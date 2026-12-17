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
            let n = stmt.column_count();
            let mut rows: Vec<String> = stmt
                .query_map([], |r| {
                    Ok((0..n)
                        .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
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
