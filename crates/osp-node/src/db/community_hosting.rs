//! Hosting notifications and the holders a busy author names (ADR 0047,
//! as amended 2026-12-10, stage 4 part E).
//!
//! Three sides, each with its own table:
//!
//! - **Kim's node, sending.** `community_hosting_out` holds the
//!   notifications waiting to go: one a file and author, due after a random
//!   wait, tried again an hour apart, at most `MAX_QUEUED` in all, the
//!   oldest dropped first past that.
//! - **Alice's node, the author's.** `community_announcers` keeps who
//!   announced a copy of each of her files, at most `MAX_ANNOUNCERS` a
//!   file, each for `ANNOUNCED_FOR_MS`, with when its piece check passed.
//!   Only one that passed is ever named.
//! - **Kim's node, asking.** `community_who_hosts` notes which authors'
//!   nodes answered busy for a file, so it asks them `who_hosts` once their
//!   wait ends, at most once a day a file; `community_named` keeps the
//!   names they gave, for a day, as sources of that one file.

use anyhow::{Context, Result};
use iroh::{EndpointId, PublicKey};
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::params;

use super::Db;
use crate::db::carriers::DAY_MS;

/// Most notifications waiting to go, the node's whole queue.
pub(crate) const MAX_QUEUED: usize = 1024;
/// How long a notification waits for its author's profile before it's
/// dropped.
pub(crate) const PROFILE_WAIT_MS: i64 = 7 * DAY_MS;
/// The wait before a notification is tried again.
pub(crate) const RETRY_AFTER_MS: i64 = 60 * 60 * 1000;
/// Tries after the first, before a notification is dropped.
pub(crate) const MAX_RETRIES: u32 = 3;
/// Most announcers kept of one file.
pub(crate) const MAX_ANNOUNCERS: usize = 64;
/// How long an announcement holds, from its notification.
pub(crate) const ANNOUNCED_FOR_MS: i64 = 7 * DAY_MS;
/// The wait before an announcer whose check couldn't reach it, or found
/// it busy, is checked again.
pub(crate) const CHECK_AGAIN_MS: i64 = 60 * 60 * 1000;
/// How long a name from an author's node is a source, and the least time
/// between two `who_hosts` about one file to one author's node: its draw
/// holds for the day.
pub(crate) const NAMED_FOR_MS: i64 = DAY_MS;

/// A notification waiting to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outgoing {
    pub blob: BlobHash,
    pub author: PublicKey,
    pub queued_ms: i64,
    pub tries: u32,
}

/// An announcement waiting for its piece check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unchecked {
    pub community: CommunityId,
    pub blob: BlobHash,
    pub endpoint: EndpointId,
}

impl Db {
    /// Queues a notification of `blob` for `community` to each of
    /// `authors`, due at `due_ms`, unless one is already waiting. Past
    /// `MAX_QUEUED`, the oldest go. The number queued, and the number
    /// dropped for room.
    pub(crate) fn queue_hosting(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        authors: &[PublicKey],
        now: i64,
        due_ms: i64,
    ) -> Result<(usize, usize)> {
        let conn = self.conn();
        let mut queued = 0;
        for a in authors {
            queued += conn.execute(
                "INSERT OR IGNORE INTO community_hosting_out
                 (community, blob, author, queued_ms, due_ms, tries)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                params![
                    community.to_string(),
                    blob.to_string(),
                    a.to_string(),
                    now,
                    due_ms
                ],
            )?;
        }
        let over = conn
            .query_row("SELECT COUNT(*) FROM community_hosting_out", [], |r| {
                r.get::<_, i64>(0)
            })?
            .saturating_sub(MAX_QUEUED as i64);
        let dropped = if over > 0 {
            conn.execute(
                "DELETE FROM community_hosting_out WHERE rowid IN
                 (SELECT rowid FROM community_hosting_out
                  ORDER BY queued_ms, rowid LIMIT ?1)",
                params![over],
            )?
        } else {
            0
        };
        Ok((queued, dropped))
    }

    /// `community`'s notifications due at `now`, the longest waiting first,
    /// at most `limit`.
    pub(crate) fn hosting_due(
        &self,
        community: &CommunityId,
        now: i64,
        limit: usize,
    ) -> Result<Vec<Outgoing>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT blob, author, queued_ms, tries FROM community_hosting_out
             WHERE community = ?1 AND due_ms <= ?2
             ORDER BY due_ms, queued_ms LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), now, limit as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, u32>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(blob, author, queued_ms, tries)| {
                Ok(Outgoing {
                    blob: blob.parse().context("a queued notification's file")?,
                    author: author.parse().context("a queued notification's author")?,
                    queued_ms,
                    tries,
                })
            })
            .collect()
    }

    /// A notification sent and answered, or dropped.
    pub(crate) fn hosting_done(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        author: &PublicKey,
    ) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_hosting_out WHERE community = ?1 AND blob = ?2 AND author = ?3",
            params![community.to_string(), blob.to_string(), author.to_string()],
        )?;
        Ok(())
    }

    /// A notification to try again at `due_ms`, after `tries` tries.
    pub(crate) fn hosting_later(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        author: &PublicKey,
        due_ms: i64,
        tries: u32,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_hosting_out SET due_ms = ?4, tries = ?5
             WHERE community = ?1 AND blob = ?2 AND author = ?3",
            params![
                community.to_string(),
                blob.to_string(),
                author.to_string(),
                due_ms,
                tries
            ],
        )?;
        Ok(())
    }

    /// Keeps `endpoint` as an announcer of `blob` for `community` from
    /// `now`: a new one waits for its piece check, one announced again
    /// keeps its check and starts its time again. Past `MAX_ANNOUNCERS` of
    /// the file, the oldest go. Whether it was new.
    pub(crate) fn take_announcer(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        endpoint: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let (c, b) = (community.to_string(), blob.to_string());
        let updated = conn.execute(
            "UPDATE community_announcers SET announced_ms = ?4
             WHERE community = ?1 AND blob = ?2 AND endpoint = ?3",
            params![c, b, endpoint.to_string(), now],
        )?;
        if updated > 0 {
            return Ok(false);
        }
        conn.execute(
            "INSERT INTO community_announcers (community, blob, endpoint, announced_ms, checked_ms)
             VALUES (?1, ?2, ?3, ?4, NULL)",
            params![c, b, endpoint.to_string(), now],
        )?;
        conn.execute(
            "DELETE FROM community_announcers WHERE rowid IN
             (SELECT rowid FROM community_announcers WHERE community = ?1 AND blob = ?2
              ORDER BY announced_ms DESC, rowid DESC LIMIT -1 OFFSET ?3)",
            params![c, b, MAX_ANNOUNCERS as i64],
        )?;
        Ok(true)
    }

    /// Announcements not yet checked and not expired at `now`, the oldest
    /// never tried first, then those tried at least `CHECK_AGAIN_MS` ago,
    /// at most `limit`.
    pub(crate) fn announcers_to_check(&self, now: i64, limit: usize) -> Result<Vec<Unchecked>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT community, blob, endpoint FROM community_announcers
             WHERE checked_ms IS NULL AND announced_ms > ?1
               AND (tried_ms IS NULL OR tried_ms <= ?3)
             ORDER BY tried_ms IS NOT NULL, announced_ms LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(
                params![now - ANNOUNCED_FOR_MS, limit as i64, now - CHECK_AGAIN_MS],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(c, b, e)| {
                Ok(Unchecked {
                    community: c.parse().context("an announcement's community")?,
                    blob: b.parse().context("an announcement's file")?,
                    endpoint: e.parse().context("an announcer")?,
                })
            })
            .collect()
    }

    /// An announcer's piece check passed at `now`.
    pub(crate) fn announcer_checked(&self, a: &Unchecked, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE community_announcers SET checked_ms = ?4
             WHERE community = ?1 AND blob = ?2 AND endpoint = ?3",
            params![
                a.community.to_string(),
                a.blob.to_string(),
                a.endpoint.to_string(),
                now
            ],
        )?;
        Ok(())
    }

    /// An announcer's check couldn't reach it, or found it busy, at `now`:
    /// checked again after `CHECK_AGAIN_MS`.
    pub(crate) fn announcer_tried(&self, a: &Unchecked, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE community_announcers SET tried_ms = ?4
             WHERE community = ?1 AND blob = ?2 AND endpoint = ?3",
            params![
                a.community.to_string(),
                a.blob.to_string(),
                a.endpoint.to_string(),
                now
            ],
        )?;
        Ok(())
    }

    /// An announcer whose piece check failed: it isn't named for the file.
    pub(crate) fn drop_announcer(&self, a: &Unchecked) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_announcers WHERE community = ?1 AND blob = ?2 AND endpoint = ?3",
            params![
                a.community.to_string(),
                a.blob.to_string(),
                a.endpoint.to_string()
            ],
        )?;
        Ok(())
    }

    /// Drops the announcements expired at `now`: how many, and how many of
    /// those were never checked.
    pub(crate) fn expire_announcers(&self, now: i64) -> Result<(usize, usize)> {
        let conn = self.conn();
        let before = now - ANNOUNCED_FOR_MS;
        let unchecked = conn.query_row(
            "SELECT COUNT(*) FROM community_announcers
             WHERE announced_ms <= ?1 AND checked_ms IS NULL",
            params![before],
            |r| r.get::<_, i64>(0),
        )? as usize;
        let expired = conn.execute(
            "DELETE FROM community_announcers WHERE announced_ms <= ?1",
            params![before],
        )?;
        Ok((expired, unchecked))
    }

    /// The announcers of `blob` for `community` whose piece check passed,
    /// not expired at `now`.
    pub(crate) fn checked_announcers(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT endpoint FROM community_announcers
             WHERE community = ?1 AND blob = ?2 AND checked_ms IS NOT NULL
               AND announced_ms > ?3",
        )?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    blob.to_string(),
                    now - ANNOUNCED_FOR_MS
                ],
                |r| r.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|e| e.parse().context("an announcer"))
            .collect()
    }

    /// `author`, an author's media endpoint, answered busy for `blob` at
    /// `now`: it's asked `who_hosts` once its wait ends, unless it was
    /// asked about the file in the last day. Whether that's now due.
    pub(crate) fn note_who_hosts_due(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        author: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let (c, b, a) = (community.to_string(), blob.to_string(), author.to_string());
        let changed = conn.execute(
            "INSERT INTO community_who_hosts (community, blob, author, due_ms, asked_ms)
             VALUES (?1, ?2, ?3, ?4, NULL)
             ON CONFLICT (community, blob, author) DO UPDATE SET due_ms = excluded.due_ms
             WHERE community_who_hosts.due_ms IS NULL
               AND (community_who_hosts.asked_ms IS NULL OR community_who_hosts.asked_ms <= ?5)",
            params![c, b, a, now, now - NAMED_FOR_MS],
        )?;
        Ok(changed > 0)
    }

    /// `community`'s `who_hosts` due, the earliest first, at most `limit`:
    /// each file and the author's media endpoint to ask.
    pub(crate) fn who_hosts_due(
        &self,
        community: &CommunityId,
        limit: usize,
    ) -> Result<Vec<(BlobHash, EndpointId)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT blob, author FROM community_who_hosts
             WHERE community = ?1 AND due_ms IS NOT NULL
             ORDER BY due_ms LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), limit as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(b, a)| {
                Ok((
                    b.parse().context("a who_hosts file")?,
                    a.parse().context("a who_hosts author")?,
                ))
            })
            .collect()
    }

    /// `who_hosts` about `blob` asked of `author` at `now`, or given up: not
    /// due again for a day.
    pub(crate) fn who_hosts_asked(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        author: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_who_hosts SET due_ms = NULL, asked_ms = ?4
             WHERE community = ?1 AND blob = ?2 AND author = ?3",
            params![
                community.to_string(),
                blob.to_string(),
                author.to_string(),
                now
            ],
        )?;
        Ok(())
    }

    /// Keeps `hosts`, named by an author's node at `now`, as sources of
    /// `blob` for a day.
    pub(crate) fn take_named(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        hosts: &[EndpointId],
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        for h in hosts {
            conn.execute(
                "INSERT INTO community_named (community, blob, host, named_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (community, blob, host) DO UPDATE SET named_ms = excluded.named_ms",
                params![community.to_string(), blob.to_string(), h.to_string(), now],
            )?;
        }
        Ok(())
    }

    /// The hosts named for `blob` of `community` in the day before `now`.
    pub(crate) fn named_hosts(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT host FROM community_named
             WHERE community = ?1 AND blob = ?2 AND named_ms > ?3
             ORDER BY named_ms DESC, host",
        )?;
        let rows = stmt
            .query_map(
                params![community.to_string(), blob.to_string(), now - NAMED_FOR_MS],
                |r| r.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|h| h.parse().context("a named host"))
            .collect()
    }

    /// Forgets names and `who_hosts` asks older than a day at `now`, and
    /// those of files this node holds for the community now.
    pub(crate) fn prune_named(&self, now: i64) -> Result<()> {
        let conn = self.conn();
        let before = now - NAMED_FOR_MS;
        conn.execute(
            "DELETE FROM community_named WHERE named_ms <= ?1",
            params![before],
        )?;
        conn.execute(
            "DELETE FROM community_who_hosts WHERE due_ms IS NULL AND asked_ms <= ?1",
            params![before],
        )?;
        Ok(())
    }

    /// Forgets what part E noted of `community`, as on unsubscribing:
    /// notifications waiting, announcers, `who_hosts` asks and names.
    pub(crate) fn forget_hosting(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        for table in [
            "community_hosting_out",
            "community_announcers",
            "community_who_hosts",
            "community_named",
        ] {
            conn.execute(
                &format!("DELETE FROM {table} WHERE community = ?1"),
                params![community.to_string()],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    const HOUR: i64 = RETRY_AFTER_MS;

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn blob(n: u32) -> BlobHash {
        let mut b = [0; 32];
        b[..4].copy_from_slice(&n.to_le_bytes());
        BlobHash::from_bytes(b)
    }

    fn endpoint() -> EndpointId {
        SecretKey::generate().public()
    }

    /// One notification a file and author; the queue stays within
    /// `MAX_QUEUED`, the oldest going; due ones come the longest waiting
    /// first; a retry moves one later; a done one goes.
    #[test]
    fn notifications_wait_in_a_bounded_queue() {
        let (_dir, db) = open();
        let c = CommunityId::from_bytes([1; 32]);
        let (alice, bob) = (endpoint(), endpoint());
        let t = 1_800_000_000_000;
        assert_eq!(
            db.queue_hosting(&c, &blob(0), &[alice, bob], t, t + 10)
                .unwrap(),
            (2, 0)
        );
        assert_eq!(
            db.queue_hosting(&c, &blob(0), &[alice], t + 1, t + 1)
                .unwrap(),
            (0, 0)
        );
        assert!(db.hosting_due(&c, t + 9, 8).unwrap().is_empty());
        let due = db.hosting_due(&c, t + 10, 8).unwrap();
        assert_eq!(due.len(), 2);
        db.hosting_later(&c, &blob(0), &alice, t + 10 + HOUR, 1)
            .unwrap();
        db.hosting_done(&c, &blob(0), &bob).unwrap();
        assert!(db.hosting_due(&c, t + HOUR, 8).unwrap().is_empty());
        let due = db.hosting_due(&c, t + 10 + HOUR, 8).unwrap();
        assert_eq!((due.len(), due[0].tries, due[0].author), (1, 1, alice));

        for n in 1..MAX_QUEUED as u32 {
            db.queue_hosting(&c, &blob(n), &[alice], t + n as i64, t)
                .unwrap();
        }
        // 1,024 now: one more drops the oldest, file 0's.
        let (queued, dropped) = db
            .queue_hosting(&c, &blob(5000), &[alice], t + 5000, t)
            .unwrap();
        assert_eq!((queued, dropped), (1, 1));
        let all = db.hosting_due(&c, t + 2 * HOUR, 2 * MAX_QUEUED).unwrap();
        assert_eq!(all.len(), MAX_QUEUED);
        assert!(all.iter().all(|o| o.blob != blob(0)));
    }

    /// Announcers wait for their check; one announced again keeps its
    /// check; past `MAX_ANNOUNCERS` the oldest go; only checked ones are
    /// named; they expire after 7 days, unchecked ones counted.
    #[test]
    fn announcers_are_bounded_checked_and_expire() {
        let (_dir, db) = open();
        let c = CommunityId::from_bytes([1; 32]);
        let f = blob(1);
        let t = 1_800_000_000_000;
        let kim = endpoint();
        assert!(db.take_announcer(&c, &f, &kim, t).unwrap());
        assert!(db.checked_announcers(&c, &f, t).unwrap().is_empty());
        let todo = db.announcers_to_check(t, 60).unwrap();
        assert_eq!(todo.len(), 1);
        db.announcer_checked(&todo[0], t + 1).unwrap();
        assert!(!db.take_announcer(&c, &f, &kim, t + 2).unwrap());
        assert_eq!(db.checked_announcers(&c, &f, t + 2).unwrap(), [kim]);

        let others: Vec<EndpointId> = (0..MAX_ANNOUNCERS).map(|_| endpoint()).collect();
        for (i, e) in others.iter().enumerate() {
            db.take_announcer(&c, &f, e, t + 10 + i as i64).unwrap();
        }
        // Kim's, the oldest, went.
        assert!(db.checked_announcers(&c, &f, t + 100).unwrap().is_empty());
        assert_eq!(
            db.announcers_to_check(t + 100, 1000).unwrap().len(),
            MAX_ANNOUNCERS
        );
        let failed = db.announcers_to_check(t + 100, 1).unwrap();
        db.drop_announcer(&failed[0]).unwrap();
        // One out of reach waits an hour, behind the others.
        let away = db.announcers_to_check(t + 100, 1).unwrap().remove(0);
        db.announcer_tried(&away, t + 100).unwrap();
        let next = db.announcers_to_check(t + 100, 1000).unwrap();
        assert_eq!(next.len(), MAX_ANNOUNCERS - 2);
        assert!(!next.contains(&away));
        let back = db
            .announcers_to_check(t + 100 + CHECK_AGAIN_MS, 1000)
            .unwrap();
        assert_eq!(back.last(), Some(&away));
        let later = t + 10 + ANNOUNCED_FOR_MS + MAX_ANNOUNCERS as i64;
        assert!(db.announcers_to_check(later, 1000).unwrap().is_empty());
        assert_eq!(
            db.expire_announcers(later).unwrap(),
            (MAX_ANNOUNCERS - 1, MAX_ANNOUNCERS - 1)
        );
    }

    /// A busy answer makes `who_hosts` due once; asked, it isn't due again
    /// for a day; names hold for a day.
    #[test]
    fn who_hosts_is_asked_at_most_daily_and_names_hold_a_day() {
        let (_dir, db) = open();
        let c = CommunityId::from_bytes([1; 32]);
        let (f, alice, kim) = (blob(1), endpoint(), endpoint());
        let t = 1_800_000_000_000;
        assert!(db.note_who_hosts_due(&c, &f, &alice, t).unwrap());
        assert!(!db.note_who_hosts_due(&c, &f, &alice, t + 1).unwrap());
        assert_eq!(db.who_hosts_due(&c, 4).unwrap(), [(f, alice)]);
        db.who_hosts_asked(&c, &f, &alice, t + 2).unwrap();
        assert!(db.who_hosts_due(&c, 4).unwrap().is_empty());
        assert!(
            !db.note_who_hosts_due(&c, &f, &alice, t + NAMED_FOR_MS)
                .unwrap()
        );
        assert!(
            db.note_who_hosts_due(&c, &f, &alice, t + 2 + NAMED_FOR_MS)
                .unwrap()
        );

        db.take_named(&c, &f, &[kim], t).unwrap();
        assert_eq!(db.named_hosts(&c, &f, t + NAMED_FOR_MS - 1).unwrap(), [kim]);
        assert!(db.named_hosts(&c, &f, t + NAMED_FOR_MS).unwrap().is_empty());
        db.prune_named(t + NAMED_FOR_MS).unwrap();
        db.forget_hosting(&c).unwrap();
        assert!(db.who_hosts_due(&c, 4).unwrap().is_empty());
    }
}
