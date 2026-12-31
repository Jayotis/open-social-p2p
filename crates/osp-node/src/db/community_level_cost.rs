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
//! or in a line, adds nothing up and costs the same whatever is held. The
//! tables in `docs/testing/p12-threads.md` are printed on request.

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
    community_level::before::COMPARED,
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
/// and each reply of theirs has one of the others' under it.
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
    let lowest = answer.0.id();
    line.push(answer);
    evidence.push(hers);
    let declared = |s: &SignedObject| serde_json::to_string(s).unwrap().len() as u64;
    let bytes = line.iter().map(size).sum::<u64>() + evidence.iter().map(declared).sum::<u64>();
    // Newcomers hold twice their tenth, which a member's talk may have.
    let full = room(f.full().half / 2, 0);
    let mut came = None;
    COMPARED.with(|compared| compared.set(false));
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
    /// In how many threads the replies are, on a node that keeps as many
    /// entries for replies that went as it may (ADR 0049, 6.0h). 0: all are
    /// in one thread, and none went yet.
    threads: usize,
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

/// `come` replies come one after the other to a node that is full of
/// newcomers' talk ([`Filled`]), each by somebody of whom nothing is held
/// but the declaration, and each is stored: one of those who hold more
/// gives for it. The case the formal round's first world met (2026-12-31):
/// a flood on a node whose room is gone. Or, with `fits`, all of them come
/// into room that's free, and nobody gives.
fn displaced(holds: Holds, come: usize, fits: bool) -> Displaced {
    let f = Filled::with(holds.replies, holds.people, holds.answered);
    let c = f.t.w.c;
    COMPARED.with(|compared| compared.set(false));
    let new: Vec<SecretKey> = (0..come)
        .map(|n| SecretKey::from_bytes(&blake3::hash(&(n as u64).to_le_bytes()).into()))
        .collect();
    let said: Vec<Said> = {
        let conn = f.db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let mut said = Vec::new();
        for (n, by) in new.iter().enumerate() {
            let declared = declare(by, &f.t, at(1));
            let signed = serde_json::to_string(&declared).unwrap();
            tx.execute(
                "INSERT INTO community_records
                 (id, seq, community, kind, scope, actor, published_ms, received_ms, signed,
                  bytes, evidence)
                 VALUES (?1, ?2, ?3, 'participation', 'membership', ?4, ?5, ?5, ?6, ?7, 1)",
                params![
                    declared.id().to_string(),
                    20_000_000 + n as i64,
                    c.to_string(),
                    by.public().to_string(),
                    at(1),
                    signed,
                    signed.len() as i64
                ],
            )
            .unwrap();
            said.push(say(by, &f.t, None, &declared, None, "🌱", at(8) + n as i64));
        }
        tx.commit().unwrap();
        said
    };
    f.db.refresh_standing(&c, at(NOW)).unwrap();
    // They hold twice their tenth, in room nobody else wanted, and that's
    // all there is.
    let whole = f.db.discussion_bytes(&c).unwrap().newcomers;
    let full = room(5 * whole, 0);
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
            assert!(note_let_go(&tx, &c.to_string(), &went, full.half, at(NOW)).unwrap());
        }
        tx.commit().unwrap();
    }
    let held = || -> i64 {
        f.db.conn()
            .query_row("SELECT COUNT(*) FROM community_replies", [], |r| r.get(0))
            .unwrap()
    };
    let store = |said: &[Said]| {
        for (obj, text) in said {
            // What's free is what the others left, their entries counted,
            // as a pull reads it.
            let now = f.db.discussion_bytes(&c).unwrap();
            let used = now.newcomers_hold() + now.gone_newcomers * GONE_BYTES;
            let admission = Admission {
                discussion: Some(DiscussionRoom {
                    free: match fits {
                        true => 1 << 40,
                        false => whole.saturating_sub(used),
                    },
                    ..full
                }),
                ..Admission::default()
            };
            let came = Came::Text(text.clone());
            let got = f.db.receive_admitted_with(
                obj,
                Some(&came),
                Some(key_of_peer()),
                at(NOW),
                |o| o.verify(),
                Some(&admission),
            );
            let got = got.unwrap().received;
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
    assert!(went > 0 || fits);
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
/// and where fifty of those who hold the most have nothing that may go.
/// Nothing is added up over everyone's replies for it: that was 87 of 100
/// steps and more, and grew with all of them. And what's kept instead costs
/// a reply that finds room next to nothing, the same at every size.
///
/// What does grow isn't held here: once a node keeps as many entries for
/// replies that went as it may, which thread's go is looked for among all of
/// them (`what_it_costs_once_the_entries_are_full`).
#[test]
fn a_reply_that_others_go_for_costs_the_same_whatever_is_held() {
    let (mut full, mut fits) = (Vec::new(), Vec::new());
    for (replies, people, answered) in [
        (300, 30, 0),
        (3_000, 30, 0),
        (3_000, 300, 0),
        (3_000, 1_000, 0),
        (3_000, 300, 50),
    ] {
        let holds = Holds {
            replies,
            people,
            answered,
            threads: 0,
        };
        let of = displaced(holds, 40, false);
        assert_eq!(of.whole, 0, "nothing is added up");
        assert!(of.went >= 1.0);
        full.push(of.steps);
        fits.push(displaced(holds, 40, true).steps);
    }
    eprintln!("steps on a full node {full:?}, and where there's room {fits:?}");
    for steps in [full, fits] {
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
         Went for each that came | Steps | of them over everyone's | ms | \
         Steps where it fits | ms |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    let sizes = [
        (1_000, 100, 0),
        (3_500, 350, 0),
        (14_000, 1_400, 0),
        (50_000, 5_000, 0),
        (100_000, 10_000, 0),
        (14_000, 100, 0),
        (14_000, 5_000, 0),
        (100_000, 100, 0),
        (100_000, 50_000, 0),
        (14_000, 1_400, 100),
        (14_000, 1_400, 400),
        (100_000, 10_000, 3_000),
    ];
    for (replies, people, answered) in sizes {
        let holds = Holds {
            replies,
            people,
            answered,
            threads: 0,
        };
        // At the largest a few tell, where each takes a quarter of a second.
        let come = if replies > 20_000 { 60 } else { 200 };
        let d = displaced(holds, come, false);
        let fits = displaced(holds, come, true);
        assert_eq!(fits.went, 0.0);
        println!(
            "| {replies} | {people} | {answered} | {:.2} | {} | {} | {:.2} | {} | {:.2} |",
            d.went, d.steps, d.whole, d.ms, fits.steps, fits.ms
        );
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
            answered: 0,
            threads,
        };
        let d = displaced(holds, 80, false);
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

/// What opening a database costs, and setting the node's secret, as a node
/// does as it starts: what newcomers hold is added up there, once. And what
/// that takes in memory for as long as it's open.
#[test]
#[ignore = "a measurement: prints a table"]
fn what_opening_a_database_costs() {
    println!(
        "| Newcomers' replies held | By how many | Opened, ms | Its secret set, ms | \
         In memory, KB |"
    );
    println!("|---:|---:|---:|---:|---:|");
    for (replies, people) in [
        (1_000, 100),
        (14_000, 1_400),
        (100_000, 10_000),
        (100_000, 50_000),
    ] {
        let f = Filled::new(replies, people);
        let path: String =
            f.db.conn()
                .query_row(
                    "SELECT file FROM pragma_database_list WHERE seq = 0",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
        // The third time: what it reads is in memory by then, both ways.
        let (mut opened, mut set, mut takes) = (0.0, 0.0, 0);
        for _ in 0..3 {
            let began = Instant::now();
            let again = Db::open(std::path::Path::new(&path)).unwrap();
            opened = began.elapsed().as_secs_f64() * 1000.0;
            let began = Instant::now();
            again.set_level_salt(&[3; 32]).unwrap();
            set = began.elapsed().as_secs_f64() * 1000.0;
            let of = |pragma: &str| -> i64 {
                let conn = again.conn();
                conn.query_row(pragma, [], |r| r.get(0)).unwrap_or(0)
            };
            takes = of("PRAGMA memory.page_count") * of("PRAGMA memory.page_size") / 1_000;
        }
        println!("| {replies} | {people} | {opened:.0} | {set:.1} | {takes} |");
    }
}
