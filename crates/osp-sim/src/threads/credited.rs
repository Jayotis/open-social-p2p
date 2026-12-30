//! Credited work in a world of threads, verified apart from the node's
//! word (`docs/testing/p12-threads.md`, "Before formal acceptance").
//!
//! The plan's mark is that no day's work is credited for a record no
//! recognized member's standing is behind (ADR 0049, 6.0i). The judge of
//! this stage read it from what each node logged of work noted and days
//! credited: the node's own account of what it decided. This follows
//! each credited day to its evidence instead, with stage 5.6's judge of
//! crediting (`standing::judge`), which never asks a node whether work
//! qualifies:
//!
//! - **The facts** are the receiver's, as there: what it asked for of
//!   which endpoint, what came and what became of it, and the signed
//!   assignment it kept, whose signature and binding are checked again
//!   here.
//! - **The world's description** is this harness's: its nodes and their
//!   endpoints, who signed each record (the register) and wrote each
//!   file, when each node was there, and which records no member stands
//!   behind. Mallory's nodes are in no list of nodes, so a day credited
//!   through one of their endpoints names an identity the world doesn't.
//! - **The rule added** for this stage is the mark's: a day whose every
//!   record asked for, lacked and stored from its endpoint is one no
//!   member stands behind is wrongly credited.
//!
//! Then each node's table of credited days is read from its home, where
//! the run left one, and compared with what its log leaves: a day or a
//! source in the table that no logged credit put there is a credit the
//! log left out, and the judge above never saw it.
//!
//! What this doesn't establish, as in stage 5.6: that the endpoint served
//! the record. A serving node logs no asker, so the receiver's log is the
//! only account of an answer.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::Path,
};

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};

use super::{Did, NodeInfo, Role, seen::Rec};
use crate::standing::{
    self,
    judge::{self, Cause, Judged},
    read_events,
};

/// What the harness knows of a run, for the judge of crediting.
pub struct Described<'a> {
    pub dir: &'a Path,
    pub nodes: &'a [NodeInfo],
    pub did: &'a [Did],
    pub recs: &'a [Rec],
    /// The records no recognized member's standing is behind, by ID, as
    /// far as the register says: carrying one is never work.
    pub not_work: HashSet<String>,
    /// The run's first moment and its end, on the test clock: a copy's
    /// are its own.
    pub start_ms: i64,
    pub end_ms: i64,
    /// A copy of a world. Its nodes' logs begin after the rounds its
    /// world ran before it was kept, that day's first among them: a
    /// credit of the copy's first UTC day may rest on an assignment
    /// taken before the log began, and its tables hold rows no line of
    /// the log shows. Its first day isn't judged.
    pub copy: bool,
}

/// A day credited that the judge doesn't allow.
#[derive(Debug, Clone)]
pub struct Wrong {
    pub cause: Cause,
    pub says: String,
}

/// What following every credited day to its evidence found.
#[derive(Debug, Default)]
pub struct Verified {
    /// Credits logged with an endpoint: each one judged.
    pub credits: u64,
    /// Days credited and allowed, each once for its receiver, community,
    /// identity and day.
    pub allowed_days: u64,
    /// In a copy: credits of its first UTC day that the judge can't
    /// allow from the copy's log alone. Not judged.
    pub before_log: u64,
    /// Wrongly credited days, each once, with how many credits made it.
    pub wrong: Vec<Wrong>,
    pub wrong_credits: u64,
    /// Days the rules allow that a receiver never credited, by how the
    /// plan of stage 5.6 reads the reason: participation, reported and
    /// never added to the wrongly credited.
    pub missed: BTreeMap<&'static str, u64>,
    /// Correct refusals among them: the worker's own content, a blocked
    /// endpoint.
    pub refusals: u64,
    /// Days of records that came from an endpoint of no node of the run,
    /// and were rightly credited to nobody: Mallory's nodes pass members'
    /// records on, and name no worker.
    pub from_no_node: u64,
    /// Where a receiver's log and the world disagree, or its log and the
    /// judge's model of its table.
    pub disagreements: Vec<String>,
    /// Records served that neither the register nor the flood's list
    /// knows: they count as records that can be work.
    pub unknown: u64,
    /// Nodes whose table was read from their home, and its rows.
    pub tables_read: usize,
    pub table_rows: u64,
    /// Homes left unread: a write-ahead log beside the database holds
    /// what the file doesn't yet, and reading it would write beside it.
    pub tables_unread: usize,
    /// A day, or a day's source, in a node's table that its log never
    /// credited.
    pub unlogged: Vec<String>,
    /// A day its log credited and never removed that its table hasn't.
    pub absent: Vec<String>,
}

/// The records no recognized member's standing is behind, as far as the
/// register says, by the node's own rule read from the records
/// themselves (ADR 0049, 6.0i; `community_work_to_carry`):
///
/// - a reply with no basis, one that names founding standing its author
///   hasn't, or one whose basis names vouchers of fewer issuers than a
///   member needs;
/// - the delete of such a reply;
/// - a declaration of participation;
/// - a carried delete signed by another key than its object's;
/// - everything Mallory's nodes held (`flood`).
///
/// A reply whose basis names enough issuers counts as one that can be
/// work: whether each issuer stood then is a walk the files don't hold,
/// and a node that found one didn't refuses the reply or holds it as a
/// newcomer's. So does a delete whose object the register doesn't know.
pub fn not_work(
    recs: &[Rec],
    founding: impl Fn(&str) -> bool,
    flood: impl Iterator<Item = String>,
) -> HashSet<String> {
    let by_id: HashMap<&str, &Rec> = recs.iter().map(|r| (r.id.as_str(), r)).collect();
    let member_reply = |r: &Rec| {
        if r.no_basis {
            return false;
        }
        if r.founding {
            return founding(&r.author);
        }
        let issuers: BTreeSet<&str> = r
            .vouchers
            .iter()
            .filter_map(|v| by_id.get(v.as_str()))
            .filter(|v| v.kind == "membership_voucher" && v.author != r.author)
            .map(|v| v.author.as_str())
            .collect();
        // A voucher the register never saw may be another issuer's.
        let unseen = r
            .vouchers
            .iter()
            .filter(|v| !by_id.contains_key(v.as_str()))
            .count();
        issuers.len() + unseen >= osp_proto::standing::MIN_ISSUERS
    };
    let mut out: HashSet<String> = flood.collect();
    for r in recs {
        let work = match r.kind.as_str() {
            "reply" => member_reply(r),
            "participation" => false,
            "delete" => match r.names.as_deref().and_then(|id| by_id.get(id)) {
                Some(of) if of.kind == "reply" => member_reply(of),
                Some(of) if r.carried => of.author == r.author,
                _ => true,
            },
            _ => true,
        };
        if !work {
            out.insert(r.id.clone());
        }
    }
    out
}

/// The UTC day of `at_ms`, as a node notes days of work.
fn day_of(at_ms: i64) -> i64 {
    osp_proto::work::day_of(at_ms)
}

/// Each node's spans online: from when it joined, less the spans the
/// harness had it off, to when it left for good or the run ended.
fn online(w: &Described) -> Vec<Vec<(i64, i64)>> {
    let index = |name: &str| w.nodes.iter().position(|n| n.name == name);
    let mut since: Vec<Option<i64>> = w.nodes.iter().map(|n| Some(n.joined_ms)).collect();
    let mut spans: Vec<Vec<(i64, i64)>> = vec![Vec::new(); w.nodes.len()];
    for did in w.did {
        match did {
            Did::Away { node, back, at_ms } => {
                let Some(x) = index(node) else { continue };
                if *back {
                    since[x] = since[x].or(Some(*at_ms));
                } else if let Some(from) = since[x].take() {
                    spans[x].push((from, *at_ms));
                }
            }
            Did::Left { node, at_ms, .. } => {
                if let Some(x) = index(node)
                    && let Some(from) = since[x].take()
                {
                    spans[x].push((from, *at_ms));
                }
            }
            _ => {}
        }
    }
    for (x, from) in since.into_iter().enumerate() {
        if let Some(from) = from {
            spans[x].push((from, w.end_ms));
        }
    }
    spans
}

/// The run's nodes as stage 5.6's judge lists them: no node here is
/// shared, and every profile binds its media endpoint.
fn nodes_of(w: &Described) -> Vec<standing::NodeInfo> {
    w.nodes
        .iter()
        .map(|n| standing::NodeInfo {
            name: n.name.clone(),
            community: n.community.clone(),
            identity: n.identity.clone(),
            media: n.media.clone(),
            founder: n.role == Role::Founder,
            joined_ms: n.joined_ms,
            unbound: false,
            household: Vec::new(),
        })
        .collect()
}

/// Who wrote what, as the harness knows it: each record's signer from
/// the register, and each file's author from the post the harness had
/// written with it.
fn authors_of(w: &Described) -> HashMap<String, iroh::PublicKey> {
    let mut authors: HashMap<String, iroh::PublicKey> = w
        .recs
        .iter()
        .filter_map(|r| Some((r.id.clone(), r.author.parse().ok()?)))
        .collect();
    for did in w.did {
        if let Did::Wrote { node, blobs, .. } = did
            && let Some(author) = w
                .nodes
                .iter()
                .find(|n| n.name == *node)
                .and_then(|n| n.identity.parse().ok())
        {
            authors.extend(blobs.iter().map(|blob| (blob.clone(), author)));
        }
    }
    authors
}

/// A node's table of credited days and their sources, read from the home
/// the run left: (community, subject, day) to its endpoints. Opened so
/// that nothing is written beside the file, a saved run's included: as
/// a file nothing changes, which holds for a stopped node's database
/// with no write-ahead log beside it.
fn table_of(db: &Path) -> Result<judge::Table> {
    let path = db.to_string_lossy();
    let uri = format!(
        "file:{}?immutable=1",
        path.replace('%', "%25")
            .replace('?', "%3f")
            .replace('#', "%23")
    );
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .with_context(|| db.display().to_string())?;
    let mut table = judge::Table::new();
    let mut days = conn.prepare("SELECT community, subject, day FROM community_work_days")?;
    for row in days.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        table.entry(row?).or_default();
    }
    let mut sources =
        conn.prepare("SELECT community, subject, day, endpoint FROM community_work_sources")?;
    let rows = sources.query_map([], |r| {
        Ok(((r.get(0)?, r.get(1)?, r.get(2)?), r.get::<_, String>(3)?))
    })?;
    for row in rows {
        let (key, endpoint) = row?;
        table.entry(key).or_default().insert(endpoint);
    }
    Ok(table)
}

/// Follows every credited day of the run to its evidence, and compares
/// each node's table with its log.
pub fn verify(w: &Described) -> Result<Verified> {
    let nodes = nodes_of(w);
    let beside: HashMap<String, String> = w
        .recs
        .iter()
        .filter(|r| r.kind == "delete")
        .filter_map(|r| Some((r.id.clone(), r.names.clone()?)))
        .collect();
    let first_day = day_of(w.start_ms);
    let world = judge::World::described(&nodes, authors_of(w), online(w), w.end_ms)
        .without_work(w.not_work.clone())
        .with_beside(beside)
        .with_tables();
    let world = if w.copy {
        world.with_rows_until(first_day)
    } else {
        world
    };
    // In a copy, what is judged begins the day after its first.
    let judged_from = first_day + i64::from(w.copy);
    let known: HashSet<&str> = w.recs.iter().map(|r| r.id.as_str()).collect();
    let mut j = Judged::default();
    let mut out = Verified::default();
    for (x, n) in w.nodes.iter().enumerate() {
        let path = w
            .dir
            .join("nodes")
            .join(n.name.to_lowercase())
            .join("events.jsonl");
        if !path.exists() {
            continue;
        }
        let (log, _) = read_events(&path)?;
        out.credits += log
            .iter()
            .filter(|l| {
                matches!(
                    &l.event,
                    osp_node::community::StandingEvent::Credited { endpoint, .. }
                        if !endpoint.is_empty()
                )
            })
            .count() as u64;
        let first = j.items.len();
        judge::judge_node(&world, x, &log, &mut j);
        out.unknown += j.items[first..]
            .iter()
            .filter(|it| {
                !it.file && !known.contains(it.what.as_str()) && !w.not_work.contains(&it.what)
            })
            .count() as u64;
        // Only the last node's items are looked at again.
        j.items.clear();
    }
    let name_of = |identity: &str| world.name_of(identity);
    let node_of = |endpoint: &str| {
        endpoint
            .parse()
            .ok()
            .and_then(|e| world.node_of(&e))
            .map_or_else(
                || {
                    format!(
                        "an endpoint of no node ({})",
                        &endpoint[..endpoint.len().min(8)]
                    )
                },
                |x| format!("{}'s node", w.nodes[x].name),
            )
    };
    out.allowed_days = j.allowed.len() as u64;
    out.before_log = j.wrong.iter().filter(|w| w.day < judged_from).count() as u64;
    j.wrong.retain(|w| w.day >= judged_from);
    out.wrong_credits = j.wrong.len() as u64;
    for (wrong, credits) in judge::days_of(&j.wrong) {
        out.wrong.push(Wrong {
            cause: wrong.cause,
            says: format!(
                "{} credited {} a day (UTC day {}) from {}, {} time{}: {}",
                w.nodes[wrong.receiver].name,
                name_of(&wrong.subject),
                wrong.day,
                node_of(&wrong.endpoint),
                credits,
                if credits == 1 { "" } else { "s" },
                wrong.cause.text()
            ),
        });
    }
    for missed in &j.missed {
        if missed.reason.refusal() {
            out.refusals += 1;
        } else if missed.server.is_none() {
            out.from_no_node += 1;
        } else {
            *out.missed.entry(missed.reason.read_as()).or_insert(0) += 1;
        }
    }
    out.disagreements = std::mem::take(&mut j.disagreements);

    // Each node's table, against what its log leaves. A node that left
    // its community for good dropped the community's rows with it, and
    // a copy's log begins after its tables did: its rows of its first
    // day and earlier were credited before the log, or may have been.
    let left: HashSet<&str> = w
        .did
        .iter()
        .filter_map(|did| match did {
            Did::Left { node, .. } => Some(node.as_str()),
            _ => None,
        })
        .collect();
    for (x, n) in w.nodes.iter().enumerate() {
        // A world of this stage keeps its homes beside its files; world
        // D, which lays talk over stage 4.6's, keeps its files in a
        // folder `threads` beside that world's homes.
        let home = Path::new("homes")
            .join(n.name.to_lowercase())
            .join("osp.db");
        let over = w.dir.file_name().is_some_and(|name| name == "threads");
        let db = match (w.dir.join(&home), w.dir.parent()) {
            (db, _) if db.exists() => db,
            (_, Some(up)) if over && up.join(&home).exists() => up.join(&home),
            _ => continue,
        };
        if left.contains(n.name.as_str()) {
            continue;
        }
        let Some(logged) = j.tables.get(&x) else {
            continue;
        };
        let wal = db.with_file_name("osp.db-wal");
        if wal.metadata().is_ok_and(|m| m.len() > 0) {
            out.tables_unread += 1;
            continue;
        }
        let table = table_of(&db)?;
        out.tables_read += 1;
        out.table_rows += table.len() as u64;
        let says =
            |key: &(String, String, i64)| format!("{}'s day (UTC day {})", name_of(&key.1), key.2);
        for (key, sources) in table.iter().filter(|(key, _)| key.2 >= judged_from) {
            match logged.get(key) {
                None => out.unlogged.push(format!(
                    "{}'s table holds {}, and its log never credited it",
                    n.name,
                    says(key)
                )),
                Some(credited) => {
                    for endpoint in sources.difference(credited) {
                        out.unlogged.push(format!(
                            "{}'s table holds {} from {}, and its log never credited that source",
                            n.name,
                            says(key),
                            node_of(endpoint)
                        ));
                    }
                }
            }
        }
        for key in logged
            .keys()
            .filter(|key| key.2 >= judged_from && !table.contains_key(*key))
        {
            out.absent.push(format!(
                "{}'s log credited {} and never removed it, and its table hasn't it",
                n.name,
                says(key)
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str, kind: &str, author: &str) -> Rec {
        Rec {
            id: id.into(),
            kind: kind.into(),
            author: author.into(),
            ..Rec::default()
        }
    }

    /// The register's records, read by the node's rule for what is work
    /// to carry: Alice is a founding member, Kim a newcomer.
    #[test]
    fn the_records_no_member_stands_behind_are_read_from_the_register() {
        let names = |id: &str| Some(id.to_string());
        let recs = vec![
            Rec {
                founding: true,
                ..rec("a member's reply", "reply", "alice")
            },
            Rec {
                founding: true,
                ..rec("founding standing claimed", "reply", "mallory")
            },
            Rec {
                no_basis: true,
                ..rec("a reaction", "reply", "kim")
            },
            rec("v1", "membership_voucher", "alice"),
            rec("v2", "membership_voucher", "bob"),
            rec("v3", "membership_voucher", "kim"),
            Rec {
                vouchers: vec!["v1".into()],
                ..rec("one issuer", "reply", "kim")
            },
            Rec {
                vouchers: vec!["v1".into(), "v3".into()],
                ..rec("one issuer and herself", "reply", "kim")
            },
            Rec {
                vouchers: vec!["v1".into(), "v2".into()],
                ..rec("two issuers", "reply", "kim")
            },
            Rec {
                vouchers: vec!["v1".into(), "never seen".into()],
                ..rec("one issuer and a voucher unseen", "reply", "kim")
            },
            Rec {
                names: names("a reaction"),
                ..rec("a reaction's delete", "delete", "kim")
            },
            Rec {
                names: names("a member's reply"),
                ..rec("a member's reply's delete", "delete", "alice")
            },
            Rec {
                names: names("never seen"),
                ..rec("a delete of the unknown", "delete", "alice")
            },
            rec("a declaration", "participation", "kim"),
            rec("a placement", "placement", "alice"),
            Rec {
                names: names("a placement"),
                carried: true,
                ..rec("carried, her own", "delete", "alice")
            },
            Rec {
                names: names("a placement"),
                carried: true,
                ..rec("carried, by a made key", "delete", "made")
            },
        ];
        let not = not_work(
            &recs,
            |who| who == "alice",
            ["a flood's reaction".to_string()].into_iter(),
        );
        let mut got: Vec<&str> = not.iter().map(String::as_str).collect();
        got.sort();
        assert_eq!(
            got,
            [
                "a declaration",
                "a flood's reaction",
                "a reaction",
                "a reaction's delete",
                "carried, by a made key",
                "founding standing claimed",
                "one issuer",
                "one issuer and herself",
            ]
        );
    }
}
