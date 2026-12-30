//! What it costs a node's database to ask its store about a reply before
//! fetching it, and to store a reply with a long path above it, where
//! newcomers hold a great deal of a community's talk (ADR 0049, 6.0d and
//! 6.0f, amended 2026-12-30).
//!
//! The ordinary tests hold what must not grow: an entry of a list reads
//! its author's rows and not the community's, who holds the most is
//! worked out once for as long as nothing changes, and once for a line of
//! replies that are stored together. The table of sizes in
//! `docs/testing/p12-threads.md` is printed on request.

use std::{collections::HashMap, time::Instant};

use iroh::{PublicKey, SecretKey};
use osp_proto::{ObjectId, SignedObject, standing::DAY_MS};
use rusqlite::params;
use tempfile::TempDir;

use super::{
    Db,
    community::Came,
    community_budget::Admission,
    community_discussion::{
        DiscussionRoom,
        tests::{founding, room, size},
    },
    community_line::{Above, LineCame, LineFor, tests::FOLLOWED},
    community_placements::tests::at,
    community_replies::tests::{Said, Talk, declare, key_of_peer, listening, say, talk},
    community_walk::tests::key,
};

const NOW: i64 = 9;
const BYTES: i64 = 845;

/// A node on which `people` newcomers hold `replies` replies between
/// them, each with a declaration. With `answered`, all but the last of each
/// one's are under each other, so only that one may go; and with it held by
/// somebody else's reply, none.
struct Filled {
    t: Talk,
    _dir: TempDir,
    db: Db,
    who: Vec<PublicKey>,
}

/// An ID that's nobody's, spread over the index as a hash is.
fn id(kind: &str, n: usize) -> String {
    blake3::hash(format!("{kind} {n}").as_bytes())
        .to_hex()
        .to_string()
}

fn nobody(n: usize) -> PublicKey {
    let mut bytes = [7; 32];
    bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
    SecretKey::from_bytes(&bytes).public()
}

impl Filled {
    fn new(replies: usize, people: usize) -> Filled {
        let t = talk();
        let (dir, db) = listening(&t);
        let who: Vec<PublicKey> = (0..people).map(nobody).collect();
        let c = t.w.c.to_string();
        {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let mut record = tx
                .prepare(
                    "INSERT INTO community_records
                     (id, seq, community, kind, scope, actor, published_ms, received_ms, signed,
                      bytes, evidence)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, '{}', ?8, ?9)",
                )
                .unwrap();
            for (n, by) in who.iter().enumerate() {
                let (seq, by) = (1_000_000 + n as i64, by.to_string());
                let kind = "participation";
                record
                    .execute(params![
                        id("declaration", n),
                        seq,
                        c,
                        kind,
                        "membership",
                        by,
                        at(1),
                        505,
                        true
                    ])
                    .unwrap();
            }
            let mut reply = tx
                .prepare(
                    "INSERT INTO community_replies
                     (id, community, thread, author, day, published_ms, standing, salt, text, part,
                      bytes, text_bytes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'newcomer', hex(zeroblob(16)), '🌱',
                             'newcomers', ?7, 36)",
                )
                .unwrap();
            let mut with = tx
                .prepare("INSERT INTO community_kept_with (record, needs) VALUES (?1, ?2)")
                .unwrap();
            let thread = t.thread.to_string();
            for n in 0..replies {
                let (id_, by) = (id("reply", n), who[n % people].to_string());
                let dated = at(2) + n as i64;
                let seq = 10_000_000 + n as i64;
                let (bytes, day) = (BYTES - 36, dated / DAY_MS);
                record
                    .execute(params![
                        id_,
                        seq,
                        c,
                        "reply",
                        "discussion",
                        by,
                        dated,
                        bytes,
                        false
                    ])
                    .unwrap();
                reply
                    .execute(params![id_, c, thread, by, day, dated, bytes])
                    .unwrap();
                with.execute(params![id_, id("declaration", n % people)])
                    .unwrap();
            }
            drop((record, reply, with));
            tx.commit().unwrap();
        }
        db.refresh_standing(&t.w.c, at(NOW)).unwrap();
        Filled {
            t,
            _dir: dir,
            db,
            who,
        }
    }

    /// Their tenth is what they hold, and nothing is free.
    fn full(&self) -> DiscussionRoom {
        let held = self.db.discussion_bytes(&self.t.w.c).unwrap();
        room(10 * held.newcomers, 0)
    }

    /// Asks what a page of a list has the store asked: `entries` of them,
    /// by those who hold something here and older than all they hold. All
    /// are passed by.
    fn asks(&self, entries: usize, room: &DiscussionRoom) {
        self.asks_from(0, entries, room);
    }

    fn asks_from(&self, first: usize, entries: usize, room: &DiscussionRoom) {
        let owner = key(90).public();
        for n in first..first + entries {
            let by = &self.who[n % self.who.len()];
            let reply: ObjectId = id("listed", n).parse().unwrap();
            assert!(!self.db.discussion_entombed(&reply, by).unwrap());
            let dated = at(1) + n as i64 % 1_000;
            assert!(
                self.db
                    .discussion_would_refuse(&self.t.w.c, by, dated, &reply, room, &owner)
                    .unwrap()
            );
        }
    }

    /// Something changed in what newcomers hold.
    fn changes(&self) {
        let conn = self.db.conn();
        conn.execute("UPDATE newcomers_level SET changes = changes + 1", [])
            .unwrap();
    }
}

/// Runs and steps of what the database was asked while `ask` ran: of
/// working out who holds the most, and of everything else.
#[derive(Debug, Clone, Copy, Default)]
struct Cost {
    level_runs: u64,
    level_steps: u64,
    runs: u64,
    steps: u64,
    author: u64,
    membership: u64,
    tombstone: u64,
}

fn cost(db: &Db, ask: impl FnOnce()) -> Cost {
    db.count_statements(true).unwrap();
    ask();
    let all = db.take_statements();
    db.count_statements(false).unwrap();
    let mut cost = Cost::default();
    for (sql, of) in all {
        let whole = sql.contains("GROUP BY") || sql.contains("LIMIT ?3") || sql.contains("k.needs");
        if whole {
            cost.level_steps += of.steps;
            if sql.contains("FROM community_replies") && sql.contains("GROUP BY") {
                cost.level_runs += of.runs;
            }
            continue;
        }
        cost.runs += of.runs;
        cost.steps += of.steps;
        if sql.contains("community_replies ") {
            cost.author += of.steps;
        } else if sql.contains("standing") {
            cost.membership += of.steps;
        } else if sql.contains("tombstones") {
            cost.tombstone += of.steps;
        }
    }
    cost
}

/// An entry costs the same whether the community has 300 newcomers'
/// replies here or ten times that, by thirty people or by three hundred,
/// or a hundred of each one's: it looks for one of its author's that's
/// older. Who holds the most is worked out once, and once
/// more when something changed. SQLite read the community's replies by
/// their dates for each entry, every one of them.
#[test]
fn an_entry_reads_its_authors_replies_and_not_the_communitys() {
    let mut steps = Vec::new();
    for (replies, people) in [(300, 30), (3_000, 300), (3_000, 30)] {
        let f = Filled::new(replies, people);
        let full = f.full();
        let asked = cost(&f.db, || f.asks(200, &full));
        assert_eq!(asked.level_runs, 1);
        let again = cost(&f.db, || {
            f.asks(100, &full);
            f.changes();
            f.asks(100, &full);
        });
        assert_eq!(again.level_runs, 1, "the first hundred find it worked out");
        steps.push(asked.steps / 200);
    }
    eprintln!("an entry takes {steps:?} steps");
    let most = steps[0] + steps[0] / 10;
    assert!(steps.iter().all(|steps| *steps <= most), "{steps:?}");
}

/// The table: 8,000 entries, what eight lists' pages may ask in a round, at
/// sizes from the harness's small worlds up, by few newcomers and many and
/// one a reply. All are passed by; then the same with one store in every
/// hundred; and what it would cost to work out who holds the most for
/// each entry.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_asking_before_a_fetch_costs() {
    println!(
        "| Replies held | Newcomers | Steps an entry | of them its author's | membership | \
         tombstones | Statements an entry | Working out who holds the most, thousand steps | ms | \
         8,000 entries, ms | with a store in every 100, ms | if it were worked out for each, s |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for replies in [3_500, 23_000, 100_000] {
        for people in [10, 1_000, 10_000, replies] {
            if people > replies {
                continue;
            }
            // As much each: one with less would have some of its fetched.
            let replies = replies / people * people;
            let f = Filled::new(replies, people);
            let full = f.full();
            let of = cost(&f.db, || f.asks(8_000, &full));
            assert_eq!(of.level_runs, 1);
            f.changes();
            let began = Instant::now();
            f.asks(1, &full);
            let level = began.elapsed().as_secs_f64() * 1000.0;
            let began = Instant::now();
            f.asks(8_000, &full);
            let steady = began.elapsed().as_secs_f64() * 1000.0;
            let began = Instant::now();
            for hundred in 0..80 {
                f.changes();
                f.asks_from(100 * hundred, 100, &full);
            }
            let stores = began.elapsed().as_secs_f64() * 1000.0;
            println!(
                "| {replies} | {people} | {} | {} | {} | {} | {:.1} | {} | {level:.1} | {steady:.0} | \
                 {stores:.0} | {:.0} |",
                of.steps / 8_000,
                of.author / 8_000,
                of.membership / 8_000,
                of.tombstone / 8_000,
                of.runs as f64 / 8_000.0,
                of.level_steps / 1_000,
                level * 8.0,
            );
        }
    }
}

/// A member's answer under a path of `links` newcomers' replies that this
/// node lacks, ten by each of them, stored with it in one transaction:
/// how many seconds that takes, or what it costs if it's `counted`, which
/// takes time of its own.
fn a_long_line(replies: usize, people: usize, links: usize, counted: bool) -> (f64, Cost) {
    let f = Filled::new(replies, people);
    let who: Vec<SecretKey> = (0..links.div_ceil(10))
        .map(|n| SecretKey::from_bytes(&blake3::hash(&n.to_le_bytes()).into()))
        .collect();
    let mut evidence: Vec<SignedObject> = who.iter().map(|k| declare(k, &f.t, at(1))).collect();
    let mut line: Vec<Said> = Vec::new();
    for n in 0..links {
        let (by, declared) = (&who[n % who.len()], &evidence[n % who.len()]);
        let next = say(
            by,
            &f.t,
            line.last(),
            declared,
            None,
            "🌱",
            at(3) + n as i64,
        );
        line.push(next);
    }
    let kim = &f.t.w.kim;
    let hers = declare(kim, &f.t, at(1));
    let answer = say(kim, &f.t, line.last(), &hers, founding(), "Lovely", at(8));
    let lowest = answer.0.id();
    line.push(answer);
    evidence.push(hers);
    let declared = |s: &SignedObject| serde_json::to_string(s).unwrap().len() as u64;
    let bytes = line.iter().map(size).sum::<u64>() + evidence.iter().map(declared).sum::<u64>();
    // Newcomers hold twice their tenth, which a member's talk may have.
    let full = room(f.full().half / 2, 0);
    let mut came = None;
    FOLLOWED.with(|followed| followed.set(false));
    let began = Instant::now();
    let mut store = || {
        let sent: HashMap<ObjectId, Above> = line
            .iter()
            .map(|(obj, text)| {
                let above = Above {
                    obj: obj.clone(),
                    beside: Some(Came::Text(text.clone())),
                    delete: None,
                };
                (obj.id(), above)
            })
            .collect();
        let admission = Admission {
            discussion: Some(full),
            ..Admission::default()
        };
        let line = f.db.receive_line(
            &f.t.w.c,
            &lowest,
            LineFor::Member,
            sent,
            &evidence,
            bytes,
            key_of_peer(),
            at(NOW),
            |o| o.verify(),
            &admission,
        );
        came = Some(line.unwrap().0);
    };
    let of = match counted {
        true => cost(&f.db, store),
        false => {
            store();
            Cost::default()
        }
    };
    let took = began.elapsed().as_secs_f64();
    assert!(matches!(came, Some(LineCame::Stored { .. })), "{came:?}");
    f.db.discussion_bytes(&f.t.w.c).unwrap();
    (took, of)
}

/// A line above a member's answer works out who holds the most once,
/// however long it is, and takes its room from them one after the other.
/// It was worked out for each reply of it, with the node's database held
/// all the while. And a reply that goes for it, or comes with it, costs
/// the same beside ten times as many: to let one go, every record of the
/// community's discussion was read for its delete.
#[test]
fn a_line_works_out_who_holds_the_most_once_and_reads_its_own_rows() {
    let mut steps = Vec::new();
    for (replies, people) in [(300, 30), (3_000, 300)] {
        let (_, of) = a_long_line(replies, people, 50, true);
        assert!(of.level_runs <= 2, "{} times", of.level_runs);
        steps.push(of.steps / 50);
    }
    eprintln!("a reply of a line takes {steps:?} steps");
    assert!(steps[1] <= steps[0] + steps[0] / 5, "{steps:?}");
}

/// The longest line a pull may bring, on a node as full as the plan's.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_a_long_line_costs() {
    for (replies, people) in [(3_500, 350), (23_000, 2_300)] {
        for links in [10, 100, 1_000] {
            let (took, _) = a_long_line(replies, people, links, false);
            println!(
                "{replies} held by {people}: a line of {links} took {took:.2} s in one transaction"
            );
        }
    }
}
