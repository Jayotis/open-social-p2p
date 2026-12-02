//! What an observer's node holds, read from its database while it runs, on
//! a read-only connection of the harness's own. Nothing is written.

use std::{collections::BTreeMap, path::Path};

use anyhow::Result;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

/// A group as the node keeps it (`tag_groups`), with the owner's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub handle: u64,
    pub tag: String,
    pub members: Vec<String>,
    pub suggested: bool,
    pub answer: Option<String>,
}

pub struct Observed {
    conn: Connection,
}

impl Observed {
    pub fn open(db: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(
            db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        Ok(Self { conn })
    }

    pub fn groups(&self) -> Result<Vec<Kept>> {
        let mut stmt = self.conn.prepare(
            "SELECT g.handle, g.tag, g.members, g.suggested, a.answer
             FROM tag_groups g LEFT JOIN tag_group_answers a ON a.handle = g.handle
             ORDER BY g.handle",
        )?;
        let rows = stmt.query_map([], |r| {
            let members: String = r.get(2)?;
            Ok(Kept {
                handle: r.get::<_, i64>(0)? as u64,
                tag: r.get(1)?,
                members: serde_json::from_str(&members).unwrap_or_default(),
                suggested: r.get::<_, i64>(3)? != 0,
                answer: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Tags still waiting for the pass.
    pub fn due(&self) -> Result<u64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM tags_due", [], |r| r.get::<_, i64>(0))?
            as u64)
    }

    /// Kept acts under each tag.
    pub fn acts_by_tag(&self) -> Result<BTreeMap<String, u64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT tag, COUNT(*) FROM tag_acts GROUP BY tag")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every kept act, as (tag, resharer, author, day), sorted.
    pub fn acts(&self) -> Result<Vec<(String, String, String, i64)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT tag, resharer, author, day FROM tag_acts ORDER BY 1, 2, 3, 4")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A resharer's kept acts, across tags.
    pub fn acts_of(&self, resharer: &str) -> Result<u64> {
        Ok(self
            .conn
            .query_row(
                "SELECT acts FROM tag_act_resharers WHERE resharer = ?1",
                [resharer],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0) as u64)
    }

    /// Acts kept under `tag` by or of `person`.
    pub fn acts_with(&self, tag: &str, person: &str) -> Result<u64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM tag_acts WHERE tag = ?1 AND (resharer = ?2 OR author = ?2)",
            [tag, person],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    /// Kept acts backed by the reshare `id`.
    pub fn acts_by_reshare(&self, id: &str) -> Result<u64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM tag_acts WHERE reshare = ?1",
            [id],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    /// Kept acts resting on the original `id`.
    pub fn acts_by_post(&self, id: &str) -> Result<u64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM tag_acts WHERE post = ?1", [id], |r| {
                r.get::<_, i64>(0)
            })? as u64)
    }

    /// The store's totals: acts, copies and the copies' bytes.
    pub fn totals(&self) -> Result<(u64, u64, u64, u64)> {
        Ok(self.conn.query_row(
            "SELECT acts, copies, copy_bytes, marks FROM tag_act_totals",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, i64>(2)? as u64,
                    r.get::<_, i64>(3)? as u64,
                ))
            },
        )?)
    }

    /// The IDs held only as kept copies, not as ordinary objects.
    pub fn copies_only(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM tag_act_copies WHERE id NOT IN (SELECT id FROM objects) ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Bytes each named table and its indexes take (`dbstat`), if the
    /// SQLite build has it.
    pub fn sizes(&self, tables: &[&str]) -> Result<BTreeMap<String, u64>> {
        let mut out = BTreeMap::new();
        for t in tables {
            let bytes: Option<i64> = self
                .conn
                .query_row(
                    "SELECT SUM(pgsize) FROM dbstat WHERE name = ?1
                       OR name IN (SELECT name FROM sqlite_master WHERE tbl_name = ?1)",
                    [t],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten()
                .flatten();
            out.insert(t.to_string(), bytes.unwrap_or(0) as u64);
        }
        Ok(out)
    }
}

/// People `x` and `y` share, as (shared, in either).
pub fn overlap(x: &[String], y: &[String]) -> (usize, usize) {
    let shared = x.iter().filter(|p| y.contains(p)).count();
    (shared, x.len() + y.len() - shared)
}

/// At least `num`/`den` of their people shared.
pub fn shares(x: &[String], y: &[String], num: usize, den: usize) -> bool {
    let (shared, either) = overlap(x, y);
    either > 0 && shared * den >= either * num
}

pub fn same(x: &[String], y: &[String]) -> bool {
    let mut x = x.to_vec();
    let mut y = y.to_vec();
    x.sort();
    y.sort();
    x == y
}
