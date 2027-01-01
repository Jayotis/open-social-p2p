//! What a peer's answer to a `get` is worth to it (ADR 0048, 5.1b).
//!
//! What it sent that this node lacked and stored is its work, for the
//! partner record and for the day, if a recognized member's standing is
//! behind it (`db/community_behind`), and an answer with any record refused
//! counts for nothing. That isn't always known once the answer was gone
//! through. A record that lacks something it names waits in the pending
//! table for up to 20 minutes, and a reply may be in hand while a page is
//! read (`community_talk`). Each is checked once what it lacks is here, and
//! may be refused then, after others of its answer were stored.
//!
//! A voucher is checked later still: it's stored at once, and a round walks
//! it (`community_walk`), in most cases the same round. So is a receipt, which
//! names vouchers for its signer. Each is work once it's found valid.
//! Refused, it's a refused record of its answer: its peer had to check it
//! before it passed it on. What it rests on may not be here, and then
//! nothing is known of it yet. An answer waits half a day for that
//! (`CHECK_WAIT_MS`).
//!
//! A sponsorship or a Writer recognition names vouchers too, and nodes pass
//! it on whatever they know of it. So it's followed as long, apart from the
//! rest of its answer: nothing waits for it, and that it fails takes nothing
//! from what came with it. A stranger can sign one that nobody can decide,
//! and have it spread.
//!
//! So what's stored of an answer is noted here, and credited once nothing
//! of the answer is left to be checked. For most that's as soon as it was
//! gone through. One that waited and isn't stored in the end takes nothing
//! from the others, unless it was refused. Nor does one that wasn't decided
//! in time, and it's no work itself.
//!
//! An answer follows the copy it brought. If that one waits out its time or
//! is let go, and another peer sends the record next, what becomes of it
//! then is of that peer's answer. One that was found valid stays that,
//! though a voucher it names gives way before its answer is credited.
//!
//! It's kept in memory only, and of so many answers and so many records at
//! most (`MAX_FOLLOWED`, `MAX_APART`). A node that stops meanwhile credits
//! nothing of such an answer: that can miss a day, and never credits one
//! wrongly.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    mem,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::{
    ObjectId, SignedObject,
    community::CommunityId,
    work::{CHECK_WAIT_MS, day_of},
};

use crate::{
    community::Received,
    db::{
        Db,
        community_behind::{self, Behind, Known},
        now_ms,
        partners::Way,
    },
};

/// Most answers followed at once, so that a peer which sends vouchers
/// nobody can decide fills no memory. Past it one goes, and nothing more of
/// it counts: one that's credited but for what's apart, or else the oldest
/// of the peer that has the most.
const MAX_FOLLOWED: usize = 1_000;

/// Most records followed apart from the rest of their answers at once, for
/// the same reason. One more is work only if it's known to be as it's
/// stored.
const MAX_APART: usize = 1_000;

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

    /// Whether it has waited as long as it does for what's stored of it to
    /// be checked.
    fn has_waited(&self, now: i64) -> bool {
        now - self.0.asked_ms >= CHECK_WAIT_MS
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

/// A record of an answer that's checked only after it's stored.
#[derive(Default)]
struct Later {
    /// A round walks it. Any other names vouchers that are walked.
    voucher: bool,
    /// It was found valid, for a voucher by the last walk of it.
    valid: bool,
    /// What carrying it is worth then. None for one that was here before, or
    /// that waited.
    carried: Option<Carried>,
    /// Of one that's followed apart, what it names that isn't decided: it's
    /// looked at again once a round has walked one of those. None until it was
    /// looked at.
    undecided: Option<Vec<ObjectId>>,
}

impl Later {
    /// Whether a look may find more of it than the last did, once a round has
    /// decided the vouchers `walked`.
    fn may_be_decided(&self, walked: &HashSet<ObjectId>) -> bool {
        let names = self.undecided.as_ref();
        !self.valid && names.is_none_or(|names| names.iter().any(|id| walked.contains(id)))
    }
}

/// An answer of which something may be left to be checked.
struct Open {
    answer: GetAnswer,
    carried: Vec<Carried>,
    /// Its records that wait in the pending table, or that the store is
    /// looking at.
    waiting: HashSet<ObjectId>,
    /// Those checked only after they're stored, which all else of it waits
    /// for. Each is here from before the store looks at it, so that no walk is
    /// missed.
    later: HashMap<ObjectId, Later>,
    /// Those that nothing waits for, and that are credited by themselves.
    apart: HashMap<ObjectId, Later>,
    /// All of it has been credited but what's in `apart`.
    credited: bool,
}

impl Open {
    /// Whether something of it may be credited.
    fn has_work(&self) -> bool {
        let mut later = self.later.values().chain(self.apart.values());
        !self.carried.is_empty() || later.any(|l| l.carried.is_some())
    }

    fn followed_later(&mut self, id: &ObjectId) -> Option<&mut Later> {
        self.later.get_mut(id).or_else(|| self.apart.get_mut(id))
    }

    /// Follows the record `id` no longer.
    fn forget(&mut self, id: &ObjectId) {
        self.later.remove(id);
        self.apart.remove(id);
    }

    /// This node knows `behind` of its record `id`.
    fn found(&mut self, id: &ObjectId, behind: &Behind) {
        match behind {
            Behind::Member => {
                if let Some(later) = self.followed_later(id) {
                    later.valid = true;
                }
            }
            Behind::Unknown(undecided) => {
                if let Some(later) = self.apart.get_mut(id) {
                    later.undecided = Some(undecided.clone());
                }
            }
            Behind::Refused(_) if self.later.contains_key(id) => self.answer.had_a_bad_record(),
            // Its peer needn't have known.
            Behind::Nobody | Behind::Refused(_) => self.forget(id),
        }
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
                later: HashMap::new(),
                apart: HashMap::new(),
                credited: false,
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
        if let Some(rest) = self.open.iter().position(|o| o.credited) {
            self.open.remove(rest);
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
    fn follow(&self, answer: &GetAnswer, record: ObjectId, known: Known) -> Vec<*const Of> {
        let mut followed = self.followed();
        let brought = |o: &&Open| {
            let later = o.later.contains_key(&record) || o.apart.contains_key(&record);
            o.waiting.contains(&record) || later
        };
        let earlier = (followed.open.iter().filter(brought))
            .map(|o| Arc::as_ptr(&o.answer.0))
            .filter(|of| *of != Arc::as_ptr(&answer.0))
            .collect();
        let open = followed.of(answer);
        open.waiting.insert(record);
        if let Known::OnceWalked | Known::OnceThoseAreWalked = known {
            let later = Later {
                voucher: known == Known::OnceWalked,
                ..Later::default()
            };
            open.later.insert(record, later);
        }
        earlier
    }

    /// `record` of `answer` is stored, and is followed apart from the rest of
    /// it, if there's room for that.
    fn follow_apart(&self, answer: &GetAnswer, record: ObjectId) {
        let mut followed = self.followed();
        if followed.open.iter().map(|o| o.apart.len()).sum::<usize>() < MAX_APART {
            followed.of(answer).apart.insert(record, Later::default());
        }
    }

    /// The copies of `record` that `earlier` brought are here no more. One
    /// that had been found valid was work, and stays that.
    fn gone(&self, record: &ObjectId, earlier: &[*const Of]) {
        let mut followed = self.followed();
        for o in &mut followed.open {
            if earlier.contains(&Arc::as_ptr(&o.answer.0)) {
                o.waiting.remove(record);
                let later = o.later.remove(record).or(o.apart.remove(record));
                let valid = later.filter(|l| l.valid);
                o.carried.extend(valid.and_then(|l| l.carried));
            }
        }
    }

    /// `record` of `answer` is stored, and carrying it was work. If it's
    /// checked later it is once it's found valid. `known`: a member's standing
    /// is behind it already.
    pub fn carried(&self, answer: &GetAnswer, record: &ObjectId, carried: Carried, known: bool) {
        let mut followed = self.followed();
        let open = followed.of(answer);
        match open.followed_later(record) {
            Some(later) => later.carried = Some(carried),
            None if known => open.carried.push(carried),
            // It isn't followed, so nothing will find it valid.
            None => {}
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
                let Some(voucher) = o.later.get_mut(id) else {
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
                o.later.clear();
                o.apart.clear();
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

    /// What was served in the answers of which nothing is left to be checked
    /// at `now` that the rest waits for, and no record was refused: of what's
    /// checked later, what was found valid. An answer goes with that, unless
    /// something apart is left of it.
    pub fn settled(&self, now: i64) -> Vec<Served> {
        let mut settled = Vec::new();
        self.followed().open.retain_mut(|o| {
            let waited = o.answer.has_waited(now);
            let decided = waited || o.later.values().all(|later| later.valid);
            if !o.waiting.is_empty() || !decided || o.in_hand() {
                return true;
            }
            if o.answer.is_bad() {
                return false;
            }
            let mut carried = mem::take(&mut o.carried);
            let later = o.later.drain().chain(o.apart.extract_if(|_, l| l.valid));
            carried.extend(
                later
                    .filter(|(_, l)| l.valid)
                    .filter_map(|(_, l)| l.carried),
            );
            if !carried.is_empty() {
                settled.push(Served {
                    community: o.answer.0.community,
                    peer: o.answer.0.peer,
                    carried,
                });
            }
            o.credited = true;
            !waited && !o.apart.is_empty()
        });
        settled
    }
}

impl Db {
    /// Has the store look at `record`, which came in `answer`. If it's
    /// refused, nothing of the answer counts. If it's left waiting it's
    /// followed, and from before the look: that may wake it at once, and
    /// refuse it. One that's checked later is followed also once it's
    /// stored.
    pub(crate) fn look_for(
        &self,
        answer: &GetAnswer,
        record: ObjectId,
        known: Known,
        look: impl FnOnce() -> Result<Received>,
    ) -> Result<Received> {
        let answers = self.answers();
        let _looking = answers.looking();
        let earlier = answers.follow(answer, record, known);
        let received = look();
        // This copy is here now, so one that came before isn't any more.
        if let Ok(Received::Waiting { .. } | Received::Stored { .. }) = received {
            answers.gone(&record, &earlier);
        }
        // (It waits, it's here and may be checked later, it's bad.)
        let (waits, here, bad) = match &received {
            Ok(Received::Waiting { .. }) => (true, true, false),
            Ok(Received::Stored { .. }) => (false, true, false),
            // It came before. It may wait: by itself, say, and now beside
            // the record it's a delete of. Or it was checked since.
            Ok(Received::Had) => {
                let waits = self.community_pending(&record).unwrap_or(true);
                (waits, true, false)
            }
            Ok(_) => (false, false, false),
            Err(_) => (false, false, true),
        };
        let mut followed = answers.followed();
        let open = followed.of(answer);
        if !waits {
            open.waiting.remove(&record);
        }
        if !here {
            open.later.remove(&record);
        }
        drop(followed);
        if bad {
            answer.had_a_bad_record();
        }
        if let Ok(Received::Had) = received
            && let Known::OnceWalked | Known::OnceThoseAreWalked = known
        {
            let behind = self.standing_behind(&record)?;
            let behind = behind.unwrap_or(Behind::Unknown(Vec::new()));
            self.found_behind(answer, &record, &behind);
            // Valid already, nothing of it is left to be found.
            if behind == Behind::Member {
                answers.followed().of(answer).later.remove(&record);
            }
        }
        received
    }

    /// `obj` was stored of `answer` at `at_ms`. That's work of whoever sent
    /// it, if a recognized member's standing is behind it
    /// (`db/community_behind`), and once that's known. `bytes`: its size, with
    /// what came beside it.
    pub(crate) fn carried(
        &self,
        answer: &GetAnswer,
        obj: &SignedObject,
        at_ms: i64,
        bytes: impl FnOnce() -> Result<u64>,
    ) -> Result<()> {
        let (id, known) = (obj.id(), community_behind::known(obj));
        if known == Known::Apart {
            // From before it's looked at, so that no walk is missed.
            self.answers().follow_apart(answer, id);
        }
        let behind = self.behind_stored(&answer.0.community, obj)?;
        if known != Known::Already {
            self.found_behind(answer, &id, &behind);
        }
        if let Behind::Member | Behind::Unknown(_) = behind {
            let carried = Carried {
                bytes: bytes()?,
                author: obj.signer(),
                at_ms,
            };
            let member = behind == Behind::Member;
            self.answers().carried(answer, &id, carried, member);
        }
        Ok(())
    }

    /// This node found `behind` of the record `id` of `answer`.
    fn found_behind(&self, answer: &GetAnswer, id: &ObjectId, behind: &Behind) {
        self.log_behind(&answer.0.community, id, Some(behind), now_ms());
        self.answers().followed().of(answer).found(id, behind);
    }

    /// Looks again at what's followed apart in `community`, once a round has
    /// walked some vouchers there and come to `verdicts`: at what names one of
    /// those, and at no more, so that what nobody can decide costs a round
    /// nothing.
    pub(crate) fn find_behind_again(
        &self,
        community: &CommunityId,
        verdicts: &[(ObjectId, &'static str, Option<String>)],
        now: i64,
    ) -> Result<()> {
        let decided = |verdict: &str| verdict != "waiting";
        let walked: HashSet<ObjectId> = (verdicts.iter())
            .filter(|(_, verdict, _)| decided(verdict))
            .map(|(id, ..)| *id)
            .collect();
        let of = |o: &Open| -> Vec<ObjectId> {
            let may_be = o.apart.iter().filter(|(_, l)| l.may_be_decided(&walked));
            may_be.map(|(id, _)| *id).collect()
        };
        self.find_behind(community, now, of, |id| self.standing_behind(id))
    }

    /// A round has checked the receipts of `community` that it hadn't found to
    /// count, and come to `found`. One that an answer waits for and that isn't
    /// among them counted as it was stored, or it has gone from the store.
    /// Then it says nothing of its answer, which waits for it no longer. One
    /// that waits in the pending table is looked at once it has left that.
    pub(crate) fn receipts_checked(
        &self,
        community: &CommunityId,
        found: &HashMap<ObjectId, Behind>,
        now: i64,
    ) -> Result<()> {
        let of = |o: &Open| -> Vec<ObjectId> {
            let receipts = o.later.iter().filter(|(_, l)| !l.voucher && !l.valid);
            let waits = |id: &ObjectId| o.waiting.contains(id) && !found.contains_key(id);
            let left = receipts.filter(|(id, _)| !waits(id));
            left.map(|(id, _)| *id).collect()
        };
        self.find_behind(community, now, of, |id| match found.get(id) {
            Some(behind) => Ok(Some(behind.clone())),
            None => self.standing_behind(id),
        })
    }

    /// Notes what `look` says is behind each of the records `of` an answer in
    /// `community`, None if it isn't here any more. An answer that nothing is
    /// to be credited of, or that has waited its time, is asked for none.
    fn find_behind(
        &self,
        community: &CommunityId,
        now: i64,
        of: impl Fn(&Open) -> Vec<ObjectId>,
        look: impl Fn(&ObjectId) -> Result<Option<Behind>>,
    ) -> Result<()> {
        // Held until it's all logged, so that nothing is credited before the
        // line it rests on.
        let mut followed = self.answers().followed();
        let looking = followed.looking > 0;
        let mut brought: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
        for (n, o) in followed.open.iter().enumerate() {
            let over = o.answer.is_bad() || o.answer.has_waited(now);
            if !over && o.answer.0.community == *community {
                for id in of(o) {
                    brought.entry(id).or_default().push(n);
                }
            }
        }
        for (id, answers) in brought {
            let behind = look(&id)?;
            // While the store looks at a record, that may be on its way
            // between its tables, and hasn't gone.
            if behind.is_none() && looking {
                continue;
            }
            self.log_behind(community, &id, behind.as_ref(), now);
            for n in answers {
                match &behind {
                    Some(behind) => followed.open[n].found(&id, behind),
                    None => followed.open[n].forget(&id),
                }
            }
        }
        Ok(())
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
        db.look_for(&first, id(1), Known::Already, waits).unwrap();
        answers.carried(&first, &id(11), carried(1), true);
        db.look_for(&second, id(2), Known::Already, waits).unwrap();
        answers.carried(&second, &id(12), carried(2), true);
        drop((first, second));
        assert!(settled(answers).is_empty());
        // The second's goes, and the first's waits on.
        answers.look_again(|r| Ok(*r == id(1))).unwrap();
        assert_eq!(settled(answers), [[key(2)]]);
        // What was in hand is stored: work of the same answer.
        answers.carried(&in_hand, &id(13), carried(3), true);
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
            answers.carried(a, &id(11), carried(1), true);
        }
        hand.had_a_bad_record();
        let bad = || anyhow::bail!("bad");
        assert!(db.look_for(&looked, id(3), Known::Already, bad).is_err());
        db.look_for(&waited, id(1), Known::Already, waits).unwrap();
        answers.refused(&id(1));
        let look = || {
            answers.refused(&id(2));
            waits()
        };
        db.look_for(&woken, id(2), Known::Already, look).unwrap();
        db.look_for(&good, id(1), Known::Already, || {
            Ok(Received::Stored { woke: 0 })
        })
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
            db.look_for(a, id(1), Known::Already, waits).unwrap();
            answers.carried(a, &id(author + 10), carried(author), true);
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
        answers.carried(&a, &id(11), carried(1), true);
        for _ in 0..2 {
            db.look_for(&a, id(1), Known::Already, waits).unwrap();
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
            answers.carried(a, &id(11), carried(1), true);
        }
        let look = || {
            round();
            answers.refused(&id(1));
            waits()
        };
        db.look_for(&woken, id(1), Known::Already, look).unwrap();
        let look = || {
            round();
            waits()
        };
        db.look_for(&waited, id(2), Known::Already, look).unwrap();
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
        db.look_for(&crowds, id(1), Known::Already, waits).unwrap();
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
        db.look_for(answer, id(n), Known::OnceWalked, stored)
            .unwrap();
        db.answers().carried(answer, &id(n), carried(n), true);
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
            answers.carried(a, &id(9), carried(9), true);
        }
        answers.carried(&beside, &id(5), carried(5), true);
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
            db.look_for(&a, id(1), Known::OnceWalked, walked_at_once)
                .unwrap();
            answers.carried(&a, &id(1), carried(1), true);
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
            answers.carried(&a, &id(9), carried(9), true);
            drop(a);
            walk(answers, &[(1, "valid"), (2, "waiting")], 1);
            assert!(settled_at(answers, CHECK_WAIT_MS - 1).is_empty());
            walk(answers, &[(2, late)], CHECK_WAIT_MS);
            let given = settled_at(answers, CHECK_WAIT_MS);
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
            db.look_for(a, its_own, Known::OnceWalked, stored).unwrap();
            answers.carried(a, &its_own, carried(2), true);
        }
        let open = answers.followed().open.len();
        assert_eq!(open, MAX_FOLLOWED);
        assert!(floods[0].is_bad() && !floods[1].is_bad());
        answers.carried(&floods[0], &id(9), carried(9), true);
        drop(floods);
        walk(answers, &[(1, "valid")], 1);
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled_at(answers, 1), [[key(1)]]);
    }

    /// The sponsorship `record`, by the author `n`, is stored of `answer`, and
    /// isn't decided.
    fn undecided(answers: &Answers, answer: &GetAnswer, record: ObjectId, n: u8) {
        answers.follow_apart(answer, record);
        let waits_for = Behind::Unknown(vec![id(99)]);
        answers.followed().of(answer).found(&record, &waits_for);
        answers.carried(answer, &record, carried(n), false);
    }

    /// Nothing waits for what's followed apart, and it's given by itself: once
    /// it's found valid, within half a day of when it was asked for, and once.
    /// One that fails isn't, and spoils nothing.
    #[test]
    fn what_is_followed_apart_is_given_by_itself() {
        let decided = |n: u8, behind: Behind, at: i64| {
            let answers = Answers::default();
            let a = answer();
            undecided(&answers, &a, id(1), 1);
            undecided(&answers, &a, id(2), 2);
            answers.carried(&a, &id(9), carried(9), true);
            drop(a);
            assert_eq!(settled_at(&answers, 1), [[key(9)]]);
            assert!(settled_at(&answers, at - 1).is_empty());
            answers.followed().open[0].found(&id(n), &behind);
            let given = settled_at(&answers, at);
            assert!(settled_at(&answers, at).is_empty());
            (given, answers.followed().open.len())
        };
        let last = CHECK_WAIT_MS - 1;
        assert_eq!(decided(1, Behind::Member, 2), (vec![vec![key(1)]], 1));
        assert_eq!(decided(2, Behind::Member, last), (vec![vec![key(2)]], 1));
        for behind in [Behind::Refused("bad".into()), Behind::Nobody] {
            assert_eq!(decided(1, behind, last), (vec![], 1));
        }
        // Then it's over, and the other isn't waited for either.
        let late = decided(1, Behind::Refused("bad".into()), CHECK_WAIT_MS);
        assert_eq!(late, (vec![], 0));
    }

    /// No more than so many records are followed apart. One more is work only
    /// if it's known to be as it's stored, and if it's known to be bad that
    /// spoils nothing either. When as many answers are followed as may be, one
    /// that only such a record is left of goes first.
    #[test]
    fn so_many_are_followed_apart_and_their_answers_go_first() {
        let (_dir, db) = store();
        let answers = db.answers();
        let honest = answer();
        voucher_came(&db, &honest, 1);
        drop(honest);
        for n in 0..MAX_APART {
            let a = answer();
            undecided(answers, &a, ObjectId::of(&n.to_le_bytes()), 2);
            drop(a);
            assert!(settled_at(answers, 1).is_empty());
        }
        let apart = || {
            let followed = answers.followed();
            followed.open.iter().map(|o| o.apart.len()).sum::<usize>()
        };
        assert_eq!(apart(), MAX_APART - 1, "an answer went for the last");
        let (last, more) = (answer(), answer());
        undecided(answers, &last, id(3), 3);
        assert_eq!(apart(), MAX_APART - 1, "and another for this");
        for n in [4, 5] {
            undecided(answers, &last, id(n), n);
        }
        assert_eq!(apart(), MAX_APART);
        let bad = Behind::Refused("bad".into());
        answers.followed().of(&last).found(&id(5), &bad);
        assert!(!last.is_bad());
        assert!(
            !answers
                .followed()
                .open
                .iter()
                .any(|o| o.apart.contains_key(&id(5)))
        );
        answers.carried(&more, &id(6), carried(6), true);
        drop((last, more));
        walk(answers, &[(1, "valid")], 1);
        answers.look_again(|_| Ok(false)).unwrap();
        assert_eq!(settled_at(answers, 1), [[key(1)], [key(6)]]);
    }
}
