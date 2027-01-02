//! What the owner's app is shown of communities' posts and threads (Doc 46,
//! R1 to R3): read from what this node holds, a page at a time. Nothing
//! here asks anyone anything, and nothing here changes what the node keeps,
//! but for when its owner last looked at a thread.
//!
//! **A thread's head** is its post as one author placed it. Where it stands
//! is read from that author's chain (`community_threads`); the post itself
//! is the one kept beside a placement that shows it.
//!
//! **A reaction** is a reply that's a single emoji and that nothing answers
//! (ADR 0049, 6.2). It's drawn on what it answers, counted apart from the
//! replies, and moves no post in any order.
//!
//! **What isn't shown.** A reply its author took back, one by somebody the
//! owner blocked, and one on the project's hide list (ADR 0042) keep their
//! place only while something stands under them; with nothing there, they're
//! left out. A blocked person's record stays on this node and is served as
//! before: the block is the owner's alone (Doc 25).
//!
//! **Counting stops** at [`COUNTED`]. A thread somebody filled with a
//! hundred thousand replies costs a page no more than that.

use anyhow::{Context, Result};
use osp_proto::{
    ObjectId, PublicKey, SignedObject,
    community::{CommunityId, ThreadId},
    rpc::{MAX_REACTIONS, NotShown, PostOrder, PostPlace, Reaction, Reactions, ReplyOrder},
};
use rusqlite::{Connection, OptionalExtension, functions::FunctionFlags, params};

use super::{Db, blocks, hide};

/// The migration for stage 6.6's lists.
///
/// `community_looked`: how far the owner had seen a thread when they last
/// looked: the number the newest record here had then
/// (`community_records.seq`). By number and not by date, as a reply can
/// come long after it was signed.
///
/// The two indexes of replies get their date, so that a page is read in its
/// order instead of sorted from the whole thread.
pub(super) const LISTS_STEP: &str = "
    CREATE TABLE community_looked (
        community TEXT NOT NULL,
        thread    TEXT NOT NULL,
        seq       INTEGER NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, thread)
    ) WITHOUT ROWID;
    DROP INDEX community_replies_by_thread;
    CREATE INDEX community_replies_by_thread
        ON community_replies (community, thread, published_ms);
    DROP INDEX community_replies_by_parent;
    CREATE INDEX community_replies_by_parent ON community_replies (parent, published_ms)
        WHERE parent IS NOT NULL;
";

/// Where counting replies stops: past it there are at least that many.
pub(crate) const COUNTED: u32 = 1_000;

/// Rows of a thread read at most to count its replies, or to find its last
/// one. A thread of reactions alone costs a list no more than this.
const READ: u32 = 2_000;

/// Something stands under the reply `r`: a reply that isn't taken back, or
/// one that is and has something under it in turn.
const ANSWERED: &str = "EXISTS (SELECT 1 FROM community_replies k
     WHERE k.parent = r.id
       AND (k.text IS NOT NULL
            OR EXISTS (SELECT 1 FROM community_replies g WHERE g.parent = k.id)))";

/// The owner blocked `r`'s author, or `r` itself.
const BLOCKED: &str = "EXISTS (SELECT 1 FROM blocks b
     WHERE (b.kind = 'account' AND b.target = r.author)
        OR (b.kind = 'post' AND b.target = r.id))";

/// The project's hide list holds `r`, which the list doesn't spare: the
/// owner's own, and those of people they excepted (`hide::hides_reply`).
const LISTED: &str = "((SELECT EXISTS (SELECT 1 FROM hide_list))
     AND NOT r.own
     AND EXISTS (SELECT 1 FROM hide_list h WHERE h.kind = 'post' AND h.h = hide_entry(r.id))
     AND NOT EXISTS (SELECT 1 FROM hide_exceptions e WHERE e.actor = r.author))";

/// `r` may be read here: not taken back, blocked or listed.
fn legible() -> String {
    format!("(r.text IS NOT NULL AND NOT {BLOCKED} AND NOT {LISTED})")
}

/// `r` is drawn as a reaction.
fn reaction() -> String {
    format!(
        "({} AND single_emoji(r.text) AND NOT {ANSWERED})",
        legible()
    )
}

/// `r` is shown as a reply, with its words.
fn open_reply() -> String {
    format!(
        "({} AND NOT (single_emoji(r.text) AND NOT {ANSWERED}))",
        legible()
    )
}

/// `r` answers what `under` names, isn't the owner's, and is shown: in words,
/// or as a reaction.
fn answer_to(under: Under<'_>, reacted: bool) -> String {
    let shown = if reacted { reaction() } else { open_reply() };
    format!("{} AND NOT r.own AND {shown}", under.sql())
}

/// `r` has a place in the thread: with its words, or without them because
/// of what's under it.
fn stands() -> String {
    format!("({} OR (NOT {} AND {ANSWERED}))", open_reply(), legible())
}

/// What the answers are to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Under<'a> {
    Post(&'a CommunityId, &'a ThreadId),
    Reply(&'a ObjectId),
}

impl Under<'_> {
    /// As SQL over `r`, with its one or two parameters first.
    pub(super) fn sql(&self) -> &'static str {
        match self {
            Under::Post(..) => "r.community = ?1 AND r.thread = ?2 AND r.parent IS NULL",
            Under::Reply(_) => "r.parent = ?1 AND ?2 IS NULL",
        }
    }

    /// The answer named by the third parameter, as a table.
    const ONE: &'static str = "(SELECT * FROM community_replies WHERE id = ?3)";

    /// The newest lines there, at most [`READ`], as a table: those under the
    /// reply, or of the whole thread. With the same one or two parameters.
    fn newest(&self) -> String {
        let there = match self {
            Under::Post(..) => "community = ?1 AND thread = ?2",
            Under::Reply(_) => "parent = ?1",
        };
        format!(
            "(SELECT * FROM community_replies WHERE {there}
              ORDER BY published_ms DESC LIMIT {READ})"
        )
    }

    pub(super) fn params(&self) -> (String, Option<String>) {
        match self {
            Under::Post(c, t) => (c.to_string(), Some(t.to_string())),
            Under::Reply(id) => (id.to_string(), None),
        }
    }
}

/// A reply as the store has it, for showing.
#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub id: ObjectId,
    pub parent: Option<ObjectId>,
    pub author: PublicKey,
    pub published_ms: i64,
    /// Absent if it isn't shown, and `not_shown` says why.
    pub text: Option<String>,
    pub not_shown: Option<NotShown>,
    /// Its number among this node's records.
    pub seq: i64,
}

/// A post as one author placed it in a community.
#[derive(Clone, Debug)]
pub(crate) struct Head {
    pub community: CommunityId,
    pub thread: ThreadId,
    pub post: ObjectId,
    pub author: PublicKey,
    /// When they first placed it.
    pub placed_ms: i64,
    /// The newest reply's date that isn't a reaction, or `placed_ms`.
    pub talk_ms: i64,
}

impl Head {
    pub(crate) fn place(&self, order: PostOrder) -> PostPlace {
        PostPlace {
            ms: match order {
                PostOrder::Talk => self.talk_ms,
                PostOrder::Newest => self.placed_ms,
            },
            community: self.community,
            post: self.post,
        }
    }
}

/// Who answered something, as [`Db::answerers`] finds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answerers {
    /// How many people did.
    pub count: usize,
    /// Those whose answers came last, the latest first.
    pub latest: Vec<PublicKey>,
    /// What came last.
    pub text: String,
}

/// Whether a reply that says `text` is a reaction, while nothing answers it.
pub(super) fn reacts(text: &str) -> bool {
    text.len() <= 2 * 35 && osp_proto::emoji::single_emoji(text)
}

/// Gives `conn` the two functions the queries here use.
pub(super) fn functions(conn: &Connection) -> Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    conn.create_scalar_function("single_emoji", 1, flags, |of| {
        Ok(of.get_raw(0).as_str_or_null()?.is_some_and(reacts))
    })?;
    conn.create_scalar_function("hide_entry", 1, flags, |of| {
        let id: String = of.get(0)?;
        Ok(id.parse().ok().map(|id| hide::post_hex(&id)))
    })?;
    Ok(())
}

type ShownRow = (
    String,
    Option<String>,
    String,
    i64,
    Option<String>,
    bool,
    bool,
    i64,
);

fn shown_columns() -> String {
    format!(
        "r.id, r.parent, r.author, r.published_ms, r.text, {BLOCKED}, {LISTED},
         COALESCE((SELECT q.seq FROM community_records q WHERE q.id = r.id), 0)"
    )
}

fn shown_row(r: &rusqlite::Row) -> rusqlite::Result<ShownRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
    ))
}

fn into_shown(row: ShownRow) -> Result<Shown> {
    let (id, parent, author, published_ms, text, blocked, listed, seq) = row;
    let not_shown = match (&text, blocked, listed) {
        (_, true, _) => Some(NotShown::Blocked),
        (_, _, true) => Some(NotShown::Listed),
        (None, ..) => Some(NotShown::Deleted),
        _ => None,
    };
    Ok(Shown {
        id: id.parse()?,
        parent: parent.map(|p| p.parse()).transpose()?,
        author: author.parse()?,
        published_ms,
        text: text.filter(|_| not_shown.is_none()),
        not_shown,
        seq,
    })
}

impl Db {
    /// The posts of `community`, or of every community subscribed to, in
    /// `order`, those after `after` first, at most `limit`: whatever state
    /// they're in, which the caller reads. None by somebody the owner
    /// blocked.
    ///
    /// A thread is listed once. Anyone can sign a placement of somebody
    /// else's post, and it's kept though it shows nothing (ADR 0049, 6.3).
    /// So the head is the placement whose post is here, or else the first.
    ///
    /// It reads every placement of the communities it lists, and one reply
    /// or a few of each thread, to put them in order.
    pub(crate) fn thread_heads(
        &self,
        community: Option<&CommunityId>,
        order: PostOrder,
        after: Option<&PostPlace>,
        limit: usize,
    ) -> Result<Vec<Head>> {
        let talk = talk_of("h.c", "h.t", "h.placed");
        let by = match order {
            PostOrder::Talk => "talk",
            PostOrder::Newest => "placed",
        };
        let only = match community {
            Some(_) => "s.community = ?1",
            None => "?1 IS NULL",
        };
        let sql = format!(
            "WITH placed AS (
                 SELECT p.community AS c, p.thread AS t, p.post AS post, p.author AS author,
                        MIN(p.published_ms) AS placed,
                        MAX(EXISTS (SELECT 1 FROM community_content k WHERE k.record = p.id))
                            AS here
                 FROM community_subscriptions s
                 CROSS JOIN community_placements p INDEXED BY community_placements_by_thread
                     ON p.community = s.community
                 WHERE {only} AND s.state != 'checking'
                 GROUP BY p.community, p.thread, p.author),
             h AS (SELECT c, t, post, author, placed,
                          ROW_NUMBER() OVER (PARTITION BY c, t
                                             ORDER BY here DESC, placed, author) AS n
                   FROM placed),
             w AS (SELECT h.c, h.t, h.post, h.author, h.placed, {talk} AS talk FROM h
                   WHERE h.n = 1
                     AND NOT EXISTS (SELECT 1 FROM blocks b
                                     WHERE b.kind = 'account' AND b.target = h.author))
             SELECT c, t, post, author, placed, talk FROM w
             WHERE ?2 IS NULL OR ({by}, post, c) < (?2, ?3, ?4)
             ORDER BY {by} DESC, post DESC, c DESC LIMIT ?5"
        );
        let conn = self.conn();
        let rows: Vec<HeadRow> = conn
            .prepare_cached(&sql)?
            .query_map(
                params![
                    community.map(|c| c.to_string()),
                    after.map(|a| a.ms),
                    after.map(|a| a.post.to_string()),
                    after.map(|a| a.community.to_string()),
                    i64::try_from(limit)?,
                ],
                head_row,
            )?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(into_head).collect()
    }

    /// The head of `thread`, as `thread_heads` picks it, if this node holds
    /// a placement of its post.
    pub(crate) fn head_of(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<Option<Head>> {
        let talk = talk_of("?1", "?2", "h.placed");
        let row: Option<HeadRow> = self
            .conn()
            .prepare_cached(&format!(
                "WITH h AS (
                     SELECT p.community AS c, p.thread AS t, p.post AS post, p.author AS author,
                            MIN(p.published_ms) AS placed,
                            MAX(EXISTS (SELECT 1 FROM community_content k WHERE k.record = p.id))
                                AS here
                     FROM community_placements p
                     WHERE p.community = ?1 AND p.thread = ?2 GROUP BY p.author
                     ORDER BY here DESC, placed, p.author LIMIT 1)
                 SELECT h.c, h.t, h.post, h.author, h.placed, {talk} FROM h"
            ))?
            .query_row(params![community.to_string(), thread.to_string()], head_row)
            .optional()?;
        row.map(into_head).transpose()
    }

    /// The post kept beside a placement by `head`'s author that shows it,
    /// and whether that placement is confirmed.
    pub(crate) fn placed_post(&self, head: &Head) -> Result<Option<(SignedObject, bool)>> {
        let row: Option<(String, bool)> = self
            .conn()
            .prepare_cached(
                "SELECT c.post, p.confirmed FROM community_placements p
                 JOIN community_content c ON c.record = p.id
                 WHERE p.community = ?1 AND p.thread = ?2 AND p.author = ?3
                   AND p.gone_ms IS NULL AND (p.confirmed OR p.shown)
                 ORDER BY p.confirmed DESC, p.published_ms DESC, p.id LIMIT 1",
            )?
            .query_row(
                params![
                    head.community.to_string(),
                    head.thread.to_string(),
                    head.author.to_string()
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(json, confirmed)| {
            Ok((
                serde_json::from_str(&json).context("corrupt post beside a placement")?,
                confirmed,
            ))
        })
        .transpose()
    }

    /// Why the owner isn't shown `post`, a placed one: they blocked it, its
    /// author or a file of its, or the project's hide list holds it or one.
    pub(crate) fn post_not_shown(&self, post: &SignedObject) -> Result<Option<NotShown>> {
        let (id, payload) = (post.id(), post.stored_payload()?);
        let conn = self.conn();
        Ok(if blocks::blocks_object(&conn, &id, &payload)? {
            Some(NotShown::Blocked)
        } else if hide::hides_object(&conn, &id, &payload)? {
            Some(NotShown::Listed)
        } else {
            None
        })
    }

    /// Whether the owner blocked `actor`.
    pub(crate) fn account_blocked(&self, actor: &PublicKey) -> Result<bool> {
        blocks::blocks_account(&self.conn(), &actor.to_string())
    }

    /// How many replies of `thread` are shown, reactions apart, and how many
    /// of them came since the owner last looked, their own aside; none if
    /// they never looked. Each stops at [`COUNTED`], and at [`READ`] rows
    /// read: then there may be more, which the last says.
    pub(crate) fn thread_counts(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<(u32, Option<u32>, bool)> {
        let open = open_reply();
        let conn = self.conn();
        let (c, t) = (community.to_string(), thread.to_string());
        let (read, replies): (u32, u32) = conn
            .prepare_cached(&format!(
                "SELECT COUNT(*), COALESCE(SUM({open}), 0) FROM (
                     SELECT * FROM community_replies
                     WHERE community = ?1 AND thread = ?2
                     ORDER BY published_ms LIMIT {READ}) r"
            ))?
            .query_row(params![c, t], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let more = read == READ || replies >= COUNTED;
        let replies = replies.min(COUNTED);
        let Some(seen) = looked(&conn, &c, &t)? else {
            return Ok((replies, None, more));
        };
        // Mostly nothing came in the whole community, which one look tells.
        let newest: i64 = conn
            .prepare_cached(
                "SELECT COALESCE(MAX(seq), 0) FROM community_records
                 INDEXED BY community_records_by_scope
                 WHERE community = ?1 AND scope = 'discussion'",
            )?
            .query_row(params![c], |r| r.get(0))?;
        if newest <= seen {
            return Ok((replies, Some(0), more));
        }
        let new: u32 = conn
            .prepare_cached(&format!(
                "SELECT COUNT(*) FROM (
                     SELECT 1 FROM (
                         SELECT * FROM community_replies
                         WHERE community = ?1 AND thread = ?2
                         ORDER BY published_ms DESC LIMIT {READ}) r
                     JOIN community_records q ON q.id = r.id
                     WHERE q.seq > ?3 AND NOT r.own AND {open} LIMIT {COUNTED})"
            ))?
            .query_row(params![c, t, seen], |r| r.get(0))?;
        Ok((replies, Some(new), more))
    }

    /// The answers to `under` that have a place in the thread, in `order`,
    /// those after `after` first, at most `limit`.
    pub(crate) fn replies_under(
        &self,
        under: Under<'_>,
        order: ReplyOrder,
        after: Option<(i64, &ObjectId)>,
        limit: usize,
    ) -> Result<Vec<Shown>> {
        let (past, way) = match order {
            ReplyOrder::Oldest => (">", "ASC"),
            ReplyOrder::Newest => ("<", "DESC"),
        };
        let sql = format!(
            "SELECT {} FROM community_replies r
             WHERE {} AND (?3 IS NULL OR (r.published_ms, r.id) {past} (?3, ?4)) AND {}
             ORDER BY r.published_ms {way}, r.id {way} LIMIT ?5",
            shown_columns(),
            under.sql(),
            stands(),
        );
        let (a, b) = under.params();
        let conn = self.conn();
        let rows: Vec<ShownRow> = conn
            .prepare_cached(&sql)?
            .query_map(
                params![
                    a,
                    b,
                    after.map(|(ms, _)| ms),
                    after.map(|(_, id)| id.to_string()),
                    i64::try_from(limit)?
                ],
                shown_row,
            )?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(into_shown).collect()
    }

    /// How many answers `under` has that have a place in the thread. Stops
    /// at [`COUNTED`].
    pub(crate) fn count_answers(&self, under: Under<'_>) -> Result<u32> {
        let (a, b) = under.params();
        Ok(self
            .conn()
            .prepare_cached(&format!(
                "SELECT COUNT(*) FROM (
                     SELECT 1 FROM community_replies r WHERE {} AND {} LIMIT {COUNTED})",
                under.sql(),
                stands()
            ))?
            .query_row(params![a, b], |r| r.get(0))?)
    }

    /// The reactions to `under`, the kind that came first first. Somebody
    /// who sent the same one twice counts once.
    pub(crate) fn reactions(&self, under: Under<'_>) -> Result<Reactions> {
        let (a, b) = under.params();
        let conn = self.conn();
        let rows: Vec<(String, u32, Option<String>)> = conn
            .prepare_cached(&format!(
                "SELECT emoji, COUNT(DISTINCT author), MIN(CASE WHEN own THEN id END)
                 FROM (SELECT TRIM(r.text, ' ' || char(10)) AS emoji, r.author AS author,
                              r.own AS own, r.id AS id, r.published_ms AS at_ms
                       FROM community_replies r WHERE {} AND {}
                       ORDER BY r.published_ms LIMIT {COUNTED})
                 GROUP BY emoji ORDER BY MIN(at_ms), emoji",
                under.sql(),
                reaction()
            ))?
            .query_map(params![a, b], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let others = rows.iter().skip(MAX_REACTIONS).map(|(_, n, _)| n).sum();
        Ok(Reactions {
            kinds: rows
                .into_iter()
                .take(MAX_REACTIONS)
                .map(|(emoji, count, own)| {
                    Ok(Reaction {
                        emoji,
                        count,
                        own: own.map(|id| id.parse()).transpose()?,
                    })
                })
                .collect::<Result<_>>()?,
            others,
        })
    }

    /// Whether somebody's answer to `under` is shown, in words or as a
    /// reaction: mostly told by one look at `latest`, the last that was
    /// noted.
    pub(crate) fn is_answered(
        &self,
        under: Under<'_>,
        reacted: bool,
        latest: Option<&str>,
    ) -> Result<bool> {
        let (a, b) = under.params();
        let conn = self.conn();
        let among = |from: &str| {
            format!(
                "SELECT EXISTS (SELECT 1 FROM {from} r WHERE {})",
                answer_to(under, reacted)
            )
        };
        let noted: bool = conn
            .prepare_cached(&among(Under::ONE))?
            .query_row(params![a, b, latest], |r| r.get(0))?;
        Ok(noted
            || conn
                .prepare_cached(&among(&under.newest()))?
                .query_row(params![a, b], |r| r.get(0))?)
    }

    /// The people whose answers to `under` are shown, in words or as
    /// reactions, others than the owner. None if nobody's is. It looks at the
    /// newest [`READ`] lines there, and at `latest`, the last that was noted:
    /// a crowd of reactions hides nobody's words.
    pub(crate) fn answerers(
        &self,
        under: Under<'_>,
        reacted: bool,
        latest: Option<&str>,
    ) -> Result<Option<Answerers>> {
        let (a, b) = under.params();
        let which = answer_to(under, reacted);
        let one = |from: &str| {
            format!(
                "SELECT r.author, r.text,
                        COALESCE((SELECT q.seq FROM community_records q WHERE q.id = r.id), 0)
                 FROM {from} r WHERE {which}"
            )
        };
        let mut rows: Vec<(String, String, i64)> = self
            .conn()
            .prepare_cached(&format!(
                "{} UNION {}",
                one(Under::ONE),
                one(&under.newest())
            ))?
            .query_map(params![a, b, latest], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.sort_by_key(|(_, _, seq)| std::cmp::Reverse(*seq));
        let Some((_, text, _)) = rows.first() else {
            return Ok(None);
        };
        let text = text.clone();
        let mut latest: Vec<PublicKey> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (author, _, _) in &rows {
            if seen.insert(author) {
                latest.push(author.parse()?);
            }
        }
        Ok(Some(Answerers {
            count: latest.len(),
            latest,
            text,
        }))
    }

    /// What the owner's own reply `id` says, if it's here and they haven't
    /// taken it back.
    pub(crate) fn own_reply_text(&self, id: &ObjectId) -> Result<Option<String>> {
        let text: Option<Option<String>> = self
            .conn()
            .prepare_cached("SELECT text FROM community_replies WHERE id = ?1 AND own")?
            .query_row(params![id.to_string()], |r| r.get(0))
            .optional()?;
        Ok(text.flatten())
    }

    /// The owner's reaction `emoji` to `under`, if they have it there.
    pub(crate) fn own_reaction(&self, under: Under<'_>, emoji: &str) -> Result<Option<ObjectId>> {
        let (a, b) = under.params();
        let id: Option<String> = self
            .conn()
            .prepare_cached(&format!(
                "SELECT r.id FROM community_replies r
                 WHERE {} AND {} AND r.own AND TRIM(r.text, ' ' || char(10)) = TRIM(?3, ' ' || char(10))
                 LIMIT 1",
                under.sql(),
                reaction()
            ))?
            .query_row(params![a, b, emoji], |r| r.get(0))
            .optional()?;
        id.map(|id| id.parse()).transpose()
    }

    /// The reply `id` of `thread` as it's shown, if this node holds it.
    pub(crate) fn shown_reply(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        id: &ObjectId,
    ) -> Result<Option<Shown>> {
        let row = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {} FROM community_replies r
                 WHERE r.id = ?1 AND r.community = ?2 AND r.thread = ?3",
                shown_columns()
            ))?
            .query_row(
                params![id.to_string(), community.to_string(), thread.to_string()],
                shown_row,
            )
            .optional()?;
        row.map(into_shown).transpose()
    }

    /// How far the owner had seen `thread` when they last looked.
    pub(crate) fn thread_looked(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<Option<i64>> {
        looked(&self.conn(), &community.to_string(), &thread.to_string())
    }

    /// The number of the newest record here: what a page is as new as.
    pub(crate) fn newest_record_seq(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM community_records",
            [],
            |r| r.get(0),
        )?)
    }

    /// The owner looked at `thread` of `community` at `now`, as it was with
    /// the records up to `upto`. Never back: two devices can look in any
    /// order. Nothing is kept of a thread this node holds no post of.
    pub(crate) fn note_looked(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        upto: i64,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_looked (community, thread, seq, at_ms)
             SELECT ?1, ?2, MIN(?3, (SELECT COALESCE(MAX(seq), 0) FROM community_records)), ?4
             WHERE EXISTS (SELECT 1 FROM community_placements p
                           WHERE p.community = ?1 AND p.thread = ?2)
             ON CONFLICT (community, thread)
             DO UPDATE SET seq = MAX(seq, excluded.seq), at_ms = MAX(at_ms, excluded.at_ms)",
            params![community.to_string(), thread.to_string(), upto, now],
        )?;
        Ok(())
    }

    /// When `community` was founded, by its founding record here.
    pub(crate) fn community_founded_ms(&self, community: &CommunityId) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT published_ms FROM community_founding WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The size `community`'s posts here declare for `blob`, if one of them
    /// has it.
    pub(crate) fn community_file_size(
        &self,
        community: &CommunityId,
        blob: &osp_proto::BlobHash,
    ) -> Result<Option<u64>> {
        let size: Option<i64> = self
            .conn()
            .prepare_cached(
                "SELECT MAX(size) FROM community_media WHERE community = ?1 AND blob = ?2",
            )?
            .query_row(params![community.to_string(), blob.to_string()], |r| {
                r.get(0)
            })?;
        Ok(size.map(|s| s.max(0) as u64))
    }
}

/// When somebody last talked in the thread `t` of `c`: the date of its
/// newest shown reply, reactions aside, among the newest [`READ`], and no
/// earlier than `placed`.
fn talk_of(c: &str, t: &str, placed: &str) -> String {
    format!(
        "MAX({placed}, COALESCE((
            SELECT r.published_ms FROM (
                SELECT * FROM community_replies
                WHERE community = {c} AND thread = {t}
                ORDER BY published_ms DESC LIMIT {READ}) r
            WHERE {} LIMIT 1), {placed}))",
        open_reply()
    )
}

type HeadRow = (String, String, String, String, i64, i64);

fn head_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<HeadRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn into_head(row: HeadRow) -> Result<Head> {
    let (community, thread, post, author, placed_ms, talk_ms) = row;
    Ok(Head {
        community: community.parse()?,
        thread: thread.parse()?,
        post: post.parse()?,
        author: author.parse()?,
        placed_ms,
        talk_ms,
    })
}

fn looked(conn: &Connection, community: &str, thread: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT seq FROM community_looked WHERE community = ?1 AND thread = ?2")?
        .query_row(params![community, thread], |r| r.get(0))
        .optional()?)
}

/// What the owner saw of `community`'s threads goes with its records: they
/// get new numbers if they come again.
pub(super) fn forget(conn: &Connection, community: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM community_looked WHERE community = ?1",
        params![community],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use osp_proto::{community::thread_id, rpc::BlockTarget, standing::IssuerBasis};

    use super::*;
    use crate::db::{
        community_placements::tests::{HOUR, at, place, post, take, take_placed, writer},
        community_replies::tests::{
            Said, Talk, declare, hear_with, listening, say, take_back, talk,
        },
    };

    const MINUTE: i64 = 60 * 1000;

    fn founding() -> Option<IssuerBasis> {
        Some(IssuerBasis::Founding)
    }

    /// Talk in "Tomatoes", by founding members, each with a declaration.
    struct Room {
        t: Talk,
        _dir: tempfile::TempDir,
        db: Db,
        now: i64,
    }

    impl Room {
        fn new() -> Self {
            let t = talk();
            let (_dir, db) = listening(&t);
            Room {
                t,
                _dir,
                db,
                now: at(1) + 2 * HOUR,
            }
        }

        /// `by` says `text` a minute after whatever was said last.
        fn said(&mut self, by: &iroh::SecretKey, under: Option<&Said>, text: &str) -> Said {
            self.now += MINUTE;
            let declared = declare(by, &self.t, at(0) + HOUR);
            let basis = if by.public() == self.t.w.jimmy.public() {
                None
            } else {
                founding()
            };
            let said = say(by, &self.t, under, &declared, basis, text, self.now);
            hear_with(&self.db, &said, &declared, self.now).unwrap();
            assert!(
                self.db.held_reply(&said.0.id()).unwrap().is_some(),
                "{text:?} wasn't taken"
            );
            said
        }

        fn top(&self) -> Under<'_> {
            Under::Post(&self.t.w.c, &self.t.thread)
        }

        fn words(&self, under: Under<'_>) -> Vec<String> {
            words(
                &self
                    .db
                    .replies_under(under, ReplyOrder::Oldest, None, 100)
                    .unwrap(),
            )
        }
    }

    fn words(rows: &[Shown]) -> Vec<String> {
        rows.iter()
            .map(|r| match (&r.text, r.not_shown) {
                (Some(text), None) => text.clone(),
                (None, Some(why)) => format!("{why:?}"),
                other => panic!("neither shown nor not: {other:?}"),
            })
            .collect()
    }

    /// Doc 46, R3: a single emoji nothing answers is a reaction on what it
    /// answers. Two emoji, or one somebody answered, is a reply.
    #[test]
    fn a_single_emoji_is_a_reaction_until_somebody_answers_it() {
        let mut room = Room::new();
        let (alice, bob, kim, jimmy) = (
            room.t.w.alice.clone(),
            room.t.w.bob.clone(),
            room.t.w.kim.clone(),
            room.t.w.jimmy.clone(),
        );
        let first = room.said(&alice, None, "When do you sow?");
        room.said(&bob, Some(&first), "👍");
        room.said(&jimmy, Some(&first), " 👍\n");
        room.said(&kim, Some(&first), "🍅");
        room.said(&kim, Some(&first), "🍅🍅");
        let answered = room.said(&jimmy, Some(&first), "👀");
        let under = Under::Reply(&first.0.id());

        let got = room.db.reactions(under).unwrap();
        let kinds: Vec<(&str, u32)> = got
            .kinds
            .iter()
            .map(|k| (k.emoji.as_str(), k.count))
            .collect();
        assert_eq!(kinds, [("👍", 2), ("🍅", 1), ("👀", 1)]);
        assert_eq!(room.words(under), ["🍅🍅"]);

        room.said(&alice, Some(&answered), "Looking for what?");
        let kinds: Vec<String> = room
            .db
            .reactions(under)
            .unwrap()
            .kinds
            .into_iter()
            .map(|k| k.emoji)
            .collect();
        assert_eq!(kinds, ["👍", "🍅"]);
        assert_eq!(room.words(under), ["🍅🍅", "👀"]);
        // Reactions aren't among the replies counted: Alice's two, the two
        // tomatoes and the eyes.
        let counted = room.db.thread_counts(&room.t.w.c, &room.t.thread).unwrap();
        assert_eq!(counted, (4, None, false));
    }

    /// Somebody who sends the same reaction twice counts once, and the
    /// owner's own is named so they can take it back.
    #[test]
    fn the_same_reaction_twice_by_one_person_counts_once() {
        let mut room = Room::new();
        let (alice, bob) = (room.t.w.alice.clone(), room.t.w.bob.clone());
        let first = room.said(&alice, None, "Basil too");
        let one = room.said(&bob, Some(&first), "👍");
        room.said(&bob, Some(&first), "👍");
        let under = Under::Reply(&first.0.id());
        let got = room.db.reactions(under).unwrap();
        assert_eq!((got.kinds[0].count, got.kinds[0].own), (1, None));
        room.db
            .conn()
            .execute(
                "UPDATE community_replies SET own = 1 WHERE id = ?1",
                params![one.0.id().to_string()],
            )
            .unwrap();
        let got = room.db.reactions(under).unwrap();
        assert_eq!(got.kinds[0].own, Some(one.0.id()));
    }

    /// Bob answers Alice, and then a crowd sends reactions, more than an
    /// entry in Activity reads. By the answer that was noted it's still found
    /// that he did. What nobody can read any more says nothing.
    #[test]
    fn a_crowd_of_reactions_hides_nobodys_words() {
        let mut room = Room::new();
        let (alice, bob) = (room.t.w.alice.clone(), room.t.w.bob.clone());
        let first = room.said(&alice, None, "Basil too");
        let words = room.said(&bob, Some(&first), "How much of it?");
        let id = words.0.id().to_string();
        let other = room.said(&bob, None, "Dill").0.id().to_string();
        let crowd = |parent: &str| {
            let sql = format!(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {})
                 INSERT INTO community_replies
                     (id, community, thread, parent, author, day, published_ms, standing, part,
                      bytes, text_bytes, salt, text)
                 SELECT printf('%064x', i), community, thread, parent, printf('%064x', i), day,
                        published_ms + i, standing, part, bytes, text_bytes, salt, '\u{1f44d}'
                 FROM community_replies, n WHERE id = '{parent}'",
                READ + 5
            );
            room.db.conn().execute(&sql, []).unwrap();
        };
        crowd(&id);
        let under = Under::Reply(&first.0.id());
        let who = |latest: Option<&str>| {
            let who = room.db.answerers(under, false, latest).unwrap();
            who.map(|w| (w.count, w.latest, w.text))
        };
        assert_eq!(who(None), None, "further back than it reads");
        let by_bob = (1, vec![bob.public()], "How much of it?".to_string());
        assert_eq!(who(Some(&id)), Some(by_bob));
        let counts = |reacted, latest| room.db.is_answered(under, reacted, latest).unwrap();
        assert!(counts(false, Some(&id)) && counts(true, None));
        assert!(!counts(false, None));
        // Another reply of his, elsewhere, is no answer to this one.
        assert!(!counts(false, Some(&other)));

        let block = BlockTarget::Account {
            actor: bob.public(),
        };
        room.db.block(&block, &alice.public()).unwrap();
        assert!(!counts(false, Some(&id)));
        assert_eq!(who(Some(&id)), None);
    }

    /// A reply taken back keeps its place while something stands under it,
    /// without its words, and is left out when nothing does.
    #[test]
    fn a_reply_taken_back_keeps_its_place_only_for_what_is_under_it() {
        let mut room = Room::new();
        let (alice, bob) = (room.t.w.alice.clone(), room.t.w.bob.clone());
        let first = room.said(&alice, None, "Sow in March");
        let under = room.said(&bob, Some(&first), "April here");
        let alone = room.said(&alice, None, "Never mind");
        for said in [&first, &alone] {
            room.now += MINUTE;
            let back = take_back(&alice, &room.t, said, room.now);
            take(&room.db, &back, room.now).unwrap();
        }
        assert_eq!(room.words(room.top()), ["Deleted"]);
        assert_eq!(room.words(Under::Reply(&first.0.id())), ["April here"]);

        // The last answer goes too: nothing is left to keep a place for.
        room.now += MINUTE;
        let back = take_back(&bob, &room.t, &under, room.now);
        take(&room.db, &back, room.now).unwrap();
        assert!(room.words(room.top()).is_empty());
        assert_eq!(
            room.db.thread_counts(&room.t.w.c, &room.t.thread).unwrap(),
            (0, None, false)
        );
    }

    /// Doc 46, R3: a person the owner blocked isn't read, in replies or in
    /// reactions, and what others answered them stays. Their record is
    /// still on the node and still served.
    #[test]
    fn a_blocked_persons_replies_arent_shown_and_are_still_held() {
        let mut room = Room::new();
        let (alice, bob, kim) = (
            room.t.w.alice.clone(),
            room.t.w.bob.clone(),
            room.t.w.kim.clone(),
        );
        let first = room.said(&bob, None, "Peat is fine");
        room.said(&alice, Some(&first), "It isn't");
        room.said(&bob, None, "Nobody answers this");
        let liked = room.said(&alice, None, "Compost");
        room.said(&bob, Some(&liked), "👎");
        room.db
            .block(
                &BlockTarget::Account {
                    actor: bob.public(),
                },
                &kim.public(),
            )
            .unwrap();

        assert_eq!(room.words(room.top()), ["Blocked", "Compost"]);
        assert_eq!(room.words(Under::Reply(&first.0.id())), ["It isn't"]);
        assert!(
            room.db
                .reactions(Under::Reply(&liked.0.id()))
                .unwrap()
                .kinds
                .is_empty()
        );
        let (replies, ..) = room.db.thread_counts(&room.t.w.c, &room.t.thread).unwrap();
        assert_eq!(replies, 2);
        let text = room.db.community_text_beside(&first.0.id()).unwrap();
        assert_eq!(text.unwrap().text, "Peat is fine");
    }

    /// Pages in either order meet end to end: nothing twice, nothing left
    /// out, also among replies with the same date.
    #[test]
    fn pages_of_answers_meet_end_to_end_in_both_orders() {
        let mut room = Room::new();
        let (alice, bob) = (room.t.w.alice.clone(), room.t.w.bob.clone());
        for n in 0..7 {
            let by = if n % 2 == 0 { &alice } else { &bob };
            room.said(by, None, &format!("reply {n}"));
            if n % 3 == 0 {
                // The next one gets this one's date.
                room.now -= MINUTE;
            }
        }
        let whole = room.words(room.top());
        assert_eq!(whole.len(), 7);
        for (order, want) in [
            (ReplyOrder::Oldest, whole.clone()),
            (ReplyOrder::Newest, whole.iter().rev().cloned().collect()),
        ] {
            let mut got = Vec::new();
            let mut after: Option<(i64, ObjectId)> = None;
            loop {
                let page = room
                    .db
                    .replies_under(
                        room.top(),
                        order,
                        after.as_ref().map(|(ms, id)| (*ms, id)),
                        2,
                    )
                    .unwrap();
                let Some(last) = page.last() else { break };
                after = Some((last.published_ms, last.id));
                got.extend(words(&page));
            }
            assert_eq!(got, want, "{order:?}");
        }
    }

    /// What came since the owner looked is new by when it came and not by
    /// its date, and the owner's own never is.
    #[test]
    fn what_came_since_the_owner_looked_is_new_whatever_its_date() {
        let mut room = Room::new();
        let (alice, bob) = (room.t.w.alice.clone(), room.t.w.bob.clone());
        let (c, thread) = (room.t.w.c, room.t.thread);
        room.said(&alice, None, "One");
        let seen = room.db.newest_record_seq().unwrap();
        room.db.note_looked(&c, &thread, seen, room.now).unwrap();
        assert_eq!(
            room.db.thread_counts(&c, &thread).unwrap(),
            (1, Some(0), false)
        );
        // Signed before "One", and it came after.
        room.now -= 30 * MINUTE;
        let late = room.said(&bob, None, "Two");
        assert_eq!(
            room.db.thread_counts(&c, &thread).unwrap(),
            (2, Some(1), false)
        );
        let row = room
            .db
            .shown_reply(&c, &thread, &late.0.id())
            .unwrap()
            .unwrap();
        assert!(row.seq > seen);
        // Another device looked at an older page afterwards.
        let now_seen = room.db.newest_record_seq().unwrap();
        room.db
            .note_looked(&c, &thread, now_seen, room.now)
            .unwrap();
        room.db.note_looked(&c, &thread, seen, room.now).unwrap();
        assert_eq!(
            room.db.thread_counts(&c, &thread).unwrap(),
            (2, Some(0), false)
        );
        // A number from nowhere can't make what comes next old.
        room.db
            .note_looked(&c, &thread, i64::MAX, room.now)
            .unwrap();
        room.now += HOUR;
        room.said(&bob, None, "Three");
        assert_eq!(
            room.db.thread_counts(&c, &thread).unwrap(),
            (3, Some(1), false)
        );
    }

    /// R1: the post with the newest reply first, and reactions move
    /// nothing; or the newest post first. Pages meet end to end.
    #[test]
    fn posts_are_listed_by_talk_or_by_date_and_reactions_move_nothing() {
        let mut room = Room::new();
        let (alice, bob) = (room.t.w.alice.clone(), room.t.w.bob.clone());
        let mut posts = vec![room.t.post.id()];
        for n in 1..4 {
            let day = at(1) + n * 10 * MINUTE;
            let one = post(&bob, &format!("Post {n}"), day);
            let placed = place(&bob, room.t.w.c, &one, writer(), None, day);
            take_placed(&room.db, &placed, &one, day).unwrap();
            posts.push(one.id());
        }
        let list = |room: &Room, order| {
            let mut got = Vec::new();
            let mut after = None;
            loop {
                let page = room
                    .db
                    .thread_heads(Some(&room.t.w.c), order, after.as_ref(), 3)
                    .unwrap();
                let Some(last) = page.last() else { break };
                after = Some(last.place(order));
                got.extend(page.iter().map(|h| h.post));
            }
            got
        };
        let newest: Vec<ObjectId> = posts.iter().rev().copied().collect();
        assert_eq!(list(&room, PostOrder::Talk), newest, "nobody said anything");
        assert_eq!(list(&room, PostOrder::Newest), newest);

        room.said(&alice, None, "👍");
        assert_eq!(list(&room, PostOrder::Talk), newest, "a reaction moved it");
        room.said(&alice, None, "Lovely");
        let mut talk = vec![posts[0]];
        talk.extend(newest.iter().filter(|p| **p != posts[0]));
        assert_eq!(list(&room, PostOrder::Talk), talk);
        assert_eq!(list(&room, PostOrder::Newest), newest);
    }

    /// The head says where it stands through its author's chain, and the
    /// post beside it is there only while it's shown.
    #[test]
    fn a_heads_post_is_there_while_it_is_shown() {
        let room = Room::new();
        let head = room
            .db
            .head_of(&room.t.w.c, &room.t.thread)
            .unwrap()
            .unwrap();
        let (post, confirmed) = room.db.placed_post(&head).unwrap().unwrap();
        assert_eq!((post.id(), confirmed), (room.t.post.id(), false));
        assert_eq!(room.db.post_not_shown(&post).unwrap(), None);
        room.db
            .block(
                &BlockTarget::Account {
                    actor: room.t.w.bob.public(),
                },
                &room.t.w.kim.public(),
            )
            .unwrap();
        assert_eq!(
            room.db.post_not_shown(&post).unwrap(),
            Some(NotShown::Blocked)
        );
        assert!(
            room.db
                .head_of(&room.t.w.c, &thread_id(&room.t.w.c, &ObjectId::of(b"none")))
                .unwrap()
                .is_none()
        );
    }

    /// Seventy others sign a placement of Bob's post, each at the moment
    /// Bob's was signed, which a node keeps without the post (ADR 0049,
    /// 6.3). The thread is listed once, as Bob's, and the lists go on past
    /// it to what comes after. Without Bob's here it's listed once all the
    /// same, as whoever's comes first.
    #[test]
    fn a_thread_is_listed_once_whoever_else_signed_for_its_post() {
        let room = Room::new();
        let (c, bob) = (room.t.w.c, room.t.w.bob.public());
        let later = post(&room.t.w.alice, "Beans", at(1) + HOUR);
        let placed = place(&room.t.w.alice, c, &later, writer(), None, at(1) + HOUR);
        take_placed(&room.db, &placed, &later, at(1) + HOUR).unwrap();
        for n in 100..170u8 {
            let other = iroh::SecretKey::from_bytes(&[n; 32]).public();
            room.db
                .conn()
                .execute(
                    "INSERT INTO community_placements
                         (id, community, thread, post, author, published_ms)
                     SELECT ?1, community, thread, post, ?2, published_ms
                     FROM community_placements WHERE id = ?3",
                    params![
                        ObjectId::from_bytes([n; 32]).to_string(),
                        other.to_string(),
                        room.t.placed.id().to_string()
                    ],
                )
                .unwrap();
        }
        let list = |order| {
            let mut got = Vec::new();
            let mut after = None;
            loop {
                let page = room
                    .db
                    .thread_heads(Some(&c), order, after.as_ref(), 1)
                    .unwrap();
                let Some(head) = page.first() else { break };
                after = Some(head.place(order));
                got.push((head.post, head.author));
            }
            got
        };
        let alices = (later.id(), room.t.w.alice.public());
        for order in [PostOrder::Talk, PostOrder::Newest] {
            assert_eq!(list(order), [alices, (room.t.post.id(), bob)]);
        }
        let head = room.db.head_of(&c, &room.t.thread).unwrap().unwrap();
        assert_eq!(head.author, bob);
        room.db
            .conn()
            .execute("DELETE FROM community_content", [])
            .unwrap();
        assert_eq!(list(PostOrder::Talk).len(), 2);
    }

    /// What somebody the owner blocked placed isn't read for the lists.
    #[test]
    fn a_blocked_persons_posts_are_passed_over_by_the_lists() {
        let room = Room::new();
        let heads = || {
            room.db
                .thread_heads(None, PostOrder::Talk, None, 10)
                .unwrap()
                .len()
        };
        assert_eq!(heads(), 1);
        room.db
            .block(
                &BlockTarget::Account {
                    actor: room.t.w.bob.public(),
                },
                &room.t.w.kim.public(),
            )
            .unwrap();
        assert_eq!(heads(), 0);
    }
}
