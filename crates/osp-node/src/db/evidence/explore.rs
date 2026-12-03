//! Exploring the kept evidence's limits (ADR 0046 choice 6): fills a store on
//! disk to a number of acts, then measures what SQLite takes for it
//! (`dbstat`, the file, the WAL), how long a full evaluation pass takes, and
//! how long trims to the budgets take. Ignored: run it by hand on the
//! hardware being sized, for example
//!
//! ```text
//! OSP_EXPLORE_DIR=/data/local/tmp/explore OSP_EXPLORE_LAYOUT=spread \
//!     ./osp_node-… --ignored --exact db::evidence::explore::kept_evidence_limits --nocapture
//! ```
//!
//! Settings, from the environment: `OSP_EXPLORE_ACTS` (100000), `_PEOPLE`
//! (2000), `_CLUSTER` (people resharing each other, 6), `_LAYOUT`
//! (`spread`: a tag per hundred people;
//! `one`: every act under one tag), `_CONTENT` (bytes of a post's text,
//! 280), `_DIR` (a temporary directory).

use std::{
    path::Path,
    time::{Duration, Instant},
};

use osp_proto::{Announce, Note, Payload, SecretKey, SignedObject};
use rusqlite::{Connection, params};

use super::{EvidenceLimits, store_bytes};
use crate::{
    db::{DAY_MS, Db, day_of, now_ms, tags},
    groups,
};

fn env<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

const STORE: [&str; 15] = [
    "tag_acts",
    "sqlite_autoindex_tag_acts_1",
    "tag_acts_by_reshare",
    "tag_acts_by_post",
    "tag_acts_by_resharer",
    "tag_acts_by_author",
    "tag_acts_by_day",
    "tag_act_totals",
    "tag_act_resharers",
    "tag_act_resharers_by_acts",
    "tag_act_counts",
    "tag_act_copies",
    "sqlite_autoindex_tag_act_copies_1",
    "tag_act_copies_by_actor",
    "tag_pairs_marked",
];

/// Bytes on disk of each of the store's tables and indexes, by `dbstat`.
fn dbstat(conn: &Connection) -> Vec<(String, u64)> {
    STORE
        .iter()
        .map(|name| {
            let bytes: i64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(pgsize), 0) FROM dbstat WHERE name = ?1",
                    params![name],
                    |row| row.get(0),
                )
                .unwrap();
            (name.to_string(), bytes as u64)
        })
        .collect()
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn wal(db_path: &Path) -> u64 {
    file_len(&db_path.with_extension("db-wal"))
}

fn checkpoint(conn: &Connection) {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

fn report(label: &str, conn: &Connection, path: &Path) -> (u64, u64, u64) {
    let stats = dbstat(conn);
    let acts: u64 = stats[..11].iter().map(|s| s.1).sum();
    let copies: u64 = stats[11..].iter().map(|s| s.1).sum();
    let (n, c, signed): (i64, i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM tag_acts), (SELECT COUNT(*) FROM tag_act_copies),
                    (SELECT COALESCE(SUM(LENGTH(signed)), 0) FROM tag_act_copies)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    println!("== {label}");
    for (name, bytes) in &stats {
        println!("   {name:36} {}", mib(*bytes));
    }
    println!(
        "   acts {n}: {} ({} B/act); copies {c}: {} for {} signed ({}%)",
        mib(acts),
        if n > 0 { acts / n as u64 } else { 0 },
        mib(copies),
        mib(signed as u64),
        if signed > 0 {
            copies * 100 / signed as u64
        } else {
            0
        },
    );
    println!(
        "   counted {}; file {}; WAL {}",
        mib(store_bytes(conn).unwrap()),
        mib(file_len(path)),
        mib(wal(path)),
    );
    (acts, copies, signed as u64)
}

struct Person {
    key: SecretKey,
    id: String,
}

#[test]
#[ignore = "exploration: run by hand on the hardware being sized"]
fn kept_evidence_limits() {
    let acts_wanted: usize = env("OSP_EXPLORE_ACTS", 100_000);
    let people_n: usize = env("OSP_EXPLORE_PEOPLE", 2_000);
    let layout: String = env("OSP_EXPLORE_LAYOUT", "spread".to_string());
    let content: usize = env("OSP_EXPLORE_CONTENT", 280);
    let size: usize = env("OSP_EXPLORE_CLUSTER", 6);
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::env::var("OSP_EXPLORE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| tmp.path().to_path_buf());
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("explore.db");
    for ext in ["db", "db-wal", "db-shm"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    println!(
        "acts {acts_wanted}, people {people_n}, layout {layout}, post text {content} B, at {}",
        path.display()
    );
    let db = Db::open(&path).unwrap();
    let conn = db.conn();
    let base_file = file_len(&path);

    let people: Vec<Person> = (0..people_n)
        .map(|_| {
            let key = SecretKey::generate();
            let id = key.public().to_string();
            Person { key, id }
        })
        .collect();
    // Clusters resharing each other; a cluster's tag, about a hundred
    // people's.
    let tag_of = |p: usize| match layout.as_str() {
        "one" => "gold".to_string(),
        _ => format!("tag{:03}", p / size * size / 100),
    };
    let today = day_of(now_ms());
    let filler = "x".repeat(content.saturating_sub(12));

    // Fill: slot s gives each person one act, on author s % (size - 1) of
    // their cluster's others, on day 7 * (s / (size - 1)) % 30 back; each act its own reshare and
    // each (author, tag, day) its own post, copied as if evicted.
    let started = Instant::now();
    let mut max_wal = 0;
    let mut posts = std::collections::HashMap::<(usize, i64), (String, String)>::new();
    let mut made = 0;
    let mut signing = Duration::ZERO;
    'fill: for s in 0.. {
        assert!(
            s < 1_000,
            "too many acts for the people: raise OSP_EXPLORE_PEOPLE"
        );
        let tx = conn.unchecked_transaction().unwrap();
        for r in 0..people_n {
            let cluster = r / size * size;
            let a = cluster + (r % size + 1 + s % (size - 1)) % size;
            if a >= people_n {
                continue;
            }
            let tag = tag_of(r);
            // 7 is prime to 30: a pair goes through all 30 days.
            let day = today - (s / (size - 1) * 7 % 30) as i64;
            let ms = day * DAY_MS + 3_600_000;
            let t0 = Instant::now();
            let (post_id, post_json) = posts
                .entry((a, day))
                .or_insert_with(|| {
                    let payload = Payload::Note(Note {
                        actor: people[a].key.public(),
                        content: format!("@-{tag} {filler}"),
                        published: osp_proto::rfc3339_from_ms(ms as u64),
                        attachment: vec![],
                        in_reply_to: None,
                    });
                    let obj = SignedObject::sign(&people[a].key, &payload).unwrap();
                    (obj.id().to_string(), serde_json::to_string(&obj).unwrap())
                })
                .clone();
            let reshare = SignedObject::sign(
                &people[r].key,
                &Payload::Announce(Announce {
                    actor: people[r].key.public(),
                    object: post_id.parse().unwrap(),
                    object_actor: people[a].key.public(),
                    published: osp_proto::rfc3339_from_ms(ms as u64 + 60_000),
                    hosting: false,
                }),
            )
            .unwrap();
            signing += t0.elapsed();
            let reshare_id = reshare.id().to_string();
            // A pair's slots can fall on a day it already has.
            if tx
                .execute(
                    "INSERT OR IGNORE INTO tag_acts (tag, resharer, author, day, reshare, post)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![tag, people[r].id, people[a].id, day, reshare_id, post_id],
                )
                .unwrap()
                == 0
            {
                continue;
            }
            tx.execute(
                "INSERT OR IGNORE INTO tag_act_copies (id, actor, signed, bytes)
                 VALUES (?1, ?2, ?3, LENGTH(CAST(?3 AS BLOB))),
                        (?4, ?5, ?6, LENGTH(CAST(?6 AS BLOB)))",
                params![
                    reshare_id,
                    people[r].id,
                    serde_json::to_string(&reshare).unwrap(),
                    post_id,
                    people[a].id,
                    post_json
                ],
            )
            .unwrap();
            made += 1;
            if made == acts_wanted {
                tx.commit().unwrap();
                break 'fill;
            }
        }
        tx.commit().unwrap();
        max_wal = max_wal.max(wal(&path));
    }
    max_wal = max_wal.max(wal(&path));
    println!(
        "filled {made} acts in {:.1?} ({:.1?} signing); WAL at most {}",
        started.elapsed(),
        signing,
        mib(max_wal)
    );
    checkpoint(&conn);
    let (act_bytes, copy_bytes, signed_bytes) =
        report("full, every act's objects copied", &conn, &path);
    println!(
        "   file grew {} from {}",
        mib(file_len(&path) - base_file),
        mib(base_file)
    );

    // Evaluation: every tag due, a whole pass with no time limit.
    conn.execute(
        "INSERT OR IGNORE INTO tags_due (tag) SELECT DISTINCT tag FROM tag_acts",
        [],
    )
    .unwrap();
    tags::stamp_due(&conn).unwrap();
    let due: i64 = conn
        .query_row("SELECT COUNT(*) FROM tags_due", [], |row| row.get(0))
        .unwrap();
    drop(conn);
    let mut slowest = (Duration::ZERO, String::new(), 0, 0);
    let mut links_time = Duration::ZERO;
    let mut expand_time = Duration::ZERO;
    let mut groups_found = 0;
    loop {
        let t0 = Instant::now();
        let Some((tag, _, links)) = db.take_due_tag().unwrap() else {
            break;
        };
        let t1 = Instant::now();
        let n_links = links.len();
        if std::env::var("OSP_EXPLORE_DEBUG").is_ok() && slowest.1.is_empty() {
            println!("   first link {:?}", links.first());
        }
        let found = groups::find(links);
        let t2 = Instant::now();
        links_time += t1 - t0;
        expand_time += t2 - t1;
        groups_found += found.iter().filter(|c| c.suggested).count();
        if t2 - t0 > slowest.0 {
            slowest = (t2 - t0, tag, n_links, found.len());
        }
    }
    println!(
        "== evaluation of {due} tags: reading links {links_time:.1?}, expanding {expand_time:.1?}; \
         {groups_found} groups suggested; slowest tag {} {:.1?} ({} links, {} candidates)",
        slowest.1, slowest.0, slowest.2, slowest.3
    );
    {
        let conn = db.conn();
        conn.execute(
            "INSERT OR IGNORE INTO tags_due (tag) SELECT DISTINCT tag FROM tag_acts",
            [],
        )
        .unwrap();
        tags::stamp_due(&conn).unwrap();
        checkpoint(&conn);
    }
    let unlimited = EvidenceLimits {
        // Not usize::MAX: the trim reads these as i64.
        per_identity: 1 << 40,
        acts: 1 << 40,
        bytes: 1 << 60,
    };
    let mut runner = groups::Runner::default();
    runner.limits = unlimited;
    let t0 = Instant::now();
    let pass = runner.pass(&db, &mut || false).unwrap();
    println!(
        "   a whole pass (trim, evaluate, save): {:.1?}, {} tags; WAL {}",
        t0.elapsed(),
        pass.tags,
        mib(wal(&path))
    );
    let mut budgeted = groups::Runner::default();
    budgeted.limits = unlimited;
    db.conn()
        .execute(
            "INSERT OR IGNORE INTO tags_due (tag) SELECT DISTINCT tag FROM tag_acts",
            [],
        )
        .unwrap();
    let started = Instant::now();
    let mut passes = 0;
    loop {
        let start = Instant::now();
        let r = budgeted
            .pass(&db, &mut || start.elapsed() >= groups::PASS_BUDGET)
            .unwrap();
        passes += 1;
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM tags_due", [], |row| row.get(0))
            .unwrap();
        if left == 0 && !r.cut_off {
            break;
        }
    }
    println!(
        "   in {}-limited passes: {passes} passes, {:.1?}",
        humantime(groups::PASS_BUDGET),
        started.elapsed()
    );

    // Trims: nothing to drop and a hundred over, as most passes find it;
    // a tenth over the act budget, a tenth over the bytes, and one flooder
    // far past the cap. Each in one transaction, as the pass does.
    // Meanwhile another thread reads the database as the app would, and
    // the longest it waited is what a trim holds everyone else up.
    let trim = |label: &str, limits: EvidenceLimits| {
        checkpoint(&db.conn());
        let done = std::sync::atomic::AtomicBool::new(false);
        let (trimmed, took, waited) = std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                let mut longest = Duration::ZERO;
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let t0 = Instant::now();
                    let _: i64 = db
                        .conn()
                        .query_row("SELECT COUNT(*) FROM tags_due", [], |row| row.get(0))
                        .unwrap();
                    longest = longest.max(t0.elapsed());
                    std::thread::sleep(Duration::from_millis(1));
                }
                longest
            });
            let t0 = Instant::now();
            let trimmed = db.trim_evidence(&limits).unwrap();
            let took = t0.elapsed();
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            (trimmed, took, reader.join().unwrap())
        });
        println!(
            "== trim {label}: {took:.1?}, {trimmed:?}; a reader waited at most {waited:.1?}; WAL {}",
            mib(wal(&path))
        );
    };
    trim("with nothing to drop", unlimited);
    trim(
        "a hundred acts over",
        EvidenceLimits {
            acts: made - 100,
            ..unlimited
        },
    );
    let made = made - 100;
    trim(
        "to 90% of the acts",
        EvidenceLimits {
            acts: made * 9 / 10,
            ..unlimited
        },
    );
    let counted = store_bytes(&db.conn()).unwrap();
    trim(
        "to 90% of the counted bytes",
        EvidenceLimits {
            bytes: counted * 9 / 10,
            ..unlimited
        },
    );
    {
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let flooder = SecretKey::generate().public().to_string();
        for i in 0..5_000i64 {
            tx.execute(
                "INSERT INTO tag_acts (tag, resharer, author, day, reshare, post)
                 VALUES ('gold', ?1, ?2, ?3, ?4, ?5)",
                params![
                    flooder,
                    people[(i / 29) as usize % people_n].id,
                    today - i % 29,
                    format!("r{i:060}"),
                    format!("p{i:060}")
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    trim(
        "a flooder of 5,000 to the cap of 1,000",
        EvidenceLimits {
            per_identity: 1_000,
            ..unlimited
        },
    );
    checkpoint(&db.conn());
    report("after the trims", &db.conn(), &path);
    println!(
        "   freelist {} pages",
        db.conn()
            .query_row("PRAGMA freelist_count", [], |row| row.get::<_, i64>(0))
            .unwrap()
    );
    println!(
        "calibration: {} B per act's record, copies at {}% of their signed JSON",
        act_bytes / made as u64,
        copy_bytes * 100 / signed_bytes.max(1)
    );
}

fn humantime(d: Duration) -> String {
    format!("{:.0?}", d)
}
