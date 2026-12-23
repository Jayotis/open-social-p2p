//! Checking a subscription's founding record through several contacts
//! (ADR 0047, amended 2026-12-22, part 3).
//!
//! Kim pastes a community's code, which names up to 8 nodes. Her node asks
//! them for the community's founding record, one at a time, each from a
//! viewing endpoint and for 10 seconds at most. The first that serves a
//! record which passes its checks makes the subscription active. Until
//! then it's being checked, for 10 minutes at most.
//!
//! **Apart from the pull round.** These asks are made here, by one
//! scheduler for the whole node, and never in a pull round: a contact that
//! doesn't answer holds up no community's pull.
//!
//! **One ask at a time on the node, in turns.** The checks take turns, the
//! one that waited longest first. In a check, a contact not asked yet goes
//! before one asked again. A new subscription's contact not asked yet goes
//! before everything else, as a person is waiting for it. So a check with
//! many nodes to ask never has two asks in a row while another check has
//! one due.
//!
//! **It gives way.** An ask starts only when a viewing endpoint is free and
//! no pull, fetch or private view waits for one.
//!
//! **A new subscription's check** asks the contacts its owner gave, in the
//! order given. One that answers without the record, or with one that
//! fails, isn't asked again. One that was busy or didn't answer is asked
//! again no sooner than 3 minutes later, 4 times at most. It ends when a
//! contact serves the record, when 10 minutes have passed since the
//! request, or when the owner cancels, and by nothing else: with every
//! contact refusing it waits for the owner to add one. It takes 8 contacts
//! at most in its life, and 4 such checks run at once.
//!
//! **Cancelling is not leaving.** The owner's cancel ends a check and
//! nothing else. It and the taking of a record that a contact served keep
//! out of each other's way: the cancel comes first, and nothing of the
//! record is kept, or the record does, and the subscription is active and
//! stays. Leaving it is a request of its own, which her app asks her to
//! confirm.
//!
//! **A check after a pause for room** (item 9) is that of a subscription
//! whose founding record went with the pause. It asks the peers the
//! subscription kept, has no 10 minutes and no 4 asks, and ends when a
//! peer serves the record or the owner unsubscribes. A peer that didn't
//! answer is asked again no sooner than an hour later; one that answers
//! without the record has given part 2's sign; a lead that doesn't answer
//! uses a try.
//!
//! **What's kept.** What each contact did is held in memory while the
//! check runs, and for 10 minutes after it ended, for the owner to read.
//! Nothing of it is written down, and nothing is kept about any node that
//! asks this one. After a restart a check goes on with its first deadline
//! and asks its contacts afresh.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Result, bail, ensure};
use iroh::{EndpointAddr, EndpointId};
use osp_proto::{
    SignedObject,
    community::{COMMUNITY_ALPN, CommunityId, MAX_CODE_NODES},
    rpc::{
        CheckEnd, CommunityCheck, CommunitySubscription, ContactAnswer, ContactStatus,
        SubscriptionState,
    },
};
use tokio::sync::Notify;
use tracing::{debug, info};

use crate::{
    busy::is_busy,
    community::{NoRoomForFounding, Subscribing, network_wait},
    community_diag::{BusyPath, ConnKind},
    db::{community_peers::RETRY_AFTER_MS, now_ms, partners::Way, subscriptions::CHECKING_FOR_MS},
    node::Core,
    viewing::ViewingFor,
};

/// Longest one ask takes, connecting and answering together. Past it the
/// ask is cut and counts as no answer.
pub(crate) const ASK_WAIT: Duration = Duration::from_secs(10);

/// With the `sim` feature, the contacts a test keeps from answering, and
/// how long an ask of each takes in place of `ASK_WAIT` (`set_ask_wait`).
#[cfg(feature = "sim")]
static SHORTER_WAITS: Mutex<std::collections::BTreeMap<EndpointId, Duration>> =
    Mutex::new(std::collections::BTreeMap::new());

/// From now on an ask of `contact` takes `wait` at most, or with none as
/// long as a built node gives it. For a test that keeps `contact` from
/// answering, so each ask of it needn't cost 10 seconds. The others keep
/// theirs: beside a build, a live contact's answer has taken over half a
/// second, and a wait shortened for all would take that for silence.
#[cfg(feature = "sim")]
pub fn set_ask_wait(contact: EndpointId, wait: Option<Duration>) {
    let mut waits = SHORTER_WAITS.lock().unwrap_or_else(|e| e.into_inner());
    match wait {
        Some(wait) => waits.insert(contact, wait),
        None => waits.remove(&contact),
    };
}

/// Soonest a new subscription's contact that was busy or didn't answer is
/// asked again: the time between pull rounds.
pub(crate) const ASK_AGAIN_MS: i64 = 3 * 60 * 1000;

/// Most asks of one contact in a new subscription's check. A maximum, not
/// a number to reach.
pub(crate) const MAX_ASKS: u8 = 4;

/// Most contacts a new subscription's check takes in its life.
pub(crate) const MAX_CONTACTS: usize = MAX_CODE_NODES;

/// Most new subscriptions' checks at once. Another is refused.
pub(crate) const MAX_CHECKS: usize = 4;

/// Longest a subscribe request waits for its answer.
pub(crate) const REQUEST_WAIT: Duration = Duration::from_secs(20);

/// How long an ended check's answers are remembered, in memory.
const ENDED_KEPT_MS: i64 = CHECKING_FOR_MS;

/// Most ended checks remembered.
const MAX_ENDED: usize = 16;

/// How often the scheduler looks for an ask that has come due: while a
/// new subscription is checked, when a person may be waiting; while only
/// checks after a pause for room are open, whose asks are an hour apart;
/// and with none open. It's woken at once by a new check and by a contact
/// added.
const LOOK_EVERY: Duration = Duration::from_secs(1);
const LOOK_EVERY_RECOVERING: Duration = Duration::from_secs(15);
const LOOK_EVERY_IDLE: Duration = Duration::from_secs(60);

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// What the owner is told when a fifth check is asked for.
pub(crate) const TOO_MANY_CHECKS: &str = "this node is already checking 4 communities you \
     subscribed to: try again in a few minutes";

/// The node's checks, in memory.
pub(crate) struct Checks {
    state: Mutex<State>,
    /// Held for an ask, from choosing it to noting its answer: one at a
    /// time on the node.
    asking: tokio::sync::Mutex<()>,
    /// A check began or a contact was added: the scheduler looks at once.
    wake: Notify,
    /// Counts what happened to any check, for requests waiting on one.
    changed: tokio::sync::watch::Sender<u64>,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            asking: tokio::sync::Mutex::new(()),
            wake: Notify::new(),
            changed: tokio::sync::watch::channel(0).0,
        }
    }
}

#[derive(Default)]
struct State {
    open: Vec<Open>,
    /// Checks that ended, with when, oldest first.
    ended: VecDeque<(i64, CommunityCheck)>,
    /// Turns given so far: each ask takes the next.
    turns: u64,
    /// The UTC day the node's tries of leads were found spent.
    no_tries_day: Option<i64>,
    #[cfg(feature = "sim")]
    log: Vec<CheckAsk>,
}

/// One check under way.
struct Open {
    community: CommunityId,
    began_ms: i64,
    /// A new subscription's: when it ends without a record. None for a
    /// check after a pause for room.
    ends_ms: Option<i64>,
    /// A new subscription's contacts, in the order they're asked.
    contacts: Vec<Contact>,
    /// A check after a pause for room: when it last asked each peer.
    peers_asked: HashMap<EndpointId, i64>,
    /// The turn of its last ask.
    turn: u64,
}

struct Contact {
    endpoint: EndpointId,
    answer: ContactAnswer,
    asks: u8,
    /// When its last ask ended.
    last_ms: i64,
}

impl Contact {
    fn new(endpoint: EndpointId) -> Self {
        Self {
            endpoint,
            answer: ContactAnswer::NotAsked,
            asks: 0,
            last_ms: 0,
        }
    }
}

impl Open {
    fn recovery(&self) -> bool {
        self.ends_ms.is_none()
    }

    /// As its owner reads it at `now`.
    fn status(&self, ended: Option<CheckEnd>, now: i64) -> CommunityCheck {
        CommunityCheck {
            community: self.community,
            began_ms: self.began_ms,
            ends_ms: self.ends_ms,
            left_ms: match ended {
                Some(_) => None,
                None => self.ends_ms.map(|ends| (ends - now).max(0)),
            },
            contacts: self
                .contacts
                .iter()
                .map(|c| ContactStatus {
                    endpoint: c.endpoint,
                    answer: c.answer,
                    asks: c.asks,
                })
                .collect(),
            asked: if self.recovery() {
                self.peers_asked.len() as u32
            } else {
                self.contacts.iter().filter(|c| c.asks > 0).count() as u32
            },
            ended,
        }
    }
}

/// An ask the scheduler chose.
#[derive(Debug, Clone, Copy)]
struct Ask {
    community: CommunityId,
    to: EndpointId,
    of: AskOf,
}

/// Whom an ask is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AskOf {
    /// A contact of a new subscription's check.
    Contact,
    /// A reachable peer of a check after a pause for room.
    Reachable,
    /// A lead of one: the ask spends a try.
    Lead,
    /// A peer of one that wasn't carrying the community, due a recheck.
    Recheck,
}

/// What came of an ask.
enum Answer {
    Record(Box<SignedObject>, Option<u64>),
    Without,
    Busy,
    Silent,
}

/// One ask a check made, for tests: whom, when on the node's clock, and
/// how long it took.
#[cfg(feature = "sim")]
#[derive(Debug, Clone)]
pub struct CheckAsk {
    pub community: CommunityId,
    pub to: EndpointId,
    pub began_ms: i64,
    pub ended_ms: i64,
    pub took: Duration,
    pub answer: ContactAnswer,
}

impl Checks {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// Has the scheduler look now.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    /// The check of `community`: the one open, or the last that ended, if
    /// it's still remembered at `now`.
    pub(crate) fn status(&self, community: &CommunityId, now: i64) -> Option<CommunityCheck> {
        let state = self.lock();
        if let Some(open) = state.open.iter().find(|o| o.community == *community) {
            return Some(open.status(None, now));
        }
        state
            .ended
            .iter()
            .rev()
            .find(|(at, check)| check.community == *community && now - at < ENDED_KEPT_MS)
            .map(|(_, check)| check.clone())
    }

    /// The open check of `community`.
    pub(crate) fn open(&self, community: &CommunityId) -> Option<CommunityCheck> {
        self.lock()
            .open
            .iter()
            .find(|o| o.community == *community)
            .map(|o| o.status(None, now_ms()))
    }

    /// Begins a check, if none is open for `community`: a new
    /// subscription's, ending at `ends_ms`, or one after a pause for room.
    fn begin(&self, community: &CommunityId, began_ms: i64, ends_ms: Option<i64>) {
        let mut state = self.lock();
        if state.open.iter().any(|o| o.community == *community) {
            return;
        }
        state
            .ended
            .retain(|(_, check)| check.community != *community);
        state.open.push(Open {
            community: *community,
            began_ms,
            ends_ms,
            contacts: Vec::new(),
            peers_asked: HashMap::new(),
            // It has had no turn yet, so its first comes before the next
            // of any check that has.
            turn: 0,
        });
    }

    /// Adds `contact` to the new subscription's check open for
    /// `community`, after those it has; nothing if it has it already. A
    /// check after a pause for room asks the subscription's peers, of
    /// which the contact is now one: if it asked it lately, that's
    /// forgotten, so the node its owner names is asked next.
    fn add(&self, community: &CommunityId, contact: EndpointId) {
        let mut state = self.lock();
        let Some(open) = state.open.iter_mut().find(|o| o.community == *community) else {
            return;
        };
        if open.recovery() {
            open.peers_asked.remove(&contact);
        } else if !open.contacts.iter().any(|c| c.endpoint == contact) {
            open.contacts.push(Contact::new(contact));
        }
    }

    /// Ends the open check of `community` as `how`, and remembers what its
    /// contacts did.
    fn end(&self, community: &CommunityId, how: CheckEnd, now: i64) {
        let mut state = self.lock();
        let Some(at) = state.open.iter().position(|o| o.community == *community) else {
            return;
        };
        let open = state.open.remove(at);
        state
            .ended
            .retain(|(_, check)| check.community != *community);
        state.ended.push_back((now, open.status(Some(how), now)));
        while state.ended.len() > MAX_ENDED
            || state
                .ended
                .front()
                .is_some_and(|(at, _)| now - at >= ENDED_KEPT_MS)
        {
            state.ended.pop_front();
        }
        drop(state);
        self.changed();
    }

    /// How long the scheduler may sleep before it looks again.
    fn look_every(&self) -> Duration {
        let state = self.lock();
        if state.open.iter().any(|o| !o.recovery()) {
            LOOK_EVERY
        } else if state.open.is_empty() {
            LOOK_EVERY_IDLE
        } else {
            LOOK_EVERY_RECOVERING
        }
    }

    /// The asks made so far, oldest first.
    #[cfg(feature = "sim")]
    pub(crate) fn log(&self) -> Vec<CheckAsk> {
        self.lock().log.clone()
    }
}

impl Core {
    /// The owner's subscribe request (ADR 0047 §4.1; amended 2026-12-22,
    /// part 3). Active at once if the founding record is already here;
    /// otherwise checked through `contacts`, in the order given, until one
    /// serves it. Subscribing to an active one changes nothing, to a paused
    /// one resumes it, and to one being checked adds the contacts.
    ///
    /// It answers once the subscription is active, the check has ended or
    /// each contact has been asked once, and after `REQUEST_WAIT` whatever
    /// became of it: the check goes on by itself.
    pub(crate) async fn subscribe_community(
        &self,
        community: &CommunityId,
        contacts: &[EndpointId],
    ) -> Result<CommunitySubscription> {
        let mut given: Vec<EndpointId> = Vec::new();
        for contact in contacts {
            if !given.contains(contact) {
                given.push(*contact);
            }
        }
        ensure!(
            given.len() <= MAX_CONTACTS,
            "a subscription is checked through {MAX_CONTACTS} nodes at most"
        );
        self.not_own_media(&given)?;
        self.begin_subscribing(community, &given)?;
        if self.subscription_state(community)? == Some(SubscriptionState::Checking) {
            self.checks.wake();
            self.first_asks(community, &given).await?;
        }
        // Not while a contact's answer is being taken in, or a check ended:
        // what's said is what came of it.
        let _held = self.subscribing();
        let Some(sub) = self.db.subscription(community)? else {
            match self
                .checks
                .status(community, now_ms())
                .and_then(|c| c.ended)
            {
                Some(CheckEnd::NoRoom) => {
                    bail!("no room in the community budget to subscribe")
                }
                Some(CheckEnd::Cancelled) => bail!("the check was cancelled"),
                Some(CheckEnd::TimedOut) => {
                    bail!("no node served its founding record in 10 minutes")
                }
                // From another of her devices, before this was answered.
                Some(CheckEnd::Subscribed) | None => bail!("you unsubscribed from it meanwhile"),
            }
        };
        let budget = self.community_budget(now_ms())?;
        self.show_subscription(sub, &budget)
    }

    /// What a subscribe request changes before anything is asked: the
    /// subscription active, resumed or being checked, and its contacts
    /// taken.
    fn begin_subscribing(&self, community: &CommunityId, given: &[EndpointId]) -> Result<()> {
        let held = self.subscribing();
        match self.subscription_state(community)? {
            Some(SubscriptionState::Active) => {}
            Some(SubscriptionState::Paused) => self.resume_subscription(community, &held)?,
            was @ (None | Some(SubscriptionState::Checking)) => {
                let founded = self.db.community_founded(community)?;
                if was.is_none() && !founded {
                    ensure!(
                        !given.is_empty(),
                        "name a node to reach the community through: \
                         its founding record isn't on this node"
                    );
                    ensure!(self.new_checks()? < MAX_CHECKS, "{TOO_MANY_CHECKS}");
                }
                self.room_for_contacts(community, given)?;
                // A former subscription's remains: it catches up before it
                // shows anything (§4.5).
                self.db.subscribe_again(community)?;
                // No reactivation until a peer's membership list is read.
                self.db.begin_rejoining(community)?;
                if founded {
                    self.activate_subscription(community, &held)?;
                } else {
                    self.db.begin_subscription(community, now_ms())?;
                    self.open_check(community, &held)?;
                }
            }
        }
        // The owner's contacts are always taken (§4.2), and kept as its
        // contacts once it's active.
        for contact in given {
            self.db.add_contact(community, contact, now_ms())?;
            self.checks.add(community, *contact);
        }
        Ok(())
    }

    /// The owner adds a contact for a community subscribed to (ADR 0047
    /// §4.2), taken whatever a referral said of it. For one being checked
    /// it's asked next, ahead of any contact waiting to be asked again.
    /// It's kept among the community's contacts, 8 at most (part 4).
    pub(crate) fn add_community_contact(
        &self,
        community: &CommunityId,
        endpoint: EndpointId,
    ) -> Result<()> {
        let held = self.subscribing();
        let state = self.subscription_state(community)?;
        ensure!(state.is_some(), "not subscribed to that community");
        self.not_own_media(&[endpoint])?;
        if state == Some(SubscriptionState::Checking) {
            // After a restart its check may not be open yet.
            self.open_check(community, &held)?;
            self.room_for_contacts(community, &[endpoint])?;
        }
        if !self.db.add_contact(community, &endpoint, now_ms())? {
            // Tried now, as she asked, and not kept for later: she removes
            // one of the 8 to keep another (part 4).
            info!(
                "community {} has its {MAX_CONTACTS} contacts: {} is tried, and not kept",
                community.fmt_short(),
                endpoint.fmt_short()
            );
        }
        self.checks.add(community, endpoint);
        self.checks.wake();
        self.checks.changed();
        Ok(())
    }

    /// The owner cancels the new subscription's check of `community`:
    /// nothing is left. False if there's none, as for a subscription that
    /// is active, paused, or checked after a pause for room: those are
    /// unsubscribed from, and this leaves them as they are.
    pub(crate) fn cancel_check(&self, community: &CommunityId) -> Result<bool> {
        // Not while a record a contact served is being taken: then the
        // subscription is active before this looks, and stays.
        let held = self.subscribing();
        // Opened first if a restart left it unopened, so what's remembered
        // of it names its contacts.
        self.open_check(community, &held)?;
        if !self.db.drop_checking(community)? {
            return Ok(false);
        }
        self.checks.end(community, CheckEnd::Cancelled, now_ms());
        info!(%community, "the owner cancelled the check: not subscribed");
        Ok(true)
    }

    /// The check of `community`, open or lately ended, as its owner reads
    /// it.
    pub(crate) fn community_check(
        &self,
        community: &CommunityId,
    ) -> Result<Option<CommunityCheck>> {
        self.open_checks(&self.subscribing())?;
        Ok(self.checks.status(community, now_ms()))
    }

    /// For a subscription being checked after a pause for room: how many
    /// nodes the check has asked, if nobody is left to ask. Its carrying
    /// peers and its leads are gone, so only a contact its owner adds can
    /// bring the community back.
    pub(crate) fn nobody_to_ask(&self, community: &CommunityId) -> Result<Option<u32>> {
        if !self.db.catching_up(community)?
            || !self.db.carrying_peers(community)?.is_empty()
            || !self.db.potential_peers(community)?.is_empty()
        {
            return Ok(None);
        }
        Ok(Some(self.checks.open(community).map_or(0, |c| c.asked)))
    }

    fn not_own_media(&self, contacts: &[EndpointId]) -> Result<()> {
        let own = self
            .endpoints
            .as_ref()
            .and_then(|e| e.media.as_ref())
            .map(|m| m.endpoint.id());
        ensure!(
            own.is_none_or(|own| !contacts.contains(&own)),
            "that's your own node's code"
        );
        Ok(())
    }

    /// How many new subscriptions are being checked.
    fn new_checks(&self) -> Result<usize> {
        let mut checks = 0;
        for sub in self.db.subscriptions()? {
            if sub.state == SubscriptionState::Checking && !self.db.catching_up(&sub.community)? {
                checks += 1;
            }
        }
        Ok(checks)
    }

    /// Refuses contacts that would take a new subscription's check past
    /// the 8 of its life.
    fn room_for_contacts(&self, community: &CommunityId, contacts: &[EndpointId]) -> Result<()> {
        let Some(check) = self.checks.open(community) else {
            return Ok(());
        };
        if check.ends_ms.is_none() {
            return Ok(());
        }
        let new = contacts
            .iter()
            .filter(|c| !check.contacts.iter().any(|has| has.endpoint == **c))
            .count();
        ensure!(
            check.contacts.len() + new <= MAX_CONTACTS,
            "this check has had {} of its {MAX_CONTACTS} nodes: cancel it and subscribe \
             again to try others",
            check.contacts.len()
        );
        Ok(())
    }

    /// Opens the check of `community` in memory if its subscription is
    /// being checked and none is open: on subscribing, and after a restart,
    /// with its first deadline and the contacts the database kept. With
    /// `subscribing` held, so it doesn't end meanwhile.
    fn open_check(&self, community: &CommunityId, _held: &Subscribing<'_>) -> Result<()> {
        let Some(sub) = self.db.subscription(community)? else {
            return Ok(());
        };
        if sub.state != SubscriptionState::Checking || self.checks.open(community).is_some() {
            return Ok(());
        }
        if self.db.catching_up(community)? {
            let began = self.db.resumed_ms(community)?.unwrap_or(sub.since_ms);
            self.checks.begin(community, began, None);
        } else {
            self.checks.begin(
                community,
                sub.since_ms,
                Some(sub.since_ms + CHECKING_FOR_MS),
            );
            for contact in self.db.contacts(community)? {
                self.checks.add(community, contact);
            }
        }
        self.checks.changed();
        Ok(())
    }

    /// Brings the checks in memory in line with the subscriptions: opens
    /// one for each being checked, and drops those whose subscription is no
    /// longer. With `subscribing` held, so one whose subscription is
    /// changing has its end noted first.
    pub(crate) fn open_checks(&self, held: &Subscribing<'_>) -> Result<()> {
        let checking: BTreeSet<CommunityId> = self
            .db
            .subscriptions()?
            .into_iter()
            .filter(|s| s.state == SubscriptionState::Checking)
            .map(|s| s.community)
            .collect();
        let dropped = {
            let mut state = self.checks.lock();
            let before = state.open.len();
            state.open.retain(|o| checking.contains(&o.community));
            before != state.open.len()
        };
        if dropped {
            self.checks.changed();
        }
        for community in &checking {
            self.open_check(community, held)?;
        }
        Ok(())
    }

    /// Ends the new subscriptions' checks whose 10 minutes have passed at
    /// `now`.
    fn expire_checks(&self, now: i64) -> Result<()> {
        let _held = self.subscribing();
        for community in self.db.expire_checking(now)? {
            self.checks.end(&community, CheckEnd::TimedOut, now);
            info!(
                "no node served the founding record of community {} in 10 minutes: \
                 not subscribed",
                community.fmt_short()
            );
        }
        Ok(())
    }

    /// Waits for the subscribe request's answer: the subscription is no
    /// longer being checked, or each of `given` has been asked once, or
    /// `REQUEST_WAIT` has passed.
    async fn first_asks(&self, community: &CommunityId, given: &[EndpointId]) -> Result<()> {
        let until = tokio::time::Instant::now() + REQUEST_WAIT;
        let mut changed = self.checks.changed.subscribe();
        loop {
            changed.borrow_and_update();
            if self.subscription_state(community)? != Some(SubscriptionState::Checking) {
                return Ok(());
            }
            let asked = {
                let state = self.checks.lock();
                state
                    .open
                    .iter()
                    .find(|o| o.community == *community)
                    .is_none_or(|open| {
                        given.iter().all(|g| {
                            open.peers_asked.contains_key(g)
                                || open.contacts.iter().any(|c| c.endpoint == *g && c.asks > 0)
                        })
                    })
            };
            if asked {
                return Ok(());
            }
            if tokio::time::timeout_at(until, changed.changed())
                .await
                .is_err()
            {
                return Ok(());
            }
        }
    }

    /// Makes every ask that is due now, one at a time, and ends the checks
    /// whose 10 minutes have passed. True if a check is still open. The
    /// scheduler's loop calls it; a test may too, to have what is due made
    /// before it goes on.
    pub(crate) async fn run_checks(&self) -> Result<bool> {
        loop {
            let _one = self.checks.asking.lock().await;
            self.open_checks(&self.subscribing())?;
            let now = now_ms();
            self.expire_checks(now)?;
            let Some(ask) = self.next_ask(now)? else {
                return Ok(!self.checks.lock().open.is_empty());
            };
            if !self.ask(ask).await? {
                // No viewing endpoint is free, or something waits for one:
                // the ask gives way, and its turn comes at the next look.
                return Ok(true);
            }
        }
    }

    /// The ask whose turn it is at `now`, if any is due.
    fn next_ask(&self, now: i64) -> Result<Option<Ask>> {
        // What each check could ask now: one not asked yet in it, and one
        // to ask again.
        let open: Vec<(CommunityId, bool, u64)> = self
            .checks
            .lock()
            .open
            .iter()
            .map(|o| (o.community, o.recovery(), o.turn))
            .collect();
        let mut due: Vec<(u64, bool, Option<Ask>, Option<Ask>)> = Vec::new();
        for (community, recovery, turn) in open {
            let (first, again) = if recovery {
                self.recovery_asks(&community, now)?
            } else {
                self.contact_asks(&community, now)
            };
            if first.is_some() || again.is_some() {
                due.push((turn, recovery, first, again));
            }
        }
        // A new subscription's contact not asked yet goes before all else.
        // Then the checks in turn, the one that waited longest first, each
        // with a first ask before one made again.
        due.sort_by_key(|(turn, _, _, _)| *turn);
        let waiting = due
            .iter()
            .find(|(_, recovery, first, _)| !recovery && first.is_some())
            .or(due.first());
        Ok(waiting.and_then(|(_, _, first, again)| first.or(*again)))
    }

    /// What a new subscription's check could ask at `now`: its first
    /// contact not asked yet, and the one whose last ask is oldest among
    /// those to ask again.
    fn contact_asks(&self, community: &CommunityId, now: i64) -> (Option<Ask>, Option<Ask>) {
        let state = self.checks.lock();
        let Some(open) = state.open.iter().find(|o| o.community == *community) else {
            return (None, None);
        };
        let ask = |c: &Contact| Ask {
            community: *community,
            to: c.endpoint,
            of: AskOf::Contact,
        };
        let first = open.contacts.iter().find(|c| c.asks == 0).map(ask);
        let again = open
            .contacts
            .iter()
            .filter(|c| {
                matches!(c.answer, ContactAnswer::NoAnswer | ContactAnswer::Busy)
                    && c.asks > 0
                    && c.asks < MAX_ASKS
                    && now - c.last_ms >= ASK_AGAIN_MS
            })
            .min_by_key(|c| c.last_ms)
            .map(ask);
        (first, again)
    }

    /// What a check after a pause for room could ask at `now`: its
    /// reachable peers that carry the community and didn't fail to answer
    /// in the last hour, its leads due a try, and its peers due a recheck;
    /// none that is busy, and none this check asked in the last hour.
    fn recovery_asks(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<(Option<Ask>, Option<Ask>)> {
        let mut peers: Vec<(EndpointId, AskOf)> = Vec::new();
        for peer in self.db.reachable_ready(community, now)? {
            peers.push((peer, AskOf::Reachable));
        }
        let no_tries = self.checks.lock().no_tries_day == Some(now.div_euclid(DAY_MS));
        if !no_tries {
            for peer in self.db.potential_due(community, now)? {
                peers.push((peer, AskOf::Lead));
            }
        }
        for peer in self.db.rechecks_due(community, now)? {
            if !peers.iter().any(|(p, _)| *p == peer) {
                peers.push((peer, AskOf::Recheck));
            }
        }
        peers.retain(|(peer, _)| !self.busy.waiting(peer, now));
        let state = self.checks.lock();
        let Some(open) = state.open.iter().find(|o| o.community == *community) else {
            return Ok((None, None));
        };
        let ask = |(to, of): &(EndpointId, AskOf)| Ask {
            community: *community,
            to: *to,
            of: *of,
        };
        let first = peers
            .iter()
            .find(|(p, _)| !open.peers_asked.contains_key(p))
            .map(ask);
        let again = peers
            .iter()
            .filter(|(p, _)| {
                open.peers_asked
                    .get(p)
                    .is_some_and(|last| now - last >= RETRY_AFTER_MS)
            })
            .min_by_key(|(p, _)| open.peers_asked[p])
            .map(ask);
        Ok((first, again))
    }

    /// Makes `ask` and notes what came of it. False if it gave way: no
    /// viewing endpoint was free, or something else waited for one.
    async fn ask(&self, ask: Ask) -> Result<bool> {
        let Ask { community, to, of } = ask;
        let Some(lease) = self
            .viewing
            .lease_giving_way(ViewingFor::Peer(to), || self.viewing_endpoint())
            .await?
        else {
            debug!("a check's ask waits for a viewing endpoint");
            return Ok(false);
        };
        let began_ms = now_ms();
        let turn = {
            let mut state = self.checks.lock();
            state.turns += 1;
            let turn = state.turns;
            if let Some(open) = state.open.iter_mut().find(|o| o.community == community) {
                open.turn = turn;
                if open.recovery() {
                    open.peers_asked.insert(to, began_ms);
                }
            }
            turn
        };
        debug!(
            turn,
            ?of,
            "asking {} for the founding record",
            to.fmt_short()
        );
        match of {
            // A try of a lead is one of the node's for the day. With none
            // left, no lead is asked until tomorrow.
            AskOf::Lead if !self.db.note_try(&community, &to, began_ms)? => {
                self.checks.lock().no_tries_day = Some(began_ms.div_euclid(DAY_MS));
                debug!("the node's tries for today are used up");
                return Ok(true);
            }
            AskOf::Recheck => self.db.note_recheck(&community, &to, began_ms)?,
            _ => {}
        }
        let began = tokio::time::Instant::now();
        let asked = async {
            let conn = self
                .measured_connect(
                    ConnKind::Pull,
                    lease
                        .inner
                        .endpoint
                        .connect(EndpointAddr::new(to), COMMUNITY_ALPN),
                )
                .await?;
            let found = self.founding_over(&conn, &community, to).await;
            conn.close(0u32.into(), b"done");
            found
        };
        let wait = network_wait(ASK_WAIT);
        #[cfg(feature = "sim")]
        let wait = {
            let waits = SHORTER_WAITS.lock().unwrap_or_else(|e| e.into_inner());
            waits.get(&to).copied().unwrap_or(wait)
        };
        // One wait for connecting and answering together: a contact that
        // connects and says nothing, or answers a byte at a time, is cut.
        let answer = match tokio::time::timeout(wait, asked).await {
            Err(_) => Answer::Silent,
            Ok(Err(e)) if is_busy(&e) => Answer::Busy,
            Ok(Err(e)) => {
                debug!(
                    "the founding record of {} didn't come from {}: {e:#}",
                    community.fmt_short(),
                    to.fmt_short()
                );
                Answer::Silent
            }
            Ok(Ok((Some(obj), request))) => Answer::Record(Box::new(obj), request),
            Ok(Ok((None, _))) => Answer::Without,
        };
        drop(lease);
        let took = began.elapsed();
        // Held from reading the state until all that comes of the answer is
        // noted. So the owner's cancel comes before it all or after it, and
        // her requests read it whole.
        let held = self.subscribing();
        let answer = if of == AskOf::Contact {
            self.contact_answered(&community, to, answer, &held)?
        } else {
            self.peer_answered(&community, to, of, answer, &held)?
        };
        #[cfg(feature = "sim")]
        self.checks.lock().log.push(CheckAsk {
            community,
            to,
            began_ms,
            ended_ms: now_ms(),
            took,
            answer,
        });
        drop(held);
        debug!(?answer, ?took, "{} was asked", to.fmt_short());
        self.checks.changed();
        Ok(true)
    }

    /// Notes what a new subscription's contact did. A record that passes
    /// makes the subscription active and ends the check; nothing else ends
    /// it.
    fn contact_answered(
        &self,
        community: &CommunityId,
        to: EndpointId,
        answer: Answer,
        held: &Subscribing<'_>,
    ) -> Result<ContactAnswer> {
        let now = now_ms();
        // The owner may have cancelled while it was asked, or the 10
        // minutes passed: then nothing is made of the answer, and nothing
        // it sent is kept.
        let checking = self.subscription_state(community)? == Some(SubscriptionState::Checking);
        let mut end = None;
        let answer = match answer {
            Answer::Record(obj, request) if checking => {
                match self.store_founding(community, &obj, to, request) {
                    Ok(new) => match self.activate_subscription(community, held) {
                        Ok(()) => {
                            self.founding_served(community, to, &obj, new)?;
                            end = Some(CheckEnd::Subscribed);
                            ContactAnswer::Served
                        }
                        Err(e) => {
                            // No room for it: the subscription wasn't made,
                            // and nothing of it is left.
                            info!("community {}: {e:#}", community.fmt_short());
                            self.db.forget_rejoining(community)?;
                            end = Some(CheckEnd::NoRoom);
                            ContactAnswer::Served
                        }
                    },
                    // It passed, and the budget has no room even for it:
                    // no other contact's would fit either.
                    Err(e) if e.is::<NoRoomForFounding>() => {
                        info!("community {}: {e:#}; not subscribed", community.fmt_short());
                        self.db.drop_checking(community)?;
                        end = Some(CheckEnd::NoRoom);
                        ContactAnswer::Served
                    }
                    Err(e) => {
                        info!(
                            "the founding record of community {} from {} failed: {e:#}",
                            community.fmt_short(),
                            to.fmt_short()
                        );
                        ContactAnswer::BadRecord
                    }
                }
            }
            Answer::Record(..) | Answer::Silent => ContactAnswer::NoAnswer,
            Answer::Without => ContactAnswer::NotServing,
            Answer::Busy => ContactAnswer::Busy,
        };
        {
            let mut state = self.checks.lock();
            if let Some(contact) = state
                .open
                .iter_mut()
                .find(|o| o.community == *community)
                .and_then(|o| o.contacts.iter_mut().find(|c| c.endpoint == to))
            {
                contact.answer = answer;
                contact.asks = contact.asks.saturating_add(1);
                contact.last_ms = now;
            }
        }
        if let Some(how) = end {
            self.checks.end(community, how, now);
        }
        Ok(answer)
    }

    /// Notes what a peer of a check after a pause for room did, as a pull
    /// would: a record that passes makes the subscription active again; an
    /// answer without it is part 2's sign; a lead that didn't answer has
    /// used a try; a reachable peer that didn't isn't asked for an hour.
    fn peer_answered(
        &self,
        community: &CommunityId,
        to: EndpointId,
        of: AskOf,
        answer: Answer,
        held: &Subscribing<'_>,
    ) -> Result<ContactAnswer> {
        let now = now_ms();
        let lead = of == AskOf::Lead;
        // As for a contact: the owner may have left it meanwhile, and what
        // she left isn't made active again.
        let checking = self.subscription_state(community)? == Some(SubscriptionState::Checking);
        let unanswered = |busy: bool| -> Result<()> {
            if busy {
                self.note_busy(to, if lead { BusyPath::Try } else { BusyPath::Pull });
            }
            if lead {
                self.try_failed(community, &to, busy)?;
            } else if !busy {
                self.db.note_unanswered(community, &to, now)?;
            }
            Ok(())
        };
        let answer = match answer {
            Answer::Record(obj, request) if checking => {
                match self.store_founding(community, &obj, to, request) {
                    Ok(new) => {
                        self.note_not_busy(&to);
                        match self.activate_subscription(community, held) {
                            Ok(()) => {
                                self.founding_served(community, to, &obj, new)?;
                                self.checks.end(community, CheckEnd::Subscribed, now);
                            }
                            Err(e) => info!("community {}: {e:#}", community.fmt_short()),
                        }
                        ContactAnswer::Served
                    }
                    // It passed and found no room: nothing against the
                    // peer, which is asked again in its turn.
                    Err(e) if e.is::<NoRoomForFounding>() => {
                        self.note_not_busy(&to);
                        info!("community {}: {e:#}", community.fmt_short());
                        ContactAnswer::Served
                    }
                    Err(e) => {
                        info!(
                            "the founding record of community {} from {} failed: {e:#}",
                            community.fmt_short(),
                            to.fmt_short()
                        );
                        unanswered(false)?;
                        ContactAnswer::BadRecord
                    }
                }
            }
            Answer::Record(..) => ContactAnswer::NoAnswer,
            Answer::Without => {
                self.note_not_busy(&to);
                self.note_not_carrying(community, &to)?;
                ContactAnswer::NotServing
            }
            Answer::Busy => {
                unanswered(true)?;
                ContactAnswer::Busy
            }
            Answer::Silent => {
                unanswered(false)?;
                ContactAnswer::NoAnswer
            }
        };
        // It shows as unavailable while none of its peers serves it (§4.5).
        if checking {
            crate::community_copies::mark(
                &self.community_room.unanswered,
                community,
                answer != ContactAnswer::Served,
            );
        }
        Ok(answer)
    }

    /// `peer` served the founding record that made the subscription
    /// active: it's reachable, and if this node lacked the record, that's
    /// work for the partner record and for the day (ADR 0048 §5.1). Served
    /// to a node that held it, it's credited nothing.
    fn founding_served(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        obj: &SignedObject,
        new: bool,
    ) -> Result<()> {
        // Cancelled or ended meanwhile: nothing is made of it.
        if !self.db.subscription_active(community)? {
            return Ok(());
        }
        self.db.note_served(community, &peer, now_ms())?;
        if new {
            let bytes = serde_json::to_vec(obj)?.len() as u64;
            self.db
                .credit_partner(community, &peer, &peer, Way::ServedMe, bytes, now_ms())?;
            self.note_work(community, peer, BTreeSet::from([obj.signer()]))?;
        }
        Ok(())
    }
}

/// The scheduler: makes the checks' asks as they come due, for as long as
/// the node runs. It compares times with the node's clock at each look
/// and sleeps until nothing.
pub(crate) async fn checks_loop(core: Arc<Core>) {
    loop {
        if let Err(e) = core.run_checks().await {
            debug!("checking subscriptions failed: {e:#}");
        }
        tokio::select! {
            () = core.checks.wake.notified() => {}
            () = tokio::time::sleep(core.checks.look_every()) => {}
        }
    }
}
