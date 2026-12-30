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
//! So what's stored of an answer is noted here, and credited once nothing
//! of the answer is left to be checked. For most that's as soon as it was
//! gone through. One that waited and isn't stored in the end takes nothing
//! from the others, unless it was refused.
//!
//! An answer follows the copy it brought. If that one waits out its time or
//! is let go, and another peer sends the record next, what becomes of it
//! then is of that peer's answer.
//!
//! It's kept in memory only. A node that stops meanwhile credits nothing of
//! such an answer: that can miss a day, and never credits one wrongly.

use std::{
    collections::{BTreeSet, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::{ObjectId, community::CommunityId, work::day_of};

use crate::{
    community::Received,
    db::{Db, now_ms, partners::Way},
    node::Core,
};

/// One answer with records. Each record of it that's in hand holds this.
#[derive(Debug, Clone)]
pub(crate) struct GetAnswer(Arc<Of>);

#[derive(Debug)]
struct Of {
    community: CommunityId,
    peer: EndpointId,
    /// One of what came in it was refused.
    bad: AtomicBool,
}

impl GetAnswer {
    /// An answer of `peer`'s to a `get` of `community`.
    pub fn new(community: CommunityId, peer: EndpointId) -> Self {
        Self(Arc::new(Of {
            community,
            peer,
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

/// An answer of which something may be left to be checked.
struct Open {
    answer: GetAnswer,
    carried: Vec<Carried>,
    /// Its records that wait in the pending table, or that the store is
    /// looking at.
    waiting: HashSet<ObjectId>,
}

impl Open {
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
            self.open.push(Open {
                answer: answer.clone(),
                carried: Vec::new(),
                waiting: HashSet::new(),
            });
            self.open.len() - 1
        });
        &mut self.open[at]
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
    /// Gives the answers that brought it before.
    fn follow(&self, answer: &GetAnswer, record: ObjectId) -> Vec<*const Of> {
        let mut followed = self.followed();
        let earlier = (followed.open.iter())
            .filter(|o| o.waiting.contains(&record))
            .map(|o| Arc::as_ptr(&o.answer.0))
            .collect();
        followed.of(answer).waiting.insert(record);
        earlier
    }

    /// The copies of `record` that `earlier` brought wait no more.
    fn gone(&self, record: &ObjectId, earlier: &[*const Of]) {
        let mut followed = self.followed();
        for o in &mut followed.open {
            if earlier.contains(&Arc::as_ptr(&o.answer.0)) {
                o.waiting.remove(record);
            }
        }
    }

    /// A record of `answer` is stored, and carrying it was work.
    pub fn carried(&self, answer: &GetAnswer, carried: Carried) {
        self.followed().of(answer).carried.push(carried);
    }

    /// `record`, which waited in the pending table, was refused: nothing of
    /// the answer it came in counts.
    pub fn refused(&self, record: &ObjectId) {
        let followed = self.followed();
        for o in followed.open.iter().filter(|o| o.waiting.contains(record)) {
            o.answer.had_a_bad_record();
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
            if o.answer.is_bad() || (o.carried.is_empty() && !o.in_hand()) {
                o.waiting.clear();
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

    /// Takes out the answers of which nothing is left to be checked, and
    /// gives what was served in those with no record refused.
    pub fn settled(&self) -> Vec<Served> {
        self.followed()
            .open
            .extract_if(.., |o| o.waiting.is_empty() && !o.in_hand())
            .filter(|o| !o.carried.is_empty() && !o.answer.is_bad())
            .map(|o| Served {
                community: o.answer.0.community,
                peer: o.answer.0.peer,
                carried: o.carried,
            })
            .collect()
    }
}

impl Db {
    /// Has the store look at `record`, which came in `answer`. If it's
    /// refused, nothing of the answer counts. If it's left waiting it's
    /// followed, and from before the look: that may wake it at once, and
    /// refuse it.
    pub(crate) fn look_for(
        &self,
        answer: &GetAnswer,
        record: ObjectId,
        look: impl FnOnce() -> Result<Received>,
    ) -> Result<Received> {
        let answers = self.answers();
        let _looking = answers.looking();
        let earlier = answers.follow(answer, record);
        let received = look();
        match received {
            // This copy waits, so one that came before doesn't any more.
            Ok(Received::Waiting { .. }) => answers.gone(&record, &earlier),
            // It came before and waits: by itself, say, and now beside the
            // record it's a delete of.
            Ok(Received::Had) if self.community_pending(&record).unwrap_or(true) => {}
            _ => _ = answers.followed().of(answer).waiting.remove(&record),
        }
        if received.is_err() {
            answer.had_a_bad_record();
        }
        received
    }
}

impl Core {
    /// Credits each peer with what it served in the answers of which
    /// nothing is left to be checked and nothing was refused: for the
    /// partner record by its size (ADR 0047 §4.2), which fades from now on,
    /// and for vouching (ADR 0048 §5.1) with an item for each author, so
    /// that one not by the day's worker credits it. That's work of the day
    /// it came on.
    pub(crate) fn credit_answers(&self) -> Result<()> {
        for served in self.db.answers().settled() {
            let Served {
                community, peer, ..
            } = served;
            let now = now_ms();
            let bytes = served.carried.iter().map(|c| c.bytes).sum();
            self.db
                .credit_partner(&community, &peer, &peer, Way::ServedMe, bytes, now)?;
            let items: BTreeSet<(i64, PublicKey)> = (served.carried.iter())
                .map(|c| (day_of(c.at_ms), c.author))
                .collect();
            for (day, author) in items {
                self.db
                    .note_work(&community, &peer, day, &BTreeSet::from([author]), now)?;
            }
        }
        Ok(())
    }

    /// The same once a peer was pulled from, and once a round has looked
    /// again at what waits: what has left the pending table is settled.
    pub(crate) fn credit_what_was_decided(&self) -> Result<()> {
        self.db
            .answers()
            .look_again(|id| self.db.community_pending(id))?;
        self.credit_answers()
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
        GetAnswer::new(CommunityId::from_bytes([7; 32]), key(2))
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
        let served = answers.settled().into_iter();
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
        db.look_for(&first, id(1), waits).unwrap();
        answers.carried(&first, carried(1));
        db.look_for(&second, id(2), waits).unwrap();
        answers.carried(&second, carried(2));
        drop((first, second));
        assert!(settled(answers).is_empty());
        // The second's goes, and the first's waits on.
        answers.look_again(|r| Ok(*r == id(1))).unwrap();
        assert_eq!(settled(answers), [[key(2)]]);
        // What was in hand is stored: work of the same answer.
        answers.carried(&in_hand, carried(3));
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
            answers.carried(a, carried(1));
        }
        hand.had_a_bad_record();
        let bad = || anyhow::bail!("bad");
        assert!(db.look_for(&looked, id(3), bad).is_err());
        db.look_for(&waited, id(1), waits).unwrap();
        answers.refused(&id(1));
        let look = || {
            answers.refused(&id(2));
            waits()
        };
        db.look_for(&woken, id(2), look).unwrap();
        db.look_for(&good, id(1), || Ok(Received::Stored { woke: 0 }))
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
            db.look_for(a, id(1), waits).unwrap();
            answers.carried(a, carried(author));
        }
        answers.refused(&id(1));
        drop((first, second));
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled(answers), [[key(1)]]);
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
            answers.carried(a, carried(1));
        }
        let look = || {
            round();
            answers.refused(&id(1));
            waits()
        };
        db.look_for(&woken, id(1), look).unwrap();
        let look = || {
            round();
            waits()
        };
        db.look_for(&waited, id(2), look).unwrap();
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
        db.look_for(&crowds, id(1), waits).unwrap();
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
}
