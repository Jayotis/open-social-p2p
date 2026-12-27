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
//! **Taken out.** A placement its author deleted or withdrew, by a signed
//! record this node checked, keeps its row without its post, and a reply
//! its author took back keeps its row without its text: so a peer that
//! hasn't heard doesn't put either back.
//!
//! **Bounds.** A community's cache goes a day after it was begun, so
//! nothing its author took back since is shown for longer. All of them
//! together hold at most `max_bytes`, the one read longest ago going
//! first and never the one being read.

use anyhow::{Context, Result};
use iroh::{EndpointId, PublicKey};
use osp_proto::{ObjectId, SignedObject, community::CommunityId, reply::ReplyText};
use rusqlite::{OptionalExtension, params};

use super::Db;

/// The migration for a visitor's cache.
///
/// `visited_communities`: one row for a community being read, with its
/// founding record as signed, when the cache was begun and when it was
/// last read.
///
/// `visited_records`: a placement or a reply, as signed, with what came
/// beside it: the post, or the text and salt, as JSON. `gone`: its author
/// took it out, and `beside` is empty. `basis`: for a reply, what it
/// claims to stand on.
///
/// `visited_lists`: where reading a peer's list got to: `list` is
/// `content`, or a thread's ID.
pub(super) const VISITS_STEP: &str = "
    CREATE TABLE visited_communities (
        community TEXT PRIMARY KEY,
        founding  TEXT NOT NULL,
        began_ms  INTEGER NOT NULL,
        read_ms   INTEGER NOT NULL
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
        bytes        INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX visited_records_by_thread
        ON visited_records (community, kind, thread, published_ms, id);
    CREATE TABLE visited_lists (
        community TEXT NOT NULL,
        list      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        after     INTEGER NOT NULL,
        epoch     TEXT NOT NULL,
        more      INTEGER NOT NULL,
        PRIMARY KEY (community, list)
    ) WITHOUT ROWID;";

/// The kinds a visitor's cache keeps.
pub(crate) const PLACEMENT: &str = "placement";
pub(crate) const REPLY: &str = "reply";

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

/// Where reading one of a peer's lists got to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VisitedList {
    pub peer: EndpointId,
    pub after: u64,
    pub epoch: String,
    pub more: bool,
}

const COLUMNS: &str = "id, thread, parent, author, published_ms, signed, beside, basis, gone";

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
    ))
}

fn visited(row: Row) -> Result<Visited> {
    let (id, thread, parent, author, published_ms, signed, beside, basis, gone) = row;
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
    })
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

    /// A visit of `community` begins at `now`, with its checked founding
    /// record.
    pub(crate) fn visit_began(
        &self,
        community: &CommunityId,
        founding: &SignedObject,
        now: i64,
    ) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT OR IGNORE INTO visited_communities (community, founding, began_ms, read_ms)
                 VALUES (?1, ?2, ?3, ?3)",
            )?
            .execute(params![
                community.to_string(),
                serde_json::to_string(founding)?,
                now
            ])?;
        Ok(())
    }

    /// `community` was read at `now`.
    pub(crate) fn visit_read(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE visited_communities SET read_ms = ?2 WHERE community = ?1")?
            .execute(params![community.to_string(), now])?;
        Ok(())
    }

    /// Keeps a checked placement or reply in the visitor's cache. One
    /// already there stays as it is: what was taken out isn't put back.
    /// True if it's new.
    pub(crate) fn visit_keep(&self, r: &VisitedRecord) -> Result<bool> {
        let signed = serde_json::to_string(r.obj)?;
        let bytes = signed.len() + r.beside.as_deref().map_or(0, str::len);
        let kept = self
            .conn()
            .prepare_cached(
                "INSERT OR IGNORE INTO visited_records
                 (id, community, kind, thread, parent, author, published_ms, signed, beside,
                  basis, gone, bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?
            .execute(params![
                r.obj.id().to_string(),
                r.community.to_string(),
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
            ])?;
        Ok(kept > 0)
    }

    /// The cached record `id`'s author took it out, by a signed record
    /// this node checked: what came beside it goes, and the row stays so
    /// it isn't put back.
    pub(crate) fn visit_took_out(&self, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "UPDATE visited_records
                 SET gone = 1, beside = NULL, bytes = length(CAST(signed AS BLOB))
                 WHERE id = ?1 AND NOT gone",
            )?
            .execute(params![id.to_string()])?
            > 0)
    }

    /// The cached record `id`.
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

    /// The placements a visit of `community` cached, newest first, those
    /// taken out among them.
    pub(crate) fn visited_placements(&self, community: &CommunityId) -> Result<Vec<Visited>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM visited_records
             WHERE community = ?1 AND kind = 'placement' ORDER BY published_ms DESC, id"
        ))?;
        let rows = stmt
            .query_map(params![community.to_string()], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(visited).collect()
    }

    /// The replies a visit cached of `thread` in `community`, oldest
    /// first.
    pub(crate) fn visited_replies(
        &self,
        community: &CommunityId,
        thread: &str,
    ) -> Result<Vec<Visited>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM visited_records
             WHERE community = ?1 AND kind = 'reply' AND thread = ?2
             ORDER BY published_ms, id"
        ))?;
        let rows = stmt
            .query_map(params![community.to_string(), thread], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(visited).collect()
    }

    /// Where reading `list` of `community` got to, and from whom.
    pub(crate) fn visited_list(
        &self,
        community: &CommunityId,
        list: &str,
    ) -> Result<Option<VisitedList>> {
        let found: Option<(String, i64, String, bool)> = self
            .conn()
            .prepare_cached(
                "SELECT peer, after, epoch, more FROM visited_lists
                 WHERE community = ?1 AND list = ?2",
            )?
            .query_row(params![community.to_string(), list], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        let Some((peer, after, epoch, more)) = found else {
            return Ok(None);
        };
        Ok(Some(VisitedList {
            peer: peer.parse()?,
            after: after.max(0) as u64,
            epoch,
            more,
        }))
    }

    pub(crate) fn set_visited_list(
        &self,
        community: &CommunityId,
        list: &str,
        at: &VisitedList,
    ) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT OR REPLACE INTO visited_lists (community, list, peer, after, epoch, more)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                community.to_string(),
                list,
                at.peer.to_string(),
                i64::try_from(at.after).unwrap_or(i64::MAX),
                at.epoch,
                at.more
            ])?;
        Ok(())
    }

    /// The bytes a visit of `community` holds.
    pub(crate) fn visited_bytes(&self, community: &CommunityId) -> Result<u64> {
        let bytes: i64 = self
            .conn()
            .prepare_cached(
                "SELECT COALESCE(SUM(bytes), 0) FROM visited_records WHERE community = ?1",
            )?
            .query_row(params![community.to_string()], |r| r.get(0))?;
        Ok(bytes.max(0) as u64)
    }

    /// Everything a visit of `community` cached goes.
    pub(crate) fn forget_visit(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        for table in ["visited_records", "visited_lists", "visited_communities"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE community = ?1"),
                params![c],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Keeps the visitor's caches within `max_bytes` together: those
    /// begun more than `keeps_ms` ago go, then the one read longest ago,
    /// and never `reading`. Returns how many communities' caches went.
    pub(crate) fn trim_visits(
        &self,
        reading: &CommunityId,
        max_bytes: u64,
        keeps_ms: i64,
        now: i64,
    ) -> Result<usize> {
        let caches: Vec<(String, i64, i64)> = {
            let conn = self.conn();
            let mut stmt = conn.prepare_cached(
                "SELECT c.community, c.began_ms,
                        (SELECT COALESCE(SUM(bytes), 0) FROM visited_records r
                         WHERE r.community = c.community)
                 FROM visited_communities c ORDER BY c.read_ms, c.community",
            )?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut total: u64 = caches.iter().map(|(_, _, b)| (*b).max(0) as u64).sum();
        let mut gone = 0;
        for (community, began, bytes) in caches {
            let community: CommunityId = community.parse()?;
            if community == *reading {
                continue;
            }
            if began + keeps_ms <= now || total > max_bytes {
                self.forget_visit(&community)?;
                total = total.saturating_sub(bytes.max(0) as u64);
                gone += 1;
            }
        }
        Ok(gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::community_placements::tests::{HOUR, at, place, post, world, writer};
    use crate::db::community_walk::tests::key;

    const DAY: i64 = 24 * HOUR;

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        (dir, db)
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
        let before = db.community_table_rows().unwrap();
        let beans = post(&w.bob, "Beans", at(2));
        let placed = place(&w.bob, c, &beans, writer(), None, at(2));
        let thread = osp_proto::community::thread_id(&c, &beans.id()).to_string();
        let now = at(3);
        assert!(db.visited_founding(&c, DAY, now).unwrap().is_none());
        db.visit_began(&c, &w.found, now).unwrap();
        assert_eq!(
            db.visited_founding(&c, DAY, now).unwrap().unwrap().id(),
            w.found.id()
        );
        let record = |beside: Option<String>| VisitedRecord {
            community: &c,
            kind: PLACEMENT,
            thread: thread.clone(),
            parent: None,
            author: w.bob.public(),
            published_ms: at(2),
            obj: &placed,
            beside,
            basis: None,
        };
        let with_post = Some(serde_json::to_string(&beans).unwrap());
        assert!(db.visit_keep(&record(with_post.clone())).unwrap());
        assert!(!db.visit_keep(&record(with_post.clone())).unwrap(), "once");
        let held = db.visited_placements(&c).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].post().unwrap().unwrap().id(), beans.id());
        assert!(!held[0].gone);
        assert!(db.visited_bytes(&c).unwrap() > 0);
        assert_eq!(
            db.community_table_rows().unwrap(),
            before,
            "nothing of it is in the community store"
        );

        // Taken out, by a record the node checked: never put back.
        assert!(db.visit_took_out(&placed.id()).unwrap());
        assert!(!db.visit_took_out(&placed.id()).unwrap());
        assert!(!db.visit_keep(&record(with_post)).unwrap());
        let held = db.visited(&placed.id()).unwrap().unwrap();
        assert!(held.gone && held.beside.is_none());

        // Where a list was read to.
        let lee = key(99).public();
        assert_eq!(db.visited_list(&c, "content").unwrap(), None);
        let at_seven = VisitedList {
            peer: lee,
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
    }

    /// The caches' bound: the one read longest ago goes first, and never
    /// the one being read.
    #[test]
    fn the_cache_read_longest_ago_goes_first_and_never_the_one_being_read() {
        let w = world();
        let (_dir, db) = open();
        let other = CommunityId::from_bytes([9; 32]);
        let beans = post(&w.bob, "Beans", at(2));
        let keep = |c: &CommunityId, now: i64| {
            let placed = place(&w.bob, *c, &beans, writer(), None, at(2));
            db.visit_began(c, &w.found, now).unwrap();
            db.visit_keep(&VisitedRecord {
                community: c,
                kind: PLACEMENT,
                thread: "t".into(),
                parent: None,
                author: w.bob.public(),
                published_ms: at(2),
                obj: &placed,
                beside: Some(serde_json::to_string(&beans).unwrap()),
                basis: None,
            })
            .unwrap();
            db.visited_bytes(c).unwrap()
        };
        let first = keep(&w.c, at(3));
        let second = keep(&other, at(3) + HOUR);
        let now = at(3) + 2 * HOUR;
        // Room for both: nothing goes.
        assert_eq!(db.trim_visits(&other, first + second, DAY, now).unwrap(), 0);
        // Room for one: the one read longest ago goes, unless it's the
        // one being read.
        assert_eq!(db.trim_visits(&w.c, second, DAY, now).unwrap(), 1);
        assert_eq!(db.visited_bytes(&other).unwrap(), 0);
        assert_eq!(db.visited_bytes(&w.c).unwrap(), first);
        // One begun a day ago goes when another is read.
        assert_eq!(db.trim_visits(&other, u64::MAX, DAY, at(4)).unwrap(), 1);
        assert_eq!(db.visited_bytes(&w.c).unwrap(), 0);
    }
}
