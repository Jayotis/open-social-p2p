//! The owner's Activity (ADR 0038 §3): one row for each thing that
//! happened, by what it's about, with whether it's read. What an entry says
//! (names, counts, text) is read from where that's kept when it's shown, so
//! a like taken back or a reply deleted needs nothing here.

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{ObjectId, community::CommunityId};
use rusqlite::{Connection, OptionalExtension, params};

use super::Db;

/// Most entries kept, those of answers in communities aside. Past this, the
/// oldest change goes.
pub const MAX_ACTIVITY: i64 = 1_000;

/// Most entries kept of who answered the owner in communities. They're
/// counted by themselves, since anybody can make up identities there: a crowd
/// pushes out nothing but the like of it.
pub const MAX_ANSWERS: i64 = 500;

/// How the key of every entry about a community begins (ADR 0048 §5.7): an
/// app is given those only if it asks for them.
pub(crate) const ABOUT_COMMUNITIES: &str = "community:";

/// The owner became a member of `community`.
pub(crate) fn earned_key(community: &CommunityId) -> String {
    format!("{ABOUT_COMMUNITIES}member:{community}")
}

/// `community` stopped arriving, and the owner didn't pause it.
pub(crate) fn stopped_key(community: &CommunityId) -> String {
    format!("{ABOUT_COMMUNITIES}stopped:{community}")
}

/// The node stopped sending the owner's leaving of `community`, with fewer
/// than 3 nodes having confirmed it.
pub(crate) fn given_up_key(community: &CommunityId) -> String {
    format!("{ABOUT_COMMUNITIES}given_up:{community}")
}

/// A Writer offer to the owner: what the key begins with, and then the
/// recognition's ID.
pub(crate) fn offer_key_start(community: &CommunityId) -> String {
    format!("{ABOUT_COMMUNITIES}offer:{community}:")
}

pub(crate) fn offer_key(community: &CommunityId, recognition: &ObjectId) -> String {
    format!("{}{recognition}", offer_key_start(community))
}

/// `subject` was suggested as a Writer, for the owner, a moderator.
pub(crate) fn suggested_key(community: &CommunityId, subject: &PublicKey) -> String {
    format!("{ABOUT_COMMUNITIES}suggested:{community}:{subject}")
}

/// How the key of every entry of who answered the owner in a community
/// begins.
const ANSWERS: &str = "community:answer";

/// The two kinds of it: in words, and with a reaction.
pub(crate) const ANSWERED: &str = "answer";
pub(crate) const REACTED: &str = "answer_reaction";

/// Somebody answered the owner's `post` in `community`, or `reply`, a reply
/// of theirs in its thread.
pub(crate) fn answered_key(
    community: &CommunityId,
    post: &ObjectId,
    reply: Option<&ObjectId>,
    reacted: bool,
) -> String {
    let what = if reacted { REACTED } else { ANSWERED };
    match reply {
        Some(reply) => format!("{ABOUT_COMMUNITIES}{what}:{community}:{post}:{reply}"),
        None => format!("{ABOUT_COMMUNITIES}{what}:{community}:{post}"),
    }
}

/// Somebody asks the owner to sponsor `post` in `community`.
pub(crate) fn asked_key(community: &CommunityId, post: &ObjectId) -> String {
    format!("{ABOUT_COMMUNITIES}asked:{community}:{post}")
}

/// What `sponsor` said of the owner's `post` in `community`.
pub(crate) fn sponsor_key(community: &CommunityId, post: &ObjectId, sponsor: &PublicKey) -> String {
    format!("{ABOUT_COMMUNITIES}sponsor:{community}:{post}:{sponsor}")
}

/// The owner's `placement` in `community` wasn't confirmed in its day.
pub(crate) fn not_confirmed_key(community: &CommunityId, placement: &ObjectId) -> String {
    format!("{ABOUT_COMMUNITIES}unconfirmed:{community}:{placement}")
}

/// An Activity entry, as it's kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActivityRow {
    pub key: String,
    pub seq: u64,
    pub first_ms: i64,
    pub last_ms: i64,
    pub read: bool,
    /// Of who answered the owner in a community: the last answer noted.
    pub latest: Option<String>,
}

impl ActivityRow {
    pub(crate) fn about_a_community(&self) -> bool {
        self.key.starts_with(ABOUT_COMMUNITIES)
    }
}

/// Notes something for the owner's Activity under `key`. A key new here
/// gets an entry, read if `read`. One already here changes only if `again`,
/// as grouped entries do ("and 3 others liked"): it moves up and is unread.
pub(crate) fn note(conn: &Connection, key: &str, again: bool, read: bool, now: i64) -> Result<()> {
    let held: Option<i64> = conn
        .query_row(
            "SELECT first_ms FROM activity WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    // A change takes a new `seq`, never one given before (AUTOINCREMENT), so
    // a device's "read through" never covers it.
    let (first, read) = match held {
        Some(_) if !again => return Ok(()),
        Some(first) => {
            conn.execute("DELETE FROM activity WHERE key = ?1", params![key])?;
            (first, false)
        }
        None => (now, read),
    };
    conn.execute(
        "INSERT INTO activity (key, first_ms, last_ms, read) VALUES (?1, ?2, ?3, ?4)",
        params![key, first, now, read],
    )?;
    let answers = key.starts_with(ANSWERS);
    conn.execute(
        "DELETE FROM activity WHERE seq IN (
             SELECT seq FROM activity WHERE (substr(key, 1, length(?1)) = ?1) = ?2
             ORDER BY seq DESC LIMIT -1 OFFSET ?3)",
        params![
            ANSWERS,
            answers,
            if answers { MAX_ANSWERS } else { MAX_ACTIVITY }
        ],
    )?;
    Ok(())
}

/// Notes `reply`, an answer to the owner in a community, under `key`
/// (`answered_key`): the entry moves up, is unread, and keeps which answer it
/// was. So whether it says anything is known by one look.
pub(crate) fn note_answer(conn: &Connection, key: &str, reply: &ObjectId, now: i64) -> Result<()> {
    note(conn, key, true, false, now)?;
    conn.execute(
        "UPDATE activity SET latest = ?2 WHERE key = ?1",
        params![key, reply.to_string()],
    )?;
    Ok(())
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<ActivityRow> {
    Ok(ActivityRow {
        key: r.get(0)?,
        seq: r.get::<_, i64>(1)?.max(0) as u64,
        first_ms: r.get(2)?,
        last_ms: r.get(3)?,
        read: r.get(4)?,
        latest: r.get(5)?,
    })
}

impl Db {
    /// Notes something for the owner's Activity (`note`).
    pub(crate) fn note_activity(&self, key: &str, again: bool, read: bool, now: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        note(&tx, key, again, read, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Entries, the latest change first: at most `limit` of those `before`
    /// a `seq`, or of all.
    pub(crate) fn activity_rows(
        &self,
        before: Option<u64>,
        limit: usize,
    ) -> Result<Vec<ActivityRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT key, seq, first_ms, last_ms, read, latest FROM activity
             WHERE seq < ?1 ORDER BY seq DESC LIMIT ?2",
        )?;
        let before = before.map_or(i64::MAX, |b| b.min(i64::MAX as u64) as i64);
        let rows = stmt
            .query_map(params![before, limit as i64], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The entries not read, the latest change first.
    pub(crate) fn unread_activity(&self) -> Result<Vec<ActivityRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT key, seq, first_ms, last_ms, read, latest FROM activity
             WHERE read = 0 ORDER BY seq DESC",
        )?;
        let rows = stmt
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Marks read the entries named, and with `through` every one whose
    /// `seq` is no later, but for those about communities unless
    /// `communities`: the page they weren't on doesn't read them.
    pub(crate) fn mark_activity_read(
        &self,
        keys: &[String],
        through: Option<u64>,
        communities: bool,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for key in keys {
            tx.execute("UPDATE activity SET read = 1 WHERE key = ?1", params![key])?;
        }
        if let Some(through) = through {
            tx.execute(
                "UPDATE activity SET read = 1
                 WHERE seq <= ?1 AND (?2 OR substr(key, 1, length(?3)) != ?3)",
                params![
                    through.min(i64::MAX as u64) as i64,
                    communities,
                    ABOUT_COMMUNITIES
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drops an entry whose subject is gone.
    pub(crate) fn forget_activity(&self, key: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM activity WHERE key = ?1", params![key])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn keys(rows: &[ActivityRow]) -> Vec<&str> {
        rows.iter().map(|r| r.key.as_str()).collect()
    }

    #[test]
    fn a_grouped_entry_moves_up_and_is_unread_again() {
        let (_dir, db) = open();
        db.note_activity("liked:p", true, false, 1).unwrap();
        db.note_activity("reply:r", false, false, 2).unwrap();
        db.mark_activity_read(&[], Some(u64::MAX), false).unwrap();
        assert!(db.unread_activity().unwrap().is_empty());

        // A one-off entry noted again stays as it was.
        db.note_activity("reply:r", false, false, 3).unwrap();
        assert!(db.unread_activity().unwrap().is_empty());

        // A grouped one moves to the top, unread, keeping when it began.
        db.note_activity("liked:p", true, false, 4).unwrap();
        let rows = db.activity_rows(None, 10).unwrap();
        assert_eq!(keys(&rows), ["liked:p", "reply:r"]);
        assert_eq!(
            (rows[0].first_ms, rows[0].last_ms, rows[0].read),
            (1, 4, false)
        );
        assert!(rows[1].read);
    }

    #[test]
    fn read_through_a_seq_leaves_later_changes_unread() {
        let (_dir, db) = open();
        db.note_activity("a", false, false, 1).unwrap();
        db.note_activity("b", false, false, 2).unwrap();
        let seen = db.activity_rows(None, 10).unwrap()[0].seq;
        db.note_activity("c", false, false, 3).unwrap();
        db.note_activity("d", false, true, 4).unwrap();
        db.mark_activity_read(&[], Some(seen), false).unwrap();
        assert_eq!(keys(&db.unread_activity().unwrap()), ["c"]);
        db.mark_activity_read(&["c".to_string()], None, false)
            .unwrap();
        assert!(db.unread_activity().unwrap().is_empty());
    }

    /// An app that didn't ask for entries about communities marks what it
    /// showed read, and leaves those unread for one that will show them.
    #[test]
    fn reading_through_leaves_communities_unread_unless_they_were_shown() {
        let (_dir, db) = open();
        let gardeners = CommunityId::from_bytes([1; 32]);
        db.note_activity("liked:p", true, false, 1).unwrap();
        db.note_activity(&earned_key(&gardeners), false, false, 2)
            .unwrap();
        db.mark_activity_read(&[], Some(u64::MAX), false).unwrap();
        let unread = db.unread_activity().unwrap();
        assert_eq!(keys(&unread), [earned_key(&gardeners)]);
        assert!(unread[0].about_a_community());
        db.mark_activity_read(&[], Some(u64::MAX), true).unwrap();
        assert!(db.unread_activity().unwrap().is_empty());
    }

    /// A crowd answers a thousand things of the owner's in a community. Its
    /// oldest entries go, and none of anybody else's.
    #[test]
    fn a_crowd_of_answers_pushes_out_only_its_own() {
        let (_dir, db) = open();
        let gardeners = CommunityId::from_bytes([1; 32]);
        db.note_activity("liked:p", true, false, 1).unwrap();
        db.note_activity(&earned_key(&gardeners), false, false, 2)
            .unwrap();
        for i in 0..MAX_ANSWERS + 20 {
            let post = ObjectId::of(&i.to_be_bytes());
            let key = answered_key(&gardeners, &post, None, i % 2 == 0);
            note_answer(&db.conn(), &key, &post, 3 + i).unwrap();
        }
        let all = db.activity_rows(None, 5_000).unwrap();
        assert_eq!(all.len() as i64, MAX_ANSWERS + 2);
        let rest: Vec<&str> = keys(&all)
            .into_iter()
            .filter(|k| !k.starts_with(ANSWERS))
            .collect();
        assert_eq!(rest, [&earned_key(&gardeners), "liked:p"]);
        let newest = ObjectId::of(&(MAX_ANSWERS + 19).to_be_bytes());
        assert_eq!(all[0].latest, Some(newest.to_string()));
    }

    #[test]
    fn pages_read_on_and_the_oldest_go_past_the_cap() {
        let (_dir, db) = open();
        for i in 0..MAX_ACTIVITY + 5 {
            db.note_activity(&format!("k{i}"), false, false, i).unwrap();
        }
        let all = db.activity_rows(None, usize::MAX >> 1).unwrap();
        assert_eq!(all.len() as i64, MAX_ACTIVITY);
        assert_eq!(all.last().unwrap().key, "k5");
        let page = db.activity_rows(Some(all[1].seq), 2).unwrap();
        assert_eq!(keys(&page), [all[2].key.as_str(), all[3].key.as_str()]);
        db.forget_activity("k5").unwrap();
        assert_eq!(
            db.activity_rows(None, 2000).unwrap().len() as i64,
            MAX_ACTIVITY - 1
        );
    }
}
