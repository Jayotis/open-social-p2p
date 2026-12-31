//! What a peer's answer to a `get` is worth to it (ADR 0048, 5.1b).
//!
//! What it sent that this node lacked and stored is its work, for the
//! partner record and for the day, and an answer with any record refused
//! counts for nothing. That isn't always known once the answer was gone
//! through. A record that lacks something it names waits in the pending
//! table for up to 20 minutes, and a reply may be in hand while a page is
//! read (`community_talk`). Each is checked once what it lacks is here, and
//! may be refused then, after others of its answer were stored.
//!
//! A voucher is checked later still: it's stored at once, and a round walks
//! it (`community_walk`), in most cases the same round. It's work once a
//! walk has found it valid. Refused, it's a refused record of its answer.
//! What its basis names may not be here, and then nothing is known of it
//! yet. An answer waits half a day for that (`VOUCHER_WAIT_MS`).
//!
//! So what's stored of an answer is noted here, and credited once nothing
//! of the answer is left to be checked. For most that's as soon as it was
//! gone through. One that waited and isn't stored in the end takes nothing
//! from the others, unless it was refused. Nor does a voucher that no walk
//! decided in time, and it's no work itself.
//!
//! An answer follows the copy it brought. If that one waits out its time or
//! is let go, and another peer sends the record next, what becomes of it
//! then is of that peer's answer.
//!
//! It's kept in memory only, and of so many answers at most
//! (`MAX_FOLLOWED`). A node that stops meanwhile credits nothing of such an
//! answer: that can miss a day, and never credits one wrongly.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::{
    ObjectId,
    community::CommunityId,
    work::{VOUCHER_WAIT_MS, day_of},
};

use crate::{
    community::Received,
    db::{Db, partners::Way},
};

/// Most answers followed at once, so that a peer which sends vouchers
/// nobody can decide fills no memory. Past it one goes, and nothing of it
/// counts: the oldest of the peer that has the most.
const MAX_FOLLOWED: usize = 1_000;

/// One answer with records. Each record of it that's in hand holds this.
#[derive(Debug, Clone)]
pub(crate) struct GetAnswer(Arc<Of>);

#[derive(Debug)]
struct Of {
    community: CommunityId,
    peer: EndpointId,
    asked_ms: i64,
    /// One of what came in it was refused, or it's followed no more.
    bad: AtomicBool,
}

impl GetAnswer {
    /// An answer of `peer`'s to a `get` of `community`, which was asked
    /// for at `asked_ms`.
    pub fn new(community: CommunityId, peer: EndpointId, asked_ms: i64) -> Self {
        Self(Arc::new(Of {
            community,
            peer,
            asked_ms,
            bad: AtomicBool::new(false),
        }))
    }

    /// One of what came in it was refused: nothing of it counts.
    pub fn had_a_bad_record(&self) {
        self.0.bad.store(true, Ordering::Relaxed);
    }

    fn is_bad(&self) -> bool {
        self.0.bad.load(Ordering::Relaxed)
    }

    /// Whether it has waited as long as it does for a voucher's walk.
    fn has_waited(&self, now: i64) -> bool {
        now - self.0.asked_ms >= VOUCHER_WAIT_MS
    }
}

/// A record that was stored and whose carrying is work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Carried {
    /// Its size, with what came beside it.
    pub bytes: u64,
    pub author: PublicKey,
    /// When it was stored: it's work of that day.
    pub at_ms: i64,
}

/// What a peer served this node in one answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Served {
    pub community: CommunityId,
    pub peer: EndpointId,
    pub carried: Vec<Carried>,
}

/// A voucher of an answer.
#[derive(Default)]
struct Voucher {
    /// The last walk of it found it valid.
    valid: bool,
    /// What carrying it is worth then. None for one that was here before.
    carried: Option<Carried>,
}

/// An answer of which something may be left to be checked.
struct Open {
    answer: GetAnswer,
    carried: Vec<Carried>,
    /// Its records that wait in the pending table, or that the store is
    /// looking at.
    waiting: HashSet<ObjectId>,
    /// Its vouchers. Each is here from before the store looks at it, so
    /// that no walk of it is missed.
    vouchers: HashMap<ObjectId, Voucher>,
}

impl Open {
    /// Whether something of it may be credited.
    fn has_work(&self) -> bool {
        let mut vouchers = self.vouchers.values();
        !self.carried.is_empty() || vouchers.any(|v| v.carried.is_some())
    }

    /// Whether a record of it is in hand. Once none is, the answer is
    /// marked only for one that waits.
    fn in_hand(&mut self) -> bool {
        Arc::get_mut(&mut self.answer.0).is_none()
    }
}

/// The answers of which something may be left to be checked.
#[derive(Default)]
struct Followed {
    open: Vec<Open>,
    /// How many looks at records are under way ([`Answers::looking`]).
    looking: usize,
}

impl Followed {
    fn of(&mut self, answer: &GetAnswer) -> &mut Open {
        let known = |o: &Open| Arc::ptr_eq(&o.answer.0, &answer.0);
        let at = self.open.iter().position(known).unwrap_or_else(|| {
            self.make_room();
            self.open.push(Open {
                answer: answer.clone(),
                carried: Vec::new(),
                waiting: HashSet::new(),
                vouchers: HashMap::new(),
            });
            self.open.len() - 1
        });
        &mut self.open[at]
    }

    /// Lets an answer go if there are [`MAX_FOLLOWED`].
    fn make_room(&mut self) {
        if self.open.len() < MAX_FOLLOWED {
            return;
        }
        let mut of_each: BTreeMap<EndpointId, usize> = BTreeMap::new();
        for o in &self.open {
            *of_each.entry(o.answer.0.peer).or_default() += 1;
        }
        let most = of_each.into_iter().max_by_key(|(_, answers)| *answers);
        let theirs = |o: &Open| most.is_some_and(|(peer, _)| peer == o.answer.0.peer);
        if let Some(oldest) = self.open.iter().position(theirs) {
            self.open.remove(oldest).answer.had_a_bad_record();
        }
    }
}

/// Those answers. Locked before the database's connection, never while
/// that's held.
#[derive(Default)]
pub(crate) struct Answers(Mutex<Followed>);

/// A look at records that may leave the pending table for it, or are on
/// their way there. One that isn't in the table meanwhile isn't settled
/// for that.
pub(crate) struct Looking<'a>(&'a Answers);

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        self.0.followed().looking -= 1;
    }
}

impl Answers {
    fn followed(&self) -> MutexGuard<'_, Followed> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The store looks at records until this is dropped, and has said by
    /// then which it refused. An owner's look for more of a thread goes on
    /// beside a round.
    pub fn looking(&self) -> Looking<'_> {
        self.followed().looking += 1;
        Looking(self)
    }

    /// `answer` follows `record` from now on, as the store looks at it.
    /// Gives the other answers that brought it before.
    fn follow(&self, answer: &GetAnswer, record: ObjectId, voucher: bool) -> Vec<*const Of> {
        let mut followed = self.followed();
        let earlier = (followed.open.iter())
            .filter(|o| o.waiting.contains(&record) || o.vouchers.contains_key(&record))
            .map(|o| Arc::as_ptr(&o.answer.0))
            .filter(|of| *of != Arc::as_ptr(&answer.0))
            .collect();
        let open = followed.of(answer);
        open.waiting.insert(record);
        if voucher {
            open.vouchers.insert(record, Voucher::default());
        }
        earlier
    }

    /// The copies of `record` that `earlier` brought are here no more. A
    /// voucher that had been found valid was work, and stays that.
    fn gone(&self, record: &ObjectId, earlier: &[*const Of]) {
        let mut followed = self.followed();
        for o in &mut followed.open {
            if earlier.contains(&Arc::as_ptr(&o.answer.0)) {
                o.waiting.remove(record);
                let voucher = o.vouchers.remove(record).filter(|v| v.valid);
                o.carried.extend(voucher.and_then(|v| v.carried));
            }
        }
    }

    /// `record` of `answer` is stored, and carrying it was work: if it's a
    /// voucher, once a walk finds it valid.
    pub fn carried(&self, answer: &GetAnswer, record: &ObjectId, carried: Carried) {
        let mut followed = self.followed();
        let open = followed.of(answer);
        match open.vouchers.get_mut(record) {
            Some(voucher) => voucher.carried = Some(carried),
            None => open.carried.push(carried),
        }
    }

    /// `record`, which waited in the pending table, was refused: nothing of
    /// the answer it came in counts.
    pub fn refused(&self, record: &ObjectId) {
        let followed = self.followed();
        for o in followed.open.iter().filter(|o| o.waiting.contains(record)) {
            o.answer.had_a_bad_record();
        }
    }

    /// A round has walked these vouchers at `now`: each with `valid`,
    /// `waiting` or `refused`. One that's refused is a refused record of
    /// the answer it came in. An answer that has waited its time waits for
    /// none of them any more, whatever is found of them later.
    pub fn walked(&self, verdicts: &[(ObjectId, &'static str, Option<String>)], now: i64) {
        let mut followed = self.followed();
        let open = followed.open.iter_mut();
        for o in open.filter(|o| !o.answer.has_waited(now)) {
            for (id, verdict, _) in verdicts {
                let Some(voucher) = o.vouchers.get_mut(id) else {
                    continue;
                };
                voucher.valid = *verdict == "valid";
                if *verdict == "refused" {
                    o.answer.had_a_bad_record();
                }
            }
        }
    }

    /// Of the records that waited, those of which `waits` isn't so any more
    /// are settled. While the store looks at one, that's left for the next
    /// time.
    pub fn look_again(&self, waits: impl Fn(&ObjectId) -> Result<bool>) -> Result<()> {
        let mut followed = self.followed();
        if followed.looking > 0 {
            return Ok(());
        }
        for o in &mut followed.open {
            // Nothing of it is to be credited, whatever becomes of them.
            if o.answer.is_bad() || (!o.has_work() && !o.in_hand()) {
                o.waiting.clear();
                o.vouchers.clear();
            }
            let mut left = HashSet::new();
            for id in &o.waiting {
                if waits(id)? {
                    left.insert(*id);
                }
            }
            o.waiting = left;
        }
        Ok(())
    }

    /// Takes out the answers of which nothing is left to be checked at
    /// `now`, and gives what was served in those with no record refused: of
    /// the vouchers, those that were found valid.
    pub fn settled(&self, now: i64) -> Vec<Served> {
        let decided =
            |o: &Open| o.answer.has_waited(now) || o.vouchers.values().all(|voucher| voucher.valid);
        self.followed()
            .open
            .extract_if(.., |o| o.waiting.is_empty() && decided(o) && !o.in_hand())
            .filter(|o| !o.answer.is_bad())
            .map(|mut o| {
                let valid = o.vouchers.into_values().filter(|voucher| voucher.valid);
                o.carried
                    .extend(valid.filter_map(|voucher| voucher.carried));
                Served {
                    community: o.answer.0.community,
                    peer: o.answer.0.peer,
                    carried: o.carried,
                }
            })
            .filter(|served| !served.carried.is_empty())
            .collect()
    }
}

impl Db {
    /// Has the store look at `record`, a `voucher` or not, which came in
    /// `answer`. If it's refused, nothing of the answer counts. If it's
    /// left waiting it's followed, and from before the look: that may wake
    /// it at once, and refuse it. A voucher is followed also once it's
    /// stored, for its walk.
    pub(crate) fn look_for(
        &self,
        answer: &GetAnswer,
        record: ObjectId,
        voucher: bool,
        look: impl FnOnce() -> Result<Received>,
    ) -> Result<Received> {
        let answers = self.answers();
        let _looking = answers.looking();
        let earlier = answers.follow(answer, record, voucher);
        let received = look();
        // This copy is here now, so one that came before isn't any more.
        if let Ok(Received::Waiting { .. } | Received::Stored { .. }) = received {
            answers.gone(&record, &earlier);
        }
        let (waits, to_walk, bad) = match &received {
            Ok(Received::Waiting { .. }) => (true, true, false),
            Ok(Received::Stored { .. }) => (false, true, false),
            // It came before. It may wait: by itself, say, and now beside
            // the record it's a delete of. A voucher may have been walked.
            Ok(Received::Had) => {
                let verdict = self.voucher_verdict(&record).unwrap_or_default();
                let waits = self.community_pending(&record).unwrap_or(true);
                match verdict.as_deref() {
                    Some("valid") => (waits, false, false),
                    Some("refused") => (waits, false, true),
                    _ => (waits, true, false),
                }
            }
            Ok(_) => (false, false, false),
            Err(_) => (false, false, true),
        };
        let mut followed = answers.followed();
        let open = followed.of(answer);
        if !waits {
            open.waiting.remove(&record);
        }
        if !to_walk {
            open.vouchers.remove(&record);
        }
        drop(followed);
        if bad {
            answer.had_a_bad_record();
        }
        received
    }

    /// Credits each peer with what it served in the answers of which
    /// nothing is left to be checked and nothing was refused: for the
    /// partner record by its size (ADR 0047 §4.2), and for vouching (ADR
    /// 0048 §5.1) with an item for each author, so that one not by the
    /// day's worker credits it. In both that's work of the day it came on.
    pub(crate) fn credit_answers(&self, now: i64) -> Result<()> {
        for served in self.answers().settled(now) {
            let Served {
                community, peer, ..
            } = served;
            let mut days: BTreeMap<i64, Vec<Carried>> = BTreeMap::new();
            for carried in served.carried {
                days.entry(day_of(carried.at_ms)).or_default().push(carried);
            }
            for (day, carried) in days {
                let bytes = carried.iter().map(|c| c.bytes).sum();
                let at = carried.iter().map(|c| c.at_ms).max().unwrap_or(now);
                let me = Way::ServedMe;
                self.credit_partner_since(&community, &peer, &peer, me, bytes, at, now)?;
                let authors: BTreeSet<PublicKey> = carried.iter().map(|c| c.author).collect();
                for author in authors {
                    let author = BTreeSet::from([author]);
                    self.note_work_since(&community, &peer, day, &author, at, now)?;
                }
            }
        }
        Ok(())
    }

    /// The same once a peer was pulled from, and once a round has looked
    /// again at what waits: what has left the pending table is settled.
    pub(crate) fn credit_what_was_decided(&self, now: i64) -> Result<()> {
        self.answers().look_again(|id| self.community_pending(id))?;
        self.credit_answers(now)
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    fn key(n: u8) -> PublicKey {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    fn id(n: u8) -> ObjectId {
        ObjectId::of(&[n])
    }

    fn answer() -> GetAnswer {
        GetAnswer::new(CommunityId::from_bytes([7; 32]), key(2), 0)
    }

    fn carried(author: u8) -> Carried {
        Carried {
            bytes: 100,
            author: key(author),
            at_ms: i64::from(author),
        }
    }

    fn waits() -> Result<Received> {
        Ok(Received::Waiting {
            missing: vec![id(99)],
        })
    }

    /// The authors of what's settled, an answer each.
    fn settled(answers: &Answers) -> Vec<Vec<PublicKey>> {
        settled_at(answers, 0)
    }

    fn settled_at(answers: &Answers, now: i64) -> Vec<Vec<PublicKey>> {
        let served = answers.settled(now).into_iter();
        served
            .map(|s| s.carried.iter().map(|c| c.author).collect())
            .collect()
    }

    /// A store with nothing in its pending table.
    fn store() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("osp.db")).unwrap();
        (dir, db)
    }

    /// What was served in an answer is given once, when no record of it is
    /// in hand and none waits. Another answer's records don't hold it up.
    #[test]
    fn an_answer_is_settled_once_none_of_it_is_in_hand_or_waits() {
        let (_dir, db) = store();
        let answers = db.answers();
        let (first, second) = (answer(), answer());
        let in_hand = first.clone();
        db.look_for(&first, id(1), false, waits).unwrap();
        answers.carried(&first, &id(11), carried(1));
        db.look_for(&second, id(2), false, waits).unwrap();
        answers.carried(&second, &id(12), carried(2));
        drop((first, second));
        assert!(settled(answers).is_empty());
        // The second's goes, and the first's waits on.
        answers.look_again(|r| Ok(*r == id(1))).unwrap();
        assert_eq!(settled(answers), [[key(2)]]);
        // What was in hand is stored: work of the same answer.
        answers.carried(&in_hand, &id(13), carried(3));
        drop(in_hand);
        assert!(settled(answers).is_empty());
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled(answers), [[key(1), key(3)]]);
        assert!(settled(answers).is_empty() && answers.followed().open.is_empty());
    }

    /// An answer is worth nothing once one of it is refused: in hand, as
    /// the store looked at it, once it had waited, or as it was woken in the
    /// same look that left it waiting. The answer beside it keeps its worth,
    /// also where the same record is stored of it.
    #[test]
    fn an_answer_with_a_record_refused_is_never_given() {
        let (_dir, db) = store();
        let answers = db.answers();
        let [hand, looked, waited, woken, good] = [(); 5].map(|()| answer());
        for a in [&hand, &looked, &waited, &woken, &good] {
            answers.carried(a, &id(11), carried(1));
        }
        hand.had_a_bad_record();
        let bad = || anyhow::bail!("bad");
        assert!(db.look_for(&looked, id(3), false, bad).is_err());
        db.look_for(&waited, id(1), false, waits).unwrap();
        answers.refused(&id(1));
        let look = || {
            answers.refused(&id(2));
            waits()
        };
        db.look_for(&woken, id(2), false, look).unwrap();
        db.look_for(&good, id(1), false, || Ok(Received::Stored { woke: 0 }))
            .unwrap();
        answers.refused(&id(1));
        drop((hand, looked, waited, woken, good));
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled(answers), [[key(1)]]);
        assert!(answers.followed().open.is_empty());
    }

    /// The copy an answer brought has left the table, and nobody has looked
    /// since. Another peer sends the record, and it waits again. That it's
    /// refused in the end is held against that peer's answer alone.
    #[test]
    fn a_record_that_is_sent_again_is_of_the_answer_that_brought_it_last() {
        let (_dir, db) = store();
        let answers = db.answers();
        let (first, second) = (answer(), answer());
        for (a, author) in [(&first, 1), (&second, 2)] {
            db.look_for(a, id(1), false, waits).unwrap();
            answers.carried(a, &id(author + 10), carried(author));
        }
        answers.refused(&id(1));
        drop((first, second));
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled(answers), [[key(1)]]);
    }

    /// A reply that waited may be let go and put to wait again while its
    /// page is read. It's of the same answer, which it still spoils.
    #[test]
    fn a_record_that_waits_again_is_still_of_its_answer() {
        let (_dir, db) = store();
        let answers = db.answers();
        let a = answer();
        answers.carried(&a, &id(11), carried(1));
        for _ in 0..2 {
            db.look_for(&a, id(1), false, waits).unwrap();
        }
        answers.refused(&id(1));
        drop(a);
        answers.look_again(|_| Ok(false)).unwrap();
        assert!(settled(answers).is_empty() && answers.followed().open.is_empty());
    }

    /// While the store looks at a record, one that isn't in the table isn't
    /// taken for settled: it may be on its way in, or be taken out and not
    /// decided (`a_reply_isnt_settled_while_its_looked_at_again`). A round
    /// ends a pull just then, beside an owner's look at a thread.
    #[test]
    fn nothing_is_settled_while_the_store_looks_at_a_record() {
        let (_dir, db) = store();
        let answers = db.answers();
        let round = || answers.look_again(|_| Ok(false)).unwrap();
        let [woken, waited] = [(); 2].map(|()| answer());
        for a in [&woken, &waited] {
            answers.carried(a, &id(11), carried(1));
        }
        let look = || {
            round();
            answers.refused(&id(1));
            waits()
        };
        db.look_for(&woken, id(1), false, look).unwrap();
        let look = || {
            round();
            waits()
        };
        db.look_for(&waited, id(2), false, look).unwrap();
        drop((woken, waited));
        assert!(settled(answers).is_empty());
        round();
        assert_eq!(settled(answers), [[key(1)]], "the one that only waited");
        assert!(answers.followed().open.is_empty());
    }

    /// Where nothing was work, what waits is followed no longer than its
    /// answer is in hand: a crowd's replies cost the database no look.
    #[test]
    fn an_answer_with_no_work_in_it_isnt_followed() {
        let (_dir, db) = store();
        let answers = db.answers();
        let crowds = answer();
        db.look_for(&crowds, id(1), false, waits).unwrap();
        let looked = std::cell::Cell::new(0);
        let look = |_: &ObjectId| {
            looked.set(looked.get() + 1);
            Ok(true)
        };
        answers.look_again(look).unwrap();
        assert_eq!(looked.get(), 1, "one of it is in hand yet");
        drop(crowds);
        answers.look_again(look).unwrap();
        assert_eq!(looked.get(), 1);
        assert!(settled(answers).is_empty() && answers.followed().open.is_empty());
    }

    /// The voucher `n` comes in `answer` by the author `n`, and is stored.
    fn voucher_came(db: &Db, answer: &GetAnswer, n: u8) {
        let stored = || Ok(Received::Stored { woke: 0 });
        db.look_for(answer, id(n), true, stored).unwrap();
        db.answers().carried(answer, &id(n), carried(n));
    }

    fn walk(answers: &Answers, found: &[(u8, &'static str)], now: i64) {
        let verdicts: Vec<_> = (found.iter())
            .map(|(n, verdict)| (id(*n), *verdict, None))
            .collect();
        answers.walked(&verdicts, now);
    }

    /// A voucher is work once a walk finds it valid, and is given once. What
    /// came with it waits as long. One that a walk finds waiting for what
    /// its basis names isn't decided, also where it was valid before. One
    /// that's refused is a refused record of its answer, and of no other.
    #[test]
    fn a_voucher_is_given_once_a_walk_has_found_it_valid() {
        let (_dir, db) = store();
        let answers = db.answers();
        let [two, bad, beside] = [(); 3].map(|()| answer());
        for (a, vouchers) in [(&two, [1, 2]), (&bad, [3, 4])] {
            for n in vouchers {
                voucher_came(&db, a, n);
            }
            answers.carried(a, &id(9), carried(9));
        }
        answers.carried(&beside, &id(5), carried(5));
        drop((two, bad, beside));
        let round = |now| {
            answers.look_again(|_| Ok(false)).unwrap();
            settled_at(answers, now)
        };
        assert_eq!(round(1), [[key(5)]]);
        walk(answers, &[(1, "valid"), (3, "valid")], 2);
        assert!(round(2).is_empty());
        walk(answers, &[(1, "waiting"), (2, "valid"), (4, "refused")], 3);
        assert!(round(3).is_empty());
        walk(answers, &[(1, "valid")], 4);
        let mut given = round(4);
        given[0].sort();
        let mut all = vec![key(1), key(2), key(9)];
        all.sort();
        assert_eq!(given, [all]);
        walk(answers, &[(1, "valid"), (2, "valid"), (3, "valid")], 5);
        assert!(round(5).is_empty() && answers.followed().open.is_empty());
    }

    /// A round may walk a voucher in the moment it's stored, before what
    /// it's worth is noted. That walk isn't missed.
    #[test]
    fn a_walk_as_a_voucher_is_stored_isnt_missed() {
        for verdict in ["valid", "refused"] {
            let (_dir, db) = store();
            let answers = db.answers();
            let a = answer();
            let walked_at_once = || {
                walk(answers, &[(1, verdict)], 0);
                Ok(Received::Stored { woke: 0 })
            };
            db.look_for(&a, id(1), true, walked_at_once).unwrap();
            answers.carried(&a, &id(1), carried(1));
            drop(a);
            answers.look_again(|_| Ok(false)).unwrap();
            let given = settled(answers).len();
            assert_eq!(given, usize::from(verdict == "valid"), "{verdict}");
            assert!(answers.followed().open.is_empty(), "{verdict}");
        }
    }

    /// An answer waits half a day for its vouchers. What was found valid of
    /// it then is given with the rest, and one that no walk decided isn't.
    /// Whatever a walk finds after that comes too late.
    #[test]
    fn an_answer_waits_half_a_day_for_its_vouchers() {
        for late in ["valid", "refused"] {
            let (_dir, db) = store();
            let answers = db.answers();
            let a = answer();
            for n in [1, 2] {
                voucher_came(&db, &a, n);
            }
            answers.carried(&a, &id(9), carried(9));
            drop(a);
            walk(answers, &[(1, "valid"), (2, "waiting")], 1);
            assert!(settled_at(answers, VOUCHER_WAIT_MS - 1).is_empty());
            walk(answers, &[(2, late)], VOUCHER_WAIT_MS);
            let given = settled_at(answers, VOUCHER_WAIT_MS);
            assert_eq!(given, [[key(9), key(1)]], "{late}");
            assert!(answers.followed().open.is_empty());
        }
    }

    /// A voucher was found valid, and what came with it waits. Then it
    /// goes, with all the community's records say, and another peer sends it
    /// again. The first is owed its work all the same, whatever a walk makes
    /// of the second's.
    #[test]
    fn a_voucher_found_valid_stays_work_when_another_peer_sends_it_again() {
        for again in ["valid", "refused"] {
            let (_dir, db) = store();
            let answers = db.answers();
            let (first, second) = (answer(), answer());
            for n in [1, 2] {
                voucher_came(&db, &first, n);
            }
            walk(answers, &[(1, "valid"), (2, "waiting")], 1);
            voucher_came(&db, &second, 1);
            drop((first, second));
            walk(answers, &[(1, again), (2, "valid")], 2);
            answers.look_again(|_| Ok(false)).unwrap();
            let mut given = settled_at(answers, 2);
            given[0].sort();
            let mut firsts = vec![key(1), key(2)];
            firsts.sort();
            let mut due = vec![firsts];
            due.extend((again == "valid").then(|| vec![key(1)]));
            assert_eq!(given, due, "{again}");
        }
    }

    /// No more than so many answers are followed. When there are as many,
    /// the peer that has the most loses its oldest, and nothing of that one
    /// counts, not what comes of it later either.
    #[test]
    fn so_many_answers_are_followed_and_the_most_is_one_peers_loss() {
        let (_dir, db) = store();
        let answers = db.answers();
        let honest = answer();
        voucher_came(&db, &honest, 1);
        drop(honest);
        let flood = |_| GetAnswer::new(CommunityId::from_bytes([7; 32]), key(3), 0);
        let floods: Vec<GetAnswer> = (0..MAX_FOLLOWED).map(flood).collect();
        for (n, a) in floods.iter().enumerate() {
            let its_own = ObjectId::of(&n.to_le_bytes());
            let stored = || Ok(Received::Stored { woke: 0 });
            db.look_for(a, its_own, true, stored).unwrap();
            answers.carried(a, &its_own, carried(2));
        }
        let open = answers.followed().open.len();
        assert_eq!(open, MAX_FOLLOWED);
        assert!(floods[0].is_bad() && !floods[1].is_bad());
        answers.carried(&floods[0], &id(9), carried(9));
        drop(floods);
        walk(answers, &[(1, "valid")], 1);
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled_at(answers, 1), [[key(1)]]);
    }
}
