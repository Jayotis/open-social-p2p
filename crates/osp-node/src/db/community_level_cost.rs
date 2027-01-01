//! What it costs a node's database to ask its store about a reply before
//! fetching it, and to store a reply with a long path above it, where
//! newcomers hold a great deal of a community's talk (ADR 0049, 6.0d and
//! 6.0f, amended 2026-12-30).
//!
//! And what it costs to store one that others go for, on a node whose room
//! is gone (2026-12-31).
//!
//! The ordinary tests hold what must not grow: an entry of a list reads
//! its author's rows and not the community's, who could give is looked up
//! once for as long as nothing changes, and a reply that comes, by itself
//! or in a line, adds nothing up and costs the same whatever is held. What
//! newcomers hold is added up once after a start, and only where somebody
//! is asked for room. The tables in `docs/testing/p12-threads.md` are
//! printed on request.

use std::{collections::HashMap, time::Instant};

use iroh::{PublicKey, SecretKey};
use osp_proto::{ObjectId, SignedObject, standing::DAY_MS};
use rusqlite::params;
use tempfile::TempDir;

use crate::community::Received;

use super::{
    Db,
    community::Came,
    community_budget::Admission,
    community_discussion::{
        DiscussionRoom, Part,
        tests::{founding, room, size},
    },
    community_level::{add_up, before::COMPARED},
    community_line::{Above, LineCame, LineFor},
    community_placements::tests::at,
    community_reading::{GONE_BYTES, WentForRoom, gone_room, note_let_go},
    community_replies::tests::{Said, Talk, declare, key_of_peer, listening, say, talk},
    community_walk::tests::key,
};

const NOW: i64 = 9;
const BYTES: i64 = 845;

/// A node on which `people` newcomers hold `replies` replies between
/// them, each with a declaration. All of them may go; or, of the first
/// `answered` people, none: they hold half as much again as the others,
/// and each reply of theirs has one of the others' under it. Somebody was
/// asked for room before, so what they hold is added up.
struct Filled {
    t: Talk,
    _dir: TempDir,
    db: Db,
    who: Vec<PublicKey>,
    /// When what comes does.
    now: i64,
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
        Filled::with(replies, people, 0)
    }

    fn with(replies: usize, people: usize, answered: usize) -> Filled {
        // Whose the `n`th reply is, and the one it's under.
        let each = replies / people;
        let theirs = answered * (each + each.div_ceil(2));
        assert!(2 * theirs <= replies && answered < people);
        let place = |n: usize| match n {
            _ if answered == 0 => (n % people, None),
            _ if n < theirs => (n % answered, None),
            _ => {
                let nth = n - theirs;
                (
                    answered + nth % (people - answered),
                    (nth < theirs).then_some(nth),
                )
            }
        };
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
                      bytes, text_bytes, parent)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'newcomer', hex(zeroblob(16)), '🌱',
                             'newcomers', ?7, 36, ?8)",
                )
                .unwrap();
            let mut with = tx
                .prepare("INSERT INTO community_kept_with (record, needs) VALUES (?1, ?2)")
                .unwrap();
            let thread = t.thread.to_string();
            for n in 0..replies {
                let (whose, under) = place(n);
                let (id_, by) = (id("reply", n), who[whose].to_string());
                // Ten a day by each, as many as a node takes of a newcomer.
                let day = (n / (10 * people)) as i64;
                let dated = at(2) + day * DAY_MS + n as i64;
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
                    .execute(params![
                        id_,
                        c,
                        thread,
                        by,
                        day,
                        dated,
                        bytes,
                        under.map(|n| id("reply", n))
                    ])
                    .unwrap();
                with.execute(params![id_, id("declaration", whose)])
                    .unwrap();
            }
            drop((record, reply, with));
            tx.commit().unwrap();
        }
        db.refresh_standing(&t.w.c, at(NOW)).unwrap();
        add_up(&db.conn(), &c).unwrap();
        Filled {
            t,
            _dir: dir,
            db,
            who,
            now: at(NOW),
        }
    }

    /// The `n`th reaction from now on, by `by`, dated `dated`. Their
    /// declaration is here with the first.
    fn reacts(&self, by: &SecretKey, n: usize, dated: i64) -> Said {
        let declared = declare(by, &self.t, at(1));
        let signed = serde_json::to_string(&declared).unwrap();
        let conn = self.db.conn();
        conn.prepare_cached(
            "INSERT OR IGNORE INTO community_records
             (id, seq, community, kind, scope, actor, published_ms, received_ms, signed,
              bytes, evidence)
             VALUES (?1, ?2, ?3, 'participation', 'membership', ?4, ?5, ?5, ?6, ?7, 1)",
        )
        .unwrap()
        .execute(params![
            declared.id().to_string(),
            20_000_000 + n as i64,
            self.t.w.c.to_string(),
            by.public().to_string(),
            at(1),
            signed,
            signed.len() as i64
        ])
        .unwrap();
        say(by, &self.t, None, &declared, None, "🌱", dated)
    }

    /// `said` comes to a node whose room is `room`.
    fn comes(&self, (obj, text): &Said, room: DiscussionRoom) -> Received {
        let admission = Admission {
            discussion: Some(room),
            ..Admission::default()
        };
        let came = Came::Text(text.clone());
        self.db
            .receive_admitted_with(
                obj,
                Some(&came),
                Some(key_of_peer()),
                self.now,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap()
            .received
    }

    /// `line` comes to be stored together, the topmost first in it, with
    /// the declarations `evidence`.
    fn line_comes(
        &self,
        line_for: LineFor,
        line: &[Said],
        evidence: &[SignedObject],
        room: DiscussionRoom,
    ) -> LineCame {
        let declared = |s: &SignedObject| serde_json::to_string(s).unwrap().len() as u64;
        let bytes = line.iter().map(size).sum::<u64>() + evidence.iter().map(declared).sum::<u64>();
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
            discussion: Some(room),
            ..Admission::default()
        };
        let lowest = line.last().unwrap().0.id();
        let came = self.db.receive_line(
            &self.t.w.c,
            &lowest,
            line_for,
            sent,
            evidence,
            bytes,
            key_of_peer(),
            at(NOW),
            |o| o.verify(),
            &admission,
        );
        came.unwrap().0
    }

    /// The file of its database.
    fn path(&self) -> String {
        let conn = self.db.conn();
        conn.query_row(
            "SELECT file FROM pragma_database_list WHERE seq = 0",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// The database as one that was just opened has it: nobody was asked
    /// for room yet.
    fn just_opened(&self) {
        self.db
            .conn()
            .execute_batch("DELETE FROM newcomers_added_up; DELETE FROM newcomers_hold;")
            .unwrap();
    }
}

impl Filled {
    /// `members` replies of members' beside them, thirty in a thread and
    /// one a minute, all in the database's file.
    fn members_said(&self, members: usize) {
        let conn = self.db.conn();
        let c = self.t.w.c.to_string();
        let tx = conn.unchecked_transaction().unwrap();
        let (signed, text) = ("s".repeat(900), "t".repeat(200));
        let mut record = tx
            .prepare(
                "INSERT INTO community_records
                 (id, seq, community, kind, scope, actor, published_ms, received_ms, signed,
                  bytes)
                 VALUES (?1, ?2, ?3, 'reply', 'discussion', ?4, ?5, ?5, ?6, 900)",
            )
            .unwrap();
        let mut reply = tx
            .prepare(
                "INSERT INTO community_replies
                 (id, community, thread, author, day, published_ms, standing, salt, text, part,
                  bytes, text_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'member', hex(zeroblob(16)), ?7, 'members', 900,
                         232)",
            )
            .unwrap();
        let by: Vec<String> = (0..1_000)
            .map(|n| nobody(3_000_000 + n).to_string())
            .collect();
        for n in 0..members {
            let (id_, by) = (id("member's", n), &by[n % by.len()]);
            let dated = at(2) + n as i64 * 60_000;
            let seq = 30_000_000 + n as i64;
            record
                .execute(params![id_, seq, c, by, dated, signed])
                .unwrap();
            let thread = id("thread", n / 30);
            reply
                .execute(params![id_, c, thread, by, dated / DAY_MS, dated, text])
                .unwrap();
        }
        drop((record, reply));
        tx.commit().unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
}

/// Somebody new, whose key can sign.
fn somebody(n: usize) -> SecretKey {
    SecretKey::from_bytes(&blake3::hash(&(n as u64).to_le_bytes()).into())
}

impl Filled {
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
                    .discussion_would_refuse(&self.t.w.c, by, dated, &reply, room, &owner, at(NOW))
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
/// looking up who could give, and of everything else.
#[derive(Debug, Clone, Copy, Default)]
struct Cost {
    level_runs: u64,
    level_steps: u64,
    /// Runs of what adds something up over the community's replies.
    summed: u64,
    runs: u64,
    steps: u64,
    author: u64,
    membership: u64,
    tombstone: u64,
}

fn cost(db: &Db, ask: impl FnOnce()) -> Cost {
    COMPARED.with(|compared| compared.set(false));
    db.count_statements(true).unwrap();
    ask();
    let all = db.take_statements();
    db.count_statements(false).unwrap();
    let mut cost = Cost::default();
    for (sql, of) in all {
        if sql.starts_with("/* check */") {
            continue;
        }
        if sql.contains("GROUP BY") {
            cost.summed += of.runs;
        }
        let could = sql.contains("newcomers_hold_could");
        if could || sql.contains("LIMIT ?3") || sql.contains("k.needs") {
            cost.level_steps += of.steps;
            if could {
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
/// older. Who could give is looked up once, and once more when something
/// changed, and that costs the same too. SQLite read the community's
/// replies by their dates for each entry, every one of them.
#[test]
fn an_entry_reads_its_authors_replies_and_not_the_communitys() {
    let (mut steps, mut level) = (Vec::new(), Vec::new());
    for (replies, people) in [(300, 30), (3_000, 300), (3_000, 30)] {
        let f = Filled::new(replies, people);
        let full = f.full();
        let asked = cost(&f.db, || f.asks(200, &full));
        assert_eq!((asked.level_runs, asked.summed), (1, 0));
        let again = cost(&f.db, || {
            f.asks(100, &full);
            f.changes();
            f.asks(100, &full);
        });
        assert_eq!(again.level_runs, 1, "the first hundred find it worked out");
        steps.push(asked.steps / 200);
        level.push(asked.level_steps);
    }
    eprintln!("an entry takes {steps:?} steps, and who could give {level:?}");
    for steps in [steps, level] {
        let most = steps[0] + steps[0] / 10;
        assert!(steps.iter().all(|steps| *steps <= most), "{steps:?}");
    }
}

/// The table: 8,000 entries, what eight lists' pages may ask in a round, at
/// sizes from the harness's small worlds up, by few newcomers and many and
/// one a reply. All are passed by; then the same with one store in every
/// hundred; and what it would cost to look up who could give for each
/// entry.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_asking_before_a_fetch_costs() {
    println!(
        "| Replies held | Newcomers | Steps an entry | of them its author's | membership | \
         tombstones | Statements an entry | Looking up who could give, steps | ms | \
         8,000 entries, ms | with a store in every 100, ms | if it were looked up for each, s |"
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
                of.level_steps,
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
    line.push(answer);
    evidence.push(hers);
    // Newcomers hold twice their tenth, which a member's talk may have.
    let full = room(f.full().half / 2, 0);
    let mut came = None;
    COMPARED.with(|compared| compared.set(false));
    let began = Instant::now();
    let mut store = || came = Some(f.line_comes(LineFor::Member, &line, &evidence, full));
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

/// A line above a member's answer takes its room from those who hold the
/// most, one after the other, and adds nothing up for it. And a reply that
/// goes for it, or comes with it, costs the same beside ten times as many:
/// to let one go, every record of the community's discussion was read for
/// its delete.
#[test]
fn a_line_adds_nothing_up_and_reads_its_own_rows() {
    let mut steps = Vec::new();
    for (replies, people) in [(300, 30), (3_000, 300)] {
        let (_, of) = a_long_line(replies, people, 50, true);
        assert_eq!(of.summed, 0);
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

/// What a node holds of newcomers' talk as more of it comes.
#[derive(Debug, Clone, Copy, Default)]
struct Holds {
    replies: usize,
    people: usize,
    /// How many of them hold the most and have nothing that may go.
    answered: usize,
    /// Members' replies beside them.
    members: usize,
    /// In how many threads the replies are, on a node that keeps as many
    /// entries for replies that went as it may (ADR 0049, 6.0h). 0: all are
    /// in one thread, and none went yet.
    threads: usize,
    said: When,
}

/// When what a node holds was said, as more comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum When {
    #[default]
    DaysAgo,
    /// In the last minutes, as a flood's are: each that goes leaves a trace
    /// (`community_horizon`).
    JustNow,
    /// It's dated ahead of the node's clock: and one on disk.
    Ahead,
}

/// What one more newcomer's reply costs a full node that lets others go
/// for it.
struct Displaced {
    /// Replies that went, for each that came.
    went: f64,
    /// The database's steps for each that came, all told.
    steps: u64,
    /// Of those, what read every newcomer's replies.
    whole: u64,
    /// And how long it took, in milliseconds.
    ms: f64,
}

/// What room a node has for the replies that come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Has {
    /// None: newcomers hold twice their tenth, in room nobody else wanted,
    /// and that's all there is.
    None,
    /// The same, and more came free: nobody gives.
    More,
    /// As much as an ordinary node, where newcomers hold a small part of
    /// what they're sure of. Nobody was asked for room since it started.
    Plenty,
}

/// `come` replies come one after the other to a node with many newcomers'
/// replies ([`Filled`]), each by somebody of whom nothing is held but the
/// declaration, and each is stored. Where there's no room, one of those who
/// hold more gives for it: the case the formal round's first world met
/// (2026-12-31), a flood on a node whose room is gone.
fn displaced(holds: Holds, come: usize, has: Has) -> Displaced {
    let mut f = Filled::with(holds.replies, holds.people, holds.answered);
    let c = f.t.w.c;
    COMPARED.with(|compared| compared.set(false));
    let (now, dated) = match holds.said {
        When::DaysAgo => (at(NOW), at(8)),
        // By ten replies each, all of them are of one day's first minutes.
        When::JustNow => (at(2) + 5 * 60_000, at(2) + 4 * 60_000),
        When::Ahead => (at(2) - 5 * 60_000, at(2) + 4 * 60_000),
    };
    f.now = now;
    let said: Vec<Said> = (0..come)
        .map(|n| f.reacts(&somebody(n), n, dated + n as i64))
        .collect();
    f.members_said(holds.members);
    f.db.refresh_standing(&c, now).unwrap();
    // Members have what they have besides.
    let held = f.db.discussion_bytes(&c).unwrap();
    let whole = held.newcomers;
    let full = match has {
        Has::Plenty => room(100 * whole + 2 * held.members, 0),
        _ => room(5 * whole, 0),
    };
    if has == Has::Plenty {
        f.just_opened();
    }
    if holds.threads > 0 {
        let conn = f.db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let thread = |n: i64| format!("thread {}", n % holds.threads as i64);
        tx.execute(
            "UPDATE community_replies SET thread = 'thread ' || (published_ms % ?1)",
            params![holds.threads as i64],
        )
        .unwrap();
        for n in 0..gone_room(full.half, Part::Newcomers) as i64 {
            let went = WentForRoom {
                id: &id("went", n as usize),
                thread: &thread(n),
                author: &f.who[0].to_string(),
                published_ms: at(2),
                part: Part::Newcomers,
            };
            // Before any of the replies that come was said: what was said
            // before a node started, and before the last that went there,
            // takes nobody's place (`community_horizon`).
            assert!(note_let_go(&tx, &c.to_string(), &went, full.half, at(7)).unwrap());
        }
        tx.commit().unwrap();
    }
    let held = || -> i64 {
        f.db.conn()
            .query_row("SELECT COUNT(*) FROM community_replies", [], |r| r.get(0))
            .unwrap()
    };
    let store = |said: &[Said]| {
        for said in said {
            // What's free is what the others left, their entries counted,
            // as a pull reads it.
            let now = f.db.discussion_bytes(&c).unwrap();
            let used = now.newcomers_hold() + now.gone_newcomers * GONE_BYTES;
            let free = match has {
                Has::None => whole.saturating_sub(used),
                _ => 1 << 40,
            };
            let got = f.comes(said, DiscussionRoom { free, ..full });
            assert!(matches!(got, Received::Stored { .. }), "{got:?}");
        }
    };
    let (counted, timed) = said.split_at(come / 2);
    let had = held();
    f.db.count_statements(true).unwrap();
    store(counted);
    let all = f.db.take_statements();
    f.db.count_statements(false).unwrap();
    let went = had + counted.len() as i64 - held();
    assert_eq!(went > 0, has == Has::None);
    let began = Instant::now();
    store(timed);
    let took = began.elapsed().as_secs_f64() * 1000.0;
    let own = |sql: &str| !sql.starts_with("/* check */");
    let steps = |only: &dyn Fn(&str) -> bool| -> u64 {
        let of = all.iter().filter(|(sql, _)| own(sql) && only(sql));
        of.map(|(_, of)| of.steps).sum::<u64>() / counted.len() as u64
    };
    if std::env::var_os("OSP_STATEMENTS").is_some() {
        let mut dear: Vec<_> = all.iter().filter(|(sql, _)| own(sql)).collect();
        dear.sort_by_key(|(_, of)| std::cmp::Reverse(of.steps));
        for (sql, of) in dear.into_iter().take(8) {
            let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
            let short: String = sql.chars().take(110).collect();
            eprintln!("  {:>9} steps in {:>5} runs: {short}", of.steps, of.runs);
        }
    }
    Displaced {
        went: went as f64 / counted.len() as f64,
        steps: steps(&|_| true),
        whole: steps(&|sql| sql.contains("GROUP BY")),
        ms: took / timed.len() as f64,
    }
}

/// A newcomer's reply that others go for costs a full node the same beside
/// ten times the replies, held by as many people or by ten times as many,
/// where fifty of those who hold the most have nothing that may go, and
/// beside thousands of members' replies.
/// Nothing is added up over everyone's replies for it: that was 87 of 100
/// steps and more, and grew with all of them. And what's kept instead costs
/// a reply that finds room next to nothing, the same at every size, on a
/// node that was asked for room and on an ordinary one.
///
/// Nor does it cost more for how many went where they're a flood's, said
/// just now or dated ahead of the node's clock, though each that goes leaves
/// a trace then.
///
/// What does grow isn't held here: once a node keeps as many entries for
/// replies that went as it may, which thread's go is looked for among all of
/// them (`what_it_costs_once_the_entries_are_full`).
#[test]
fn a_reply_that_others_go_for_costs_the_same_whatever_is_held() {
    let (mut full, mut fits, mut plenty) = (Vec::new(), Vec::new(), Vec::new());
    let (mut just_now, mut ahead) = (Vec::new(), Vec::new());
    for (replies, people, answered, members) in [
        (300, 30, 0, 0),
        (3_000, 30, 0, 0),
        (3_000, 300, 0, 0),
        (3_000, 1_000, 0, 0),
        (3_000, 300, 50, 0),
        (300, 30, 0, 3_000),
    ] {
        for (said, has, steps) in [
            (When::DaysAgo, Has::None, &mut full),
            (When::DaysAgo, Has::More, &mut fits),
            (When::DaysAgo, Has::Plenty, &mut plenty),
            (When::JustNow, Has::None, &mut just_now),
            (When::Ahead, Has::None, &mut ahead),
        ] {
            if said != When::DaysAgo && replies > 10 * people {
                continue;
            }
            let holds = Holds {
                replies,
                people,
                answered,
                members,
                threads: 0,
                said,
            };
            let of = displaced(holds, 40, has);
            assert_eq!(of.whole, 0, "nothing is added up");
            assert!(of.went >= 1.0 || has != Has::None);
            steps.push(of.steps);
        }
    }
    eprintln!(
        "steps on a full node {full:?}, once there's room {fits:?}, and with plenty {plenty:?}"
    );
    eprintln!("where a flood's go, said just now {just_now:?}, and dated ahead {ahead:?}");
    for steps in [full, fits, plenty, just_now, ahead] {
        let most = steps[0] + steps[0] / 4;
        assert!(steps.iter().all(|steps| *steps <= most), "{steps:?}");
    }
}

/// The table of what a reply costs that others go for, as the replies
/// held grow, as the people who hold them do, and where those who hold the
/// most have nothing that may go.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_a_reply_costs_that_others_go_for() {
    println!(
        "| Newcomers' replies held | By how many | Of whom hold the most, and nothing may go | \
         Members' beside them | Went for each that came | Steps | of them over everyone's | ms | \
         Steps once it fits | ms | Steps on an ordinary node | ms |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    let sizes = [
        (1_000, 100, 0, 0),
        (3_500, 350, 0, 0),
        (14_000, 1_400, 0, 0),
        (50_000, 5_000, 0, 0),
        (100_000, 10_000, 0, 0),
        (100_000, 100, 0, 0),
        (100_000, 50_000, 0, 0),
        (14_000, 1_400, 400, 0),
        (100_000, 10_000, 3_000, 0),
        (14_000, 1_400, 0, 50_000),
        (14_000, 1_400, 0, 200_000),
    ];
    for (replies, people, answered, members) in sizes {
        let holds = Holds {
            replies,
            people,
            answered,
            members,
            ..Holds::default()
        };
        // At the largest a few tell, where each takes a quarter of a second.
        let come = if replies + members > 20_000 { 40 } else { 200 };
        let d = displaced(holds, come, Has::None);
        let fits = displaced(holds, come, Has::More);
        let plenty = displaced(holds, come, Has::Plenty);
        println!(
            "| {replies} | {people} | {answered} | {members} | {:.2} | {} | {} | {:.2} | {} | {:.2} | {} | {:.2} |",
            d.went, d.steps, d.whole, d.ms, fits.steps, fits.ms, plenty.steps, plenty.ms
        );
    }
}

/// The same where what goes is a flood's. Each that goes leaves a trace, and
/// one dated ahead of the node's clock leaves one on disk as well.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_it_costs_where_a_floods_go() {
    println!(
        "| Newcomers' replies held | By how many | Went for each that came | \
         Steps, said days ago | ms | Just now | ms | Dated ahead | ms |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for (replies, people) in [(1_000, 100), (14_000, 1_400), (100_000, 10_000)] {
        let of = [When::DaysAgo, When::JustNow, When::Ahead].map(|said| {
            let holds = Holds {
                replies,
                people,
                said,
                ..Holds::default()
            };
            displaced(holds, 400, Has::None)
        });
        let each = of.iter().map(|d| format!("{} | {:.2}", d.steps, d.ms));
        let each = each.collect::<Vec<_>>().join(" | ");
        println!("| {replies} | {people} | {:.2} | {each} |", of[1].went);
    }
}

/// The same once a node keeps as many entries for replies that went as it
/// may. Each one that goes is one more, and then a thread's go: which, is
/// looked for among all that have some, and each one's replies are read for
/// one of the owner's. That grows, and did before what newcomers hold was
/// kept.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_it_costs_once_the_entries_are_full() {
    println!(
        "| Newcomers' replies held | By how many | In how many threads | \
         Went for each that came | Steps | of them over everyone's | ms |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|");
    for (replies, people, threads) in [
        (6_000, 600, 1),
        (6_000, 600, 100),
        (6_000, 600, 1_000),
        (60_000, 6_000, 100),
        (60_000, 6_000, 1_000),
    ] {
        let holds = Holds {
            replies,
            people,
            threads,
            ..Holds::default()
        };
        let d = displaced(holds, 80, Has::None);
        println!(
            "| {replies} | {people} | {threads} | {:.2} | {} | {} | {:.2} |",
            d.went, d.steps, d.whole, d.ms
        );
    }
}

/// What it costs to ask about a list's entry by somebody of whom nothing is
/// held, the first time after something changed and then again: whether a
/// declaration of theirs is here all the same is looked for among all of the
/// community's, once.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_a_strangers_entry_costs() {
    println!("| Newcomers' replies held | By how many | The first, steps | ms | Another, steps |");
    println!("|---:|---:|---:|---:|---:|");
    for (replies, people) in [
        (1_000, 100),
        (14_000, 1_400),
        (100_000, 10_000),
        (100_000, 50_000),
    ] {
        let f = Filled::new(replies, people);
        let whole = f.db.discussion_bytes(&f.t.w.c).unwrap().newcomers;
        let (full, owner) = (room(5 * whole, 0), key(90).public());
        let asks = |n: usize| {
            let reply: ObjectId = id("listed", n).parse().unwrap();
            let refuses = f.db.discussion_would_refuse(
                &f.t.w.c,
                &nobody(1_000_000 + n),
                at(8),
                &reply,
                &full,
                &owner,
                at(NOW),
            );
            assert!(!refuses.unwrap());
        };
        let all = |of: Cost| of.level_steps + of.steps;
        let first = all(cost(&f.db, || asks(0)));
        let another = all(cost(&f.db, || asks(1)));
        f.changes();
        let began = Instant::now();
        asks(2);
        let ms = began.elapsed().as_secs_f64() * 1000.0;
        println!("| {replies} | {people} | {first} | {ms:.1} | {another} |");
    }
}

/// What newcomers hold is added up once after a database is opened, and not
/// before somebody is asked for room. Not as it's opened, nor for replies
/// that fit: an ordinary node never adds it up. Then not for each reply
/// that finds no room either, by itself or in a line, though all that was
/// done for it is undone.
#[test]
fn what_newcomers_hold_is_added_up_once_and_only_where_somebody_is_asked() {
    let f = Filled::new(300, 30);
    let whole = f.db.discussion_bytes(&f.t.w.c).unwrap().newcomers;
    // With one more Mallory would hold more than anyone, and all she holds
    // is newer than what comes then.
    let mallory = somebody(0);
    let hers: Vec<Said> = (0..10)
        .map(|n| f.reacts(&mallory, n, at(8) + n as i64))
        .collect();
    let older: Vec<Said> = (0..10)
        .map(|n| f.reacts(&mallory, n, at(3) + n as i64))
        .collect();
    f.db.refresh_standing(&f.t.w.c, at(NOW)).unwrap();
    // Closed first, as a node does: what a connection keeps follows its own
    // changes alone.
    let path = f.path();
    let Filled {
        t,
        _dir,
        db,
        who,
        now,
    } = f;
    drop(db);
    let db = Db::open(std::path::Path::new(&path)).unwrap();
    let f = Filled {
        t,
        _dir,
        db,
        who,
        now,
    };
    f.db.refresh_standing(&f.t.w.c, at(NOW)).unwrap();
    let kept = || -> i64 {
        let conn = f.db.conn();
        conn.query_row("SELECT COUNT(*) FROM newcomers_hold", [], |r| r.get(0))
            .unwrap()
    };

    let plenty = room(100 * whole, 1 << 40);
    let fits = cost(&f.db, || {
        for said in &hers {
            assert!(matches!(f.comes(said, plenty), Received::Stored { .. }));
        }
    });
    assert_eq!((fits.summed, kept()), (0, 0), "an ordinary node");

    let full = f.full();
    let refused = |said: &[Said]| {
        cost(&f.db, || {
            for said in said {
                assert_eq!(f.comes(said, full), Received::NoRoom { essential: false });
            }
        })
    };
    assert_eq!(refused(&older[..1]).summed, 1);
    assert_eq!(kept(), 31, "undone with the reply, it would be gone");
    assert_eq!(refused(&older[1..]).summed, 0);
    let asked = cost(&f.db, || f.asks(200, &full));
    assert_eq!((asked.level_runs, asked.summed), (1, 0));

    f.just_opened();
    let lines = cost(&f.db, || {
        for said in &older {
            let came = f.line_comes(LineFor::Itself, std::slice::from_ref(said), &[], full);
            let no_room = Received::NoRoom { essential: false };
            assert!(
                matches!(&came, LineCame::Refused(_, Ok(why)) if *why == no_room),
                "{came:?}"
            );
        }
    });
    assert_eq!((lines.summed, kept()), (1, 31));
}

/// What a start costs a node: opening its database, and then the first time
/// somebody is asked for room, when what newcomers hold is added up. Read
/// from the disk, as when the machine has just started, and with all of it
/// in memory. That pass reads members' replies too. And what's kept takes
/// from then on.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_a_start_costs() {
    println!(
        "| Newcomers' replies held | By how many | Members' beside them | Opened from the disk, \
         ms | from memory | First asked, from the disk, ms | from memory | Kept in memory, KB |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|---:|");
    for (replies, people, members) in [
        (1_000, 100, 0),
        (14_000, 1_400, 0),
        (14_000, 1_400, 50_000),
        (14_000, 1_400, 200_000),
        (100_000, 10_000, 0),
        (100_000, 50_000, 0),
    ] {
        let f = Filled::new(replies, people);
        let c = f.t.w.c.to_string();
        f.members_said(members);
        let path = f.path();
        let start = |cold: bool| -> (f64, f64, i64) {
            if cold {
                let file = std::fs::File::open(&path).unwrap();
                file.sync_all().unwrap();
                rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::DontNeed).unwrap();
            }
            let began = Instant::now();
            let again = Db::open(std::path::Path::new(&path)).unwrap();
            again.set_level_salt(&[3; 32]).unwrap();
            let opened = began.elapsed().as_secs_f64() * 1000.0;
            let conn = again.conn();
            let of = |pragma: &str| -> i64 { conn.query_row(pragma, [], |r| r.get(0)).unwrap() };
            let pages = "PRAGMA memory.page_count";
            let empty = of(pages);
            let began = Instant::now();
            add_up(&conn, &c).unwrap();
            let asked = began.elapsed().as_secs_f64() * 1000.0;
            let kept = (of(pages) - empty) * of("PRAGMA memory.page_size") / 1_000;
            (opened, asked, kept)
        };
        let from_disk = start(true);
        // The third time: what it reads is in memory by then.
        start(false);
        start(false);
        let (opened, asked, kept) = start(false);
        println!(
            "| {replies} | {people} | {members} | {:.0} | {opened:.0} | {:.0} | {asked:.0} | {kept} |",
            from_disk.0, from_disk.1
        );
    }
}
