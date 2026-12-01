//! Emerging groups kept between passes, and the owner's answers to them
//! (ADR 0046 §3.3). `crate::groups` finds them; this keeps them.
//!
//! Each group has a handle that stays with it as it changes: when a tag is
//! evaluated again, its new groups are paired one to one with its old ones,
//! the pair sharing the most people first, so a group that gains or loses a
//! few people keeps its handle and the owner's answer. A handle is local: it
//! never leaves the node and isn't a community ID.
//!
//! Answering No also keeps a record of the group's people, which outlives
//! the group: a group that fades and comes back under the same tag with half
//! the same people stays hidden.

use anyhow::{Context, Result};
use osp_proto::{SignedObject, rpc::GroupAnswer};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{DAY_MS, Db, now_ms, tags};
use crate::groups::{Candidate, jaccard};

/// Most tags with groups kept. Past it, the tags whose groups have been
/// inactive longest go.
pub const MAX_GROUP_TAGS: usize = 1_000;

/// Most suggested groups kept. Past it, the longest inactive go.
pub const MAX_SUGGESTED: usize = 200;

/// A group keeps its handle when the new one shares at least half its
/// people (Jaccard), and a No record hides a group sharing as much.
const SAME_GROUP: (usize, usize) = (1, 2);

/// How long Later hides a group.
pub const LATER_FOR_MS: i64 = 7 * DAY_MS;

/// Most people a No record keeps.
pub const DISMISSED_PEOPLE: usize = 500;

/// An answer as the database keeps it.
fn answer_str(answer: GroupAnswer) -> &'static str {
    match answer {
        GroupAnswer::Interested => "interested",
        GroupAnswer::Later => "later",
        GroupAnswer::No => "no",
    }
}

fn parse_answer(s: &str) -> Option<GroupAnswer> {
    match s {
        "interested" => Some(GroupAnswer::Interested),
        "later" => Some(GroupAnswer::Later),
        "no" => Some(GroupAnswer::No),
        _ => None,
    }
}

/// A group as kept.
#[derive(Clone, Debug, PartialEq)]
pub struct TagGroup {
    pub handle: i64,
    pub tag: String,
    /// The tag as most of its posts spell it.
    pub shown: String,
    pub members: Vec<String>,
    pub founders: Vec<String>,
    pub days: u32,
    pub suggested: bool,
    pub first_ms: i64,
    pub updated_ms: i64,
    /// The start of the day of its last act.
    pub last_act_ms: i64,
    pub answer: Option<GroupAnswer>,
}

/// A No record.
#[derive(Clone, Debug, PartialEq)]
pub struct Dismissed {
    pub id: i64,
    pub tag: String,
    pub shown: String,
    pub members: Vec<String>,
    pub at_ms: i64,
}

impl Db {
    /// Takes the oldest due tag off the queue, with its mark's time and its
    /// links now, in one go so no change slips between them.
    pub fn take_due_tag(&self) -> Result<Option<(String, i64, Vec<tags::TagLink>)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let due: Option<(String, Option<i64>)> = tx
            .query_row(
                "SELECT tag, since_ms FROM tags_due ORDER BY since_ms, tag LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((tag, since)) = due else {
            return Ok(None);
        };
        let now = now_ms();
        tx.execute("DELETE FROM tags_due WHERE tag = ?1", params![tag])?;
        let links = tags::tag_links(&tx, &tag, now)?;
        tx.commit()?;
        Ok(Some((tag, since.unwrap_or(now), links)))
    }

    /// Puts a tag cut off by the time limit back at the front of the queue,
    /// by its old mark, even if something marked it again meanwhile.
    pub fn mark_tag_due_again(&self, tag: &str, since_ms: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO tags_due (tag, since_ms) VALUES (?1, ?2)
             ON CONFLICT (tag) DO UPDATE
                 SET since_ms = min(coalesce(since_ms, excluded.since_ms), excluded.since_ms)",
            params![tag, since_ms],
        )?;
        Ok(())
    }

    /// Marks every tag with a group to look at again: done once a day,
    /// because weights fade and acts leave the window as days pass.
    pub fn mark_tag_groups_due(&self) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO tags_due (tag) SELECT DISTINCT tag FROM tag_groups",
            [],
        )?;
        tags::stamp_due(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Keeps `found` as `tag`'s groups, in place of the ones before: each
    /// new group takes the handle of the old one closest to it, one to one,
    /// and an old group nothing matches goes, with its answer. Then the
    /// limits on tags and suggested groups.
    pub fn save_tag_groups(&self, tag: &str, found: &[Candidate]) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        save_tag_groups(&tx, tag, found, now_ms())?;
        trim_groups(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Every group kept, by tag and then members, with its answer.
    #[cfg(test)]
    pub fn tag_groups(&self) -> Result<Vec<TagGroup>> {
        tag_groups(&self.conn(), None)
    }

    /// The suggested groups the owner hasn't hidden: not answered No, not
    /// answered Later in the last week, and not like a group they said No to.
    pub fn shown_tag_groups(&self) -> Result<Vec<TagGroup>> {
        let conn = self.conn();
        let now = now_ms();
        let dismissed = dismissed(&conn)?;
        let later: Vec<(i64, i64)> = {
            let mut stmt = conn.prepare(
                "SELECT handle, until_ms FROM tag_group_answers
                 WHERE answer = 'later' AND until_ms IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        Ok(tag_groups(&conn, None)?
            .into_iter()
            .filter(|g| g.suggested && g.answer != Some(GroupAnswer::No))
            .filter(|g| !later.iter().any(|&(h, until)| h == g.handle && until > now))
            .filter(|g| !dismissed.iter().any(|d| hides(d, g)))
            .collect())
    }

    /// Saves the owner's answer to the group `handle`, or takes it back with
    /// `None`. No also keeps a record of the group's people; taking a No
    /// back removes the records hiding the group. False if there's no such
    /// group.
    pub fn answer_tag_group(&self, handle: i64, answer: Option<GroupAnswer>) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let Some(group) = tag_groups(&tx, Some(handle))?.pop() else {
            return Ok(false);
        };
        let now = now_ms();
        let was = group.answer;
        match answer {
            Some(answer) => {
                let until = (answer == GroupAnswer::Later).then_some(now + LATER_FOR_MS);
                tx.execute(
                    "INSERT OR REPLACE INTO tag_group_answers (handle, answer, until_ms)
                     VALUES (?1, ?2, ?3)",
                    params![handle, answer_str(answer), until],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM tag_group_answers WHERE handle = ?1",
                    params![handle],
                )?;
            }
        }
        if was == Some(GroupAnswer::No) && answer != Some(GroupAnswer::No) {
            for d in dismissed(&tx)? {
                if hides(&d, &group) {
                    tx.execute(
                        "DELETE FROM tag_group_dismissed WHERE id = ?1",
                        params![d.id],
                    )?;
                }
            }
        }
        if answer == Some(GroupAnswer::No) && was != Some(GroupAnswer::No) {
            // A group has at most `MAX_PEOPLE`, under `DISMISSED_PEOPLE`.
            let members: Vec<&String> = group.members.iter().take(DISMISSED_PEOPLE).collect();
            tx.execute(
                "INSERT INTO tag_group_dismissed (tag, shown, members, at_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    group.tag,
                    group.shown,
                    serde_json::to_string(&members)?,
                    now
                ],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// The newest posts by `members` under `tag` that this node holds now,
    /// at most `limit`.
    pub fn tag_group_posts(
        &self,
        tag: &str,
        members: &[String],
        limit: usize,
    ) -> Result<Vec<SignedObject>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT o.signed FROM post_tags t JOIN objects o ON o.id = t.post
             WHERE t.tag = ?1 AND t.actor IN (SELECT value FROM json_each(?2))
             ORDER BY t.published_ms DESC, t.post LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![tag, serde_json::to_string(members)?, limit as i64],
            |row| row.get::<_, String>(0),
        )?;
        let mut posts = Vec::new();
        for json in rows {
            posts.push(serde_json::from_str(&json?).context("corrupt stored object")?);
        }
        Ok(posts)
    }

    /// The No records, newest first, so a No can be found and taken back.
    pub fn dismissed_tag_groups(&self) -> Result<Vec<Dismissed>> {
        let mut all = dismissed(&self.conn())?;
        all.sort_by(|x, y| y.at_ms.cmp(&x.at_ms).then(y.id.cmp(&x.id)));
        Ok(all)
    }

    /// Takes back a No by its record, for a group that's gone: the record
    /// goes, and so does the No of any group it hid. False if there's no
    /// such record.
    pub fn take_back_dismissed(&self, id: i64) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let Some(record) = dismissed(&tx)?.into_iter().find(|d| d.id == id) else {
            return Ok(false);
        };
        tx.execute("DELETE FROM tag_group_dismissed WHERE id = ?1", params![id])?;
        for group in tag_groups(&tx, None)? {
            if group.answer == Some(GroupAnswer::No) && hides(&record, &group) {
                tx.execute(
                    "DELETE FROM tag_group_answers WHERE handle = ?1",
                    params![group.handle],
                )?;
            }
        }
        tx.commit()?;
        Ok(true)
    }
}

/// Whether a No record hides `group`: the same tag, and half the same
/// people.
fn hides(d: &Dismissed, group: &TagGroup) -> bool {
    let (num, den) = SAME_GROUP;
    let (shared, all) = jaccard(&d.members, &group.members);
    d.tag == group.tag && shared * den >= all * num
}

fn tag_groups(conn: &Connection, handle: Option<i64>) -> Result<Vec<TagGroup>> {
    let mut stmt = conn.prepare_cached(
        "SELECT g.handle, g.tag, g.shown, g.members, g.founders, g.days, g.suggested,
                g.first_ms, g.updated_ms, g.last_act_ms, a.answer
         FROM tag_groups g LEFT JOIN tag_group_answers a ON a.handle = g.handle
         WHERE ?1 IS NULL OR g.handle = ?1
         ORDER BY g.tag, g.members",
    )?;
    let rows = stmt.query_map(params![handle], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, u32>(5)?,
            row.get::<_, bool>(6)?,
            row.get::<_, i64>(7)?,
            row.get::<_, i64>(8)?,
            row.get::<_, i64>(9)?,
            row.get::<_, Option<String>>(10)?,
        ))
    })?;
    let mut groups = Vec::new();
    for row in rows {
        let (handle, tag, shown, members, founders, days, suggested, first, updated, last, answer) =
            row?;
        groups.push(TagGroup {
            handle,
            tag,
            shown,
            members: serde_json::from_str(&members)?,
            founders: serde_json::from_str(&founders)?,
            days,
            suggested,
            first_ms: first,
            updated_ms: updated,
            last_act_ms: last,
            answer: answer.as_deref().and_then(parse_answer),
        });
    }
    Ok(groups)
}

fn dismissed(conn: &Connection) -> Result<Vec<Dismissed>> {
    let mut stmt =
        conn.prepare_cached("SELECT id, tag, shown, members, at_ms FROM tag_group_dismissed")?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    let mut all = Vec::new();
    for row in rows {
        let (id, tag, shown, members, at_ms) = row?;
        all.push(Dismissed {
            id,
            tag,
            shown,
            members: serde_json::from_str(&members)?,
            at_ms,
        });
    }
    Ok(all)
}

fn save_tag_groups(tx: &Transaction, tag: &str, found: &[Candidate], now: i64) -> Result<()> {
    let old: Vec<(i64, Vec<String>, i64)> = {
        let mut stmt =
            tx.prepare_cached("SELECT handle, members, first_ms FROM tag_groups WHERE tag = ?1")?;
        let rows = stmt.query_map(params![tag], |row| {
            Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?))
        })?;
        let mut old = Vec::new();
        for row in rows {
            let (handle, members, first) = row?;
            old.push((handle, serde_json::from_str(&members)?, first));
        }
        old
    };
    // Every new and old pair sharing half their people, closest first; ties
    // to the older handle.
    let (num, den) = SAME_GROUP;
    let mut pairs = Vec::new();
    for (i, group) in found.iter().enumerate() {
        for (j, (_, members, _)) in old.iter().enumerate() {
            let (shared, all) = jaccard(&group.members, members);
            if shared * den >= all * num {
                pairs.push((shared, all, i, j));
            }
        }
    }
    pairs.sort_by(|x, y| {
        // x.shared / x.all, larger first.
        (y.0 * x.1)
            .cmp(&(x.0 * y.1))
            .then_with(|| old[x.3].2.cmp(&old[y.3].2))
            .then_with(|| old[x.3].0.cmp(&old[y.3].0))
            .then(x.2.cmp(&y.2))
    });
    let mut new_handle: Vec<Option<(i64, i64)>> = vec![None; found.len()];
    let mut old_taken = vec![false; old.len()];
    for (_, _, i, j) in pairs {
        if new_handle[i].is_none() && !old_taken[j] {
            new_handle[i] = Some((old[j].0, old[j].2));
            old_taken[j] = true;
        }
    }
    for (j, (handle, _, _)) in old.iter().enumerate() {
        if !old_taken[j] {
            remove_group(tx, *handle)?;
        }
    }
    for (group, kept) in found.iter().zip(new_handle) {
        let (handle, first) = match kept {
            Some(kept) => kept,
            None => (new_group_handle(tx)?, now),
        };
        let shown: String = tx
            .query_row(
                "SELECT shown FROM post_tags
                 WHERE tag = ?1 AND actor IN (SELECT value FROM json_each(?2))
                 GROUP BY shown ORDER BY COUNT(*) DESC, shown LIMIT 1",
                params![tag, serde_json::to_string(&group.members)?],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| tag.to_string());
        tx.execute(
            "INSERT OR REPLACE INTO tag_groups
                 (handle, tag, shown, members, founders, days, suggested,
                  first_ms, updated_ms, last_act_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                handle,
                tag,
                shown,
                serde_json::to_string(&group.members)?,
                serde_json::to_string(&group.founders)?,
                group.days as i64,
                group.suggested,
                first,
                now,
                group.last_day.max(0) * DAY_MS,
            ],
        )?;
    }
    Ok(())
}

/// Keeps at most [`MAX_GROUP_TAGS`] tags and [`MAX_SUGGESTED`] suggested
/// groups, dropping the longest inactive first, not the weakest, so a small
/// new group isn't pushed out by large old ones.
fn trim_groups(tx: &Transaction) -> Result<()> {
    let over: Vec<String> = {
        let mut stmt = tx.prepare_cached(
            "SELECT tag FROM tag_groups GROUP BY tag
             ORDER BY MAX(last_act_ms) DESC, tag LIMIT -1 OFFSET ?1",
        )?;
        let rows = stmt.query_map(params![MAX_GROUP_TAGS as i64], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for tag in over {
        let handles: Vec<i64> = {
            let mut stmt = tx.prepare_cached("SELECT handle FROM tag_groups WHERE tag = ?1")?;
            let rows = stmt.query_map(params![tag], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for handle in handles {
            remove_group(tx, handle)?;
        }
    }
    let over: Vec<i64> = {
        let mut stmt = tx.prepare_cached(
            "SELECT handle FROM tag_groups WHERE suggested
             ORDER BY last_act_ms DESC, first_ms DESC, handle LIMIT -1 OFFSET ?1",
        )?;
        let rows = stmt.query_map(params![MAX_SUGGESTED as i64], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for handle in over {
        remove_group(tx, handle)?;
    }
    Ok(())
}

/// Removes a group with its answer. A No record stays.
fn remove_group(tx: &Transaction, handle: i64) -> Result<()> {
    tx.execute("DELETE FROM tag_groups WHERE handle = ?1", params![handle])?;
    tx.execute(
        "DELETE FROM tag_group_answers WHERE handle = ?1",
        params![handle],
    )?;
    Ok(())
}

/// A random handle no group has, under 2^53 so it's exact in any app's
/// numbers.
fn new_group_handle(tx: &Transaction) -> Result<i64> {
    loop {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
        let handle = (u64::from_le_bytes(bytes) & ((1 << 53) - 1)) as i64;
        let taken: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tag_groups WHERE handle = ?1)
                 OR EXISTS (SELECT 1 FROM tag_group_answers WHERE handle = ?1)",
            params![handle],
            |row| row.get(0),
        )?;
        if handle != 0 && !taken {
            return Ok(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn group(members: &[&str]) -> Candidate {
        let mut members: Vec<String> = members.iter().map(|m| m.to_string()).collect();
        members.sort();
        Candidate {
            founders: members.clone(),
            members,
            days: 3,
            last_day: 20_000,
            suggested: true,
        }
    }

    fn handles(db: &Db) -> Vec<(Vec<String>, i64, Option<GroupAnswer>)> {
        db.tag_groups()
            .unwrap()
            .into_iter()
            .map(|g| (g.members, g.handle, g.answer))
            .collect()
    }

    /// A group keeps its handle as people join and leave, and across a
    /// restart.
    #[test]
    fn handles_stay_with_a_changing_group() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        db.save_tag_groups("gold", &[group(&["a", "b", "c", "d"])])
            .unwrap();
        let handle = handles(&db)[0].1;
        assert!((1..1 << 53).contains(&handle));
        db.save_tag_groups("gold", &[group(&["a", "b", "c", "d", "e"])])
            .unwrap();
        assert_eq!(handles(&db)[0].1, handle);
        db.save_tag_groups("gold", &[group(&["a", "b", "c", "e"])])
            .unwrap();
        assert_eq!(handles(&db)[0].1, handle);
        drop(db);
        let db = Db::open(&path).unwrap();
        db.save_tag_groups("gold", &[group(&["a", "b", "c", "e"])])
            .unwrap();
        assert_eq!(handles(&db)[0].1, handle);
        // Under half the same people: a new group.
        db.save_tag_groups("gold", &[group(&["a", "x", "y", "z"])])
            .unwrap();
        assert_ne!(handles(&db)[0].1, handle);
    }

    /// When a group splits, only the closest part keeps the handle and the
    /// answer; Interested isn't copied onto the other. Two new groups that
    /// both match one old one: only the closer gets it, one to one.
    #[test]
    fn a_split_keeps_one_handle_and_its_answer() {
        let (_dir, db) = open();
        db.save_tag_groups("gold", &[group(&["a", "b", "c", "d", "e", "f"])])
            .unwrap();
        let handle = handles(&db)[0].1;
        assert!(
            db.answer_tag_group(handle, Some(GroupAnswer::Interested))
                .unwrap()
        );
        db.save_tag_groups(
            "gold",
            &[group(&["a", "b", "c", "d"]), group(&["e", "f", "g"])],
        )
        .unwrap();
        let now = handles(&db);
        assert_eq!(
            now[0],
            (
                strings(&["a", "b", "c", "d"]),
                handle,
                Some(GroupAnswer::Interested)
            )
        );
        assert_ne!(now[1].1, handle);
        assert_eq!(now[1].2, None);

        // Both new groups share half with the old: the closer keeps it.
        db.save_tag_groups(
            "gold",
            &[group(&["a", "b", "c"]), group(&["a", "b", "c", "d", "x"])],
        )
        .unwrap();
        let now = handles(&db);
        let of = |members: &[&str]| now.iter().find(|g| g.0 == strings(members)).unwrap();
        assert_eq!(
            of(&["a", "b", "c", "d", "x"]).1,
            handle,
            "4 of 5 beats 3 of 4"
        );
        assert_ne!(of(&["a", "b", "c"]).1, handle);
        assert_eq!(of(&["a", "b", "c"]).2, None);
    }

    fn strings(s: &[&str]) -> Vec<String> {
        s.iter().map(|m| m.to_string()).collect()
    }

    /// A group answered No that fades and comes back with half the same
    /// people stays hidden, until the No is taken back by its record.
    #[test]
    fn a_no_outlives_its_group() {
        let (_dir, db) = open();
        db.save_tag_groups("gold", &[group(&["a", "b", "c", "d"])])
            .unwrap();
        let handle = handles(&db)[0].1;
        assert_eq!(db.shown_tag_groups().unwrap().len(), 1);
        db.answer_tag_group(handle, Some(GroupAnswer::No)).unwrap();
        assert!(db.shown_tag_groups().unwrap().is_empty());

        db.save_tag_groups("gold", &[]).unwrap();
        assert!(db.tag_groups().unwrap().is_empty());
        let records = db.dismissed_tag_groups().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].members, strings(&["a", "b", "c", "d"]));

        db.save_tag_groups("gold", &[group(&["a", "b", "c", "e"])])
            .unwrap();
        assert!(db.shown_tag_groups().unwrap().is_empty());
        // Not under another tag.
        db.save_tag_groups("tin", &[group(&["a", "b", "c", "e"])])
            .unwrap();
        assert_eq!(db.shown_tag_groups().unwrap()[0].tag, "tin");

        assert!(db.take_back_dismissed(records[0].id).unwrap());
        assert!(!db.take_back_dismissed(records[0].id).unwrap());
        assert_eq!(db.shown_tag_groups().unwrap().len(), 2);
    }

    /// Later hides a group for a week; taking a No back by its group
    /// removes its record.
    #[test]
    fn later_hides_for_a_week_and_answers_come_back() {
        let (_dir, db) = open();
        db.save_tag_groups("gold", &[group(&["a", "b", "c"])])
            .unwrap();
        let handle = handles(&db)[0].1;
        db.answer_tag_group(handle, Some(GroupAnswer::Later))
            .unwrap();
        assert!(db.shown_tag_groups().unwrap().is_empty());
        let until: i64 = db
            .conn()
            .query_row("SELECT until_ms FROM tag_group_answers", [], |r| r.get(0))
            .unwrap();
        assert!(until - now_ms() > LATER_FOR_MS - 60_000);
        db.conn()
            .execute(
                "UPDATE tag_group_answers SET until_ms = ?1",
                params![now_ms() - 1],
            )
            .unwrap();
        assert_eq!(db.shown_tag_groups().unwrap().len(), 1);

        db.answer_tag_group(handle, Some(GroupAnswer::No)).unwrap();
        assert_eq!(db.dismissed_tag_groups().unwrap().len(), 1);
        db.answer_tag_group(handle, None).unwrap();
        assert!(db.dismissed_tag_groups().unwrap().is_empty());
        assert_eq!(db.shown_tag_groups().unwrap()[0].answer, None);
        assert!(!db.answer_tag_group(handle + 1, None).unwrap());
    }

    /// Past the limits, the groups inactive longest go, not the smallest.
    #[test]
    fn the_longest_inactive_go_first() {
        let (_dir, db) = open();
        let at = |n: usize, people: &[&str]| Candidate {
            last_day: 20_000 + n as i64,
            ..group(people)
        };
        for n in 0..=MAX_SUGGESTED {
            // The oldest is the largest.
            let people: &[&str] = if n == 0 {
                &["a", "b", "c", "d", "e"]
            } else {
                &["a", "b", "c"]
            };
            db.save_tag_groups(&format!("t{n}"), &[at(n, people)])
                .unwrap();
        }
        let kept = db.tag_groups().unwrap();
        assert_eq!(kept.len(), MAX_SUGGESTED);
        assert!(kept.iter().all(|g| g.tag != "t0"));

        let (_dir, db) = open();
        for n in 0..=MAX_GROUP_TAGS {
            let unsuggested = Candidate {
                suggested: false,
                ..at(n, &["a", "b", "c"])
            };
            db.save_tag_groups(&format!("t{n}"), &[unsuggested])
                .unwrap();
        }
        let kept = db.tag_groups().unwrap();
        assert_eq!(kept.len(), MAX_GROUP_TAGS);
        assert!(kept.iter().all(|g| g.tag != "t0"));
    }
}
