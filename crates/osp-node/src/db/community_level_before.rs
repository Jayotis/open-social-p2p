//! Who gives, as it was worked out until 2026-12-31: what newcomers hold
//! added up from the rows each time somebody is asked for room. Kept as it
//! was, for the tests alone: whatever a test lets go by the level goes by
//! this first, is undone, and goes again by the totals that are kept
//! ([`super::HOLDINGS`]). The two must let the same records go, in the same
//! order, for the same room. What could go for a reply before it's fetched
//! is held against it in the same way.
//!
//! Two things it doesn't tell. What the two ways share isn't held against
//! anything here: which reply of one author's is the oldest that may go,
//! and that the owner isn't asked. And inside a line of replies that's
//! stored together (`community_line`) what newcomers hold was carried from
//! one reply to the next, where this adds it up again each time. The two
//! were the same but for a line with a member's answer that she had taken
//! back: what was carried was wrong from there on, and who gives is another
//! since (`a_line_with_an_answer_taken_back_takes_from_whoever_holds_the_most`).

use std::{
    cell::Cell,
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    rc::Rc,
};

use super::*;

thread_local! {
    /// Whether the two are compared. Not where statements are counted.
    pub(in crate::db) static COMPARED: Cell<bool> = const { Cell::new(true) };
}

/// What one newcomer holds: the bytes of their stored replies in the
/// newcomers' part and of their records that wait, and how many wait.
#[derive(Debug, Clone, Copy, Default)]
struct Holds {
    bytes: u64,
    waiting: u64,
}

/// What every newcomer of a community holds here, what waits counted with
/// what's stored: one pass over the replies in their part, and the
/// community's waiting records.
struct Holdings {
    salt: [u8; 32],
    by: HashMap<Rc<str>, Holds>,
    /// The most bytes first, and at equal bytes this node's own order. An
    /// entry whose bytes aren't what `by` has is out of date. Whoever has
    /// nothing that may go isn't here, until that changes.
    most: BinaryHeap<Held>,
}

/// Who holds how much, and this node's own order among equals.
type Held = (u64, Reverse<[u8; 32]>, Rc<str>);

impl Holdings {
    fn read(tx: &Transaction, community: &str) -> Result<Holdings> {
        let mut holdings = Holdings {
            salt: salt(tx)?,
            by: HashMap::new(),
            most: BinaryHeap::new(),
        };
        for (author, bytes) in stored_by_newcomers(tx, community)? {
            holdings.by.entry(author.into()).or_default().bytes += bytes;
        }
        for (author, bytes, records) in waiting_by_signer(tx, community)? {
            let theirs = holdings.by.entry(author.into()).or_default();
            theirs.bytes += bytes;
            theirs.waiting += records;
        }
        let who: Vec<Rc<str>> = holdings.by.keys().cloned().collect();
        for author in who {
            holdings.may_give(&author);
        }
        Ok(holdings)
    }

    fn of(&self, author: &str) -> u64 {
        self.by.get(author).map_or(0, |theirs| theirs.bytes)
    }

    /// `author` holds something else than before, or has a reply that may
    /// go again: they're asked by what they hold now.
    fn may_give(&mut self, author: &Rc<str>) {
        let bytes = self.of(author);
        if bytes > 0 {
            let order = blake3::keyed_hash(&self.salt, author.as_bytes());
            self.most
                .push((bytes, Reverse(*order.as_bytes()), author.clone()));
        }
    }
}

struct Before<'a> {
    level: Level<'a>,
    holdings: Holdings,
    under_by: Option<String>,
    /// Those who aren't asked for what comes and may be for the next: the
    /// owner, its author, and whoever has nothing but the reply it's under.
    aside: Vec<Held>,
}

/// What went, in its order, and the bytes it gave.
type Went = (u64, Vec<String>);

/// What [`Level::give`] is to let go, by this way. All of it is undone.
/// None where the two aren't compared.
pub(super) fn gives<'a>(
    tx: &'a Transaction<'a>,
    community: &'a str,
    tips: Tips<'a>,
    arriving: Option<Arriving<'a>>,
    need: u64,
) -> Result<Option<Went>> {
    if !COMPARED.with(Cell::get) {
        return Ok(None);
    }
    tx.execute_batch("SAVEPOINT before")?;
    let under_by = match tips.under {
        Some(under) => newcomers_reply_by(tx, under)?,
        None => None,
    };
    let mut before = Before {
        level: Level {
            tx,
            community,
            tips,
            arriving,
            passed: HashSet::new(),
            went: Vec::new(),
        },
        holdings: Holdings::read(tx, community)?,
        under_by,
        aside: Vec::new(),
    };
    let mut gave = 0u64;
    while gave < need {
        let Some((author, gives)) = before.next()? else {
            break;
        };
        gave += before.goes(&author, gives)?;
    }
    let went = std::mem::take(&mut before.level.went);
    tx.execute_batch("ROLLBACK TO before; RELEASE before")?;
    Ok(Some((gave, went)))
}

impl Before<'_> {
    /// Who gives next, and what.
    fn next(&mut self) -> Result<Option<(Rc<str>, Gives)>> {
        let with_it = self
            .level
            .arriving
            .map_or(0, |a| self.holdings.of(a.author) + a.size);
        while let Some((bytes, ..)) = self.holdings.most.peek() {
            if *bytes <= with_it {
                break;
            }
            let Some(held) = self.holdings.most.pop() else {
                break;
            };
            let author = held.2.clone();
            let theirs = self.holdings.by.get(&author).copied().unwrap_or_default();
            if theirs.bytes != held.0 {
                continue;
            }
            if !self.level.may_be_asked(&author) {
                self.aside.push(held);
                continue;
            }
            let (tx, community) = (self.level.tx, self.level.community);
            if theirs.waiting > 0
                && !community_standing::recognized(tx, community, &author)?
                && let Some((_, id, bytes)) = newest_waiting(tx, community, &author)?
            {
                return Ok(Some((author, Gives::Waiting(id, bytes))));
            }
            if let Some(tip) = self.level.oldest_tip(&author)? {
                return Ok(Some((author, Gives::Held(tip))));
            }
            // Nothing of theirs may go: passed, until one is a tip again.
            // Or it may, and isn't to for this one.
            if self.under_by.as_deref() == Some(&*author) || self.level.tips.spared.is_some() {
                self.aside.push(held);
            }
        }
        // Nobody else holds more than the author of what comes: theirs
        // goes for it, the oldest, if it's older.
        let Some(arriving) = self.level.arriving else {
            return Ok(None);
        };
        if self.level.tips.owner == Some(arriving.author) {
            return Ok(None);
        }
        Ok(self
            .level
            .oldest_tip(arriving.author)?
            .filter(|tip| {
                arriving
                    .dated
                    .is_none_or(|dated| (tip.published_ms, tip.id.as_str()) < dated)
            })
            .map(|tip| (arriving.author.into(), Gives::Held(tip))))
    }

    /// Lets go of what `author` gives. Returns the room it makes.
    fn goes(&mut self, author: &Rc<str>, gives: Gives) -> Result<u64> {
        let (tx, community) = (self.level.tx, self.level.community);
        let theirs = self.holdings.by.entry(author.clone()).or_default();
        match gives {
            Gives::Waiting(id, bytes) => {
                theirs.bytes = theirs.bytes.saturating_sub(bytes);
                theirs.waiting = theirs.waiting.saturating_sub(1);
                drop_waiting(tx, &id)?;
                self.level.went.push(id);
                self.holdings.may_give(author);
                Ok(bytes)
            }
            Gives::Held(tip) => {
                theirs.bytes = theirs.bytes.saturating_sub(tip.bytes);
                let Tips { half, now, .. } = self.level.tips;
                let gone = let_go_for_room(tx, community, &tip.id, half, now)?;
                self.holdings.may_give(author);
                // The reply above it may be a tip now, and its author one
                // who was passed.
                if let Some(parent) = gone.parent
                    && let Some(above) = newcomers_reply_by(tx, &parent)?
                {
                    self.holdings.may_give(&above.into());
                }
                self.level.went.push(tip.id);
                Ok(gone.bytes.min(tip.bytes))
            }
        }
    }
}

/// Holds `most`, those who could give for a reply that isn't fetched yet,
/// against the same added up from the rows, where the two are compared.
/// And what each newcomer holds, which a reply's author is asked for.
pub(super) fn could(
    conn: &Connection,
    community: &str,
    owner: Option<&str>,
    most: &[Holder],
) -> Result<()> {
    if !COMPARED.with(Cell::get) {
        return Ok(());
    }
    let waiting: HashMap<String, u64> = waiting_by_signer(conn, community)?
        .into_iter()
        .map(|(author, bytes, _)| (author, bytes))
        .collect();
    let mut holds: HashMap<String, u64> =
        stored_by_newcomers(conn, community)?.into_iter().collect();
    for (author, bytes) in &waiting {
        *holds.entry(author.clone()).or_default() += bytes;
    }
    let mut by_bytes: BinaryHeap<(u64, &str)> = holds
        .iter()
        .map(|(author, bytes)| (*bytes, author.as_str()))
        .filter(|(_, author)| owner != Some(author))
        .collect();
    let mut before = Vec::new();
    while before.len() < ASKED
        && let Some((bytes, author)) = by_bytes.pop()
    {
        let waits = waiting.contains_key(author)
            && !community_standing::recognized(conn, community, author)?;
        before.extend(Holder::read(conn, community, author, bytes, waits)?);
    }
    assert_eq!(most, before, "as when it was added up");
    for (author, bytes) in &holds {
        assert_eq!(held_by(conn, community, author)?, *bytes);
    }
    assert_eq!(holdings_astray(conn)?, 0);
    Ok(())
}

/// What each newcomer holds of `community`'s talk here, in bytes: one
/// pass over the replies in their part.
fn stored_by_newcomers(conn: &Connection, community: &str) -> Result<Vec<(String, u64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT author, SUM(bytes + text_bytes) FROM community_replies
             WHERE community = ?1 AND part = 'newcomers' GROUP BY author",
        )?
        .query_map(params![community], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u64))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// The records of `community`'s discussion that wait, by who signed them:
/// their bytes, and how many. The pending table's limit for a community
/// bounds them.
fn waiting_by_signer(conn: &Connection, community: &str) -> Result<Vec<(String, u64, u64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT actor, SUM(bytes), COUNT(*) FROM community_pending
             WHERE community = ?1 AND room IS NOT NULL AND actor IS NOT NULL GROUP BY actor",
        )?
        .query_map(params![community], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?.max(0) as u64,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

mod tests {
    use iroh::SecretKey;
    use osp_proto::SignedObject;
    use rusqlite::types::Value;
    use tempfile::TempDir;

    use super::*;
    use crate::db::community::{Draw, all_rows};
    use crate::db::community_budget::remove_record;
    use crate::db::community_discussion::{
        Part, bring_down, bring_up, let_go_with_answers,
        tests::{admit, room, size},
    };
    use crate::db::community_placements::tests::at;
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear_with, listening, say, take_back, talk,
    };
    use crate::db::community_walk::tests::key;

    const PEOPLE: usize = 10;
    const SALT: [u8; 32] = [5; 32];

    /// What's kept of every newcomer's holdings, by their keys.
    fn kept(conn: &Connection) -> Vec<Vec<Value>> {
        all_rows(
            conn,
            "SELECT * FROM newcomers_hold ORDER BY community, author",
            [],
        )
    }

    /// Of `who`: the bytes they hold, how many of their records wait, and
    /// how many replies have none under them.
    fn of(db: &Db, who: &SecretKey) -> Option<(i64, i64, i64)> {
        db.conn()
            .query_row(
                "SELECT bytes, waiting, tips FROM newcomers_hold WHERE author = unhex(?1)",
                params![who.public().to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .unwrap()
    }

    /// Room wanted of whoever has something to give, for no newcomer's
    /// reply.
    fn anybody<'a>() -> Tips<'a> {
        Tips {
            owner: None,
            now: at(9),
            only: Some(Part::Members),
            moves_horizon: true,
            under: None,
            spared: None,
            half: 40_000,
        }
    }

    /// A node whose rows a test writes itself, in the tables where a
    /// stored reply and one that waits have them.
    struct Rows {
        t: Talk,
        who: Vec<SecretKey>,
        declared: Vec<SignedObject>,
        n: i64,
    }

    /// What a run of the random histories met.
    #[derive(Debug, Default)]
    struct Met {
        /// Times somebody was asked for room, and records that went.
        asked: usize,
        went: usize,
        /// Of those, ones that waited.
        waited: usize,
        /// Times it took more than one, and times somebody who holds
        /// enough was passed.
        several: usize,
        passed: usize,
        /// Times two of those with something to give held as much.
        equal: usize,
        undone: usize,
        /// Times it was asked before anything was added up.
        added_up: usize,
    }

    impl Rows {
        fn new() -> (Rows, TempDir, Db) {
            let t = talk();
            let (dir, db) = listening(&t);
            db.set_level_salt(&SALT).unwrap();
            let who: Vec<SecretKey> = (0..PEOPLE).map(|n| key(50 + n as u8)).collect();
            let declared = who.iter().map(|k| declare(k, &t, at(1))).collect();
            let rows = Rows {
                t,
                who,
                declared,
                n: 0,
            };
            (rows, dir, db)
        }

        fn is(&self, n: usize) -> String {
            self.who[n].public().to_string()
        }

        /// One reply more by the `by`th, under `parent`, in `part`.
        fn reply(
            &mut self,
            tx: &Connection,
            by: usize,
            parent: Option<&str>,
            part: Part,
            bytes: i64,
        ) -> String {
            self.n += 1;
            let id = blake3::hash(&self.n.to_le_bytes()).to_hex().to_string();
            let (c, by) = (self.t.w.c.to_string(), self.is(by));
            let dated = at(2) + self.n / 3;
            tx.execute(
                "INSERT INTO community_records
                 (id, seq, community, kind, scope, actor, published_ms, received_ms, signed, bytes)
                 VALUES (?1, ?2, ?3, 'reply', 'discussion', ?4, ?5, ?5, '{}', ?6)",
                params![id, 1_000_000 + self.n, c, by, dated, bytes],
            )
            .unwrap();
            let standing = match part {
                Part::Members => "member",
                Part::Newcomers => "newcomer",
            };
            tx.execute(
                "INSERT INTO community_replies
                 (id, community, thread, parent, author, day, published_ms, standing, salt, text,
                  part, bytes, text_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'salt', 'word', ?9, ?10, 36)",
                params![
                    id,
                    c,
                    format!("thread {}", self.n % 3),
                    parent,
                    by,
                    dated.div_euclid(DAY_MS),
                    dated,
                    standing,
                    part.as_str(),
                    bytes
                ],
            )
            .unwrap();
            id
        }

        /// One reply more by the `by`th that waits, `bytes` of it.
        fn waits(&mut self, tx: &Connection, by: usize, bytes: i64) {
            self.n += 1;
            let dated = at(3) + self.n;
            let declared = &self.declared[by];
            let said = say(&self.who[by], &self.t, None, declared, None, "🌱", dated);
            tx.execute(
                "INSERT INTO community_pending
                 (id, community, arrived_ms, signed, bytes, room, actor)
                 VALUES (?1, ?2, ?3, ?4, ?5, '{}', ?6)",
                params![
                    said.0.id().to_string(),
                    self.t.w.c.to_string(),
                    at(8) + self.n % 5,
                    serde_json::to_string(&said.0).unwrap(),
                    bytes,
                    self.is(by)
                ],
            )
            .unwrap();
        }

        /// The reply `id` goes, and is stored again as it was.
        fn again(tx: &Connection, id: &str) {
            let all = "id, community, thread, parent, author, day, published_ms, standing, salt,
                       text, part, bytes, text_bytes";
            tx.execute_batch(&format!(
                "CREATE TEMP TABLE again AS
                 SELECT {all} FROM community_replies WHERE id = '{id}';
                 DELETE FROM community_replies WHERE id = '{id}';
                 INSERT INTO community_replies ({all}) SELECT {all} FROM again;
                 DROP TABLE again;"
            ))
            .unwrap();
        }

        /// A held reply or a waiting one, drawn from all of `sql`'s.
        fn one(&self, tx: &Connection, sql: &str, draw: &mut Draw) -> Option<String> {
            let ids = all_rows(tx, sql, []);
            let at = draw.below(ids.len().max(1) as u64) as usize;
            ids.into_iter().nth(at).map(|row| match &row[0] {
                Value::Text(id) => id.clone(),
                other => panic!("{other:?}"),
            })
        }

        /// Something changes in the rows, drawn at random. What's kept
        /// follows each time.
        fn changes(&mut self, tx: &Transaction, draw: &mut Draw) {
            let c = self.t.w.c;
            let by = draw.below(PEOPLE as u64) as usize;
            let bytes = [809, 809, 809, 900, 1_300][draw.below(5) as usize];
            let held = "SELECT id FROM community_replies ORDER BY id";
            match draw.below(16) {
                0..=6 => {
                    let parent = match draw.one_in(2) {
                        true => self.one(tx, held, draw),
                        false => None,
                    };
                    let part = match draw.one_in(6) {
                        true => Part::Members,
                        false => Part::Newcomers,
                    };
                    self.reply(tx, by, parent.as_deref(), part, bytes);
                    if let (Part::Members, Some(parent)) = (part, parent) {
                        bring_up(tx, &parent.parse().unwrap()).unwrap();
                    }
                }
                7 | 8 => self.waits(tx, by, bytes),
                9 => {
                    let waiting = "SELECT id FROM community_pending ORDER BY id";
                    if let Some(id) = self.one(tx, waiting, draw) {
                        drop_waiting(tx, &id).unwrap();
                    }
                }
                10 => {
                    if let Some(id) = self.one(tx, held, draw) {
                        tx.execute(
                            "UPDATE community_replies
                             SET salt = NULL, text = NULL, text_bytes = 0 WHERE id = ?1",
                            params![id],
                        )
                        .unwrap();
                        bring_down(tx, &id).unwrap();
                    }
                }
                11 => {
                    if let Some(id) = self.one(tx, held, draw) {
                        let_go_with_answers(tx, &c.to_string(), &id, at(9)).unwrap();
                    }
                }
                12 => {
                    // One with replies under it that stay, or one stored
                    // after its answers, as no rule of the node's has it.
                    if let Some(id) = self.one(tx, held, draw) {
                        match draw.one_in(2) {
                            true => remove_record(tx, &c.to_string(), &id).unwrap(),
                            false => Rows::again(tx, &id),
                        }
                    }
                }
                13 => {
                    if let Some(id) = self.one(tx, held, draw) {
                        bring_up(tx, &id.parse().unwrap()).unwrap();
                    }
                }
                _ => {
                    let status = ["member", "never", "never"][draw.below(3) as usize];
                    tx.execute(
                        "INSERT INTO community_standing
                         (community, identity, status, level, link_pending)
                         VALUES (?1, ?2, ?3, 'subscriber', 0)
                         ON CONFLICT DO UPDATE SET status = excluded.status",
                        params![c.to_string(), self.is(by), status],
                    )
                    .unwrap();
                }
            }
            assert_eq!(holdings_astray(tx).unwrap(), 0);
        }

        /// Somebody is asked for room, as any of the ways it's asked for
        /// has it. By both ways: `Level::give` compares them.
        fn asks(&self, tx: &Transaction, draw: &mut Draw, met: &mut Met) {
            let c = self.t.w.c.to_string();
            let held = "SELECT id FROM community_replies ORDER BY id";
            let author = self.is(draw.below(PEOPLE as u64) as usize);
            let owner = self.is(draw.below(PEOPLE as u64) as usize);
            let under = match draw.one_in(3) {
                true => self.one(tx, held, draw),
                false => None,
            };
            let id = "8".repeat(64);
            let tips = Tips {
                owner: draw.one_in(2).then_some(owner.as_str()),
                now: at(9),
                only: Some(Part::Members),
                moves_horizon: true,
                under: under.as_deref(),
                spared: draw.one_in(4).then_some("thread 1"),
                half: 40_000,
            };
            let dated = at(2) + draw.below(60) as i64;
            let arriving = (!draw.one_in(3)).then_some(Arriving {
                author: &author,
                size: [400, 845, 1_350][draw.below(3) as usize],
                dated: (!draw.one_in(3)).then_some((dated, id.as_str())),
            });
            let need = 1 + draw.below(3_000);
            let count = |of: &str| -> i64 {
                tx.query_row(&format!("SELECT COUNT(*) FROM {of}"), [], |r| r.get(0))
                    .unwrap()
            };
            let had = (count("community_replies"), count("community_pending"));
            // As the first thing that asking does.
            met.added_up += usize::from(count("newcomers_added_up") == 0);
            add_up(tx, &c).unwrap();
            let equal = count(
                "(SELECT 1 FROM newcomers_hold WHERE tips > 0 OR waiting > 0
                  GROUP BY community, bytes HAVING COUNT(*) > 1)",
            );
            // Who'd be asked first, by what they hold alone.
            let most: Option<Vec<u8>> = tx
                .query_row(
                    "SELECT author FROM newcomers_hold ORDER BY bytes DESC, turn LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .unwrap();
            let first = |tx: &Transaction| -> Option<i64> {
                tx.query_row(
                    "SELECT bytes FROM newcomers_hold WHERE author = ?1",
                    params![most],
                    |r| r.get(0),
                )
                .optional()
                .unwrap()
            };
            let theirs = first(tx);
            let gave = Level::give(tx, &c, tips, arriving, need).unwrap();
            let left = (count("community_replies"), count("community_pending"));
            let went = (had.0 - left.0 + had.1 - left.1) as usize;
            assert_eq!(gave > 0, went > 0);
            met.asked += 1;
            met.went += went;
            met.waited += (had.1 - left.1) as usize;
            met.several += usize::from(went > 1);
            met.passed += usize::from(went > 0 && first(tx) == theirs);
            met.equal += usize::from(equal > 0 && went > 0);
            assert_eq!(holdings_astray(tx).unwrap(), 0);
        }
    }

    /// Whatever changes the rows, in whatever order, what's kept of each
    /// newcomer's holdings is what the rows add up to; what's undone,
    /// all of it or back to a savepoint, is undone in what's kept; and
    /// whoever is asked for room gives the same records in the same order
    /// as when it was added up, for a reply that comes and for one that's
    /// asked about before it's fetched. The same whenever it's added up:
    /// before anything is asked, or in the middle of what's then undone, as
    /// on a node that was just started.
    #[test]
    fn who_gives_is_who_gave_when_what_they_hold_was_added_up() {
        let mut met = Met::default();
        for seed in 1..=8 {
            let mut draw = Draw(seed * 7_919);
            let (mut rows, _dir, db) = Rows::new();
            let c = rows.t.w.c.to_string();
            // Written on the node's own connection, whose triggers these are.
            let conn = db.conn();
            for _ in 0..60 {
                if draw.one_in(4) {
                    // As a database that was just opened has it.
                    conn.execute_batch(
                        "DELETE FROM newcomers_added_up; DELETE FROM newcomers_hold;",
                    )
                    .unwrap();
                }
                let tx = conn.unchecked_transaction().unwrap();
                let before = kept(&tx);
                for _ in 0..=draw.below(4) {
                    rows.changes(&tx, &mut draw);
                }
                let between = kept(&tx);
                tx.execute_batch("SAVEPOINT some").unwrap();
                rows.changes(&tx, &mut draw);
                rows.asks(&tx, &mut draw, &mut met);
                if draw.one_in(3) {
                    tx.execute_batch("ROLLBACK TO some").unwrap();
                    assert_eq!(kept(&tx), between);
                    met.undone += 1;
                }
                tx.execute_batch("RELEASE some").unwrap();
                rows.asks(&tx, &mut draw, &mut met);
                match draw.one_in(4) {
                    true => {
                        drop(tx);
                        assert_eq!(kept(&conn), before);
                        met.undone += 1;
                    }
                    false => tx.commit().unwrap(),
                }
                assert_eq!(holdings_astray(&conn).unwrap(), 0);
                let owner = rows.is(draw.below(PEOPLE as u64) as usize);
                let owner = draw.one_in(2).then_some(owner.as_str());
                add_up(&conn, &c).unwrap();
                KnownLevel::read(&conn, &c, owner, 0).unwrap();
            }
        }
        eprintln!("{met:?}");
        // Each of the ways it can go was met, and often.
        let least = [
            met.went,
            met.waited,
            met.several,
            met.passed,
            met.equal,
            met.undone,
            met.added_up,
        ];
        assert!(least.iter().all(|n| *n >= 50), "{met:?}");
    }

    /// Olga holds the most, and the one reply of hers that may go is one
    /// that isn't to for this room: it's in the thread that's spared, or the
    /// one that what comes is under. So she's passed, and Ned gives his,
    /// which is under another of hers. That one may go now, and she still
    /// holds the most: it's hers that goes next, and not Zoe's.
    #[test]
    fn whoever_was_passed_is_asked_again_once_another_of_theirs_may_go() {
        let (mut rows, _dir, db) = Rows::new();
        let c = rows.t.w.c.to_string();
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let (olga, ned, zoe) = (0, 1, 2);
        let mut reacts = |by: usize, under: Option<&str>, bytes: i64| {
            rows.reply(&tx, by, under, Part::Newcomers, bytes)
        };
        // Each in another thread than the one before it.
        let stays = reacts(olga, None, 1_300);
        let goes = reacts(olga, None, 1_300);
        // More than Zoe's two, and less than Olga's.
        reacts(ned, Some(&goes), 2_000);
        let zoes = [reacts(zoe, None, 809), reacts(zoe, None, 809)];
        let thread: String = tx
            .query_row(
                "SELECT thread FROM community_replies WHERE id = ?1",
                params![stays],
                |r| r.get(0),
            )
            .unwrap();
        let spared = Tips {
            spared: Some(&thread),
            ..anybody()
        };
        let under = Tips {
            under: Some(&stays),
            ..anybody()
        };
        for tips in [spared, under] {
            tx.execute_batch("SAVEPOINT one").unwrap();
            // More than Ned's one has.
            assert!(Level::give(&tx, &c, tips, None, 2_500).unwrap() >= 2_500);
            let left = all_rows(&tx, "SELECT id FROM community_replies ORDER BY id", []);
            let mut stay = [&stays, &zoes[0], &zoes[1]].map(|id| vec![Value::Text(id.clone())]);
            stay.sort_by_key(|row| format!("{row:?}"));
            assert_eq!(left, stay);
            tx.execute_batch("ROLLBACK TO one; RELEASE one").unwrap();
        }
    }

    /// Each change that a node makes, by the way it makes it. Mallory
    /// reacts, answers herself, and reacts once more. Ned's reaction to her
    /// last waits for his declaration, which then comes. Kim, a member,
    /// answers Mallory's answer, which brings two of hers into the members'
    /// part, and takes that back, which leaves them to the newcomers again.
    /// Ned takes his back. Then room is wanted: his goes, and hers above it
    /// may go again, and goes.
    #[test]
    fn what_a_newcomer_holds_follows_what_a_node_takes_and_lets_go() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (kim, mallory, ned) = (&t.w.kim, key(60), key(50));
        let [kim_s, mallory_s, ned_s] = [kim, &mallory, &ned].map(|k| declare(k, &t, at(1)));
        let says = |under: Option<&Said>, n: i64| {
            say(&mallory, &t, under, &mallory_s, None, "🔥", at(2) + n)
        };
        let now = at(9);
        add_up(&db.conn(), &t.w.c.to_string()).unwrap();
        let (first, under) = (says(None, 0), says(None, 1));
        let bytes = |said: &[&Said]| said.iter().map(|s| size(s)).sum::<u64>() as i64;
        assert_eq!(of(&db, &mallory), None);
        hear_with(&db, &first, &mallory_s, now).unwrap();
        assert_eq!(of(&db, &mallory), Some((bytes(&[&first]), 0, 1)));
        let answer = says(Some(&first), 2);
        hear_with(&db, &answer, &mallory_s, now).unwrap();
        hear_with(&db, &under, &mallory_s, now).unwrap();
        let all = bytes(&[&first, &answer, &under]);
        assert_eq!(of(&db, &mallory), Some((all, 0, 2)), "the first is no tip");

        // One that waits counts as it waits, and as it's stored.
        let neds = say(&ned, &t, Some(&under), &ned_s, None, "🌱", at(3));
        admit(&db, &neds, room(1 << 30, 1 << 30), now);
        let (waits, waiting, tips) = of(&db, &ned).unwrap();
        assert!(waits > 0);
        assert_eq!((waiting, tips), (1, 0));
        assert_eq!(of(&db, &mallory), Some((all, 0, 2)));
        from_peer(&db, &ned_s, now).unwrap();
        assert_eq!(of(&db, &ned), Some((bytes(&[&neds]), 0, 1)));
        assert_eq!(of(&db, &mallory), Some((all, 0, 1)), "Ned's is under hers");

        // Kim, a member, answers Mallory's answer.
        let founding = crate::db::community_discussion::tests::founding();
        let kims = say(kim, &t, Some(&answer), &kim_s, founding, "No", at(4));
        hear_with(&db, &kims, &kim_s, now).unwrap();
        assert_eq!(of(&db, &mallory), Some((bytes(&[&under]), 0, 0)));
        assert_eq!(of(&db, kim), None, "a member's");
        from_peer(&db, &take_back(kim, &t, &kims, at(5)), now).unwrap();
        let (held, waiting, tips) = of(&db, &mallory).unwrap();
        assert_eq!((held, waiting, tips), (all, 0, 0), "back, and answered");

        // Ned takes his back: it keeps its place without its words.
        from_peer(&db, &take_back(&ned, &t, &neds, at(5)), now).unwrap();
        let (held, _, tips) = of(&db, &ned).unwrap();
        assert!(held < bytes(&[&neds]) && tips == 1);

        // Room is wanted, once and then again. Mallory holds the most, and
        // each of hers has a reply under it.
        let gives = |need: u64| {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let gave = Level::give(&tx, &t.w.c.to_string(), anybody(), None, need).unwrap();
            tx.commit().unwrap();
            gave
        };
        assert!(gives(1) > 0);
        assert_eq!(of(&db, &ned), None, "he holds nothing any more");
        assert_eq!(
            of(&db, &mallory),
            Some((all, 0, 1)),
            "hers above his may go"
        );
        assert!(gives(1) > 0);
        assert_eq!(of(&db, &mallory), Some((bytes(&[&first, &answer]), 0, 0)));
        assert_eq!(gives(1), 0, "Kim's is under the others");
        assert_eq!(holdings_astray(&db.conn()).unwrap(), 0);
    }

    /// A database that's opened again: nothing is added up until somebody is
    /// asked. Then it's what it was, and once the node has set its secret,
    /// who gives among equals is who gave before it closed. One written by a
    /// build that kept nothing of the kind is opened in the same way:
    /// nothing of it is in a file, the database's or one of SQLite's own.
    #[test]
    fn a_database_opened_again_has_what_newcomers_hold() {
        let mut draw = Draw(31);
        let (mut rows, _dir, db) = Rows::new();
        for _ in 0..120 {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            rows.changes(&tx, &mut draw);
            tx.commit().unwrap();
        }
        let c = rows.t.w.c.to_string();
        // What goes for 9,000 bytes, by what's kept, and is undone.
        let gives = |db: &Db| -> Vec<Vec<Value>> {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let all = "SELECT id FROM community_replies UNION ALL
                       SELECT id FROM community_pending ORDER BY id";
            let had = all_rows(&tx, all, []);
            Level::give(&tx, &c, anybody(), None, 9_000).unwrap();
            let left = all_rows(&tx, all, []);
            had.into_iter().filter(|id| !left.contains(id)).collect()
        };
        let gave = gives(&db);
        add_up(&db.conn(), &c).unwrap();
        let had = kept(&db.conn());
        assert!(had.len() > 5 && gave.len() > 5, "{had:?} {gave:?}");
        let path: String = db
            .conn()
            .query_row(
                "SELECT file FROM pragma_database_list WHERE name = 'main'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // `main` is the database's file, and `temp` may become one.
        for (schema, there) in [("main", 0), ("temp", 0), ("memory", 1)] {
            let tables = format!(
                "SELECT COUNT(*) FROM {schema}.sqlite_schema
                 WHERE type = 'table' AND name = 'newcomers_hold'"
            );
            let tables: i64 = db.conn().query_row(&tables, [], |r| r.get(0)).unwrap();
            assert_eq!(tables, there, "{schema}");
        }
        // One in memory keeps its journal there, and one in a file that
        // SQLite made for itself doesn't. Neither has a name.
        let journal: String = db
            .conn()
            .query_row("PRAGMA memory.journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(journal, "memory");
        // Nor is anything sorted as it's added up, which may take one.
        for sql in ADD_UP {
            let plan = all_rows(&db.conn(), &format!("EXPLAIN QUERY PLAN {sql}"), [&c]);
            assert!(!format!("{plan:?}").contains("TEMP B-TREE"), "{plan:?}");
        }
        drop(db);

        let db = Db::open(std::path::Path::new(&path)).unwrap();
        assert!(kept(&db.conn()).is_empty(), "nobody was asked yet");
        add_up(&db.conn(), &c).unwrap();
        assert_eq!(holdings_astray(&db.conn()).unwrap(), 0);
        assert_ne!(kept(&db.conn()), had, "its secret isn't set yet");
        db.set_level_salt(&SALT).unwrap();
        assert_eq!(kept(&db.conn()), had);
        assert_eq!(gives(&db), gave);
        // And it goes on from there.
        for _ in 0..40 {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            rows.changes(&tx, &mut draw);
            rows.asks(&tx, &mut draw, &mut Met::default());
            tx.commit().unwrap();
        }
    }

    /// Not run with the suite: on homes a run left, who gives is who gave.
    /// `OSP_SAVED_HOMES` is a folder of **copies** of nodes' homes. In each
    /// community, room is asked for as a flood asks for it, until 2,000
    /// records went, by both ways each time.
    #[test]
    #[ignore = "on copies of saved homes: OSP_SAVED_HOMES"]
    fn on_saved_homes_who_gives_is_who_gave() {
        let homes = std::env::var("OSP_SAVED_HOMES").expect("OSP_SAVED_HOMES: copies of homes");
        let mut all = 0;
        for home in std::fs::read_dir(homes).unwrap() {
            let path = home.unwrap().path().join("osp.db");
            let began = std::time::Instant::now();
            let db = Db::open(&path).unwrap();
            let opened = began.elapsed().as_secs_f64();
            db.set_level_salt(&SALT).unwrap();
            let conn = db.conn();
            let communities: Vec<(String, i64)> = conn
                .prepare(
                    "SELECT community, COUNT(DISTINCT author) FROM community_replies
                     WHERE part = 'newcomers' GROUP BY community",
                )
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            for (c, people) in communities {
                let tx = conn.unchecked_transaction().unwrap();
                let held = || -> i64 {
                    tx.query_row(
                        "SELECT COUNT(*) FROM community_replies
                         WHERE community = ?1 AND part = 'newcomers'",
                        params![c],
                        |r| r.get(0),
                    )
                    .unwrap()
                };
                let had = held();
                let mut asked = 0;
                while had - held() < 2_000 {
                    let author = key(1 + (asked % 200) as u8).public().to_string();
                    let tips = Tips {
                        half: 32 << 20,
                        ..anybody()
                    };
                    let arriving = (asked % 5 != 0).then_some(Arriving {
                        author: &author,
                        size: 845,
                        dated: None,
                    });
                    asked += 1;
                    if Level::give(&tx, &c, tips, arriving, 845).unwrap() == 0 {
                        break;
                    }
                }
                let went = had - held();
                KnownLevel::read(&tx, &c, None, 0).unwrap();
                println!(
                    "{}: opened in {opened:.2} s; {had} newcomers' replies by {people}; \
                     asked {asked} times, {went} went, by both ways the same",
                    path.display()
                );
                all += went;
                tx.commit().unwrap();
            }
        }
        assert!(all > 0);
    }
}
