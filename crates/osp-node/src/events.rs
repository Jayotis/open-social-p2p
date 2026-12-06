//! What the node did or saw lately (ADR 0036 §1): a short list of events
//! for its owner's devices to draw. Each comes from something that
//! happened. Busy ones are summed, so one thing happening often is drawn
//! once. The list is the node's own: it goes in no backup, and nothing is
//! sent anywhere because of it.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_proto::universe::{EVENT_HOURS, Event, EventWhat, MAX_EVENTS, SUM_MINUTES};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

const HOUR_MS: i64 = 60 * 60 * 1000;
const MINUTE_MS: i64 = 60 * 1000;

/// Who sent the bytes of a fetch event, as the node keeps it beside the
/// event: the author's own nodes together, and each other node. It stays in
/// the node's `events` table and never goes into the event, which names no
/// endpoint (ADR 0033).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sources {
    pub author: u64,
    pub others: BTreeMap<EndpointId, u64>,
}

impl Sources {
    /// Whether the author's own nodes sent most of it (ADR 0033,
    /// `from_author`): the largest contributor, not a majority. Counted
    /// together, they sent something, and at least as much as any other
    /// single node: a tie goes to the author.
    pub(crate) fn mostly_author(&self) -> bool {
        self.author > 0 && self.others.values().all(|b| self.author >= *b)
    }

    fn add(mut self, other: Sources) -> Sources {
        self.author = self.author.saturating_add(other.author);
        for (node, bytes) in other.others {
            let b = self.others.entry(node).or_default();
            *b = b.saturating_add(bytes);
        }
        self
    }
}

/// What an event is about, so that events about the same thing are summed.
fn subject(what: &EventWhat) -> String {
    let or_none = |v: Option<String>| v.unwrap_or_default();
    match what {
        EventWhat::Found { directory, .. } => format!("found:{directory}"),
        EventWhat::Reshared { from, author, .. } => format!("reshared:{from}:{author}"),
        EventWhat::Fetched { author, post, .. } => format!(
            "fetched:{}:{}",
            or_none(author.map(|a| a.to_string())),
            or_none(post.map(|p| p.to_string()))
        ),
        EventWhat::Served { author, post, .. } => format!(
            "served:{}:{}",
            or_none(author.map(|a| a.to_string())),
            or_none(post.map(|p| p.to_string()))
        ),
        EventWhat::Machine { words, met } => format!("machine:{words}:{met}"),
    }
}

/// `earlier` and `then` summed: counts added, the newest of the rest. A
/// fetch's `from_author` and `host` are read again from all the bytes the
/// sum counts, when the node kept who sent them (`sources`): a thumbnail
/// from Alice's node and the photo from Jimmy's are mostly Jimmy's.
fn sum(
    earlier: EventWhat,
    then: EventWhat,
    sources: Option<(Sources, Sources)>,
) -> (EventWhat, Option<Sources>) {
    if let (
        EventWhat::Fetched { .. },
        EventWhat::Fetched { .. },
        Some((earlier_sources, then_sources)),
    ) = (&earlier, &then, &sources)
    {
        let all = earlier_sources.clone().add(then_sources.clone());
        let (summed, _) = sum(earlier, then, None);
        let EventWhat::Fetched {
            author,
            post,
            bytes,
            host,
            kept_by_copy,
            ..
        } = summed
        else {
            unreachable!("two fetches sum to a fetch")
        };
        let from_author = all.mostly_author();
        let summed = EventWhat::Fetched {
            author,
            post,
            bytes,
            host: if from_author { None } else { host },
            kept_by_copy,
            from_author,
        };
        return (summed, Some(all));
    }
    // Without both tallies, who sent most of all of it isn't known: summed
    // as before, and no partial tally kept for the next.
    let summed = match (earlier, then) {
        (EventWhat::Found { people: a, .. }, EventWhat::Found { directory, people }) => {
            EventWhat::Found {
                directory,
                people: a.saturating_add(people),
            }
        }
        (
            EventWhat::Fetched {
                bytes: a,
                host: earlier_host,
                kept_by_copy: earlier_kept,
                from_author: earlier_from_author,
                ..
            },
            EventWhat::Fetched {
                author,
                post,
                bytes,
                host,
                kept_by_copy,
                from_author,
            },
        ) => EventWhat::Fetched {
            author,
            post,
            bytes: a.saturating_add(bytes),
            host: host.or(earlier_host),
            kept_by_copy: kept_by_copy || earlier_kept,
            from_author: from_author || earlier_from_author,
        },
        (
            EventWhat::Served { bytes: a, .. },
            EventWhat::Served {
                author,
                post,
                bytes,
            },
        ) => EventWhat::Served {
            author,
            post,
            bytes: a.saturating_add(bytes),
        },
        // Reshares keep the newest post; a machine's turn is the same turn.
        (_, then) => then,
    };
    (summed, None)
}

/// Adds an event that happened at `now`: summed into one about the same
/// thing that started within `SUM_MINUTES`, which then comes again with a
/// new `seq`. Drops those older than `EVENT_HOURS`, and the oldest past
/// `MAX_EVENTS`. `sources` is who sent a fetch's bytes, kept beside it. In
/// a transaction the caller holds.
pub(crate) fn add(
    tx: &Connection,
    what: EventWhat,
    sources: Option<Sources>,
    now: i64,
) -> Result<()> {
    let subject = subject(&what);
    let earlier: Option<(i64, i64, i64, String, Option<String>)> = tx
        .query_row(
            "SELECT seq, first_ms, count, what, sources FROM events
             WHERE subject = ?1 AND first_ms > ?2 ORDER BY seq DESC LIMIT 1",
            params![subject, now - SUM_MINUTES as i64 * MINUTE_MS],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (first, count, what, sources) = match earlier {
        Some((seq, first, count, json, earlier_sources)) => {
            tx.execute("DELETE FROM events WHERE seq = ?1", params![seq])?;
            let earlier: EventWhat = serde_json::from_str(&json).context("corrupt event")?;
            let earlier_sources: Option<Sources> = earlier_sources
                .map(|s| serde_json::from_str(&s).context("corrupt event sources"))
                .transpose()?;
            let both = earlier_sources.zip(sources);
            let (what, sources) = sum(earlier, what, both);
            (first, count + 1, what, sources)
        }
        None => (now, 1, what, sources),
    };
    let sources = sources.map(|s| serde_json::to_string(&s)).transpose()?;
    tx.execute(
        "INSERT INTO events (subject, first_ms, last_ms, count, what, sources)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            subject,
            first,
            now,
            count,
            serde_json::to_string(&what)?,
            sources
        ],
    )?;
    tx.execute(
        "DELETE FROM events WHERE last_ms < ?1",
        params![now - EVENT_HOURS as i64 * HOUR_MS],
    )?;
    tx.execute(
        "DELETE FROM events WHERE seq NOT IN
             (SELECT seq FROM events ORDER BY seq DESC LIMIT ?1)",
        params![MAX_EVENTS as i64],
    )?;
    Ok(())
}

/// The events after `since`, oldest first, from the last `EVENT_HOURS`
/// before `now`. A `since` past the newest `seq` ever given is from before
/// the node started afresh, so it gets them all.
pub(crate) fn since(conn: &Connection, since: Option<u64>, now: i64) -> Result<Vec<Event>> {
    let newest: i64 = conn
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = 'events'",
            [],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let since = since
        .map(|s| s.min(i64::MAX as u64) as i64)
        .filter(|s| *s <= newest)
        .unwrap_or(0);
    let mut stmt = conn.prepare(
        "SELECT seq, first_ms, last_ms, count, what FROM events
         WHERE seq > ?1 AND last_ms >= ?2 ORDER BY seq",
    )?;
    let rows = stmt.query_map(params![since, now - EVENT_HOURS as i64 * HOUR_MS], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let minute = |ms: i64| (ms.div_euclid(MINUTE_MS) * 60).max(0) as u64;
    rows.map(|row| {
        let (seq, first, last, count, json) = row?;
        Ok(Event {
            seq: seq as u64,
            first: minute(first),
            last: minute(last),
            count: count.clamp(0, u32::MAX as i64) as u32,
            what: serde_json::from_str(&json).context("corrupt event")?,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn found(people: u32) -> EventWhat {
        EventWhat::Found {
            directory: "able-baker-charlie".into(),
            people,
        }
    }

    fn served(bytes: u64) -> EventWhat {
        EventWhat::Served {
            author: None,
            post: None,
            bytes,
        }
    }

    #[test]
    fn events_about_one_thing_within_the_hour_are_summed_and_come_again() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let start = 1_000 * HOUR_MS;
        db.add_event_at(served(100), start).unwrap();
        db.add_event_at(found(2), start + MINUTE_MS).unwrap();
        let first = db.events_at(None, start + MINUTE_MS).unwrap();
        assert_eq!(first.len(), 2);
        let seen = first.last().unwrap().seq;

        // Within the hour: summed, and given again after what was seen.
        db.add_event_at(served(50), start + 30 * MINUTE_MS).unwrap();
        let again = db.events_at(Some(seen), start + 30 * MINUTE_MS).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].count, 2);
        assert_eq!(again[0].first, (start / 1000) as u64);
        assert_eq!(again[0].what, served(150));
        assert_eq!(db.events_at(None, start + 30 * MINUTE_MS).unwrap().len(), 2);

        // Past the hour from the first: a new one.
        db.add_event_at(served(1), start + 61 * MINUTE_MS).unwrap();
        assert_eq!(db.events_at(None, start + 61 * MINUTE_MS).unwrap().len(), 3);

        // A day on, the old ones are gone, even unasked.
        let later = start + 26 * HOUR_MS;
        assert!(db.events_at(None, later).unwrap().is_empty());
        db.add_event_at(found(1), later).unwrap();
        let left = db.events_at(None, later).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].what, found(1));

        // A `since` from before a fresh start gets everything.
        assert_eq!(db.events_at(Some(10_000), later).unwrap().len(), 1);
        assert!(db.events_at(Some(left[0].seq), later).unwrap().is_empty());
    }

    #[test]
    fn at_most_max_events_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let now = 1_000 * HOUR_MS;
        for n in 0..MAX_EVENTS + 20 {
            let what = EventWhat::Machine {
                words: format!("machine-{n}"),
                met: true,
            };
            db.add_event_at(what, now).unwrap();
        }
        let kept = db.events_at(None, now).unwrap();
        assert_eq!(kept.len(), MAX_EVENTS);
        assert_eq!(
            kept[0].what,
            EventWhat::Machine {
                words: "machine-20".into(),
                met: true
            }
        );
    }

    fn node(byte: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[byte; 32]).public()
    }

    fn fetched(bytes: u64, host: Option<iroh::PublicKey>, from_author: bool) -> EventWhat {
        EventWhat::Fetched {
            author: Some(node(1)),
            post: None,
            bytes,
            host,
            kept_by_copy: false,
            from_author,
        }
    }

    fn sources(author: u64, others: &[(u8, u64)]) -> Sources {
        Sources {
            author,
            others: others.iter().map(|(n, b)| (node(*n), *b)).collect(),
        }
    }

    fn from_author_of(db: &Db, now: i64) -> (bool, Option<iroh::PublicKey>, u64) {
        let all = db.events_at(None, now).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        let EventWhat::Fetched {
            from_author,
            host,
            bytes,
            ..
        } = &all[0].what
        else {
            panic!("{all:?}")
        };
        (*from_author, *host, *bytes)
    }

    /// Kim's node fetched the thumbnail of Alice's post from Alice's node,
    /// and the photo from Jimmy's: summed, the author's node didn't send
    /// most of it, in either order. That's what flaked
    /// `each_event_comes_from_a_real_action`.
    #[test]
    fn a_summed_fetch_says_who_sent_most_of_all_its_bytes() {
        let jimmy = node(2);
        let thumbnail = || (fetched(2_000, None, true), sources(2_000, &[]));
        let photo = || {
            (
                fetched(50_000, Some(jimmy), false),
                sources(0, &[(2, 50_000)]),
            )
        };
        let start = 1_000 * HOUR_MS;
        for thumbnail_first in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let db = Db::open(&dir.path().join("t.db")).unwrap();
            let (a, b) = if thumbnail_first {
                (thumbnail(), photo())
            } else {
                (photo(), thumbnail())
            };
            db.add_fetch_event_at(a.0, Some(a.1), start).unwrap();
            db.add_fetch_event_at(b.0, Some(b.1), start + MINUTE_MS)
                .unwrap();
            assert_eq!(
                from_author_of(&db, start + MINUTE_MS),
                (false, Some(jimmy), 52_000),
                "thumbnail first: {thumbnail_first}"
            );
        }

        // The other way round: the photo from Alice's node, the thumbnail
        // from Jimmy's. Mostly hers, and no host.
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.add_fetch_event_at(
            fetched(2_000, Some(jimmy), false),
            Some(sources(0, &[(2, 2_000)])),
            start,
        )
        .unwrap();
        db.add_fetch_event_at(
            fetched(50_000, None, true),
            Some(sources(50_000, &[])),
            start + MINUTE_MS,
        )
        .unwrap();
        assert_eq!(from_author_of(&db, start + MINUTE_MS), (true, None, 52_000));

        // Three nodes: the author's sent the most of any one node, though
        // not half.
        let s = sources(40, &[(2, 30), (3, 30)]);
        assert!(s.mostly_author());
        assert!(!sources(29, &[(2, 30), (3, 30)]).mostly_author());
        assert!(!sources(0, &[]).mostly_author());
        // Copies sent 60% here; the author is still the largest contributor.
        assert!(sources(40, &[(2, 30), (3, 30)]).mostly_author());
        // Ties: the author with one other node, or with two, counts as the
        // largest; a node tying another while the author sent less doesn't
        // change that it's false.
        assert!(sources(30, &[(2, 30)]).mostly_author());
        assert!(sources(30, &[(2, 30), (3, 30)]).mostly_author());
        assert!(!sources(29, &[(2, 30), (3, 30)]).mostly_author());
        // A tie summed from two fetches, in both orders, is the author's.
        for author_first in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let db = Db::open(&dir.path().join("t.db")).unwrap();
            let theirs = (fetched(500, Some(jimmy), false), sources(0, &[(2, 500)]));
            let hers = (fetched(500, None, true), sources(500, &[]));
            let (a, b) = if author_first {
                (hers, theirs)
            } else {
                (theirs, hers)
            };
            db.add_fetch_event_at(a.0, Some(a.1), start).unwrap();
            db.add_fetch_event_at(b.0, Some(b.1), start + 1).unwrap();
            assert_eq!(from_author_of(&db, start + 1), (true, None, 1_000));
        }
        // Jimmy's two fetches add up against the author's one.
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.add_fetch_event_at(
            fetched(30, None, false),
            Some(sources(0, &[(2, 30)])),
            start,
        )
        .unwrap();
        db.add_fetch_event_at(fetched(40, None, true), Some(sources(40, &[])), start + 1)
            .unwrap();
        db.add_fetch_event_at(
            fetched(30, None, false),
            Some(sources(0, &[(2, 30)])),
            start + 2,
        )
        .unwrap();
        assert!(!from_author_of(&db, start + 2).0);
    }

    /// Who sent the bytes stays in the node: the event as served has only
    /// its allowlisted fields and no endpoint ID.
    #[test]
    fn a_fetch_s_sources_never_leave_the_event_table() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let start = 1_000 * HOUR_MS;
        let jimmy = node(2);
        db.add_fetch_event_at(
            fetched(10, None, false),
            Some(sources(0, &[(2, 10)])),
            start,
        )
        .unwrap();
        let text = serde_json::to_string(&db.events_at(None, start).unwrap()).unwrap();
        assert!(!text.contains(&jimmy.to_string()), "{text}");
        assert!(!text.contains("sources"), "{text}");
    }

    /// An event kept before the node tallied sources is summed as before.
    #[test]
    fn a_fetch_without_sources_sums_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let start = 1_000 * HOUR_MS;
        db.add_event_at(fetched(10, None, true), start).unwrap();
        db.add_fetch_event_at(
            fetched(90, None, false),
            Some(sources(0, &[(2, 90)])),
            start + 1,
        )
        .unwrap();
        assert!(from_author_of(&db, start + 1).0);
    }
}
