//! The `@-` tag index (ADR 0046 §3.1): each post's tags, by key, with its
//! author and date. Posts that tag `@-gold` are found here without reading
//! every post's text.
//!
//! It follows the search index exactly: a post's tags are added where its
//! words are (`index_post`) and go where its words go (`remove_from_search`),
//! so a delete, a block, the hide list, eviction, a revoked key and the
//! opened-only rules take tags out with the words. An opened-only post is
//! never in it. Like the search index it's derived, so it isn't in
//! `MIGRATIONS`: `Db::open` builds it from `objects` when it's missing.

use anyhow::{Context, Result};
use osp_proto::{Note, Payload, SignedObject, tags::tags};
use rusqlite::{Connection, params};
use tracing::info;

use super::NOT_OPENED;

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

/// Puts a post's tags in the index, if it has any.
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
    }
    Ok(())
}

/// Takes a post's tags out of the index.
pub(super) fn remove_tags(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM post_tags WHERE post = ?1", params![id])?;
    Ok(())
}

/// Builds the index if it's missing, from the posts stored: on a database
/// from before it, or one it was dropped from.
pub(super) fn build_tag_index(conn: &Connection) -> Result<()> {
    let built: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'post_tags')",
        [],
        |row| row.get(0),
    )?;
    if built {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(TAG_SCHEMA)?;
    let mut tagged = 0;
    {
        let mut stmt = tx.prepare(&format!(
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
                index_tags(&tx, &id, &note, published_ms)?;
                tagged += 1;
            }
        }
    }
    tx.commit()?;
    if tagged > 0 {
        info!(posts = tagged, "built the tag index");
    }
    Ok(())
}
