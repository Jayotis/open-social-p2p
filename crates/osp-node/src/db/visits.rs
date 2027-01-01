//! A visitor's private cache (ADR 0049, 6.4; Doc 36, decision 37).
//!
//! Lee reads a community without subscribing. What his node reads goes
//! here and nowhere else: not into the community store, whose tables a
//! node's lists and `get` answers are read from, so none of it is ever
//! served on, counted as work, held for anyone, or shown to a peer. The
//! tables' names don't begin with `community` for that reason: nothing
//! that walks the community store finds them.
//!
//! **What's kept:** the community's founding record, the placements his
//! node read with their posts, and the replies of the threads he opened
//! with their texts. Each was checked before it was kept
//! (`community_visit`).
//!
//! **One node's view.** A community's cache is what one node, its
//! `source`, listed. A record is shown only while it's `listed`: named in
//! a list read from that node. When Lee reads the community from another
//! node, everything the first one gave goes, and the lists are read from
//! their start: nothing one node alone gave is shown as another's.
//!
//! **Taken out.** A placement its author deleted or withdrew, by a signed
//! record this node checked, keeps its row without its post, and a reply
//! its author took back keeps its row without its text. Those rows stay
//! when the source changes, unlisted: a node that hasn't heard doesn't
//! put either back, and one that never listed them isn't shown to hold
//! them.
//!
//! **Bounds.** A community's cache goes a day after it was begun, so
//! nothing its author took back since is shown for longer
//! (`expire_visits`, which the node runs by itself). All of them together
//! hold at most `max_bytes`, checked as each record is kept: the cache
//! read longest ago goes first, never the one being read, and a record
//! that doesn't fit then isn't kept.

use anyhow::{Context, Result, ensure};
use iroh::{EndpointId, PublicKey};
use osp_proto::{
    ObjectId, SignedObject,
    community::CommunityId,
    reply::ReplyText,
    rpc::{NotShown, VisitInfo},
};
use rusqlite::{Connection, OptionalExtension, params};

use super::Db;

/// The migration for a visitor's cache.
///
/// `visited_communities`: one row for a community being read, with its
/// founding record as signed, the node it's read from, when the cache
/// was begun and when it was last read. `bytes`: what it counts against
/// the caches' room, its founding record and its records' `bytes`.
///
/// `visited_records`: a placement or a reply, as signed, with what came
/// beside it: the post, or the text and salt, as JSON. `gone`: its author
/// took it out, and `beside` is empty. `listed`: the community's source
/// named it. `basis`: for a reply, what it claims to stand on. `bytes`:
/// the record, what's beside it, and `ROW_BYTES`.
///
/// `visited_lists`: where reading the source's list got to: `list` is
/// `content`, or a thread's ID.
pub(super) const VISITS_STEP: &str = "
    CREATE TABLE visited_communities (
        community TEXT PRIMARY KEY,
        founding  TEXT NOT NULL,
        source    TEXT NOT NULL,
        began_ms  INTEGER NOT NULL,
        read_ms   INTEGER NOT NULL,
        bytes     INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE visited_records (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        kind         TEXT NOT NULL,
        thread       TEXT NOT NULL,
        parent       TEXT,
        author       TEXT NOT NULL,
        published_ms INTEGER NOT NULL,
        signed       TEXT NOT NULL,
        beside       TEXT,
        basis        TEXT,
        gone         INTEGER NOT NULL DEFAULT 0,
        listed       INTEGER NOT NULL DEFAULT 1,
        bytes        INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX visited_records_by_thread
        ON visited_records (community, kind, thread, published_ms, id);
    CREATE TABLE visited_lists (
        community TEXT NOT NULL,
        list      TEXT NOT NULL,
        after     INTEGER NOT NULL,
        epoch     TEXT NOT NULL,
        more      INTEGER NOT NULL,
        PRIMARY KEY (community, list)
    ) WITHOUT ROWID;";

/// The kinds a visitor's cache keeps.
pub(crate) const PLACEMENT: &str = "placement";
pub(crate) const REPLY: &str = "reply";

/// What a row of `visited_records` counts beside its record: its IDs,
/// its author and its place in the index, which a short record wouldn't
/// otherwise pay for.
const ROW_BYTES: usize = 512;

/// A placement or a reply to keep in a visitor's cache.
pub(crate) struct VisitedRecord<'a> {
    pub community: &'a CommunityId,
    pub kind: &'static str,
    pub thread: String,
    pub parent: Option<ObjectId>,
    pub author: PublicKey,
    pub published_ms: i64,
    pub obj: &'a SignedObject,
    /// The post, or the reply's text and salt, as JSON. None: its author
    /// took it out.
    pub beside: Option<String>,
    pub basis: Option<&'static str>,
}

/// What became of a record a visit read (`visit_keep`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kept {
    /// It's in the cache now.
    New,
    /// It was there, and stays as it was.
    Held,
    /// The caches' room doesn't take it.
    NoRoom,
}

/// A row of a visitor's cache, as read back.
#[derive(Debug, Clone)]
pub(crate) struct Visited {
    pub id: ObjectId,
    pub thread: String,
    pub parent: Option<ObjectId>,
    pub author: PublicKey,
    pub published_ms: i64,
    pub signed: String,
    pub beside: Option<String>,
    pub basis: Option<String>,
    /// Its author took it out.
    #[cfg_attr(not(test), allow(dead_code))]
    pub gone: bool,
    /// The node the community is read from named it.
    pub listed: bool,
}

impl Visited {
    /// The post that came beside a placement.
    pub(crate) fn post(&self) -> Result<Option<SignedObject>> {
        self.beside
            .as_deref()
            .map(|json| serde_json::from_str(json).context("corrupt cached post"))
            .transpose()
    }

    /// The text that came beside a reply.
    pub(crate) fn text(&self) -> Result<Option<ReplyText>> {
        self.beside
            .as_deref()
            .map(|json| serde_json::from_str(json).context("corrupt cached text"))
            .transpose()
    }
}

/// Where reading one of the source's lists got to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VisitedList {
    pub after: u64,
    pub epoch: String,
    pub more: bool,
}

const COLUMNS: &str =
    "id, thread, parent, author, published_ms, signed, beside, basis, gone, listed";

type Row = (
    String,
    String,
    Option<String>,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
    bool,
    bool,
);

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
    ))
}

fn visited(row: Row) -> Result<Visited> {
    let (id, thread, parent, author, published_ms, signed, beside, basis, gone, listed) = row;
    Ok(Visited {
        id: id.parse()?,
        thread,
        parent: parent.map(|p| p.parse()).transpose()?,
        author: author.parse()?,
        published_ms,
        signed,
        beside,
        basis,
        gone,
        listed,
    })
}

/// Everything a visit of `community` cached goes.
fn forget(conn: &Connection, community: &str) -> Result<()> {
    for table in ["visited_records", "visited_lists", "visited_communities"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE community = ?1"),
            params![community],
        )?;
    }
    Ok(())
}

/// Whether the caches take `bytes` more for `reading` within `max_bytes`
/// together. If they would with other communities' caches gone, those
/// read longest ago go first, as few as it takes. Never `reading`'s own:
/// where that alone is too much with `bytes`, nothing goes.
fn make_room(conn: &Connection, reading: &str, bytes: u64, max_bytes: u64) -> Result<bool> {
    let own: i64 = conn
        .query_row(
            "SELECT bytes FROM visited_communities WHERE community = ?1",
            params![reading],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    if (own.max(0) as u64).saturating_add(bytes) > max_bytes {
        return Ok(false);
    }
    loop {
        let total: i64 = conn.query_row(
            "SELECT COALESCE(SUM(bytes), 0) FROM visited_communities",
            [],
            |r| r.get(0),
        )?;
        if (total.max(0) as u64).saturating_add(bytes) <= max_bytes {
            return Ok(true);
        }
        let oldest: Option<String> = conn
            .query_row(
                "SELECT community FROM visited_communities WHERE community <> ?1
                 ORDER BY read_ms, community LIMIT 1",
                params![reading],
                |r| r.get(0),
            )
            .optional()?;
        match oldest {
            Some(community) => forget(conn, &community)?,
            None => return Ok(false),
        }
    }
}

impl Db {
    /// The founding record of `community` as a visit cached it, if its
    /// cache is still kept at `now`: one begun more than `keeps_ms` ago
    /// goes first, with all it held.
    pub(crate) fn visited_founding(
        &self,
        community: &CommunityId,
        keeps_ms: i64,
        now: i64,
    ) -> Result<Option<SignedObject>> {
        let conn = self.conn();
        let c = community.to_string();
        let kept: Option<(String, i64)> = conn
            .prepare_cached(
                "SELECT founding, began_ms FROM visited_communities WHERE community = ?1",
            )?
            .query_row(params![c], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match kept {
            Some((_, began)) if began + keeps_ms <= now => {
                drop(conn);
                self.forget_visit(community)?;
                Ok(None)
            }
            Some((founding, _)) => Ok(Some(
                serde_json::from_str(&founding).context("corrupt cached founding record")?,
            )),
            None => Ok(None),
        }
    }

    /// The node `community`'s cache is read from.
    pub(crate) fn visit_source(&self, community: &CommunityId) -> Result<Option<EndpointId>> {
        let source: Option<String> = self
            .conn()
            .prepare_cached("SELECT source FROM visited_communities WHERE community = ?1")?
            .query_row(params![community.to_string()], |r| r.get(0))
            .optional()?;
        Ok(source.map(|s| s.parse()).transpose()?)
    }

    /// A visit of `community` begins at `now`, read from `source`, with
    /// its checked founding record. One already begun stays as it is.
    /// False: the caches' room doesn't take the founding record.
    pub(crate) fn visit_began(
        &self,
        community: &CommunityId,
        founding: &SignedObject,
        source: EndpointId,
        now: i64,
        max_bytes: u64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let begun: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM visited_communities WHERE community = ?1)",
            params![c],
            |r| r.get(0),
        )?;
        if begun {
            return Ok(true);
        }
        let founding = serde_json::to_string(founding)?;
        if !make_room(&tx, &c, founding.len() as u64, max_bytes)? {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO visited_communities
             (community, founding, source, began_ms, read_ms, bytes)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
            params![c, founding, source.to_string(), now, founding.len() as i64],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// `community` is read from `source` from now on. If that's another
    /// node than it was read from, what the cache held of that node's
    /// goes, and its lists with it. The rows of what this node saw taken
    /// out stay, unlisted, so they aren't put back. True if the source
    /// changed.
    pub(crate) fn visit_reads_from(
        &self,
        community: &CommunityId,
        source: EndpointId,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, source) = (community.to_string(), source.to_string());
        let was: Option<String> = tx
            .query_row(
                "SELECT source FROM visited_communities WHERE community = ?1",
                params![c],
                |r| r.get(0),
            )
            .optional()?;
        if was.is_none_or(|was| was == source) {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM visited_records WHERE community = ?1 AND NOT gone",
            params![c],
        )?;
        tx.execute(
            "UPDATE visited_records SET listed = 0 WHERE community = ?1",
            params![c],
        )?;
        tx.execute("DELETE FROM visited_lists WHERE community = ?1", params![c])?;
        tx.execute(
            "UPDATE visited_communities
             SET source = ?2,
                 bytes = length(CAST(founding AS BLOB))
                       + (SELECT COALESCE(SUM(bytes), 0) FROM visited_records r
                          WHERE r.community = ?1)
             WHERE community = ?1",
            params![c, source],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// `community` was read at `now`.
    pub(crate) fn visit_read(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE visited_communities SET read_ms = ?2 WHERE community = ?1")?
            .execute(params![community.to_string(), now])?;
        Ok(())
    }

    /// Keeps a checked placement or reply, which the community's source
    /// listed, in the visitor's cache, if the caches hold no more than
    /// `max_bytes` together with it (`make_room`). One already there
    /// stays as it is: what was taken out isn't put back.
    pub(crate) fn visit_keep(&self, r: &VisitedRecord, max_bytes: u64) -> Result<Kept> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (id, c) = (r.obj.id().to_string(), r.community.to_string());
        let held = tx.execute(
            "UPDATE visited_records SET listed = 1 WHERE id = ?1 AND community = ?2",
            params![id, c],
        )?;
        if held > 0 {
            tx.commit()?;
            return Ok(Kept::Held);
        }
        let signed = serde_json::to_string(r.obj)?;
        let bytes = signed.len() + r.beside.as_deref().map_or(0, str::len) + ROW_BYTES;
        if !make_room(&tx, &c, bytes as u64, max_bytes)? {
            return Ok(Kept::NoRoom);
        }
        tx.execute(
            "INSERT INTO visited_records
             (id, community, kind, thread, parent, author, published_ms, signed, beside,
              basis, gone, listed, bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12)",
            params![
                id,
                c,
                r.kind,
                r.thread,
                r.parent.map(|p| p.to_string()),
                r.author.to_string(),
                r.published_ms,
                signed,
                r.beside,
                r.basis,
                r.beside.is_none(),
                bytes as i64
            ],
        )?;
        let counted = tx.execute(
            "UPDATE visited_communities SET bytes = bytes + ?2 WHERE community = ?1",
            params![c, bytes as i64],
        )?;
        ensure!(counted == 1, "no visit of that community was begun");
        tx.commit()?;
        Ok(Kept::New)
    }

    /// The community's source named the record `id` in a list. True if
    /// the cache holds it: it's listed from now on, as it is.
    pub(crate) fn visit_listed(&self, community: &CommunityId, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "UPDATE visited_records SET listed = 1 WHERE id = ?1 AND community = ?2",
            )?
            .execute(params![id.to_string(), community.to_string()])?
            > 0)
    }

    /// The cached record `id`'s author took it out, by a signed record
    /// this node checked: what came beside it goes, and the row stays so
    /// it isn't put back.
    pub(crate) fn visit_took_out(&self, id: &ObjectId) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let id = id.to_string();
        let held: Option<(String, i64, i64)> = tx
            .query_row(
                "SELECT community, bytes, length(CAST(signed AS BLOB)) FROM visited_records
                 WHERE id = ?1 AND NOT gone",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((community, was, signed)) = held else {
            return Ok(false);
        };
        let bytes = signed + ROW_BYTES as i64;
        tx.execute(
            "UPDATE visited_records SET gone = 1, beside = NULL, bytes = ?2 WHERE id = ?1",
            params![id, bytes],
        )?;
        tx.execute(
            "UPDATE visited_communities SET bytes = bytes - ?2 WHERE community = ?1",
            params![community, was - bytes],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// The cached record `id`, listed by the community's source or not.
    pub(crate) fn visited(&self, id: &ObjectId) -> Result<Option<Visited>> {
        let found = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM visited_records WHERE id = ?1"
            ))?
            .query_row(params![id.to_string()], row)
            .optional()?;
        found.map(visited).transpose()
    }

    /// The placements the source of `community`'s cache listed, newest
    /// first, those taken out among them.
    pub(crate) fn visited_placements(&self, community: &CommunityId) -> Result<Vec<Visited>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM visited_records
             WHERE community = ?1 AND kind = 'placement' AND listed
             ORDER BY published_ms DESC, id"
        ))?;
        let rows = stmt
            .query_map(params![community.to_string()], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(visited).collect()
    }

    /// The replies the source of `community`'s cache listed of `thread`,
    /// oldest first.
    pub(crate) fn visited_replies(
        &self,
        community: &CommunityId,
        thread: &str,
    ) -> Result<Vec<Visited>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM visited_records
             WHERE community = ?1 AND kind = 'reply' AND thread = ?2 AND listed
             ORDER BY published_ms, id"
        ))?;
        let rows = stmt
            .query_map(params![community.to_string(), thread], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(visited).collect()
    }

    /// Where reading `list` of `community` from its source got to.
    pub(crate) fn visited_list(
        &self,
        community: &CommunityId,
        list: &str,
    ) -> Result<Option<VisitedList>> {
        let found: Option<(i64, String, bool)> = self
            .conn()
            .prepare_cached(
                "SELECT after, epoch, more FROM visited_lists
                 WHERE community = ?1 AND list = ?2",
            )?
            .query_row(params![community.to_string(), list], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        Ok(found.map(|(after, epoch, more)| VisitedList {
            after: after.max(0) as u64,
            epoch,
            more,
        }))
    }

    /// Reading `list` of `community` got to `at`. Nothing is noted for a
    /// community whose cache has gone since the reading began.
    pub(crate) fn set_visited_list(
        &self,
        community: &CommunityId,
        list: &str,
        at: &VisitedList,
    ) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT OR REPLACE INTO visited_lists (community, list, after, epoch, more)
                 SELECT ?1, ?2, ?3, ?4, ?5
                 WHERE EXISTS (SELECT 1 FROM visited_communities WHERE community = ?1)",
            )?
            .execute(params![
                community.to_string(),
                list,
                i64::try_from(at.after).unwrap_or(i64::MAX),
                at.epoch,
                at.more
            ])?;
        Ok(())
    }

    /// What the visits hold, in all: for tests, and counted from the
    /// rows, not from the totals kept beside them.
    pub(crate) fn visit_cache(&self) -> Result<crate::community_visit::VisitCache> {
        let conn = self.conn();
        let (communities, founding): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(length(CAST(founding AS BLOB))), 0)
             FROM visited_communities",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (records, bytes): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM visited_records",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let counted: i64 = conn.query_row(
            "SELECT COALESCE(SUM(bytes), 0) FROM visited_communities",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            counted == founding + bytes,
            "the visits' rows hold {} bytes, and their totals say {counted}",
            founding + bytes
        );
        Ok(crate::community_visit::VisitCache {
            communities: communities.max(0) as u64,
            records: records.max(0) as u64,
            bytes: counted.max(0) as u64,
        })
    }

    /// Why the owner isn't shown a reply read on a visit: they blocked who
    /// wrote it, or the project's hide list holds it.
    pub(crate) fn visited_not_shown(&self, reply: &Visited) -> Result<Option<NotShown>> {
        let obj: SignedObject =
            serde_json::from_str(&reply.signed).context("corrupt cached record")?;
        self.post_not_shown(&obj)
    }

    /// The communities with a cache, the one read most lately first, each
    /// with when it goes, `keeps_ms` after it was begun. Their names are in
    /// their founding records.
    pub(crate) fn visits(&self, keeps_ms: i64) -> Result<Vec<VisitInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT community, source, bytes, began_ms FROM visited_communities
             ORDER BY read_ms DESC, community",
        )?;
        let rows: Vec<(String, String, i64, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(community, source, bytes, began_ms)| {
                Ok(VisitInfo {
                    community: community.parse().context("a stored community")?,
                    name: None,
                    from: source.parse().context("a stored endpoint")?,
                    bytes: bytes.max(0) as u64,
                    until_ms: began_ms + keeps_ms,
                })
            })
            .collect()
    }

    /// Everything a visit of `community` cached goes.
    pub(crate) fn forget_visit(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        forget(&tx, &community.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// The caches begun more than `keeps_ms` before `now` go, whole, and so
    /// do those of communities the owner subscribes to by now: they're read
    /// from the node's own store. Returns how many communities' caches went.
    pub(crate) fn expire_visits(&self, keeps_ms: i64, now: i64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let past: Vec<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT community FROM visited_communities
                 WHERE began_ms + ?1 <= ?2
                    OR community IN (SELECT community FROM community_subscriptions
                                     WHERE state <> 'checking')",
            )?;
            stmt.query_map(params![keeps_ms, now], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for community in &past {
            forget(&tx, community)?;
        }
        tx.commit()?;
        Ok(past.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::community_placements::tests::{HOUR, World, at, place, post, world, writer};
    use crate::db::community_walk::tests::{key, subscribed};

    const DAY: i64 = 24 * HOUR;
    /// Room nothing here comes near.
    const ROOMY: u64 = 1 << 30;

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        (dir, db)
    }

    /// A placement of the post `text`, by Bob, to keep in `c`'s cache.
    struct Placed {
        c: CommunityId,
        post: SignedObject,
        placement: SignedObject,
        author: PublicKey,
    }

    impl Placed {
        fn new(w: &World, c: CommunityId, text: &str) -> Self {
            let post = post(&w.bob, text, at(2));
            let placement = place(&w.bob, c, &post, writer(), None, at(2));
            Placed {
                c,
                post,
                placement,
                author: w.bob.public(),
            }
        }

        fn record(&self) -> VisitedRecord<'_> {
            VisitedRecord {
                community: &self.c,
                kind: PLACEMENT,
                thread: "t".into(),
                parent: None,
                author: self.author,
                published_ms: at(2),
                obj: &self.placement,
                beside: Some(serde_json::to_string(&self.post).unwrap()),
                basis: None,
            }
        }

        fn id(&self) -> ObjectId {
            self.placement.id()
        }
    }

    /// What a visitor's cache keeps, and that it's no part of the
    /// community store: Lee's node reads Gardeners without subscribing.
    ///
    /// - The founding record, a placement with its post: kept, and read
    ///   back. The community store's tables hold not one row more.
    /// - The placement's author takes it out: its post goes, the row
    ///   stays, and the same placement offered again isn't put back.
    /// - A day after the cache was begun it goes, whole.
    #[test]
    fn a_visitors_cache_is_kept_apart_and_what_was_taken_out_stays_out() {
        let w = world();
        let (_dir, db) = open();
        let c = w.c;
        let alices = key(98).public();
        let before = db.community_table_rows().unwrap();
        let beans = Placed::new(&w, c, "Beans");
        let now = at(3);
        assert!(db.visited_founding(&c, DAY, now).unwrap().is_none());
        assert!(db.visit_keep(&beans.record(), ROOMY).is_err(), "no visit");
        assert!(db.visit_began(&c, &w.found, alices, now, ROOMY).unwrap());
        assert_eq!(
            db.visited_founding(&c, DAY, now).unwrap().unwrap().id(),
            w.found.id()
        );
        assert_eq!(db.visit_source(&c).unwrap(), Some(alices));
        assert_eq!(db.visit_keep(&beans.record(), ROOMY).unwrap(), Kept::New);
        assert_eq!(
            db.visit_keep(&beans.record(), ROOMY).unwrap(),
            Kept::Held,
            "once"
        );
        let held = db.visited_placements(&c).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].post().unwrap().unwrap().id(), beans.post.id());
        assert!(!held[0].gone && held[0].listed);
        let with_post = db.visit_cache().unwrap();
        assert_eq!((with_post.communities, with_post.records), (1, 1));
        assert_eq!(
            db.community_table_rows().unwrap(),
            before,
            "nothing of it is in the community store"
        );

        // Taken out, by a record the node checked: never put back, and
        // its post no longer counted.
        assert!(db.visit_took_out(&beans.id()).unwrap());
        assert!(!db.visit_took_out(&beans.id()).unwrap());
        assert_eq!(db.visit_keep(&beans.record(), ROOMY).unwrap(), Kept::Held);
        let held = db.visited(&beans.id()).unwrap().unwrap();
        assert!(held.gone && held.beside.is_none());
        let post_bytes = serde_json::to_string(&beans.post).unwrap().len() as u64;
        assert_eq!(
            db.visit_cache().unwrap().bytes,
            with_post.bytes - post_bytes
        );

        // Where a list was read to.
        assert_eq!(db.visited_list(&c, "content").unwrap(), None);
        let at_seven = VisitedList {
            after: 7,
            epoch: "e".into(),
            more: true,
        };
        db.set_visited_list(&c, "content", &at_seven).unwrap();
        assert_eq!(db.visited_list(&c, "content").unwrap(), Some(at_seven));

        // A day after it was begun, all of it goes.
        assert!(
            db.visited_founding(&c, DAY, now + DAY - 1)
                .unwrap()
                .is_some()
        );
        assert!(db.visited_founding(&c, DAY, now + DAY).unwrap().is_none());
        assert!(db.visited_placements(&c).unwrap().is_empty());
        assert_eq!(db.visited_list(&c, "content").unwrap(), None);
        assert_eq!(db.visit_cache().unwrap(), Default::default());
    }

    /// The caches' room holds for all of them together, as each record
    /// is kept (corrected on review: it was looked at once a page was
    /// in, and only for the community being read).
    ///
    /// - With room for both communities' records, both are kept.
    /// - A record that fits only without the other community's cache:
    ///   that cache goes, the one read longest ago first.
    /// - A record the community being read has no room for by itself:
    ///   not kept, and no other cache goes for it.
    /// - Never past the room, whatever is offered and however often.
    #[test]
    fn the_caches_keep_to_their_room_together_and_the_one_read_longest_ago_goes_first() {
        let w = world();
        let (_dir, db) = open();
        let (gardeners, bakers, walkers) = (
            w.c,
            CommunityId::from_bytes([9; 32]),
            CommunityId::from_bytes([10; 32]),
        );
        let from = key(98).public();
        let bytes = || db.visit_cache().unwrap().bytes;
        // What one community with one placement takes.
        let beans = Placed::new(&w, gardeners, "Beans");
        assert!(
            db.visit_began(&gardeners, &w.found, from, at(3), ROOMY)
                .unwrap()
        );
        let founding = bytes();
        assert_eq!(db.visit_keep(&beans.record(), ROOMY).unwrap(), Kept::New);
        let one = bytes();
        let record = one - founding;
        assert!(record > ROW_BYTES as u64);

        // Room for three communities' founding records and three
        // placements, and not four.
        let room = 3 * founding + 3 * record + record / 2;
        let bread = Placed::new(&w, bakers, "Bread");
        let hills = Placed::new(&w, walkers, "Hills");
        assert!(
            db.visit_began(&bakers, &w.found, from, at(3) + HOUR, room)
                .unwrap()
        );
        assert_eq!(db.visit_keep(&bread.record(), room).unwrap(), Kept::New);
        assert!(
            db.visit_began(&walkers, &w.found, from, at(3) + 2 * HOUR, room)
                .unwrap()
        );
        assert_eq!(db.visit_keep(&hills.record(), room).unwrap(), Kept::New);
        assert_eq!(db.visit_cache().unwrap().communities, 3);
        // Gardeners is read again, so Bakers is the one read longest ago.
        db.visit_read(&gardeners, at(3) + 3 * HOUR).unwrap();

        // A fourth placement, in Walkers: Bakers' cache goes for it, and
        // only Bakers'.
        let dales = Placed::new(&w, walkers, "Dales");
        assert_eq!(db.visit_keep(&dales.record(), room).unwrap(), Kept::New);
        assert!(db.visited(&bread.id()).unwrap().is_none());
        assert!(db.visit_source(&bakers).unwrap().is_none());
        assert!(db.visited(&beans.id()).unwrap().is_some());
        assert!(bytes() <= room);

        // More in Walkers, as often as it's offered: Gardeners' goes
        // next, then nothing does, and nothing more is kept.
        let mut kept = 2;
        for n in 0..60 {
            let more = Placed::new(&w, walkers, &format!("F{n:04}"));
            for _ in 0..3 {
                match db.visit_keep(&more.record(), room).unwrap() {
                    Kept::New => kept += 1,
                    Kept::Held => {}
                    Kept::NoRoom => assert!(db.visited(&more.id()).unwrap().is_none()),
                }
                assert!(bytes() <= room, "past its room at {n}");
            }
        }
        assert!(db.visit_source(&gardeners).unwrap().is_none());
        assert_eq!(db.visit_cache().unwrap().communities, 1);
        assert_eq!(db.visited_placements(&walkers).unwrap().len(), kept);
        assert!(kept < 62 && bytes() + record > room, "filled, and no more");

        // What the community being read has no room for by itself isn't
        // kept, and no other cache goes for it: a founding record, and a
        // placement.
        assert!(
            !db.visit_began(&bakers, &w.found, from, at(4), founding - 1)
                .unwrap()
        );
        assert!(
            db.visit_began(&bakers, &w.found, from, at(4), ROOMY)
                .unwrap()
        );
        let small = founding + record - 1;
        assert_eq!(db.visit_keep(&bread.record(), small).unwrap(), Kept::NoRoom);
        assert!(db.visited(&bread.id()).unwrap().is_none());
        assert_eq!(db.visit_cache().unwrap().communities, 2, "Walkers' stays");
    }

    /// A community's cache is one node's view (corrected on review: what
    /// Mallory's node alone gave was shown when Lee read from Alice's).
    ///
    /// - Read from Mallory's node: two placements, one of them taken out
    ///   by its author's signed withdrawal.
    /// - Read from Alice's node: what Mallory's gave is gone from the
    ///   cache, the lists begin again, and nothing is shown until
    ///   Alice's node lists it.
    /// - The one taken out stays in the cache, unlisted: when Alice's
    ///   node lists it, it's still taken out.
    #[test]
    fn another_source_begins_again_and_what_was_taken_out_stays_out() {
        let w = world();
        let (_dir, db) = open();
        let c = w.c;
        let (mallorys, alices) = (key(97).public(), key(98).public());
        let beans = Placed::new(&w, c, "Beans");
        let seeds = Placed::new(&w, c, "Buy my seeds");
        assert!(
            db.visit_began(&c, &w.found, mallorys, at(3), ROOMY)
                .unwrap()
        );
        let founding = db.visit_cache().unwrap().bytes;
        assert_eq!(db.visit_keep(&beans.record(), ROOMY).unwrap(), Kept::New);
        assert_eq!(db.visit_keep(&seeds.record(), ROOMY).unwrap(), Kept::New);
        assert!(db.visit_took_out(&beans.id()).unwrap());
        let at_seven = VisitedList {
            after: 7,
            epoch: "e".into(),
            more: false,
        };
        db.set_visited_list(&c, "content", &at_seven).unwrap();
        assert_eq!(db.visited_placements(&c).unwrap().len(), 2);

        // The same node again: nothing changes.
        assert!(!db.visit_reads_from(&c, mallorys).unwrap());
        assert_eq!(db.visited_placements(&c).unwrap().len(), 2);

        // Alice's node: begun again.
        assert!(db.visit_reads_from(&c, alices).unwrap());
        assert_eq!(db.visit_source(&c).unwrap(), Some(alices));
        assert!(db.visited_placements(&c).unwrap().is_empty());
        assert_eq!(db.visited_list(&c, "content").unwrap(), None);
        assert!(
            db.visited(&seeds.id()).unwrap().is_none(),
            "Mallory's alone"
        );
        let out = db.visited(&beans.id()).unwrap().unwrap();
        assert!(out.gone && !out.listed, "kept, and not shown");
        let cache = db.visit_cache().unwrap();
        assert_eq!((cache.communities, cache.records), (1, 1));
        assert!(cache.bytes > founding, "what's kept is counted");
        assert!(db.visited_founding(&c, DAY, at(3)).unwrap().is_some());

        // Alice's node lists the placement that was taken out, as a node
        // that hasn't heard does: it's hers too, and still out.
        assert!(!db.visit_listed(&c, &seeds.id()).unwrap());
        assert!(db.visit_listed(&c, &beans.id()).unwrap());
        assert_eq!(db.visit_keep(&beans.record(), ROOMY).unwrap(), Kept::Held);
        let held = db.visited_placements(&c).unwrap();
        assert_eq!(held.len(), 1);
        assert!(held[0].gone && held[0].post().unwrap().is_none());
    }

    /// The caches past their day go without a visit (corrected on
    /// review: one went only when its community, or another, was read
    /// again).
    #[test]
    fn caches_past_their_day_go_by_themselves() {
        let w = world();
        let (_dir, db) = open();
        let (gardeners, bakers) = (w.c, CommunityId::from_bytes([9; 32]));
        let from = key(98).public();
        let beans = Placed::new(&w, gardeners, "Beans");
        let bread = Placed::new(&w, bakers, "Bread");
        let began = at(3);
        assert!(
            db.visit_began(&gardeners, &w.found, from, began, ROOMY)
                .unwrap()
        );
        assert!(
            db.visit_began(&bakers, &w.found, from, began + HOUR, ROOMY)
                .unwrap()
        );
        for placed in [&beans, &bread] {
            assert_eq!(db.visit_keep(&placed.record(), ROOMY).unwrap(), Kept::New);
        }
        let list = VisitedList {
            after: 1,
            epoch: String::new(),
            more: false,
        };
        db.set_visited_list(&gardeners, "content", &list).unwrap();
        // Reading it since doesn't make it last longer.
        db.visit_read(&gardeners, began + 23 * HOUR).unwrap();

        assert_eq!(db.expire_visits(DAY, began + DAY - 1).unwrap(), 0);
        assert_eq!(db.visit_cache().unwrap().communities, 2);
        assert_eq!(db.expire_visits(DAY, began + DAY).unwrap(), 1);
        assert!(db.visit_source(&gardeners).unwrap().is_none());
        assert!(db.visited(&beans.id()).unwrap().is_none());
        assert_eq!(db.visited_list(&gardeners, "content").unwrap(), None);
        // A reading of it that was under way leaves nothing behind.
        db.set_visited_list(&gardeners, "content", &list).unwrap();
        assert_eq!(db.visited_list(&gardeners, "content").unwrap(), None);
        assert!(db.visit_keep(&beans.record(), ROOMY).is_err());
        assert!(db.visited(&beans.id()).unwrap().is_none());
        assert!(db.visited(&bread.id()).unwrap().is_some(), "an hour left");
        assert_eq!(db.expire_visits(DAY, began + DAY + HOUR).unwrap(), 1);
        assert_eq!(db.visit_cache().unwrap(), Default::default());
    }

    /// Lee looks at Gardeners and subscribes: what the visit read goes, and
    /// what he read of another community stays its day.
    #[test]
    fn a_visits_cache_goes_once_he_subscribes() {
        let w = world();
        let (_dir, db) = open();
        let (gardeners, bakers) = (w.c, CommunityId::from_bytes([9; 32]));
        let (from, began) = (key(98).public(), at(3));
        for c in [gardeners, bakers] {
            assert!(db.visit_began(&c, &w.found, from, began, ROOMY).unwrap());
        }
        assert_eq!(db.expire_visits(DAY, began).unwrap(), 0);
        subscribed(&db, &w.found, &gardeners);
        assert_eq!(db.expire_visits(DAY, began).unwrap(), 1);
        assert!(db.visit_source(&gardeners).unwrap().is_none());
        assert!(db.visit_source(&bakers).unwrap().is_some());
    }
}
