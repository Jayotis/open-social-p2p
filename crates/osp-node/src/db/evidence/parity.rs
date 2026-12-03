//! The database's trim against the in-memory model the drop order was
//! explored with (`groups::drop_order`): the same acts, day by day, with
//! deletes, a withdrawal and a resharer over the cap, under act pressure
//! and under byte pressure. After every trim the kept acts and the marks
//! are the same. And the marks' lifecycle: recorded at 3 days within the
//! window, never from days outside it, and gone with the pair's last act
//! however it goes.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use rusqlite::params;

use super::{ACT_BYTES, EvidenceLimits, MARK_BYTES, order, remove_person};
use crate::db::{Db, tags::TAG_WINDOW_DAYS};

const BASE: i64 = 20_400;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

type Act = (String, String, i64);

/// A tag and a marked pair.
type Mark = (String, String, String);

/// The model: acts by tag, and the marks, kept as the triggers keep them.
#[derive(Default)]
struct Model {
    tags: BTreeMap<String, BTreeSet<Act>>,
    marks: BTreeSet<Mark>,
    today: i64,
}

fn pair(r: &str, a: &str) -> (String, String) {
    if r < a {
        (r.into(), a.into())
    } else {
        (a.into(), r.into())
    }
}

impl Model {
    fn insert(&mut self, tag: &str, act: Act) {
        let acts = self.tags.entry(tag.into()).or_default();
        if !acts.insert(act.clone()) {
            return;
        }
        let (a, b) = pair(&act.0, &act.1);
        let days: BTreeSet<i64> = acts
            .iter()
            .filter(|x| pair(&x.0, &x.1) == (a.clone(), b.clone()) && x.2 > self.today - 30)
            .map(|x| x.2)
            .collect();
        if days.len() >= 3 {
            self.marks.insert((tag.into(), a, b));
        }
    }

    fn remove(&mut self, tag: &str, act: &Act) {
        let acts = self.tags.get_mut(tag).unwrap();
        acts.remove(act);
        let (a, b) = pair(&act.0, &act.1);
        if !acts
            .iter()
            .any(|x| pair(&x.0, &x.1) == (a.clone(), b.clone()))
        {
            self.marks.remove(&(tag.into(), a, b));
        }
    }

    fn len(&self) -> usize {
        self.tags.values().map(|a| a.len()).sum()
    }

    fn bytes(&self) -> u64 {
        self.len() as u64 * ACT_BYTES + self.marks.len() as u64 * MARK_BYTES
    }

    fn all(&self) -> Vec<(String, Act)> {
        let mut out = Vec::new();
        for (tag, acts) in &self.tags {
            for a in acts {
                out.push((tag.clone(), a.clone()));
            }
        }
        out
    }

    fn trim(&mut self, today: i64, limits: &EvidenceLimits) {
        self.today = today;
        for (tag, act) in self.all() {
            if act.2 < today - TAG_WINDOW_DAYS + 1 {
                self.remove(&tag, &act);
            }
        }
        let mut per: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
        for (tag, act) in self.all() {
            per.entry(act.0.clone())
                .or_default()
                .push((act.2, tag, act.1));
        }
        for (r, mut theirs) in per {
            if theirs.len() > limits.per_identity {
                theirs.sort();
                for (d, tag, a) in &theirs[..theirs.len() - limits.per_identity] {
                    self.remove(tag, &(r.clone(), a.clone(), *d));
                }
            }
        }
        loop {
            let (acts, bytes) = (self.len() as u64, self.bytes());
            if acts <= limits.acts as u64 && bytes <= limits.bytes {
                return;
            }
            let by_count = acts.saturating_sub(limits.acts as u64);
            let by_bytes = if bytes > limits.bytes {
                (acts * (bytes - limits.bytes)).div_ceil(bytes).max(1)
            } else {
                0
            };
            let keep = acts.saturating_sub(by_count.max(by_bytes)) as usize;
            let sizes: Vec<(String, usize)> = self
                .tags
                .iter()
                .map(|(t, a)| (t.clone(), a.len()))
                .collect();
            let mut dropped = 0;
            for (tag, target) in order::tag_targets(&sizes, keep) {
                let acts: Vec<Act> = self.tags[&tag].iter().cloned().collect();
                let marked: HashSet<(String, String)> = self
                    .marks
                    .iter()
                    .filter(|m| m.0 == tag)
                    .map(|m| (m.1.clone(), m.2.clone()))
                    .collect();
                for i in order::within_tag(&acts, target, today, &marked, |p| order::rank(p)) {
                    self.remove(&tag, &acts[i]);
                    dropped += 1;
                }
            }
            if dropped == 0 {
                return;
            }
        }
    }
}

fn insert(db: &Db, tag: &str, act: &Act, n: usize) {
    db.conn()
        .execute(
            "INSERT OR IGNORE INTO tag_acts (tag, resharer, author, day, reshare, post)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![tag, act.0, act.1, act.2, format!("r{n}"), format!("p{n}")],
        )
        .unwrap();
}

fn kept(db: &Db) -> (Vec<(String, Act)>, BTreeSet<Mark>) {
    let conn = db.conn();
    let mut stmt = conn
        .prepare(
            "SELECT tag, resharer, author, day FROM tag_acts ORDER BY tag, resharer, author, day",
        )
        .unwrap();
    let acts = stmt
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut stmt = conn
        .prepare("SELECT tag, a, b FROM tag_pairs_marked")
        .unwrap();
    let marks = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    (acts, marks)
}

/// Six groups of 10 under tags of their own, three under one shared tag as
/// well, a few people resharing anyone, and Mallory resharing everyone.
/// 40 days; on day 12 a reshare is deleted and on day 20 one person
/// withdraws.
fn run(limits: EvidenceLimits) -> (usize, usize) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("t.db")).unwrap();
    let mut model = Model::default();
    let mut rng = Rng(46);
    let people: Vec<String> = (0..60).map(|i| format!("p{i:02}")).collect();
    let mut n = 0;
    let mut deleted = None;
    let mut trims = 0;
    let mut most = 0;
    for day in 0..40 {
        let d = BASE + day;
        for (i, p) in people.iter().enumerate() {
            let g = i / 10;
            for _ in 0..3 {
                let q = if rng.below(5) == 0 {
                    rng.below(60)
                } else {
                    g * 10 + rng.below(10)
                };
                if q == i {
                    continue;
                }
                let mut tags = vec![format!("band{}", q / 10)];
                if q < 30 {
                    tags.push("shared".into());
                }
                for tag in tags {
                    let act = (p.clone(), people[q].clone(), d);
                    insert(&db, &tag, &act, n);
                    model.insert(&tag, act.clone());
                    if day == 12 && deleted.is_none() && tag == "band0" {
                        deleted = Some((tag.clone(), act, n));
                    }
                    n += 1;
                }
            }
        }
        for (q, them) in people.iter().enumerate() {
            let act = ("mallory".to_string(), them.clone(), d);
            let tag = format!("band{}", q / 10);
            insert(&db, &tag, &act, n);
            model.insert(&tag, act);
            n += 1;
        }
        if day == 12 {
            let (tag, act, k) = deleted.take().unwrap();
            db.conn()
                .execute(
                    "DELETE FROM tag_acts WHERE reshare = ?1",
                    params![format!("r{k}")],
                )
                .unwrap();
            model.remove(&tag, &act);
        }
        if day == 20 {
            remove_person(&db.conn(), "p07").unwrap();
            for (tag, act) in model.all() {
                if act.0 == "p07" || act.1 == "p07" {
                    model.remove(&tag, &act);
                }
            }
        }
        let trimmed = db.trim_evidence_at(&limits, d).unwrap();
        model.trim(d, &limits);
        let (acts, marks) = kept(&db);
        assert_eq!(acts, model.all(), "acts differ on day {day}");
        assert_eq!(marks, model.marks, "marks differ on day {day}");
        let (count, _, bytes) = db.evidence_size().unwrap();
        assert!(count <= limits.acts && bytes <= limits.bytes);
        assert_eq!(bytes, model.bytes());
        if trimmed.for_budget > 0 {
            trims += 1;
        }
        most = most.max(trimmed.for_budget);
    }
    (trims, most)
}

/// The act budget binds.
#[test]
fn the_database_trims_as_the_model_under_act_pressure() {
    let (trims, most) = run(EvidenceLimits {
        per_identity: 500,
        acts: 1_500,
        bytes: u64::MAX,
    });
    assert!(
        trims > 20 && most > super::TRIM_BATCH,
        "{trims} trims, {most} at most"
    );
}

/// The byte budget binds: marks count, and dropping acts frees marks.
#[test]
fn the_database_trims_as_the_model_under_byte_pressure() {
    let (trims, most) = run(EvidenceLimits {
        per_identity: 500,
        acts: 100_000,
        bytes: 1_500 * ACT_BYTES,
    });
    assert!(
        trims > 20 && most > super::TRIM_BATCH,
        "{trims} trims, {most} at most"
    );
}

/// A mark is recorded on a pair's third day within the window, never from
/// days outside it, and goes with the pair's last act, through expiry, a
/// delete, a withdrawal or a block.
#[test]
fn marks_follow_the_pairs_acts() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("t.db")).unwrap();
    let today = BASE + 100;
    let limits = EvidenceLimits::default();
    db.trim_evidence_at(&limits, today).unwrap();
    let act = |r: &str, a: &str, d: i64, n: usize| insert(&db, "gold", &(r.into(), a.into(), d), n);
    let marked = |a: &str, b: &str| -> bool {
        db.conn()
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM tag_pairs_marked WHERE tag = 'gold' AND a = ?1 AND b = ?2)",
                params![a, b],
                |r| r.get(0),
            )
            .unwrap()
    };

    // Two days, then a third the other way: marked.
    act("al", "jim", today - 2, 0);
    act("al", "jim", today - 1, 1);
    assert!(!marked("al", "jim"));
    act("jim", "al", today, 2);
    assert!(marked("al", "jim"));
    assert_eq!(db.evidence_marks().unwrap(), 1);

    // Days outside the window don't count.
    act("kim", "dan", today - 40, 3);
    act("kim", "dan", today - 35, 4);
    act("kim", "dan", today, 5);
    assert!(!marked("dan", "kim"));

    // A delete leaves the mark while the pair has an act, then takes it.
    let delete = |k: usize| {
        db.conn()
            .execute(
                "DELETE FROM tag_acts WHERE reshare = ?1",
                params![format!("r{k}")],
            )
            .unwrap();
    };
    delete(2);
    delete(1);
    assert!(marked("al", "jim"));
    delete(0);
    assert!(!marked("al", "jim"));

    // Withdrawal.
    for (k, d) in [(6, 2), (7, 1), (8, 0)] {
        act("eve", "fay", today - d, k);
    }
    assert!(marked("eve", "fay"));
    remove_person(&db.conn(), "fay").unwrap();
    assert!(!marked("eve", "fay"));

    // Expiry: the window moves past all three days.
    for (k, d) in [(9, 2), (10, 1), (11, 0)] {
        act("gus", "hal", today - d, k);
    }
    assert!(marked("gus", "hal"));
    db.trim_evidence_at(&limits, today + 29).unwrap();
    assert!(marked("gus", "hal"));
    db.trim_evidence_at(&limits, today + 30).unwrap();
    assert!(!marked("gus", "hal"));
    assert_eq!(db.evidence_marks().unwrap(), 0);
}
