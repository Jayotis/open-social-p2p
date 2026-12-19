//! The `@-` tag index (ADR 0046 §3.1): each post's tags, by key, with its
//! author and date. Posts that tag `@-gold` are found here without reading
//! every post's text.
//!
//! It follows the search index exactly: a post's tags are added where its
//! words are (`index_post`) and go where its words go (`remove_from_search`),
//! so a delete, a block, the hide list, eviction, a revoked key and the
//! opened-only rules take tags out with the words. An opened-only post is
//! never in it. It's derived, built from `objects`: by a migration
//! (`TAG_INDEX_STEP` in `MIGRATIONS`) on a database that hasn't got it, so
//! that the migrations leave a whole schema, and again by `Db::open` for a
//! database it went missing from since.
//!
//! The evidence for emerging groups (ADR 0046 §3.2) is read from it, not
//! kept: Jimmy resharing Alice's `@-gold` post is one act between them
//! under `@-gold`. [`Db::tag_links`] turns a tag's acts into weighted links.
//! `tags_due` marks the tags whose evidence changed, to look at again.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use osp_proto::{Note, Payload, SignedObject, tags::tags};
use rusqlite::{Connection, params};
use tracing::info;

#[cfg(any(test, feature = "sim"))]
use super::Db;
use super::{NOT_OPENED, day_of, now_ms};

/// How many days of reshares count, today included.
pub const TAG_WINDOW_DAYS: i64 = 30;

/// An act's weight halves every this many days.
pub const TAG_HALF_LIFE_DAYS: f64 = 14.0;

/// Two people linked under one tag by reshares of each other's tagged posts.
#[derive(Clone, Debug, PartialEq)]
pub struct TagLink {
    /// The pair, `a < b`.
    pub a: String,
    pub b: String,
    /// The sum over the pair's days of `0.5^(age in days / 14)`.
    pub weight: f64,
    /// The different days (since the epoch, UTC) the pair has an act on,
    /// oldest first.
    pub days: Vec<i64>,
    /// Whether `b` reshared a post of `a`'s, and whether `a` reshared one
    /// of `b`'s: a potential founder is someone whose post was reshared.
    pub a_reshared: bool,
    pub b_reshared: bool,
}

impl TagLink {
    /// The day of the pair's last act.
    pub fn last_day(&self) -> i64 {
        self.days.last().copied().unwrap_or(i64::MIN)
    }
}

#[cfg(any(test, feature = "sim"))]
impl Db {
    /// The links under `tag` (its key) from the last
    /// [`TAG_WINDOW_DAYS`] of reshares, sorted by pair.
    pub fn tag_links(&self, tag: &str) -> Result<Vec<TagLink>> {
        tag_links(&self.conn(), tag, now_ms())
    }

    /// The tags marked to look at again, oldest mark first, with when each
    /// was marked.
    pub fn tags_due(&self) -> Result<Vec<(String, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT tag, since_ms FROM tags_due ORDER BY since_ms, tag")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The tags with kept acts, for the measured run (`groups::probe`).
    pub fn tags_with_acts(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT tag FROM tag_acts ORDER BY tag")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Marks every tag with kept acts due, for measuring a pass with all of
    /// them (`groups::probe`).
    pub fn mark_every_tag_due(&self) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO tags_due (tag) SELECT DISTINCT tag FROM tag_acts",
            [],
        )?;
        stamp_due(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

/// The links under `tag` as of `now`, from the kept acts (ADR 0046 §3.2a):
/// each reshare of a post tagged `tag` by someone other than its author is
/// an act between the two, on the reshare's day. An act outlives its
/// objects' eviction, not their delete, block or hiding.
pub(crate) fn tag_links(conn: &Connection, tag: &str, now: i64) -> Result<Vec<TagLink>> {
    let today = day_of(now);
    let from = today - TAG_WINDOW_DAYS + 1;
    let mut stmt = conn.prepare_cached(
        "SELECT resharer, author, day * 86400000 FROM tag_acts WHERE tag = ?1 AND day >= ?2",
    )?;
    let rows = stmt.query_map(params![tag, from], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let acts = rows.collect::<rusqlite::Result<Vec<(String, String, i64)>>>()?;
    Ok(links_from_acts(acts, today))
}

/// Weighs acts `(resharer, author, published_ms)` into links as of the day
/// `today`. At most one act counts per pair per day, whichever direction,
/// so one busy afternoon can't build a link. Acts outside the window, and
/// anyone's reshare of their own post, don't count.
pub(crate) fn links_from_acts(
    acts: impl IntoIterator<Item = (String, String, i64)>,
    today: i64,
) -> Vec<TagLink> {
    // Per pair: its days, and which of the two had a post reshared.
    type Pair = (BTreeSet<i64>, bool, bool);
    let mut pairs: BTreeMap<(String, String), Pair> = BTreeMap::new();
    for (resharer, author, ms) in acts {
        let day = day_of(ms);
        if resharer == author || day > today || today - day >= TAG_WINDOW_DAYS {
            continue;
        }
        let a_is_author = author < resharer;
        let key = if a_is_author {
            (author, resharer)
        } else {
            (resharer, author)
        };
        let pair = pairs.entry(key).or_default();
        pair.0.insert(day);
        if a_is_author {
            pair.1 = true;
        } else {
            pair.2 = true;
        }
    }
    pairs
        .into_iter()
        .map(|((a, b), (days, a_reshared, b_reshared))| TagLink {
            a,
            b,
            weight: days
                .iter()
                .map(|day| 0.5f64.powf((today - day) as f64 / TAG_HALF_LIFE_DAYS))
                .sum(),
            days: days.into_iter().collect(),
            a_reshared,
            b_reshared,
        })
        .collect()
}

/// Dates the marks a trigger left undated (a reshare stored or removed), and
/// those of [`index_tags`] and [`remove_tags`]: a trigger can't read the
/// node's clock.
pub(super) fn stamp_due(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE tags_due SET since_ms = ?1 WHERE since_ms IS NULL",
        params![now_ms()],
    )?;
    Ok(())
}

const TAG_SCHEMA: &str = "
CREATE TABLE post_tags (
    tag          TEXT NOT NULL,
    post         TEXT NOT NULL,
    actor        TEXT NOT NULL,
    published_ms INTEGER NOT NULL,
    shown        TEXT NOT NULL,
    PRIMARY KEY (tag, post)
);
CREATE INDEX post_tags_by_post ON post_tags(post);
";

/// Puts a post's tags in the index, if it has any, and marks them to look at
/// again: reshares stored before the post can count now.
pub(super) fn index_tags(
    conn: &Connection,
    id: &str,
    note: &Note,
    published_ms: i64,
) -> Result<()> {
    let actor = note.actor.to_string();
    for tag in tags(&note.content) {
        conn.execute(
            "INSERT OR IGNORE INTO post_tags (tag, post, actor, published_ms, shown)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![tag.key, id, actor, published_ms, tag.shown],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO tags_due (tag) VALUES (?1)",
            params![tag.key],
        )?;
    }
    // Reshares held before the post now make acts (ADR 0046 §3.2a).
    super::evidence::record_post(conn, id)?;
    Ok(())
}

/// Takes a post's tags out of the index, marking them to look at again: its
/// reshares stop counting.
pub(super) fn remove_tags(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO tags_due (tag) SELECT tag FROM post_tags WHERE post = ?1",
        params![id],
    )?;
    conn.execute("DELETE FROM post_tags WHERE post = ?1", params![id])?;
    Ok(())
}

/// Stands in `MIGRATIONS` for the migration that makes the index: its work
/// is `make_tag_index`, in `migrate`, and it has no SQL of its own. A
/// database that has the index keeps it untouched, and one from before the
/// index gets it filled from the posts stored, which SQL alone can't do.
pub(super) const TAG_INDEX_STEP: &str =
    "-- post_tags (ADR 0046): made by tags::make_tag_index, this migration's step in migrate";

/// Whether the index is there.
fn tag_index_built(conn: &Connection) -> Result<bool> {
    let built = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'post_tags')",
        [],
        |row| row.get(0),
    )?;
    Ok(built)
}

/// Makes the index if it's missing, and fills it from the posts stored, in
/// the caller's transaction. One that is there is left as it is.
pub(super) fn make_tag_index(conn: &Connection) -> Result<()> {
    if tag_index_built(conn)? {
        return Ok(());
    }
    conn.execute_batch(TAG_SCHEMA)?;
    let mut tagged = 0;
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT id, signed, published_ms FROM objects WHERE kind = 'Note' AND {NOT_OPENED}"
        ))?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (id, json, published_ms) = row?;
            let obj: SignedObject = serde_json::from_str(&json).context("corrupt stored object")?;
            // Checked when it arrived; one that fails today's checks can't be
            // shown, so it isn't indexed, as in search.
            if let Ok(Payload::Note(note)) = obj.verify()
                && !note.is_reply()
            {
                index_tags(conn, &id, &note, published_ms)?;
                tagged += 1;
            }
        }
    }
    // Every tag built was marked: a rebuilt index is looked at again whole.
    stamp_due(conn)?;
    if tagged > 0 {
        info!(posts = tagged, "built the tag index");
    }
    Ok(())
}

/// Builds the index again on a database it went missing from after its
/// migrations ran: a repair, at open. The migrations make it otherwise
/// (`TAG_INDEX_STEP`).
pub(super) fn build_tag_index(conn: &Connection) -> Result<()> {
    if tag_index_built(conn)? {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    make_tag_index(&tx)?;
    tx.commit()?;
    Ok(())
}
