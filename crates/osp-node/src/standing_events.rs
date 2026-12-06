//! The standing event log, for the measured run of ADR 0048 §5.6 (`osp-sim`).
//!
//! With `SimSettings::record_standing_events`, a node keeps, as they
//! happen, the facts the harness needs to judge for itself whether the work
//! it credited was work the rules allow: what it asked peers for, what came
//! and what became of it, the work it noted, its questions about each day's
//! worker, each day credited or taken away and why, the vouchers it signed,
//! its walks, and every change in the standing it derives. The harness
//! takes them with `Node::take_standing_events`.
//!
//! Nothing here decides anything: a node behaves the same with the log on
//! or off. Off, which is always so outside `osp-sim`, each place that
//! would log costs one check of a flag.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::{BlobHash, ObjectId, Payload, SignedObject, community::CommunityId};

use crate::{
    community::Received,
    db::{community_standing::Refreshed, community_walk::WalkStep, now_ms},
    node::Core,
};

/// What became of a community record a peer sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameAs {
    /// Checked and stored, with the records it woke.
    Stored { woke: usize },
    /// Already stored, or already waiting.
    Had,
    /// Waiting for records it names.
    Waiting,
    /// Would have waited, but too many wait already.
    Dropped,
    /// No room in its community.
    NoRoom { essential: bool },
    /// Not kept: a voucher nothing here needs.
    Unneeded,
    /// Refused by the checking path, with why.
    Refused(String),
}

/// What became of an item of work noted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Noted {
    /// Credited at once, from the endpoint's kept assignment.
    Credited,
    /// Not credited: the kept assignment's worker is one of its authors.
    OwnWork,
    /// Waiting for the endpoint's assignment.
    Waiting,
    /// Not kept: the endpoint-day already waits with as many author sets
    /// as it may.
    SetsFull,
    /// Nothing: the endpoint's work doesn't count here now.
    Blocked,
    /// Nothing: its kept assignment is no longer used.
    Stopped,
}

/// What became of a day assignment that checked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakenAs {
    Kept { credited: bool },
    Same,
    Conflict,
    Declined,
    Stopped,
}

/// Why a credited day went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// Its endpoint sent bad data in the community.
    BadData,
    /// Its endpoint changed its day assignment here.
    Conflict,
    /// The community's 1,000 subjects: the one with the fewest days went.
    Bound,
    /// Older than the 30 days kept.
    Age,
}

/// One event, at `at_ms` on the test clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StandingEvent {
    /// This node asked `peer` for these records of `community`, a `get`.
    Asked {
        community: CommunityId,
        peer: EndpointId,
        ids: Vec<ObjectId>,
        at_ms: i64,
    },
    /// A community record `peer` sent, asked for or not, and what became
    /// of it. Its community and author are as it claims, if it parses.
    Came {
        peer: EndpointId,
        id: ObjectId,
        community: Option<CommunityId>,
        kind: Option<String>,
        author: PublicKey,
        came_as: CameAs,
        at_ms: i64,
    },
    /// A community file this node fetched, complete and checked, with the
    /// bytes each endpoint sent.
    FileDone {
        community: CommunityId,
        blob: BlobHash,
        sources: Vec<(EndpointId, u64)>,
        at_ms: i64,
    },
    /// An endpoint sent bytes of a file not matching their hash.
    BadData {
        endpoint: EndpointId,
        blob: BlobHash,
        communities: Vec<CommunityId>,
        at_ms: i64,
    },
    /// An item of work noted from `endpoint` on `day`, its authors, and
    /// what became of it.
    WorkNoted {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        authors: Vec<PublicKey>,
        noted: Noted,
        at_ms: i64,
    },
    /// Waiting endpoint-days pushed out by the bounds on waiting work.
    Displaced {
        community: CommunityId,
        endpoint: String,
        day: i64,
        at_ms: i64,
    },
    /// An endpoint-day that waited for its assignment until too late.
    Expired {
        community: CommunityId,
        endpoint: String,
        day: i64,
        at_ms: i64,
    },
    /// `worker` asked of an endpoint for one community and day.
    WorkerAsked {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        at_ms: i64,
    },
    /// No answer, or one that didn't check out.
    WorkerFailed {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        why: String,
        refused: bool,
        at_ms: i64,
    },
    /// An answer that checked out, naming `worker`, and what became of it.
    WorkerTaken {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        worker: PublicKey,
        taken_as: TakenAs,
        at_ms: i64,
    },
    /// A day credited to `subject`, from `endpoint` (empty for a
    /// fixture's work). `new_day` if the subject had no row for the day
    /// before; `source_kept` if the endpoint was kept as one of the row's
    /// sources (at most 4).
    Credited {
        community: CommunityId,
        subject: PublicKey,
        day: i64,
        endpoint: String,
        new_day: bool,
        source_kept: bool,
        at_ms: i64,
    },
    /// A credited day gone.
    Removed {
        community: CommunityId,
        subject: PublicKey,
        day: i64,
        removal: Removal,
        at_ms: i64,
    },
    /// An endpoint whose work doesn't count here until `until_ms`.
    Blocked {
        community: CommunityId,
        endpoint: EndpointId,
        until_ms: i64,
        removal: Removal,
        at_ms: i64,
    },
    /// A membership voucher this node's owner signed.
    VoucherSigned {
        community: CommunityId,
        id: ObjectId,
        subject: PublicKey,
        renews: Option<ObjectId>,
        issuer_basis: osp_proto::standing::IssuerBasis,
        at_ms: i64,
    },
    /// One batch of walking a community's vouchers, and how long it took:
    /// each verdict reached, as `valid`, `waiting` or `refused` with why.
    Walked {
        community: CommunityId,
        verdicts: Vec<(ObjectId, &'static str, Option<String>)>,
        more: bool,
        took_ms: u64,
        at_ms: i64,
    },
    /// A change in the standing this node derives for `identity`: the
    /// row before (None if it had none) and after (None if it went), as
    /// `level status status_ms office link_pending next_change_ms`.
    StandingChanged {
        community: CommunityId,
        identity: String,
        before: Option<String>,
        after: Option<String>,
        at_ms: i64,
    },
}

/// The log, kept by the node's database so the work tables' writes can
/// add to it once they're committed.
#[derive(Debug, Default)]
pub(crate) struct EventLog {
    on: AtomicBool,
    events: Mutex<Vec<StandingEvent>>,
    /// Each community's standing rows as last logged, to log only what
    /// changed. Empty after a restart, so a restarted node's first refresh
    /// logs every row as new.
    standing: Mutex<HashMap<CommunityId, BTreeMap<String, String>>>,
}

impl EventLog {
    pub(crate) fn set(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    pub(crate) fn on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// Keeps `event`, if the log is on.
    pub(crate) fn push(&self, event: impl FnOnce() -> StandingEvent) {
        if self.on() {
            self.lock().push(event());
        }
    }

    /// Keeps what one write collected, once it's committed.
    pub(crate) fn keep(&self, batch: Batch) {
        if !batch.events.is_empty() {
            self.lock().extend(batch.events);
        }
    }

    pub(crate) fn take(&self) -> Vec<StandingEvent> {
        std::mem::take(&mut *self.lock())
    }

    /// A batch for one write, collecting only if the log is on.
    pub(crate) fn batch(&self) -> Batch {
        Batch {
            on: self.on(),
            events: Vec::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<StandingEvent>> {
        self.events.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What one transaction changed, kept only once it commits.
#[derive(Debug)]
pub(crate) struct Batch {
    pub on: bool,
    events: Vec<StandingEvent>,
}

impl Batch {
    pub(crate) fn push(&mut self, event: impl FnOnce() -> StandingEvent) {
        if self.on {
            self.events.push(event());
        }
    }
}

impl Core {
    /// Logs that this node asked `peer` for `ids` of `community`.
    pub(crate) fn log_asked(&self, community: &CommunityId, peer: EndpointId, ids: &[ObjectId]) {
        self.db.standing_log().push(|| StandingEvent::Asked {
            community: *community,
            peer,
            ids: ids.to_vec(),
            at_ms: now_ms(),
        });
    }

    /// Logs a record `peer` sent and what became of it.
    pub(crate) fn log_came(
        &self,
        peer: EndpointId,
        obj: &SignedObject,
        received: &Result<Received>,
    ) {
        self.db.standing_log().push(|| {
            let record = match obj.stored_payload() {
                Ok(Payload::Community(record)) => Some(record),
                _ => None,
            };
            StandingEvent::Came {
                peer,
                id: obj.id(),
                community: record.as_ref().map(|r| r.community_of(obj.id())),
                kind: record.as_ref().map(|r| r.body.kind().to_string()),
                author: obj.signer(),
                came_as: match received {
                    Ok(Received::Stored { woke }) => CameAs::Stored { woke: *woke },
                    Ok(Received::Had) => CameAs::Had,
                    Ok(Received::Waiting { .. }) => CameAs::Waiting,
                    Ok(Received::Dropped) => CameAs::Dropped,
                    Ok(Received::NoRoom { essential }) => CameAs::NoRoom {
                        essential: *essential,
                    },
                    Ok(Received::Unneeded) => CameAs::Unneeded,
                    Err(e) => CameAs::Refused(format!("{e:#}")),
                },
                at_ms: now_ms(),
            }
        });
    }

    /// One batch of `community`'s voucher walks, logged.
    pub(crate) fn walk_logged(&self, community: &CommunityId) -> Result<WalkStep> {
        let started = Instant::now();
        let walked = self
            .db
            .walk_vouchers(community, osp_proto::standing::WALK_BATCH, now_ms())?;
        self.db.standing_log().push(|| StandingEvent::Walked {
            community: *community,
            verdicts: walked.verdicts.clone(),
            more: walked.more,
            took_ms: started.elapsed().as_millis() as u64,
            at_ms: now_ms(),
        });
        Ok(walked)
    }

    /// Brings `community`'s standing up to now, logging every row that
    /// changed.
    pub(crate) fn refresh_logged(&self, community: &CommunityId) -> Result<Refreshed> {
        let log = self.db.standing_log();
        let now = now_ms();
        let done = self.db.refresh_standing(community, now)?;
        if !log.on() {
            return Ok(done);
        }
        let mut last = log.standing.lock().unwrap_or_else(|e| e.into_inner());
        if done.derived == 0 && last.contains_key(community) {
            return Ok(done);
        }
        let rows = self.db.standing_snapshot(community)?;
        let before = last.remove(community).unwrap_or_default();
        let identities: std::collections::BTreeSet<&String> =
            before.keys().chain(rows.keys()).collect();
        for identity in identities {
            let (was, is) = (before.get(identity), rows.get(identity));
            if was != is {
                log.push(|| StandingEvent::StandingChanged {
                    community: *community,
                    identity: identity.clone(),
                    before: was.cloned(),
                    after: is.cloned(),
                    at_ms: now,
                });
            }
        }
        last.insert(*community, rows);
        Ok(done)
    }
}
