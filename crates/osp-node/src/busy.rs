//! Peers that turned this node away as busy (ADR 0047 §4.2, busy peers,
//! amended 2026-12-07 for run D).
//!
//! A busy answer says the peer is occupied for now: its connections for
//! strangers are all taken (`strangers::MAX_CONNECTIONS`, closed with
//! `strangers::BUSY`), or it's serving as many community requests as it
//! takes at once. It says nothing of what the peer holds, whether it can be
//! reached, or whether it's honest. So it changes no evidence: a confirmed
//! copy stays confirmed until it expires as usual, no word against the
//! copy is noted, a potential peer's busy try never counts toward its
//! exclusion, and a reachable peer isn't counted as unanswered.
//!
//! What it does change is when the node asks that endpoint again. Kim's
//! node waits 3 minutes before asking Alice's endpoint anything more, for
//! any community and by any protocol, since they all share the slots that
//! were full. A busy answer at the end of that wait doubles it, up to 30
//! minutes; any answer that isn't busy ends it. Each wait is jittered, so
//! nodes turned away together don't all come back together.

use std::{collections::HashMap, pin::Pin, sync::Mutex};

use iroh::{
    EndpointId,
    endpoint::{Closed, ConnectError, ConnectingError, Connection, ConnectionError},
};
use iroh_blobs::util::connection_pool::PoolConnectError;
use n0_future::future::now_or_never;

use crate::{strangers::BUSY, sync::random_fraction};

/// The first wait after a busy answer.
pub(crate) const FIRST_WAIT_MS: i64 = 3 * 60 * 1000;
/// The longest wait: a busy answer at the end of a wait doubles it, up to this.
pub(crate) const MOST_WAIT_MS: i64 = 30 * 60 * 1000;
/// Each wait is its length times a factor from `1 - JITTER` to `1 + JITTER`,
/// never past `MOST_WAIT_MS`.
const JITTER: f64 = 0.2;
/// How long after a wait ends its length is remembered: a busy answer
/// later than this starts again from `FIRST_WAIT_MS`.
const REMEMBERED_MS: i64 = MOST_WAIT_MS;
/// Endpoints kept before the forgotten ones are cleared out.
const PRUNE_PAST: usize = 1024;

/// A peer's answer that it's busy, on the error of the request it refused:
/// a closed connection, or the community protocol's busy answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PeerBusy;

impl std::fmt::Display for PeerBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("it's busy: asked again later")
    }
}

impl std::error::Error for PeerBusy {}

/// Whether a connection closed because the peer said it's busy.
pub(crate) fn closed_busy(reason: &ConnectionError) -> bool {
    matches!(reason, ConnectionError::ApplicationClosed(close) if close.error_code == BUSY)
}

/// Whether connecting failed because the peer closed it as busy at once.
pub(crate) fn connect_busy(e: &ConnectError) -> bool {
    match e {
        ConnectError::Connection { source, .. } => closed_busy(source),
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => closed_busy(source),
        _ => false,
    }
}

/// Whether `e` says the peer asked was busy: `PeerBusy` on it, or a busy
/// close anywhere in its chain.
pub(crate) fn is_busy(e: &anyhow::Error) -> bool {
    // On an error as its context, `PeerBusy` is found by `downcast_ref`,
    // not as a link of the chain.
    e.downcast_ref::<PeerBusy>().is_some()
        || e.chain().any(|cause| {
            cause.is::<PeerBusy>()
                || cause
                    .downcast_ref::<ConnectionError>()
                    .is_some_and(closed_busy)
                || cause
                    .downcast_ref::<ConnectError>()
                    .is_some_and(connect_busy)
                || cause
                    .downcast_ref::<PoolConnectError>()
                    .is_some_and(pool_busy)
        })
}

/// Whether the pool failed to connect because the peer closed as busy.
pub(crate) fn pool_busy(e: &PoolConnectError) -> bool {
    match e {
        PoolConnectError::ConnectError { source, .. } => connect_busy(source),
        _ => false,
    }
}

/// A watch on a pooled connection for the peer closing it, set as the pool
/// hands it over. The connection pool closes a connection the peer closed,
/// and a connection keeps only its last close's reason, so the pool's own
/// close would hide a busy peer's: this hears the first. A connection
/// already closed when handed over shows only its last.
pub(crate) struct CloseWatch {
    /// Waits for the first close; gone once it's heard.
    closed: Option<Pin<Box<dyn Future<Output = Option<Closed>> + Send>>>,
    /// The first close's reason, once heard.
    first: Option<ConnectionError>,
    /// The reason showing as the watch was set, if it had closed by then.
    before: Option<ConnectionError>,
}

impl CloseWatch {
    pub(crate) fn new(conn: &Connection) -> Self {
        Self {
            closed: Some(Box::pin(conn.weak_handle().closed())),
            first: None,
            before: conn.close_reason(),
        }
    }

    /// Whether `conn` has closed, and the peer closed it as busy.
    pub(crate) fn busy(&mut self, conn: &Connection) -> bool {
        self.closure(conn).busy()
    }

    /// How `conn` had closed, if it has: for a request on it that failed.
    pub(crate) fn closure(&mut self, conn: &Connection) -> Closure {
        if let Some(reason) = &self.before {
            return Closure::Before(CloseKind::of(reason));
        }
        let Some(last) = conn.close_reason() else {
            return Closure::Open;
        };
        if let Some(heard) = self.closed.as_mut().and_then(now_or_never) {
            self.closed = None;
            self.first = heard.map(|c| c.reason);
        }
        Closure::During(CloseKind::of(self.first.as_ref().unwrap_or(&last)))
    }
}

/// How the connection of a request that failed after connecting had
/// closed, for the diagnostic: whether a busy close can still be missed
/// (run D's checks that ended "closed", with the peer online).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closure {
    /// Still open when the request failed.
    Open,
    /// Already closed when the pool handed it over: the reason showing
    /// then, the last one.
    Before(CloseKind),
    /// Closed while the request ran: the first reason heard.
    During(CloseKind),
}

impl Closure {
    /// Whether the peer closed it as busy.
    pub(crate) fn busy(self) -> bool {
        matches!(
            self,
            Self::Before(CloseKind::Busy) | Self::During(CloseKind::Busy)
        )
    }

    /// In the report's words.
    pub(crate) fn describe(self) -> String {
        match self {
            Self::Open => "still open".into(),
            Self::Before(k) => format!("closed before handed over: {}", k.describe()),
            Self::During(k) => format!("closed during: {}", k.describe()),
        }
    }
}

/// Who closed a connection, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseKind {
    /// The peer, as busy.
    Busy,
    /// The peer, for another reason.
    Peer,
    /// This node.
    Here,
    /// Neither said: out of time, reset, or a transport error.
    Otherwise,
}

impl CloseKind {
    pub(crate) fn of(reason: &ConnectionError) -> Self {
        match reason {
            r if closed_busy(r) => Self::Busy,
            ConnectionError::ApplicationClosed(_) | ConnectionError::ConnectionClosed(_) => {
                Self::Peer
            }
            ConnectionError::LocallyClosed => Self::Here,
            _ => Self::Otherwise,
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Peer => "by the peer",
            Self::Here => "by this node",
            Self::Otherwise => "otherwise",
        }
    }
}

/// How a busy answer set a peer's wait, for the diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wait {
    /// The first wait, `FIRST_WAIT_MS`.
    First,
    /// A longer one, after a busy answer at the end of a wait; `most` if
    /// it reached `MOST_WAIT_MS`.
    Longer { most: bool },
    /// None: the wait going on stands. The ask began before it, as asks at
    /// once of one peer do, so only the first of their answers counts.
    During,
}

#[derive(Debug, Clone, Copy)]
struct Waiting {
    /// When the wait ends, jittered.
    until_ms: i64,
    /// Its length before the jitter: the next busy answer doubles it.
    wait_ms: i64,
}

/// The endpoints this node is waiting for after a busy answer, on the test
/// clock's time. Kept in memory only: a restart forgets them, which costs
/// at most one busy answer each.
#[derive(Debug, Default)]
pub(crate) struct BusyPeers {
    waits: Mutex<HashMap<EndpointId, Waiting>>,
}

impl BusyPeers {
    /// `peer` answered busy at `now`: it isn't asked again until its wait
    /// ends. A busy answer at the end of a wait doubles the next; one while
    /// a wait goes on changes nothing.
    pub(crate) fn busy(&self, peer: EndpointId, now: i64) -> Wait {
        let mut waits = self.lock();
        if waits.get(&peer).is_some_and(|w| w.until_ms > now) {
            return Wait::During;
        }
        if waits.len() > PRUNE_PAST {
            waits.retain(|_, w| w.until_ms + REMEMBERED_MS > now);
        }
        let last = waits
            .get(&peer)
            .filter(|w| w.until_ms + REMEMBERED_MS > now)
            .map(|w| w.wait_ms);
        let wait_ms = last.map_or(FIRST_WAIT_MS, |ms| (2 * ms).min(MOST_WAIT_MS));
        let factor = 1.0 + JITTER * (2.0 * random_fraction() - 1.0);
        let jittered = ((wait_ms as f64 * factor) as i64).min(MOST_WAIT_MS);
        waits.insert(
            peer,
            Waiting {
                until_ms: now + jittered,
                wait_ms,
            },
        );
        match last {
            None => Wait::First,
            Some(_) => Wait::Longer {
                most: wait_ms == MOST_WAIT_MS,
            },
        }
    }

    /// `peer` answered, not busy: its wait, if any, ends. True if it had
    /// one going.
    pub(crate) fn answered(&self, peer: &EndpointId, now: i64) -> bool {
        self.lock().remove(peer).is_some_and(|w| w.until_ms > now)
    }

    /// Whether `peer` is waited for at `now`.
    pub(crate) fn waiting(&self, peer: &EndpointId, now: i64) -> bool {
        self.lock().get(peer).is_some_and(|w| w.until_ms > now)
    }

    /// Whether any peer is waited for at `now`.
    pub(crate) fn any_waiting(&self, now: i64) -> bool {
        self.lock().values().any(|w| w.until_ms > now)
    }

    /// When the wait for `peer` going on at `now` ends, if one is. Reading
    /// it changes nothing.
    pub(crate) fn until(&self, peer: &EndpointId, now: i64) -> Option<i64> {
        self.lock()
            .get(peer)
            .map(|w| w.until_ms)
            .filter(|until| *until > now)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<EndpointId, Waiting>> {
        self.waits.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl crate::node::Core {
    /// `peer` answered busy to what `path` asked: it isn't asked anything
    /// again until its wait ends.
    pub(crate) fn note_busy(&self, peer: EndpointId, path: crate::community_diag::BusyPath) {
        let wait = self.busy.busy(peer, crate::db::now_ms());
        self.community_diag.busy(path, wait);
    }

    /// `peer` answered, and not busy: any wait for it ends.
    pub(crate) fn note_not_busy(&self, peer: &EndpointId) {
        if self.busy.answered(peer, crate::db::now_ms()) {
            self.community_diag.busy_wait_ended();
        }
    }

    /// Whether `peer` is waited for now; if so, what `path` would have
    /// asked of it is counted as passed over.
    pub(crate) fn waiting_for(
        &self,
        peer: &EndpointId,
        path: crate::community_diag::BusyPath,
    ) -> bool {
        let waiting = self.busy.waiting(peer, crate::db::now_ms());
        if waiting {
            self.community_diag.busy_skipped(path);
        }
        waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    const MIN: i64 = 60 * 1000;

    /// The wait's end, within its jitter.
    fn ends_within(busy: &BusyPeers, p: EndpointId, now: i64, wait: i64) {
        let low = now + (wait as f64 * (1.0 - JITTER)) as i64;
        let high = (now + (wait as f64 * (1.0 + JITTER)) as i64).min(now + MOST_WAIT_MS);
        assert!(busy.waiting(&p, low - 1), "waiting before {wait} ms");
        assert!(!busy.waiting(&p, high), "done by {wait} ms and its jitter");
    }

    #[test]
    fn a_busy_peer_waits_3_minutes_then_twice_as_long_up_to_30() {
        let busy = BusyPeers::default();
        let alice = peer(1);
        let mut now = 0;
        assert!(!busy.waiting(&alice, now));
        assert_eq!(busy.busy(alice, now), Wait::First);
        ends_within(&busy, alice, now, 3 * MIN);
        let mut last = 3 * MIN;
        for (wait, most) in [(6, false), (12, false), (24, false), (30, true), (30, true)] {
            // Busy again as soon as the wait is over.
            now += ((last as f64 * (1.0 + JITTER)) as i64).min(MOST_WAIT_MS);
            assert!(!busy.waiting(&alice, now));
            assert_eq!(busy.busy(alice, now), Wait::Longer { most });
            ends_within(&busy, alice, now, wait * MIN);
            last = wait * MIN;
        }
        // Another endpoint waits for nothing.
        assert!(!busy.waiting(&peer(2), now));
    }

    #[test]
    fn an_answer_ends_the_wait_and_the_next_busy_starts_again() {
        let busy = BusyPeers::default();
        let alice = peer(1);
        busy.busy(alice, 0);
        busy.busy(alice, 5 * MIN);
        // Answers to asks made before the wait leave it as it is.
        assert_eq!(busy.busy(alice, 5 * MIN + 1), Wait::During);
        ends_within(&busy, alice, 5 * MIN, 6 * MIN);
        assert!(busy.answered(&alice, 6 * MIN), "it had a wait going");
        assert!(!busy.waiting(&alice, 6 * MIN));
        assert!(!busy.answered(&alice, 6 * MIN), "nothing left to end");
        assert_eq!(busy.busy(alice, 7 * MIN), Wait::First);
        ends_within(&busy, alice, 7 * MIN, 3 * MIN);
    }

    #[test]
    fn a_long_quiet_spell_starts_the_waits_again() {
        let busy = BusyPeers::default();
        let alice = peer(1);
        busy.busy(alice, 0);
        busy.busy(alice, 10 * MIN);
        // Long after its 6-minute wait, a busy answer is a first one again.
        assert_eq!(busy.busy(alice, 60 * MIN), Wait::First);
    }

    #[test]
    fn closes_are_told_apart_by_who_closed_and_how() {
        use iroh::endpoint::{ApplicationClose, VarInt};
        let by_peer = |code: VarInt| {
            ConnectionError::ApplicationClosed(ApplicationClose {
                error_code: code,
                reason: Default::default(),
            })
        };
        assert_eq!(CloseKind::of(&by_peer(BUSY)), CloseKind::Busy);
        assert_eq!(
            CloseKind::of(&by_peer(VarInt::from_u32(0))),
            CloseKind::Peer
        );
        assert_eq!(
            CloseKind::of(&ConnectionError::LocallyClosed),
            CloseKind::Here
        );
        assert_eq!(
            CloseKind::of(&ConnectionError::TimedOut),
            CloseKind::Otherwise
        );
        assert!(Closure::During(CloseKind::Busy).busy());
        assert!(Closure::Before(CloseKind::Busy).busy());
        assert!(!Closure::Before(CloseKind::Here).busy());
        assert!(!Closure::Open.busy());
        assert_eq!(
            Closure::Before(CloseKind::Here).describe(),
            "closed before handed over: by this node"
        );
    }

    #[test]
    fn many_endpoints_are_pruned_once_forgotten() {
        let busy = BusyPeers::default();
        for n in 0..=PRUNE_PAST as u32 {
            let key = iroh::SecretKey::from_bytes(&{
                let mut b = [0u8; 32];
                b[..4].copy_from_slice(&n.to_be_bytes());
                b
            })
            .public();
            busy.busy(key, 0);
        }
        busy.busy(peer(1), 2 * MOST_WAIT_MS + MIN);
        assert_eq!(busy.lock().len(), 1);
    }
}
