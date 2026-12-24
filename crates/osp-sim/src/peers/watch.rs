//! What a node keeps for reaching a community, read from its database
//! after every round on a read-only connection of the harness's own, and
//! written as it changes. Nothing is written to the node, and nothing in
//! the node is built for it: the same reading works on any build.
//!
//! A node's `watch.jsonl` holds one line a change:
//!
//! - **a row** of one of the tables below, keyed by the peer it's about:
//!   every column the build has, so a column a later build adds (a kept
//!   place, who counts the node) is logged with no change here. Times
//!   that move with every pull are left out, or each pull would be a
//!   line;
//! - **the counts** the rows come to: the peers it can pull from, and the
//!   leads waiting;
//! - **the subscription's state**;
//! - **what its owner is told,** as her app reads it: the notice of a node
//!   short of nodes to pull from, and a new subscription's check.
//!
//! Each line has the test time and the number of the reading it came from,
//! so the list at any moment, how long a peer stayed on it and in what
//! state, and who was on whose list at a day's end are all read back from
//! the file (`Log`).

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, Result};
use osp_node::Node;
use osp_proto::community::CommunityId;
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::standing::Lines;

/// A table read for a community: its name, the column its rows are keyed
/// by after the community (none for one row a community), and the columns
/// left out.
struct Table {
    name: &'static str,
    key: Option<&'static str>,
    skip: &'static [&'static str],
}

/// The tables read, where the build has them. `community_peers`: when a
/// peer last served, was last asked for referrals and last answered a
/// `have` move with every pull, and aren't a change of its state.
/// `community_subscriptions`: the state alone is read, apart.
const TABLES: &[Table] = &[
    Table {
        name: PEERS,
        key: Some("peer"),
        skip: &["served_ms", "asked_ms", "have_ms"],
    },
    Table {
        name: ANCHORS,
        key: Some("peer"),
        skip: &[],
    },
    Table {
        name: CONTACTS,
        key: Some("peer"),
        skip: &[],
    },
    Table {
        name: EXCLUDED,
        key: Some("peer"),
        skip: &[],
    },
    Table {
        name: LEADS,
        key: None,
        skip: &[],
    },
];

pub const PEERS: &str = "community_peers";
pub const ANCHORS: &str = "community_anchors";
pub const CONTACTS: &str = "community_contacts";
pub const EXCLUDED: &str = "community_excluded";
pub const LEADS: &str = "community_leads";

/// An hour, in which a peer that didn't answer isn't picked again
/// (`community_peers::RETRY_AFTER_MS`).
const HOUR_MS: i64 = 60 * 60 * 1000;

/// What a list of peers comes to at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Reachable peers.
    pub reachable: u32,
    /// Of them, those the node can pull from: carrying the community, and
    /// with no pull left unanswered. It's the count a node short of leads
    /// goes by (ADR 0047, amended 2026-12-22, part 4), read here the same
    /// way on a build without that part.
    pub usable: u32,
    /// The same, taking a peer that didn't answer as usable again an hour
    /// later: the test a node introduces itself by.
    pub ready: u32,
    /// Reachable peers noted as not carrying the community.
    pub not_carrying: u32,
    /// Leads, and those of them not tried yet.
    pub leads: u32,
    pub untried: u32,
}

/// One line of a node's `watch.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// The reading it came from: they're numbered across the world, so two
    /// nodes' lines of one reading can be set side by side.
    pub reading: u64,
    pub at_ms: i64,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// A row as it now is, or none if it's gone. `key` is the peer's media
    /// endpoint, or empty for a table with one row a community.
    Row {
        table: String,
        key: String,
        now: Option<Map<String, Value>>,
    },
    Counts(Counts),
    /// The subscription's state: none if there's no subscription.
    Subscription {
        state: Option<String>,
    },
    /// What the owner is told of a node short of nodes to pull from:
    /// `short_of_nodes` as her app reads it, with the words. None once
    /// it's gone, and on a build that has no such notice.
    Told {
        seen: Option<Value>,
        words: Option<String>,
    },
    /// A new subscription's check as her app reads it, less the time left:
    /// what each contact did, and how it ended. None once the node no
    /// longer remembers it.
    Check {
        check: Option<Value>,
    },
}

type Rows = BTreeMap<String, Map<String, Value>>;

/// One node watched: the harness's connection to its database, and what
/// the last reading found.
pub struct Watcher {
    conn: Connection,
    community: String,
    /// The tables of `TABLES` this build has.
    has: Vec<bool>,
    rows: Vec<Rows>,
    counts: Option<Counts>,
    state: Option<Option<String>>,
    told: Option<Option<Value>>,
    check: Option<Option<Value>>,
    out: Lines,
}

impl Watcher {
    /// Opens `home`'s database to read `community` from, writing to `out`.
    pub fn open(home: &Path, community: &CommunityId, out: &Path) -> Result<Self> {
        let db = osp_node::Home::new(home).db();
        let conn = Connection::open_with_flags(
            &db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| db.display().to_string())?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        let mut has = Vec::new();
        for t in TABLES {
            has.push(has_table(&conn, t.name)?);
        }
        Ok(Self {
            conn,
            community: community.to_string(),
            has,
            rows: vec![Rows::new(); TABLES.len()],
            counts: None,
            state: None,
            told: None,
            check: None,
            out: Lines::create(out)?,
        })
    }

    /// Whether this node's build keeps anchors (ADR 0047, amended
    /// 2026-12-22, part 4).
    pub fn keeps_anchors(&self) -> bool {
        TABLES
            .iter()
            .zip(&self.has)
            .any(|(t, &has)| t.name == ANCHORS && has)
    }

    /// One reading, numbered `reading`, at the test clock's now: every
    /// change since the last is written. With `node`, what its owner is
    /// told is read too, as her app would.
    pub fn read(&mut self, reading: u64, node: Option<&Node>) -> Result<()> {
        let at_ms = osp_proto::clock::now_ms();
        let mut lines = Vec::new();
        for (i, t) in TABLES.iter().enumerate() {
            if !self.has[i] {
                continue;
            }
            let now = read_table(&self.conn, t, &self.community)?;
            let was = &self.rows[i];
            for (key, row) in &now {
                if was.get(key) != Some(row) {
                    lines.push(What::Row {
                        table: t.name.into(),
                        key: key.clone(),
                        now: Some(row.clone()),
                    });
                }
            }
            for key in was.keys() {
                if !now.contains_key(key) {
                    lines.push(What::Row {
                        table: t.name.into(),
                        key: key.clone(),
                        now: None,
                    });
                }
            }
            if t.name == PEERS {
                let counts = counts_of(&read_peers_whole(&self.conn, &self.community)?, at_ms);
                if self.counts != Some(counts) {
                    self.counts = Some(counts);
                    lines.push(What::Counts(counts));
                }
            }
            self.rows[i] = now;
        }
        let state: Option<String> = self
            .conn
            .prepare_cached("SELECT state FROM community_subscriptions WHERE community = ?1")?
            .query_map([&self.community], |r| r.get(0))?
            .next()
            .transpose()?;
        if self.state.as_ref() != Some(&state) {
            self.state = Some(state.clone());
            lines.push(What::Subscription { state });
        }
        if let Some(node) = node {
            let (seen, words) = told(node, &self.community)?;
            // The time it has lasted moves with every reading, and the
            // words with it each hour: the notice has changed when what the
            // node saw has.
            let steady = seen.clone().map(|mut v| {
                if let Some(o) = v.as_object_mut() {
                    o.remove("for_ms");
                }
                v
            });
            if self.told.as_ref() != Some(&steady) {
                self.told = Some(steady);
                lines.push(What::Told { seen, words });
            }
            let check = check(node, &self.community)?;
            if self.check.as_ref() != Some(&check) {
                self.check = Some(check.clone());
                lines.push(What::Check { check });
            }
        }
        for what in lines {
            self.out.put(&Seen {
                reading,
                at_ms,
                what,
            })?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        self.out.flush()
    }
}

fn has_table(conn: &Connection, name: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")?
        .exists([name])?)
}

fn value(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => Value::from(n),
        ValueRef::Real(f) => Value::from(f),
        ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::from(format!("{} bytes", b.len())),
    }
}

/// `table`'s rows for `community`, by key, each with every column but the
/// community, the key and those the table leaves out.
fn read_table(conn: &Connection, table: &Table, community: &str) -> Result<Rows> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT * FROM {} WHERE community = ?1",
        table.name
    ))?;
    let names: Vec<String> = stmt.column_names().map(str::to_string).collect();
    let mut rows = stmt.query([community])?;
    let mut out = Rows::new();
    while let Some(r) = rows.next()? {
        let mut key = String::new();
        let mut row = Map::new();
        for (i, name) in names.iter().enumerate() {
            if name == "community" || table.skip.contains(&name.as_str()) {
                continue;
            }
            let v = value(r.get_ref(i)?);
            if Some(name.as_str()) == table.key {
                key = v.as_str().unwrap_or_default().to_string();
            } else {
                row.insert(name.clone(), v);
            }
        }
        out.insert(key, row);
    }
    Ok(out)
}

/// What the counts are made of, for one peer: its kind, when its next
/// recheck is due if it isn't carrying the community, when it last failed
/// to answer, and how often it was tried.
type Counted = (String, Option<i64>, Option<i64>, i64);

/// What the counts are made of, for each of `community`'s peers.
fn read_peers_whole(conn: &Connection, community: &str) -> Result<Vec<Counted>> {
    let mut stmt = conn.prepare_cached(
        "SELECT kind, recheck_ms, failed_ms, tries FROM community_peers WHERE community = ?1",
    )?;
    let rows = stmt
        .query_map([community], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn counts_of(peers: &[Counted], now: i64) -> Counts {
    let mut c = Counts::default();
    for (kind, recheck, failed, tries) in peers {
        if kind == "reachable" {
            c.reachable += 1;
            if recheck.is_some() {
                c.not_carrying += 1;
            } else {
                c.usable += u32::from(failed.is_none());
                c.ready += u32::from(failed.is_none_or(|at| at <= now - HOUR_MS));
            }
        } else {
            c.leads += 1;
            c.untried += u32::from(*tries == 0);
        }
    }
    c
}

/// The counts a row of `community_peers` adds to, as `Log` reads it back.
pub fn usable_row(row: &Map<String, Value>) -> bool {
    row.get("kind").and_then(Value::as_str) == Some("reachable")
        && row.get("recheck_ms").is_none_or(Value::is_null)
        && row.get("failed_ms").is_none_or(Value::is_null)
}

/// What `node`'s owner is told of `community`: `short_of_nodes`, and the
/// words that go with it. Read through the answer's JSON, so a build whose
/// answer has no such field reads as telling her nothing.
fn told(node: &Node, community: &str) -> Result<(Option<Value>, Option<String>)> {
    for sub in node.community_subscriptions()? {
        if sub.community.to_string() != community {
            continue;
        }
        let v = serde_json::to_value(&sub)?;
        let seen = v.get("short_of_nodes").filter(|s| !s.is_null()).cloned();
        let words = seen.as_ref().and_then(|_| {
            sub.problems
                .iter()
                .find(|p| p.contains("eceiving this community"))
                .cloned()
        });
        return Ok((seen, words));
    }
    Ok((None, None))
}

fn check(node: &Node, community: &str) -> Result<Option<Value>> {
    let Ok(id) = community.parse::<CommunityId>() else {
        return Ok(None);
    };
    let Some(check) = node.community_check(&id)? else {
        return Ok(None);
    };
    let mut v = serde_json::to_value(&check)?;
    if let Some(o) = v.as_object_mut() {
        o.remove("left_ms");
        o.remove("community");
    }
    Ok(Some(v))
}

/// One change of a row: when it was read, and the row, or None once it's
/// gone.
pub type Change = (i64, Option<Map<String, Value>>);

/// A node's `watch.jsonl` read back: each row's history, and the others'.
#[derive(Debug, Default)]
pub struct Log {
    /// By table and key: each change, with its time.
    rows: BTreeMap<(String, String), Vec<Change>>,
    pub counts: Vec<(i64, Counts)>,
    pub states: Vec<(i64, Option<String>)>,
    pub told: Vec<(i64, Option<Value>, Option<String>)>,
    pub checks: Vec<(i64, Option<Value>)>,
}

impl Log {
    pub fn read(path: &Path) -> Result<Self> {
        let mut log = Self::default();
        for seen in crate::standing::read_lines::<Seen>(path)? {
            let at = seen.at_ms;
            match seen.what {
                What::Row { table, key, now } => {
                    log.rows.entry((table, key)).or_default().push((at, now));
                }
                What::Counts(c) => log.counts.push((at, c)),
                What::Subscription { state } => log.states.push((at, state)),
                What::Told { seen, words } => log.told.push((at, seen, words)),
                What::Check { check } => log.checks.push((at, check)),
            }
        }
        Ok(log)
    }

    /// `table`'s row for `key` as a reading before `t` last left it: what
    /// the node held as its round at `t` began.
    pub fn row_before(&self, table: &str, key: &str, t: i64) -> Option<&Map<String, Value>> {
        self.row_when(table, key, |at| at < t)
    }

    /// The same, with the readings at `t` in it: what it held once its
    /// round at `t` had ended.
    pub fn row_at(&self, table: &str, key: &str, t: i64) -> Option<&Map<String, Value>> {
        self.row_when(table, key, |at| at <= t)
    }

    fn row_when(
        &self,
        table: &str,
        key: &str,
        by: impl Fn(i64) -> bool,
    ) -> Option<&Map<String, Value>> {
        self.rows
            .get(&(table.to_string(), key.to_string()))?
            .iter()
            .take_while(|(at, _)| by(*at))
            .last()?
            .1
            .as_ref()
    }

    /// Every change of `table`'s row for `key`.
    pub fn history(&self, table: &str, key: &str) -> &[Change] {
        self.rows
            .get(&(table.to_string(), key.to_string()))
            .map_or(&[], Vec::as_slice)
    }

    /// The keys `table` ever had a row for.
    pub fn keys<'a>(&'a self, table: &'a str) -> impl Iterator<Item = &'a str> {
        self.rows
            .keys()
            .filter(move |(t, _)| t == table)
            .map(|(_, k)| k.as_str())
    }

    /// The counts as the node's round at `t` began.
    pub fn counts_before(&self, t: i64) -> Counts {
        self.counts
            .iter()
            .take_while(|(at, _)| *at < t)
            .last()
            .map_or_else(Counts::default, |(_, c)| *c)
    }

    /// The peers the node could pull from once its round at `t` had ended.
    pub fn usable_at(&self, t: i64) -> Vec<&str> {
        self.keys(PEERS)
            .filter(|key| self.row_at(PEERS, key, t).is_some_and(usable_row))
            .collect()
    }

    /// Every moment at which the peers it could pull from changed.
    pub fn peer_times(&self) -> Vec<i64> {
        let mut times: Vec<i64> = self
            .rows
            .iter()
            .filter(|((t, _), _)| t == PEERS)
            .flat_map(|(_, changes)| changes.iter().map(|(at, _)| *at))
            .collect();
        times.sort_unstable();
        times.dedup();
        times
    }

    /// The subscription's state once the round at `t` had ended.
    pub fn state_at(&self, t: i64) -> Option<&str> {
        self.states
            .iter()
            .take_while(|(at, _)| *at <= t)
            .last()?
            .1
            .as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counts tell a peer that carries the community and answered from
    /// one that didn't answer, one that isn't carrying it, and a lead.
    #[test]
    fn the_counts_tell_usable_peers_from_the_rest() {
        let now = 10 * HOUR_MS;
        let peers = vec![
            ("reachable".to_string(), None, None, 0),
            ("reachable".to_string(), None, Some(now - 10), 0),
            ("reachable".to_string(), None, Some(now - HOUR_MS), 0),
            ("reachable".to_string(), Some(now + 5), None, 0),
            ("potential".to_string(), None, None, 0),
            ("potential".to_string(), None, None, 2),
        ];
        assert_eq!(
            counts_of(&peers, now),
            Counts {
                reachable: 4,
                usable: 1,
                ready: 2,
                not_carrying: 1,
                leads: 2,
                untried: 1,
            }
        );
    }

    /// A log read back gives each row as a round found it and as it left
    /// it.
    #[test]
    fn a_log_gives_a_row_before_and_after_a_round() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("watch.jsonl");
        let mut out = Lines::create(&path).unwrap();
        let row = |kind: &str| {
            let mut m = Map::new();
            m.insert("kind".into(), Value::from(kind));
            m.insert("recheck_ms".into(), Value::Null);
            m.insert("failed_ms".into(), Value::Null);
            m
        };
        let lines = [
            (1, 100, Some(row("potential"))),
            (2, 200, Some(row("reachable"))),
            (3, 300, None),
        ];
        for (reading, at_ms, now) in lines {
            out.put(&Seen {
                reading,
                at_ms,
                what: What::Row {
                    table: PEERS.into(),
                    key: "bob".into(),
                    now,
                },
            })
            .unwrap();
        }
        out.put(&Seen {
            reading: 2,
            at_ms: 200,
            what: What::Counts(Counts {
                reachable: 1,
                usable: 1,
                ready: 1,
                ..Counts::default()
            }),
        })
        .unwrap();
        out.flush().unwrap();
        let log = Log::read(&path).unwrap();
        assert!(log.row_before(PEERS, "bob", 100).is_none());
        assert!(!usable_row(log.row_at(PEERS, "bob", 100).unwrap()));
        assert!(!usable_row(log.row_before(PEERS, "bob", 200).unwrap()));
        assert_eq!(log.usable_at(200), vec!["bob"]);
        assert_eq!(log.usable_at(299), vec!["bob"]);
        assert!(log.usable_at(300).is_empty());
        assert_eq!(log.counts_before(200).usable, 0);
        assert_eq!(log.counts_before(201).usable, 1);
        assert_eq!(log.peer_times(), vec![100, 200, 300]);
    }
}
