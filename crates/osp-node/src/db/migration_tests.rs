//! The migrations, held to what the consolidation's squash of them must
//! keep (the maintainer, 2026-12-10): a new database's schema is the one
//! recorded in `schema.txt`, tables, columns, constraints, foreign keys,
//! indexes, triggers and views alike; a database a newer build updated is
//! refused before anything is written to it; reopening an updated database
//! changes nothing; a migration that fails leaves the database as the one
//! before left it; and a copy made while the node runs restores whole.
//!
//! When the schema changes on purpose, write the record again with
//! `OSP_WRITE_SCHEMA=1 cargo test -p osp-node --lib migration_tests` and
//! commit it: the change then shows in review.

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use rusqlite::Connection;

use super::*;

/// The record of a new database's schema, under the crate's directory.
const RECORD: &str = "src/db/schema.txt";

/// The schema, described so that databases with the same tables, columns,
/// constraints, foreign keys, indexes, triggers and views describe it the
/// same: each object's SQL as SQLite keeps it (an added column becomes
/// part of its table's), whitespace squeezed, and the indexes SQLite makes
/// for primary keys and `UNIQUE`, which have no SQL of their own.
fn describe(conn: &Connection) -> String {
    let mut out = String::new();
    let objects: Vec<(String, String, String, Option<String>)> = conn
        .prepare(
            "SELECT type, name, tbl_name, sql FROM sqlite_master
             WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for (kind, name, table, sql) in &objects {
        let sql = sql.as_deref().map(squeeze).unwrap_or_default();
        let _ = writeln!(out, "{kind} {name} on {table}: {sql}");
        if kind != "table" {
            continue;
        }
        let indexes: Vec<(String, i64, String, i64)> = conn
            .prepare(
                "SELECT name, \"unique\", origin, partial FROM pragma_index_list(?1)
                 WHERE origin != 'c' ORDER BY name",
            )
            .unwrap()
            .query_map([name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for (index, unique, origin, partial) in indexes {
            let columns: Vec<String> = conn
                .prepare(
                    "SELECT name, \"desc\", coll FROM pragma_index_xinfo(?1)
                     WHERE key ORDER BY seqno",
                )
                .unwrap()
                .query_map([&index], |r| {
                    Ok(format!(
                        "{} {} {}",
                        r.get::<_, Option<String>>(0)?
                            .unwrap_or_else(|| "(expr)".into()),
                        if r.get::<_, i64>(1)? == 1 {
                            "desc"
                        } else {
                            "asc"
                        },
                        r.get::<_, String>(2)?
                    ))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let _ = writeln!(
                out,
                "  index {index} unique={unique} origin={origin} partial={partial}: {}",
                columns.join(", ")
            );
        }
    }
    out
}

fn squeeze(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn version(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

/// Every table's rows, each as text, in order: what a database holds.
fn contents(conn: &Connection) -> BTreeMap<String, Vec<String>> {
    contents_but(conn, &[])
}

/// The same, without the columns `left_out`, each a table and a column of
/// it.
fn contents_but(conn: &Connection, left_out: &[(&str, &str)]) -> BTreeMap<String, Vec<String>> {
    let tables: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    tables
        .into_iter()
        .map(|t| {
            let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
            let kept: Vec<usize> = stmt
                .column_names()
                .enumerate()
                .filter(|(_, column)| !left_out.contains(&(t.as_str(), *column)))
                .map(|(i, _)| i)
                .collect();
            let mut rows: Vec<String> = stmt
                .query_map([], |r| {
                    Ok(kept
                        .iter()
                        .map(|i| format!("{:?}", r.get_ref(*i).unwrap()))
                        .collect::<Vec<_>>()
                        .join("|"))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows.sort();
            (t, rows)
        })
        .collect()
}

fn open_raw(path: &Path) -> Connection {
    Connection::open(path).unwrap()
}

/// The lines in one description and not the other, at most 20 of each.
fn differences(recorded: &str, now: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (recorded.lines().collect(), now.lines().collect());
    let gone: Vec<&&str> = a.iter().filter(|l| !b.contains(l)).take(20).collect();
    let new: Vec<&&str> = b.iter().filter(|l| !a.contains(l)).take(20).collect();
    format!("recorded, not now: {gone:#?}\nnow, not recorded: {new:#?}")
}

#[test]
fn a_new_database_has_the_recorded_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.db");
    drop(Db::open(&path).unwrap());
    let now = describe(&open_raw(&path));
    let record = Path::new(env!("CARGO_MANIFEST_DIR")).join(RECORD);
    if std::env::var_os("OSP_WRITE_SCHEMA").is_some() {
        std::fs::write(&record, &now).unwrap();
        return;
    }
    let recorded = std::fs::read_to_string(&record).unwrap_or_default();
    assert!(
        recorded == now,
        "the schema isn't the one recorded in {RECORD}. If the change is meant, write it again \
         with OSP_WRITE_SCHEMA=1 and commit it.\n{}",
        differences(&recorded, &now)
    );
}

/// The migrations alone leave the whole schema, before anything else
/// `Db::open` does: the tag index is there, and SQLite, which checks every
/// trigger and view of the database before it renames or drops a column,
/// does both. Before the tag index was made by a migration it refused:
/// two triggers named a table that wasn't there yet.
#[test]
fn the_migrations_alone_leave_a_whole_schema() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    migrate(&conn).unwrap();
    assert_eq!(version(&conn), MIGRATIONS.len() as i64);
    let tag_index: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'post_tags')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(tag_index, "the migrations made no tag index");
    conn.execute_batch(
        "ALTER TABLE followers ADD COLUMN probe INTEGER;
         ALTER TABLE followers RENAME COLUMN probe TO probed;
         ALTER TABLE followers DROP COLUMN probed;",
    )
    .expect("a trigger or a view names something the migrations didn't make");
}

#[test]
fn a_database_a_newer_build_updated_is_refused_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.db");
    drop(Db::open(&path).unwrap());
    let newer = MIGRATIONS.len() as i64 + 1;
    {
        let conn = open_raw(&path);
        conn.pragma_update(None, "user_version", newer).unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let err = Db::open(&path)
        .err()
        .expect("a newer build's database opened");
    assert!(format!("{err:#}").contains("a newer build"), "{err:#}");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "refusing the database changed it"
    );
    assert_eq!(version(&open_raw(&path)), newer);
}

#[test]
fn reopening_an_updated_database_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.db");
    let db = Db::open(&path).unwrap();
    db.put_blob(&BlobHash::from_bytes([7; 32]), BlobClass::Own, 10)
        .unwrap();
    drop(db);
    let before = {
        let conn = open_raw(&path);
        (describe(&conn), version(&conn), contents(&conn))
    };
    assert_eq!(before.1, MIGRATIONS.len() as i64);
    drop(Db::open(&path).unwrap());
    let conn = open_raw(&path);
    assert_eq!(describe(&conn), before.0, "the schema changed");
    assert_eq!(version(&conn), before.1);
    assert_eq!(contents(&conn), before.2, "what it holds changed");
}

#[test]
fn a_migration_that_fails_leaves_the_database_as_the_one_before_left_it() {
    let conn = Connection::open_in_memory().unwrap();
    let exists = |c: &Connection, t: &str| {
        c.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = ?1",
            [t],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
            == 1
    };
    // Its SQL fails part of the way through.
    let failing = [
        "CREATE TABLE a (x)",
        "CREATE TABLE b (x); CREATE TABLE a (y)",
    ];
    assert!(run_migrations(&conn, &failing, |_, _| Ok(())).is_err());
    assert_eq!(version(&conn), 1);
    assert!(exists(&conn, "a"));
    assert!(
        !exists(&conn, "b"),
        "the failed migration's first statement stayed"
    );
    // Its SQL runs and what follows it fails, as a backfill could.
    let backfill_fails = ["CREATE TABLE a (x)", "CREATE TABLE c (x)"];
    let after = |_: &rusqlite::Transaction<'_>, v: i64| {
        ensure!(v != 2, "the backfill failed");
        Ok(())
    };
    assert!(run_migrations(&conn, &backfill_fails, after).is_err());
    assert_eq!(version(&conn), 1);
    assert!(!exists(&conn, "c"), "the failed migration's SQL stayed");
    // Mended, it goes on from where it stopped.
    let mended = ["CREATE TABLE a (x)", "CREATE TABLE b (x)"];
    run_migrations(&conn, &mended, |_, _| Ok(())).unwrap();
    assert_eq!(version(&conn), 2);
    assert!(exists(&conn, "b"));
}

#[test]
fn a_copy_made_while_the_node_runs_restores_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.db");
    let copy = dir.path().join("copy.db");
    let (kept, later) = (BlobHash::from_bytes([1; 32]), BlobHash::from_bytes([2; 32]));
    let db = Db::open(&path).unwrap();
    db.put_blob(&kept, BlobClass::Own, 10).unwrap();
    db.conn()
        .execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
        .unwrap();
    let at_copy = contents(&open_raw(&copy));
    db.put_blob(&later, BlobClass::Own, 20).unwrap();
    drop(db);
    // The copy in the database's place, without the old one's log.
    for end in ["", "-wal", "-shm"] {
        let mut p = path.clone().into_os_string();
        p.push(end);
        std::fs::remove_file(p).ok();
    }
    std::fs::copy(&copy, &path).unwrap();
    let db = Db::open(&path).unwrap();
    assert_eq!(db.blob(&kept).unwrap(), Some((BlobClass::Own, 10)));
    assert_eq!(db.blob(&later).unwrap(), None);
    drop(db);
    let fresh = dir.path().join("fresh.db");
    drop(Db::open(&fresh).unwrap());
    let restored = open_raw(&path);
    assert_eq!(describe(&restored), describe(&open_raw(&fresh)));
    assert_eq!(contents(&restored), at_copy);
}

/// Two nodes' databases as the code wrote them before stage 4's cleanup
/// began (`testdata/pre-consolidation/README.md`): the author's node and a
/// subscriber's.
const BEFORE_CLEANUP: [&str; 2] = ["alice", "kim"];

/// What each of those nodes told of itself before it stopped.
const FACTS_BEFORE_CLEANUP: &str = include_str!("../../testdata/pre-consolidation/facts.json");

/// Tables a migration of the cleanup dropped. What a database from before
/// held in them isn't looked for after; everything else is.
const DROPPED_BY_CLEANUP: &[&str] = &[
    "community_checks",
    "community_check_times",
    "community_releases",
    "community_deferrals",
    "community_assist_asks",
    "community_hosting_out",
    "community_announcers",
    "community_who_hosts",
    "community_named",
];

/// Columns a migration of the cleanup dropped, each with its table: what
/// a database from before held in them isn't looked for after either.
const COLUMNS_DROPPED_BY_CLEANUP: &[(&str, &str)] = &[("community_peers", "unreached_ms")];

/// Columns a migration added since those databases were made, each with
/// its table. A row from before holds nothing in them, so they're left out
/// of what's compared and looked at on their own: each starts empty.
const COLUMNS_ADDED_SINCE: &[(&str, &str)] = &[
    ("community_subscriptions", "room_needed"),
    ("community_subscriptions", "room_resumed_ms"),
    ("community_peers", "recheck_ms"),
    ("community_peers", "rechecks"),
    ("community_subscriptions", "paused_ms"),
    ("community_subscriptions", "resumed_ms"),
    ("community_peers", "joined_ms"),
    ("community_pending", "actor"),
    ("community_cursors", "reopened_ms"),
    // Not asked whether their profile goes with what they reply there.
    ("community_subscriptions", "show_profile"),
    // Never paused for room since this is kept, and nobody's answer noted.
    ("community_subscriptions", "news_from_ms"),
    ("activity", "latest"),
];

/// Columns a migration added since with a value that every row from
/// before starts with, each with its table and that value. They're left
/// out of what's compared too, and looked at on their own: each row holds
/// the value.
const COLUMNS_ADDED_SINCE_WITH_A_VALUE: &[(&str, &str, i64)] = &[
    ("community_walk", "handed_over", 0),
    ("community_records", "evidence", 0),
    ("community_records", "with_target", 0),
    ("community_cursors", "tried_seq", 0),
    ("community_cursors", "short_bytes", 0),
    ("community_cursors", "reopened_after", 0),
    ("community_cursors", "reopened_tried", 0),
    ("community_cursors", "reopened_until", 0),
    ("community_cursors", "reopened_short", 0),
    // No reply from before says that its author's profile may go with it.
    ("community_replies", "profile", 0),
    // Told of replies to them everywhere, until they turn it off.
    ("community_subscriptions", "tell_replies", 1),
];

/// Columns a migration added since that every row from before holds
/// another table's value in, each with its table and a statement counting
/// the rows that don't. They're left out of what's compared too, and
/// looked at on their own: no row differs.
const COLUMNS_ADDED_SINCE_FROM_ELSEWHERE: &[(&str, &str, &str)] = &[
    // A file's row carries its record's date (ADR 0052).
    (
        "community_media",
        "published_ms",
        "SELECT COUNT(*) FROM community_media m
         LEFT JOIN community_records r ON r.id = m.record
         WHERE r.published_ms IS NOT m.published_ms",
    ),
];

/// How many migrations those databases had run: main's when the cleanup
/// began. Every migration since runs on them here.
const MIGRATIONS_BEFORE_CLEANUP: usize = 88;

/// What those 88 migrations are, as one digest of their SQL (BLAKE3, hex,
/// each migration followed by a zero byte).
const MIGRATIONS_BEFORE_CLEANUP_DIGEST: &str =
    "e66067e1cb9281ac8543300e904e7ee86e7b00943e88892cb49962c6ca714754";

/// The migrations from before the cleanup are as they were (the
/// maintainer, 2026-12-18). Every database in use has run them, so one
/// changed here would run nowhere but on a new database, which would then
/// differ from all the others.
#[test]
fn the_migrations_from_before_the_cleanup_are_as_they_were() {
    let mut hasher = blake3::Hasher::new();
    for sql in &MIGRATIONS[..MIGRATIONS_BEFORE_CLEANUP] {
        hasher.update(sql.as_bytes());
        hasher.update(&[0]);
    }
    assert_eq!(
        hasher.finalize().to_hex().as_str(),
        MIGRATIONS_BEFORE_CLEANUP_DIGEST,
        "one of the first {MIGRATIONS_BEFORE_CLEANUP} migrations changed"
    );
}

/// The migrations since then are each in the place its change merged in
/// (the maintainer, 2026-12-18; `MIGRATIONS`): the cleanup's four, then
/// the room a paused subscription needed, then the tag index. A database
/// that ran main between two of those merges finds the rest after its
/// count only if none was put in before it, and a new database, which
/// runs them all, can't show a wrong order. So each is looked for in its
/// place by what it does.
#[test]
fn the_migrations_since_the_cleanup_began_are_in_their_merge_order() {
    let places: [(usize, &str); 6] = [
        (89, "DROP TABLE IF EXISTS community_checks"),
        (90, "ALTER TABLE community_peers DROP COLUMN unreached_ms"),
        (91, "DROP TABLE IF EXISTS community_assist_asks"),
        (92, "DROP TABLE IF EXISTS community_hosting_out"),
        (
            93,
            "ALTER TABLE community_subscriptions ADD COLUMN room_needed",
        ),
        (94, tags::TAG_INDEX_STEP),
    ];
    assert_eq!(places[0].0, MIGRATIONS_BEFORE_CLEANUP + 1);
    for (number, does) in places {
        let sql = MIGRATIONS
            .get(number - 1)
            .unwrap_or_else(|| panic!("there's no migration {number}"));
        assert!(
            sql.contains(does),
            "migration {number} isn't the one with {does:?}: {sql}"
        );
    }
}

/// A database from before the cleanup opens in this build with all it
/// held (the cleanup's safeguard: Doc 43, "Consolidation decisions"): the
/// subscription, the file held for the community and, at its author's
/// node, as her own, the records and the vouchers among them, each
/// identity's standing, and the work a voucher rests on. Every table the
/// cleanup didn't drop holds the rows it held.
#[test]
fn a_database_from_before_the_cleanup_opens_with_all_it_held() {
    let facts: serde_json::Value = serde_json::from_str(FACTS_BEFORE_CLEANUP).unwrap();
    let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
    let community: osp_proto::CommunityId = text(&facts["community"]).parse().unwrap();
    let file: osp_proto::BlobHash = text(&facts["file"]).parse().unwrap();
    let kim: iroh::PublicKey = text(&facts["kim"]["identity"]).parse().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/pre-consolidation");
    for who in BEFORE_CLEANUP {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osp.db");
        std::fs::copy(fixtures.join(format!("{who}.db")), &path).unwrap();
        let before = {
            let conn = open_raw(&path);
            assert_eq!(
                version(&conn),
                MIGRATIONS_BEFORE_CLEANUP as i64,
                "{who}: the migrations it had run"
            );
            contents_but(&conn, COLUMNS_DROPPED_BY_CLEANUP)
        };
        let mine = &facts[who];

        let db = Db::open(&path).unwrap();
        // The subscription.
        let subs = db.subscriptions().unwrap();
        assert_eq!(subs.len(), 1, "{who}: one subscription");
        assert_eq!(
            (subs[0].community, subs[0].state),
            (community, osp_proto::rpc::SubscriptionState::Active),
            "{who}"
        );
        // The file: held for the community, and at its author's node as her
        // own post's too.
        assert_eq!(
            db.community_holds_of(&file).unwrap(),
            vec![community],
            "{who}: the file is held for the community"
        );
        let own: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM holds WHERE hash = ?1 AND kind = 'own'",
                rusqlite::params![file.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            own,
            i64::from(who == "alice"),
            "{who}: the author's own hold on her post's file, and nobody else's"
        );
        // The records, and the vouchers among them, each still verifying.
        let live = db.community_live(&community).unwrap();
        assert_eq!(
            live.len() as u64,
            mine["live_records"].as_u64().unwrap(),
            "{who}: its live records"
        );
        let vouched: Vec<String> = live
            .iter()
            .filter_map(|id| {
                let obj = db.community_record(id).unwrap()?;
                let Ok(osp_proto::Payload::Community(record)) = obj.verify() else {
                    panic!("{who}: record {id} no longer verifies");
                };
                match record.body {
                    osp_proto::CommunityBody::MembershipVoucher(v) => Some(v.subject.to_string()),
                    _ => None,
                }
            })
            .collect();
        let vouched_before: Vec<String> = mine["voucher_subjects"]
            .as_array()
            .unwrap()
            .iter()
            .map(text)
            .collect();
        assert_eq!(vouched, vouched_before, "{who}: the vouchers it holds");
        // Each identity's standing, as the node last derived it.
        let standing_before: BTreeMap<String, String> =
            serde_json::from_value(mine["standing_rows"].clone()).unwrap();
        assert_eq!(
            db.standing_snapshot(&community).unwrap(),
            standing_before,
            "{who}: standing"
        );
        // The work Alice's node credited Kim with, which her voucher rests on.
        if who == "alice" {
            let work_before: Vec<(i64, i64)> =
                serde_json::from_value(facts["work_rows"].clone()).unwrap();
            assert_eq!(work_before.len(), 3);
            assert_eq!(db.work_rows(&community, &kim).unwrap(), work_before);
        }
        drop(db);

        // And everything else: each table still there holds the rows it held.
        the_rest_is_as_it_was(who, &path, &before);
    }
}

/// The database at `path`, opened by this build since `before` was read
/// from it, the columns the cleanup dropped left out: at this build's
/// version, without the tables and the columns the cleanup dropped, every
/// other table holding the rows it held, with a new database's schema, and
/// sound.
fn the_rest_is_as_it_was(who: &str, path: &Path, before: &BTreeMap<String, Vec<String>>) {
    let conn = open_raw(path);
    assert_eq!(version(&conn), MIGRATIONS.len() as i64, "{who}");
    let added: Vec<(&str, &str)> = COLUMNS_ADDED_SINCE
        .iter()
        .copied()
        .chain(
            COLUMNS_ADDED_SINCE_WITH_A_VALUE
                .iter()
                .map(|(table, column, _)| (*table, *column)),
        )
        .chain(
            COLUMNS_ADDED_SINCE_FROM_ELSEWHERE
                .iter()
                .map(|(table, column, _)| (*table, *column)),
        )
        .collect();
    let after = contents_but(&conn, &added);
    for (table, column, differing) in COLUMNS_ADDED_SINCE_FROM_ELSEWHERE {
        let differ: i64 = conn.query_row(differing, [], |r| r.get(0)).unwrap();
        assert_eq!(differ, 0, "{who}: {table}.{column} was to be its record's");
    }
    for (table, column) in COLUMNS_ADDED_SINCE {
        let filled: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM \"{table}\" WHERE \"{column}\" IS NOT NULL"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(filled, 0, "{who}: {table}.{column} was to start empty");
    }
    for (table, column, starts) in COLUMNS_ADDED_SINCE_WITH_A_VALUE {
        let other: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM \"{table}\" WHERE \"{column}\" IS NOT ?1"),
                [starts],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(other, 0, "{who}: {table}.{column} was to start as {starts}");
    }
    for (table, rows) in before {
        if DROPPED_BY_CLEANUP.contains(&table.as_str()) {
            assert!(!after.contains_key(table), "{who}: {table} was to go");
            continue;
        }
        assert_eq!(
            after.get(table),
            Some(rows),
            "{who}: what {table} held changed"
        );
    }
    for (table, column) in COLUMNS_DROPPED_BY_CLEANUP {
        let there: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
                [table, column],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(there, 0, "{who}: {table}.{column} was to go");
    }
    // Its schema is a new database's: the migrations leave the same
    // tables, columns, indexes and triggers from wherever they began.
    let dir = tempfile::tempdir().unwrap();
    let fresh = dir.path().join("fresh.db");
    drop(Db::open(&fresh).unwrap());
    let (new, updated) = (describe(&open_raw(&fresh)), describe(&conn));
    assert!(
        new == updated,
        "{who}: the updated database's schema isn't a new one's (recorded: the new one's; \
         now: the updated one's).\n{}",
        differences(&new, &updated)
    );
    let sound: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sound, "ok", "{who}");
    let broken = conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count();
    assert_eq!(broken, 0, "{who}: rows that point at rows that are gone");
}

/// The two databases from before the cleanup hold nothing in the tables it
/// drops: their nodes ran as nodes do, without counting copies. A node that
/// had counted them (in the simulator only) held rows there, and any node
/// that failed to reach a peer had noted when. Kim's database with such
/// rows and such a time put in opens too: the tables go with their rows,
/// the column with its times, and nothing else changes.
#[test]
fn what_copy_counting_left_in_a_database_goes_with_its_tables() {
    let facts: serde_json::Value = serde_json::from_str(FACTS_BEFORE_CLEANUP).unwrap();
    let (community, file) = (
        facts["community"].as_str().unwrap(),
        facts["file"].as_str().unwrap(),
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osp.db");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/pre-consolidation");
    std::fs::copy(fixtures.join("kim.db"), &path).unwrap();
    let before = {
        let conn = open_raw(&path);
        conn.execute(
            "INSERT INTO community_checks (day, blob, count) VALUES (20000, ?1, 3)",
            [file],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO community_check_times (at_ms, blob) VALUES (1765000000000, ?1)",
            [file],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO community_releases (community, blob, due_ms, kept_until_ms)
             VALUES (?1, ?2, 1765000000000, NULL)",
            [community, file],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO community_deferrals (community, blob, since_ms, eligible_ms)
             VALUES (?1, ?2, 1000, NULL)",
            [community, file],
        )
        .unwrap();
        let noted = conn
            .execute(
                "UPDATE community_peers SET unreached_ms = 1765000000000",
                [],
            )
            .unwrap();
        assert!(noted > 0, "a peer to note as out of reach");
        let held = contents_but(&conn, COLUMNS_DROPPED_BY_CLEANUP);
        for table in [
            "community_checks",
            "community_check_times",
            "community_releases",
            "community_deferrals",
        ] {
            assert_eq!(held[table].len(), 1, "{table} holds a row before");
        }
        held
    };
    drop(Db::open(&path).unwrap());
    the_rest_is_as_it_was("kim, having counted", &path, &before);
}

/// The author's help (removed 2026-12-17) ran in the simulator only, so
/// neither database from before holds its counts of the `who_hosts` a node
/// asked before an author's node. Kim's database with one put in opens
/// too: the table goes with its row, and nothing else changes.
#[test]
fn what_the_authors_help_left_in_a_database_goes_with_its_table() {
    let facts: serde_json::Value = serde_json::from_str(FACTS_BEFORE_CLEANUP).unwrap();
    let (community, file) = (
        facts["community"].as_str().unwrap(),
        facts["file"].as_str().unwrap(),
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osp.db");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/pre-consolidation");
    std::fs::copy(fixtures.join("kim.db"), &path).unwrap();
    let before = {
        let conn = open_raw(&path);
        conn.execute(
            "INSERT INTO community_assist_asks (community, blob, asks, first_ms, last_ms)
             VALUES (?1, ?2, 1, 1765000000000, 1765000000000)",
            [community, file],
        )
        .unwrap();
        let held = contents_but(&conn, COLUMNS_DROPPED_BY_CLEANUP);
        assert_eq!(
            held["community_assist_asks"].len(),
            1,
            "community_assist_asks holds a row before"
        );
        held
    };
    drop(Db::open(&path).unwrap());
    the_rest_is_as_it_was("kim, having asked before the author", &path, &before);
}

/// Hosting notifications (removed 2026-12-17) ran on every node, but
/// Kim's database from before holds none of them, and Alice's only one
/// announcer. Kim's database with a row put in each of their tables opens
/// too: a notification waiting to go, a copy announced to her node, an
/// author's node to ask `who_hosts` and a host it named. The tables go
/// with their rows, and nothing else changes.
#[test]
fn what_hosting_notifications_left_in_a_database_goes_with_their_tables() {
    let facts: serde_json::Value = serde_json::from_str(FACTS_BEFORE_CLEANUP).unwrap();
    let (community, file) = (
        facts["community"].as_str().unwrap(),
        facts["file"].as_str().unwrap(),
    );
    // Any 32 bytes in hex will do for an identity or an endpoint here:
    // nothing reads them back but the comparison.
    let someone = "ab".repeat(32);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osp.db");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/pre-consolidation");
    std::fs::copy(fixtures.join("kim.db"), &path).unwrap();
    let tables = [
        "community_hosting_out",
        "community_announcers",
        "community_who_hosts",
        "community_named",
    ];
    let before = {
        let conn = open_raw(&path);
        for sql in [
            "INSERT INTO community_hosting_out (community, blob, author, queued_ms, due_ms, tries)
             VALUES (?1, ?2, ?3, 1765000000000, 1765000000000, 0)",
            "INSERT INTO community_announcers
                 (community, blob, endpoint, announced_ms, checked_ms, tried_ms)
             VALUES (?1, ?2, ?3, 1765000000000, NULL, NULL)",
            "INSERT INTO community_who_hosts (community, blob, author, due_ms, asked_ms)
             VALUES (?1, ?2, ?3, 1765000000000, NULL)",
            "INSERT INTO community_named (community, blob, host, named_ms)
             VALUES (?1, ?2, ?3, 1765000000000)",
        ] {
            conn.execute(sql, [community, file, someone.as_str()])
                .unwrap();
        }
        let held = contents_but(&conn, COLUMNS_DROPPED_BY_CLEANUP);
        for table in tables {
            assert_eq!(held[table].len(), 1, "{table} holds a row before");
        }
        held
    };
    drop(Db::open(&path).unwrap());
    the_rest_is_as_it_was("kim, having noted hosting", &path, &before);
}

/// The last migration before a peer could be noted as not carrying its
/// community (ADR 0047, amended 2026-12-22, part 2).
const BEFORE_NOT_CARRYING: usize = 96;

/// A database from just before that note opens with every peer as it was:
/// the ones reachable carry their community until they answer otherwise,
/// one waiting out its hour still waits, a lead keeps its tries, and one
/// shut out stays so. A peer noted afterwards is noted beside the rest.
#[test]
fn peers_from_before_the_not_carrying_note_open_as_carrying() {
    use iroh::{EndpointId, SecretKey};
    use osp_proto::CommunityId;

    use crate::db::community_peers::{Referral, Sign};

    let hour = 60 * 60 * 1000;
    let now: i64 = 1_800_000_000_000;
    let gardeners = CommunityId::from_bytes([7; 32]);
    let node = |n: u8| -> EndpointId { SecretKey::from_bytes(&[n; 32]).public() };
    let (bob, carol, dave, erin) = (node(1), node(2), node(3), node(4));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osp.db");
    let before = {
        let conn = open_raw(&path);
        conn.execute_batch(SCHEMA).unwrap();
        run_migrations(&conn, &MIGRATIONS[..BEFORE_NOT_CARRYING], migration_step).unwrap();
        assert_eq!(version(&conn), BEFORE_NOT_CARRYING as i64);
        let c = gardeners.to_string();
        conn.execute(
            "INSERT INTO community_subscriptions (community, state, since_ms)
             VALUES (?1, 'active', ?2)",
            rusqlite::params![c, now - 100 * hour],
        )
        .unwrap();
        // Bob served 2 hours ago. Carol didn't answer half an hour ago.
        // Dave is a lead with one try spent today.
        for (peer, kind, source, tries, tried, served, failed) in [
            (bob, "reachable", "contact", 0, None, Some(2 * hour), None),
            (
                carol,
                "reachable",
                "referral",
                0,
                None,
                Some(30 * hour),
                Some(hour / 2),
            ),
            (dave, "potential", "introduction", 1, Some(hour), None, None),
        ] {
            let ago = |t: Option<i64>| t.map(|t| now - t);
            conn.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source, tries,
                     tried_ms, served_ms, failed_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    c,
                    peer.to_string(),
                    now - 50 * hour,
                    kind,
                    source,
                    tries,
                    ago(tried),
                    ago(served),
                    ago(failed)
                ],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO community_excluded (community, peer, until_ms) VALUES (?1, ?2, ?3)",
            rusqlite::params![c, erin.to_string(), now + 100 * hour],
        )
        .unwrap();
        contents_but(&conn, COLUMNS_ADDED_SINCE)
    };

    let db = Db::open(&path).unwrap();
    assert!(db.peers_not_carrying(&gardeners).unwrap().is_empty());
    assert!(db.rechecks_due(&gardeners, i64::MAX).unwrap().is_empty());
    assert_eq!(db.reachable_ready(&gardeners, now).unwrap(), [bob]);
    assert_eq!(
        db.reachable_ready(&gardeners, now + hour / 2).unwrap(),
        [bob, carol]
    );
    assert_eq!(db.carrying_peers(&gardeners).unwrap(), [bob, carol]);
    assert_eq!(
        db.potential_due(&gardeners, now + 23 * hour).unwrap(),
        [dave]
    );
    drop(db);
    the_rest_is_as_it_was("a node from before the note", &path, &before);

    // The note, on that database.
    let db = Db::open(&path).unwrap();
    assert_eq!(
        db.note_not_carrying(&gardeners, &carol, now).unwrap(),
        Some(Sign::First)
    );
    assert_eq!(
        db.note_not_carrying(&gardeners, &dave, now).unwrap(),
        Some(Sign::Lead)
    );
    assert_eq!(
        db.rechecks(&gardeners).unwrap(),
        [(carol, 0, now + 24 * hour)]
    );
    assert_eq!(db.reachable_ready(&gardeners, now + hour).unwrap(), [bob]);
    assert_eq!(
        db.add_referral(&gardeners, &erin, &bob, now).unwrap(),
        Referral::Excluded,
        "still shut out"
    );
}

/// The last migration before a subscription's pause was timed (ADR 0047,
/// amended 2026-12-22, part 2, item 8).
const BEFORE_PAUSE_TIMES: usize = 97;

/// A database from just before pause times opens with every subscription
/// and peer as it was. One paused then has no pause time: its peers go on
/// ageing as they did, and when it resumes they're as old as they are,
/// each asked for the founding record first. One paused afterwards is
/// timed, and its peers don't age.
#[test]
fn a_subscription_paused_before_pause_times_resumes_as_it_would_have() {
    use iroh::{EndpointId, SecretKey};
    use osp_proto::{CommunityId, rpc::SubscriptionState};

    let day = 24 * 60 * 60 * 1000;
    let now: i64 = 1_800_000_000_000;
    let (gardeners, birds) = (
        CommunityId::from_bytes([7; 32]),
        CommunityId::from_bytes([8; 32]),
    );
    let node = |n: u8| -> EndpointId { SecretKey::from_bytes(&[n; 32]).public() };
    let (bob, carol, dave) = (node(1), node(2), node(3));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osp.db");
    let before =
        {
            let conn = open_raw(&path);
            conn.execute_batch(SCHEMA).unwrap();
            run_migrations(&conn, &MIGRATIONS[..BEFORE_PAUSE_TIMES], migration_step).unwrap();
            assert_eq!(version(&conn), BEFORE_PAUSE_TIMES as i64);
            // Gardeners was paused some days ago, and Birds is active. Bob
            // served Gardeners 10 days ago and Carol 2; Dave serves Birds.
            for (c, state) in [(gardeners, "paused"), (birds, "active")] {
                conn.execute(
                    "INSERT INTO community_subscriptions (community, state, since_ms)
                 VALUES (?1, ?2, ?3)",
                    rusqlite::params![c.to_string(), state, now - 100 * day],
                )
                .unwrap();
            }
            for (c, peer, served) in [
                (gardeners, bob, 10 * day),
                (gardeners, carol, 2 * day),
                (birds, dave, 2 * day),
            ] {
                conn.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source, served_ms)
                 VALUES (?1, ?2, ?3, 'reachable', 'contact', ?4)",
                rusqlite::params![c.to_string(), peer.to_string(), now - 50 * day, now - served],
            )
            .unwrap();
            }
            contents_but(&conn, COLUMNS_ADDED_SINCE)
        };

    let db = Db::open(&path).unwrap();
    assert_eq!(db.resumed_ms(&gardeners).unwrap(), None);
    assert_eq!(db.reachable_peers(&gardeners).unwrap(), [carol, bob]);
    drop(db);
    the_rest_is_as_it_was("a node from before pause times", &path, &before);

    // Bob's 14 days end during the pause, as they did before.
    let db = Db::open(&path).unwrap();
    assert_eq!(db.forget_quiet_peers(now + 4 * day).unwrap(), 1);
    assert_eq!(db.reachable_peers(&gardeners).unwrap(), [carol]);
    let (active, paused) = (SubscriptionState::Active, SubscriptionState::Paused);
    let back = now + 5 * day;
    assert!(
        db.move_subscription(&gardeners, paused, active, back)
            .unwrap()
    );
    assert_eq!(db.resumed_ms(&gardeners).unwrap(), Some(back));
    assert!(db.needs_check(&gardeners, &carol, back).unwrap());
    // Carol is 7 days old, not 2: 7 are left.
    assert_eq!(db.forget_quiet_peers(back + 7 * day - 1).unwrap(), 0);
    // Birds, paused from here on, is timed: Dave doesn't age.
    assert!(db.move_subscription(&birds, active, paused, back).unwrap());
    assert_eq!(db.forget_quiet_peers(back + 7 * day).unwrap(), 1);
    assert!(db.reachable_peers(&gardeners).unwrap().is_empty());
    assert_eq!(db.reachable_peers(&birds).unwrap(), [dave]);
    assert_eq!(db.forget_quiet_peers(back + 100 * day).unwrap(), 0);
}

/// A database from before a node knew which replies it had let go (ADR
/// 0049, amended 2026-12-29, point 6) is carried over conservatively.
/// Such a node kept, for a thread, when a reply of it last went for room
/// and when a peer's list of it was last read whole: never which replies
/// went, or whose.
///
/// - **The tomatoes:** a reply went for room, and a list was read whole
///   since, so the old rule had gone quiet. It warns again, for members'
///   and newcomers' replies both, and takes no entry when another reply
///   goes.
/// - **The carrots:** a reply went, and the owner never opened it. The
///   same.
/// - **The beans:** opened, with a peer's list left partway at 100. The
///   place is kept, and the next look reads on from it. Nothing fell
///   back.
/// - **The dill:** opened, and a list read whole. That date isn't
///   carried over and clears nothing: what's said of its earlier replies
///   is the horizon's to say (`thread_began`), as before.
///
/// Nothing is made up: no entry and no remembered peer exists after the
/// migration, and the budget's count of discussion matches the rows.
#[test]
fn a_thread_that_let_replies_go_before_is_carried_over_as_fallen_back_for_both_parts() {
    let added = [
        COLUMNS_ADDED_SINCE,
        &[
            ("community_replies", "profile"),
            ("community_subscriptions", "tell_replies"),
        ],
    ]
    .concat();
    use iroh::{EndpointId, SecretKey};
    use osp_proto::{
        CommunityId, ObjectId,
        community::{ThreadId, thread_id},
    };

    use super::community_discussion::Part;
    use super::community_reading::{
        GONE_BYTES, MISSING_STEP, ThreadRead, WentForRoom, note_let_go,
    };

    let before_missing = MIGRATIONS
        .iter()
        .position(|step| *step == MISSING_STEP)
        .expect("the step is one of the migrations");
    let hour = 60 * 60 * 1000;
    let now: i64 = 1_800_000_000_000;
    let gardeners = CommunityId::from_bytes([7; 32]);
    let thread = |n: u8| thread_id(&gardeners, &ObjectId::from_bytes([n; 32]));
    let (tomatoes, carrots, beans, dill, endive) =
        (thread(1), thread(2), thread(3), thread(4), thread(5));
    let lee: EndpointId = SecretKey::from_bytes(&[9; 32]).public();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osp.db");
    let before = {
        let conn = open_raw(&path);
        conn.execute_batch(SCHEMA).unwrap();
        run_migrations(&conn, &MIGRATIONS[..before_missing], migration_step).unwrap();
        assert_eq!(version(&conn), before_missing as i64);
        conn.execute(
            "INSERT INTO community_subscriptions (community, state, since_ms)
             VALUES (?1, 'active', ?2)",
            rusqlite::params![gardeners.to_string(), now - 100 * hour],
        )
        .unwrap();
        // opened, let go, read whole, peer, after, more, clean
        type Row = (
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
            i64,
            bool,
            bool,
        );
        let rows: [(ThreadId, Row); 4] = [
            (
                tomatoes,
                (
                    Some(now - 9 * hour),
                    Some(now - 8 * hour),
                    Some(now - 2 * hour),
                    Some(lee.to_string()),
                    40,
                    false,
                    true,
                ),
            ),
            (
                carrots,
                (None, Some(now - 7 * hour), None, None, 0, false, false),
            ),
            (
                beans,
                (
                    Some(now - 6 * hour),
                    None,
                    None,
                    Some(lee.to_string()),
                    100,
                    true,
                    false,
                ),
            ),
            (
                dill,
                (
                    Some(now - 5 * hour),
                    None,
                    Some(now - 4 * hour),
                    Some(lee.to_string()),
                    17,
                    false,
                    true,
                ),
            ),
        ];
        for (thread, (opened, let_go, whole, peer, after, more, clean)) in rows {
            conn.execute(
                "INSERT INTO community_threads_read
                     (community, thread, opened_ms, let_go_ms, whole_ms, peer, after, more, clean)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    gardeners.to_string(),
                    thread.to_string(),
                    opened,
                    let_go,
                    whole,
                    peer,
                    after,
                    more,
                    clean
                ],
            )
            .unwrap();
        }
        let mut before = contents_but(&conn, &added);
        // The table this step makes again, and the one it adds.
        before.remove("community_threads_read");
        before
    };

    let db = Db::open(&path).unwrap();
    let read = |thread: &ThreadId| db.thread_read(&gardeners, thread).unwrap();
    // The tomatoes and the carrots warn, for both parts, from when the
    // reply went.
    let went = Some(now - 8 * hour);
    assert_eq!(
        read(&tomatoes),
        ThreadRead {
            opened_ms: Some(now - 9 * hour),
            members_fell_ms: went,
            newcomers_fell_ms: went,
            ..Default::default()
        },
        "the list read whole since clears nothing, and isn't remembered"
    );
    let went = Some(now - 7 * hour);
    assert_eq!(
        read(&carrots),
        ThreadRead {
            members_fell_ms: went,
            newcomers_fell_ms: went,
            ..Default::default()
        }
    );
    // The beans read on from their place.
    assert_eq!(
        read(&beans),
        ThreadRead {
            opened_ms: Some(now - 6 * hour),
            peer: Some(lee),
            after: 100,
            more: true,
            ..Default::default()
        }
    );
    // The dill: opened, and nothing else.
    assert_eq!(
        read(&dill),
        ThreadRead {
            opened_ms: Some(now - 5 * hour),
            ..Default::default()
        }
    );
    // Nothing made up, and the budget's count matches the rows (the test
    // build adds them up).
    let count = |table: &str| -> i64 {
        db.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(count("community_replies_gone"), 0);
    assert_eq!(count("community_threads_read"), 4);
    assert_eq!(db.discussion_bytes(&gardeners).unwrap().known_bytes(), 0);
    for thread in [&tomatoes, &carrots, &beans, &dill] {
        assert_eq!(db.thread_missing(&gardeners, thread).unwrap(), 0);
        assert_eq!(db.thread_found(&gardeners, thread).unwrap(), 0);
    }

    // Another reply goes. The tomatoes take no entry, for either part;
    // the beans and a thread with no row before do.
    let half = 100 * 10 * GONE_BYTES;
    let goes = |thread: &ThreadId, n: u8, part: Part| -> bool {
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let kept = note_let_go(
            &tx,
            &gardeners.to_string(),
            &WentForRoom {
                id: &ObjectId::from_bytes([n; 32]).to_string(),
                thread: &thread.to_string(),
                author: &SecretKey::from_bytes(&[n; 32]).public().to_string(),
                published_ms: now - 50 * hour,
                part,
            },
            half,
            now,
        )
        .unwrap();
        tx.commit().unwrap();
        kept
    };
    assert!(!goes(&tomatoes, 21, Part::Members));
    assert!(!goes(&tomatoes, 22, Part::Newcomers));
    assert!(!goes(&carrots, 23, Part::Members));
    assert!(goes(&beans, 24, Part::Members));
    assert!(goes(&endive, 25, Part::Newcomers));
    assert_eq!(count("community_replies_gone"), 2);
    assert_eq!(read(&tomatoes).gone_members, 0);
    assert_eq!(read(&beans).gone_members, 1);
    assert_eq!(read(&endive).gone_newcomers, 1);
    let kept = db.discussion_bytes(&gardeners).unwrap();
    assert_eq!((kept.gone_members, kept.gone_newcomers), (1, 1));
    drop(db);

    // Everything else is as it was.
    let conn = open_raw(&path);
    let mut after = contents_but(&conn, &added);
    for made in ["community_threads_read", "community_replies_gone"] {
        after.remove(made);
    }
    // The community's discussion row is made with its first entry, and
    // what the store derives from its records is built when it opens.
    after.remove("community_discussion");
    let mut before = before;
    before.remove("community_discussion");
    after.retain(|table, _| before.contains_key(table));
    assert_eq!(before, after);
}
