//! Partners (ADR 0023): the nodes of one swarm this node swapped media with,
//! tried first for that swarm's next posts.
//!
//! Say Jimmy and Alice both follow Kim. Alice's node fetches Kim's video
//! and Jimmy's node sends part of it, every chunk checked by Alice's. Each
//! notes the other as a partner for Kim's swarm: Alice that Jimmy served
//! her, Jimmy that he served Alice. Neither tells the other. On Kim's next
//! post each tries the other first, in 2 of the 3 places of a download,
//! the third going to a node Kim's node named that it hasn't worked with.
//!
//! A swarm is, for now, the media's author: the one key both sides of a
//! transfer know. P12's communities can be swarms of their own. The work
//! each way fades as ADR 0011's record does, and the days each way happened
//! in the last 30 are kept apart, as ADR 0018 and P12 count them. The
//! record never leaves the node.

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::community::CommunityId;
use rusqlite::{OptionalExtension, params};

use super::{Db, day_of};
use crate::{
    db::carriers::{DAY_MS, STANDING_WINDOW_DAYS},
    peers::{FORGET_AFTER, HALF_LIFE},
};

/// What a swarm is keyed by: a media author's key (ADR 0023), or a
/// community (ADR 0047 §4.2), as `community:` and its ID, so a community's
/// key never matches an author's.
pub(crate) trait Swarm {
    fn swarm_key(&self) -> String;
}

impl Swarm for PublicKey {
    fn swarm_key(&self) -> String {
        self.to_string()
    }
}

impl Swarm for CommunityId {
    fn swarm_key(&self) -> String {
        format!("community:{self}")
    }
}

/// Partners tried first for a swarm's posts, at most (a starting value).
pub(crate) const MAX_PARTNERS: usize = 4;
/// Nodes kept on record for each swarm, so one with less work so far can
/// still rise past a partner that stopped serving. The one with the least
/// work goes first.
const KEPT_PER_SWARM: usize = 16;
/// A node that sent bad data isn't a partner for this long.
pub(crate) const BAD_FOR_MS: i64 = 30 * DAY_MS;

/// Which way a transfer went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// The partner sent this node media, which it checked.
    ServedMe = 0,
    /// This node sent the partner media.
    ServedIt = 1,
}

/// One node on record for a swarm.
struct Row {
    node: String,
    endpoint: EndpointId,
    /// Both ways together, faded to now.
    work: f64,
    bad: bool,
}

fn faded(bytes: f64, faded_ms: i64, now: i64) -> f64 {
    let half_lives = (now - faded_ms).max(0) as f64 / HALF_LIFE.as_millis() as f64;
    bytes * 0.5f64.powf(half_lives)
}

impl Db {
    /// Notes `bytes` of `swarm`'s media sent `way` between this node and
    /// `node`, reached at `endpoint`, in a completed transfer at `now`.
    pub(crate) fn credit_partner(
        &self,
        swarm: &impl Swarm,
        node: &EndpointId,
        endpoint: &EndpointId,
        way: Way,
        bytes: u64,
        now: i64,
    ) -> Result<()> {
        self.credit_partner_since(swarm, node, endpoint, way, bytes, now, now)
    }

    /// The same for what was sent at `at` and counts only `now`, once all
    /// that came with it has been checked (`community_answers`). It's of the
    /// day it was sent on, and has faded since. If the node has sent bad
    /// data after it, it no longer counts, as nothing before that does
    /// ([`Db::bad_partner`]).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn credit_partner_since(
        &self,
        swarm: &impl Swarm,
        node: &EndpointId,
        endpoint: &EndpointId,
        way: Way,
        bytes: u64,
        at: i64,
        now: i64,
    ) -> Result<()> {
        if bytes == 0 {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (swarm, id) = (swarm.swarm_key(), node.to_string());
        tx.execute(
            "DELETE FROM partners WHERE faded_ms < ?1 AND bad_until_ms < ?2",
            params![now - FORGET_AFTER.as_millis() as i64, now],
        )?;
        let known: Option<(f64, f64, i64, i64)> = tx
            .query_row(
                "SELECT served_me, served_it, faded_ms, bad_until_ms FROM partners
                 WHERE swarm = ?1 AND node = ?2",
                params![swarm, id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let (mut me, mut it) = match known {
            Some((.., bad_until)) if at < bad_until - BAD_FOR_MS => return Ok(()),
            Some((me, it, at, _)) => (faded(me, at, now), faded(it, at, now)),
            None => {
                make_room(&tx, &swarm, now)?;
                (0.0, 0.0)
            }
        };
        let bytes = faded(bytes as f64, at, now);
        match way {
            Way::ServedMe => me += bytes,
            Way::ServedIt => it += bytes,
        }
        tx.execute(
            "INSERT INTO partners (swarm, node, endpoint, served_me, served_it, faded_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(swarm, node) DO UPDATE SET endpoint = excluded.endpoint,
                 served_me = excluded.served_me, served_it = excluded.served_it,
                 faded_ms = excluded.faded_ms",
            params![swarm, id, endpoint.to_string(), me, it, now],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO partner_days (swarm, node, way, day) VALUES (?1, ?2, ?3, ?4)",
            params![swarm, id, way as i64, day_of(at)],
        )?;
        tx.execute(
            "DELETE FROM partner_days WHERE day <= ?1",
            params![day_of(now) - STANDING_WINDOW_DAYS],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// `node` sent bad data of `swarm`'s media: it isn't a partner for
    /// `BAD_FOR_MS`, and its work so far no longer counts.
    pub(crate) fn bad_partner(
        &self,
        swarm: &impl Swarm,
        node: &EndpointId,
        endpoint: &EndpointId,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (swarm, id) = (swarm.swarm_key(), node.to_string());
        let known: bool = tx.query_row(
            "SELECT COUNT(*) FROM partners WHERE swarm = ?1 AND node = ?2",
            params![swarm, id],
            |row| row.get::<_, i64>(0).map(|n| n > 0),
        )?;
        if !known {
            make_room(&tx, &swarm, now)?;
        }
        tx.execute(
            "INSERT INTO partners (swarm, node, endpoint, faded_ms, bad_until_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(swarm, node) DO UPDATE SET served_me = 0, served_it = 0,
                 faded_ms = excluded.faded_ms, bad_until_ms = excluded.bad_until_ms",
            params![swarm, id, endpoint.to_string(), now, now + BAD_FOR_MS],
        )?;
        tx.execute(
            "DELETE FROM partner_days WHERE swarm = ?1 AND node = ?2",
            params![swarm, id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The partners for `swarm` at `now`, the most work first, at most
    /// `MAX_PARTNERS`: each node's public ID and the endpoint it was last
    /// reached at. None that sent bad data lately.
    pub(crate) fn partners(
        &self,
        swarm: &impl Swarm,
        now: i64,
    ) -> Result<Vec<(EndpointId, EndpointId)>> {
        let conn = self.conn();
        let mut rows = rows(&conn, &swarm.swarm_key(), now)?;
        rows.retain(|row| !row.bad && row.work > 0.0);
        rows.sort_by(|a, b| b.work.total_cmp(&a.work));
        Ok(rows
            .into_iter()
            .filter_map(|row| Some((row.node.parse().ok()?, row.endpoint)))
            .take(MAX_PARTNERS)
            .collect())
    }

    /// The nodes on record for `swarm` that may be tried as anchors at
    /// `now`, the most work first (`worked_with`). For tests.
    pub(crate) fn worked_with(&self, swarm: &impl Swarm, now: i64) -> Result<Vec<EndpointId>> {
        let nodes = worked_with(&self.conn(), &swarm.swarm_key(), now)?;
        Ok(nodes.iter().filter_map(|n| n.parse().ok()).collect())
    }

    /// Forgets the nodes on record whose last work is 90 days old, of
    /// every swarm, but one that sent bad data and is still marked for it.
    /// A round does it, so the 90 days are a bound whether or not this
    /// node credits anyone again (ADR 0047, amended 2026-12-22, "what is
    /// kept"). Before, they went only when the node next credited a
    /// partner.
    pub(crate) fn forget_old_partners(&self, now: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM partners WHERE faded_ms < ?1 AND bad_until_ms < ?2",
            params![now - FORGET_AFTER.as_millis() as i64, now],
        )?)
    }
}

/// The nodes on record for `swarm` that may be tried as anchors at `now`
/// (ADR 0047, amended 2026-12-22, part 4): each did work with this node
/// under 90 days ago and sent no bad data lately. The most work first, all
/// that are kept and not only the partners of a round.
pub(super) fn worked_with(
    conn: &rusqlite::Connection,
    swarm: &str,
    now: i64,
) -> Result<Vec<String>> {
    let recent: Vec<String> = conn
        .prepare_cached("SELECT node FROM partners WHERE swarm = ?1 AND faded_ms >= ?2")?
        .query_map(
            params![swarm, now - FORGET_AFTER.as_millis() as i64],
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut rows = rows(conn, swarm, now)?;
    rows.retain(|row| !row.bad && row.work > 0.0 && recent.contains(&row.node));
    rows.sort_by(|a, b| b.work.total_cmp(&a.work).then_with(|| a.node.cmp(&b.node)));
    Ok(rows.into_iter().map(|row| row.node).collect())
}

fn rows(conn: &rusqlite::Connection, swarm: &str, now: i64) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare(
        "SELECT node, endpoint, served_me, served_it, faded_ms, bad_until_ms
         FROM partners WHERE swarm = ?1",
    )?;
    let rows = stmt.query_map(params![swarm], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, f64>(2)?,
            row.get::<_, f64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (node, endpoint, me, it, at, bad_until) = row?;
        let Ok(endpoint) = endpoint.parse() else {
            continue;
        };
        out.push(Row {
            node,
            endpoint,
            work: faded(me + it, at, now),
            bad: bad_until > now,
        });
    }
    Ok(out)
}

/// Makes room in `swarm`'s record for one more node: drops the one with the
/// least work that didn't send bad data lately, or failing that the one
/// whose bad mark ends soonest, with its days.
fn make_room(conn: &rusqlite::Connection, swarm: &str, now: i64) -> Result<()> {
    let rows = rows(conn, swarm, now)?;
    if rows.len() < KEPT_PER_SWARM {
        return Ok(());
    }
    let least = rows
        .iter()
        .filter(|row| !row.bad)
        .min_by(|a, b| a.work.total_cmp(&b.work))
        .map(|row| row.node.clone());
    let gone = match least {
        Some(node) => node,
        None => conn.query_row(
            "SELECT node FROM partners WHERE swarm = ?1 ORDER BY bad_until_ms LIMIT 1",
            params![swarm],
            |row| row.get(0),
        )?,
    };
    conn.execute(
        "DELETE FROM partners WHERE swarm = ?1 AND node = ?2",
        params![swarm, gone],
    )?;
    conn.execute(
        "DELETE FROM partner_days WHERE swarm = ?1 AND node = ?2",
        params![swarm, gone],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    fn key() -> PublicKey {
        SecretKey::generate().public()
    }

    fn db() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        (dir, db)
    }

    fn days(db: &Db, swarm: &PublicKey, node: &EndpointId, way: Way) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(*) FROM partner_days WHERE swarm = ?1 AND node = ?2 AND way = ?3",
                params![swarm.to_string(), node.to_string(), way as i64],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn work_either_way_makes_a_partner_for_that_swarm_only() {
        let (_dir, db) = db();
        let (kim, other) = (key(), key());
        let (alice, bob) = (key(), key());
        db.credit_partner(&kim, &alice, &alice, Way::ServedMe, 1000, 0)
            .unwrap();
        db.credit_partner(&kim, &bob, &bob, Way::ServedIt, 2000, 0)
            .unwrap();
        let ids: Vec<_> = db
            .partners(&kim, 0)
            .unwrap()
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(ids, vec![bob, alice], "the most work first");
        assert!(db.partners(&other, 0).unwrap().is_empty());
    }

    #[test]
    fn at_most_four_partners_the_most_work_kept() {
        let (_dir, db) = db();
        let kim = key();
        let nodes: Vec<_> = (0..6).map(|_| key()).collect();
        for (i, node) in nodes.iter().enumerate() {
            db.credit_partner(&kim, node, node, Way::ServedMe, (i as u64 + 1) * 100, 0)
                .unwrap();
        }
        let ids: Vec<_> = db
            .partners(&kim, 0)
            .unwrap()
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(ids, vec![nodes[5], nodes[4], nodes[3], nodes[2]]);
    }

    #[test]
    fn work_fades_so_a_partner_that_stops_drops_out() {
        let (_dir, db) = db();
        let kim = key();
        let old: Vec<_> = (0..4).map(|_| key()).collect();
        for node in &old {
            db.credit_partner(&kim, node, node, Way::ServedMe, 10_000, 0)
                .unwrap();
        }
        // Eight weeks on, four half-lives: 10,000 is worth 625.
        let later = 56 * DAY_MS;
        let new = key();
        db.credit_partner(&kim, &new, &new, Way::ServedMe, 1000, later)
            .unwrap();
        let first = db.partners(&kim, later).unwrap()[0].0;
        assert_eq!(first, new);
    }

    #[test]
    fn the_record_for_a_swarm_is_bounded_and_keeps_the_most_work() {
        let (_dir, db) = db();
        let kim = key();
        let big = key();
        db.credit_partner(&kim, &big, &big, Way::ServedMe, 1_000_000, 0)
            .unwrap();
        for _ in 0..40 {
            let node = key();
            db.credit_partner(&kim, &node, &node, Way::ServedMe, 10, 0)
                .unwrap();
        }
        let kept: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM partners", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, KEPT_PER_SWARM as i64);
        assert_eq!(db.partners(&kim, 0).unwrap()[0].0, big);
    }

    #[test]
    fn bad_data_ends_a_partner_for_thirty_days() {
        let (_dir, db) = db();
        let kim = key();
        let mallory = key();
        db.credit_partner(&kim, &mallory, &mallory, Way::ServedMe, 1000, 0)
            .unwrap();
        db.bad_partner(&kim, &mallory, &mallory, 0).unwrap();
        // Work while it's marked doesn't make it one again.
        db.credit_partner(&kim, &mallory, &mallory, Way::ServedMe, 1000, DAY_MS)
            .unwrap();
        assert!(db.partners(&kim, DAY_MS).unwrap().is_empty());
        let after = BAD_FOR_MS + DAY_MS;
        db.credit_partner(&kim, &mallory, &mallory, Way::ServedMe, 1000, after)
            .unwrap();
        assert_eq!(db.partners(&kim, after).unwrap().len(), 1);
    }

    #[test]
    fn each_way_keeps_its_own_days_in_the_last_thirty() {
        let (_dir, db) = db();
        let kim = key();
        let alice = key();
        for day in [0, 1, 1, 5] {
            db.credit_partner(&kim, &alice, &alice, Way::ServedMe, 100, day * DAY_MS)
                .unwrap();
        }
        db.credit_partner(&kim, &alice, &alice, Way::ServedIt, 100, 5 * DAY_MS)
            .unwrap();
        assert_eq!(days(&db, &kim, &alice, Way::ServedMe), 3);
        assert_eq!(days(&db, &kim, &alice, Way::ServedIt), 1);
        // Day 30: day 0 is out of the window.
        db.credit_partner(&kim, &alice, &alice, Way::ServedIt, 100, 30 * DAY_MS)
            .unwrap();
        assert_eq!(days(&db, &kim, &alice, Way::ServedMe), 2);
        assert_eq!(days(&db, &kim, &alice, Way::ServedIt), 2);
    }

    /// What came one evening may count only later, once all of it has been
    /// checked. It's of the day it came on, and has faded as long as what
    /// was credited then at once.
    #[test]
    fn work_credited_later_is_of_its_own_day_and_faded_since() {
        let kim = key();
        let alice = key();
        let (evening, later) = (DAY_MS - 1, 15 * DAY_MS);
        let credit = |db: &Db, at, now| {
            db.credit_partner_since(&kim, &alice, &alice, Way::ServedMe, 1000, at, now)
                .unwrap();
        };
        let on_record = |order: [(i64, i64); 2]| {
            let (_dir, db) = db();
            for (at, now) in order {
                credit(&db, at, now);
            }
            let work = rows(&db.conn(), &kim.swarm_key(), later).unwrap()[0].work;
            (days(&db, &kim, &alice, Way::ServedMe), work)
        };
        let in_turn = on_record([(evening, evening), (later, later)]);
        assert!((in_turn.1 - 1500.0).abs() < 0.1, "{in_turn:?}");
        for late in [
            on_record([(later, later), (evening, later)]),
            on_record([(evening, later), (later, later)]),
        ] {
            assert_eq!((in_turn.0, late.0), (2, 2));
            assert!((late.1 - in_turn.1).abs() < 1e-9, "{late:?}");
        }
    }

    /// Bad data takes away a node's work so far. What it sent before that
    /// and what counts only after it is no exception. What it sends then
    /// counts again once the 30 days are over, as before.
    #[test]
    fn work_from_before_bad_data_doesnt_come_back_when_it_counts_later() {
        let (_dir, db) = db();
        let kim = key();
        let mallory = key();
        let (before, bad, after) = (DAY_MS, DAY_MS + 1, DAY_MS + 2);
        let credit = |at| {
            let me = Way::ServedMe;
            db.credit_partner_since(&kim, &mallory, &mallory, me, 1000, at, after)
                .unwrap();
            days(&db, &kim, &mallory, Way::ServedMe)
        };
        db.bad_partner(&kim, &mallory, &mallory, bad).unwrap();
        assert_eq!(credit(before), 0);
        assert!(db.partners(&kim, bad + BAD_FOR_MS).unwrap().is_empty());
        assert_eq!(credit(bad), 1);
        assert_eq!(db.partners(&kim, bad + BAD_FOR_MS).unwrap().len(), 1);
    }
}
