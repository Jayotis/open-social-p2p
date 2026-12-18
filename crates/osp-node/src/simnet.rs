//! A simulated network for the harness, `osp-sim`, and tests: nodes in one
//! process send their packets through it instead of over loopback. Each
//! node's connection to it is like a home connection: a speed each way, a
//! delay, a chance of losing each packet, and a router queue that fills up.
//! A connection can be cut off and restored. Real QUIC runs over it, so
//! congestion control, retransmission and timeouts behave as they would on
//! such a connection. A node's endpoints share its connection. A network
//! may have a relay, which carries everything to or from an endpoint with
//! no address of its own, such as a media endpoint (ADR 0014).
//!
//! It plugs into iroh as a custom transport. That API is behind iroh's
//! `unstable-custom-transports` feature, outside its semver guarantees, so
//! an iroh update may need changes here. Only the `sim` feature turns it on;
//! a real node is never built with it.

use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap, HashSet, VecDeque},
    io,
    sync::{
        Arc, Mutex, MutexGuard, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    task::{Context, Poll},
    time::Duration,
};

use iroh::{
    EndpointAddr, EndpointId, TransportAddr,
    address_lookup::{AddressLookup, EndpointData, EndpointInfo, Error, Item},
    endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
};
use iroh_base::CustomAddr;
use n0_future::boxed::BoxStream;
use serde::Serialize;
use tokio::{
    sync::{Notify, mpsc},
    task::JoinHandle,
    time::Instant,
};

/// Marks addresses on the simulated network among custom transports'.
pub const TRANSPORT_ID: u64 = 0x6f73_7073_696d; // "ospsim"
/// Longest a packet waits in a router queue. A packet that would wait
/// longer is dropped, as a home router's full queue drops it.
pub const QUEUE: Duration = Duration::from_millis(100);
/// Packets delivered to a node but not read yet. More are dropped, as a
/// full socket buffer drops them.
const RECEIVE_BUFFER: usize = 4096;

/// A node's connection to the simulated network.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Link {
    /// Upload and download speeds, in bits per second. 0 is no limit.
    pub up_bps: u64,
    pub down_bps: u64,
    /// How long a packet takes between the node and the middle of the
    /// network, each way. Between two nodes it takes both of theirs, so
    /// their round trip is twice the sum.
    pub delay: Duration,
    /// The chance, from 0 to 1, that a packet is lost on its way out, and
    /// the same on its way in.
    pub loss: f64,
}

/// A relay, as iroh's relay servers are: it limits how fast each endpoint
/// sends through it, with a token bucket. It has room for everyone: what a
/// shared relay's other users take isn't simulated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relay {
    /// How long a packet takes between the relay and the middle of the
    /// network, each way. A relayed packet takes this twice more than a
    /// direct one.
    pub delay: Duration,
    /// How fast each endpoint may send through it, in bits per second, once
    /// it has sent `burst_bytes` at its own speed. 0 is no limit.
    pub bps: u64,
    pub burst_bytes: u64,
    /// Longest a packet waits at the limit before it's dropped: `QUEUE`, as
    /// a router's, or seconds, as a VPN's and relay's buffers held on
    /// 2026-11-29 (round trips of 10 to 23 s through n0's relay).
    pub queue: Duration,
}

/// One network that nodes join. Cloning it gives another handle to the
/// same network.
#[derive(Debug, Clone)]
pub struct SimNet {
    net: Arc<Net>,
}

/// A node's place on a network: what `SimSettings::network` takes. Its
/// clones share one connection, so a node's endpoints all go through it.
#[derive(Debug, Clone)]
pub struct SimLink {
    pub net: SimNet,
    pub link: Link,
    line: Arc<Mutex<Line>>,
}

/// What the network did with the packets sent into it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct NetStats {
    pub packets: u64,
    pub bytes: u64,
    pub delivered: u64,
    /// Lost by chance, on the way out or in (`Link::loss`).
    pub lost: u64,
    /// Dropped by a full router queue or receive buffer.
    pub queue_full: u64,
    /// Dropped because the sender or receiver was cut off, or the receiver
    /// wasn't on the network.
    pub cut_off: u64,
    /// Of those, the ones sent to a receiver cut off or not on the network,
    /// and their bytes: what asking a node that's away costs.
    pub to_away: u64,
    pub to_away_bytes: u64,
    /// Passed on by the relay, and dropped at its limit.
    pub relayed: u64,
    pub relayed_bytes: u64,
    pub relay_full: u64,
}

#[derive(Debug)]
struct Net {
    ports: RwLock<HashMap<EndpointId, Arc<Port>>>,
    seed: u64,
    relay: Option<Relay>,
    /// Orders packets that reach a node at the same moment.
    next_seq: AtomicU64,
    stats: Counters,
    /// Whether to note who sends to whom (`SimNet::record_senders`).
    recording: AtomicBool,
    /// Each sender and receiver of a packet, while recording.
    sent: Mutex<HashSet<(EndpointId, EndpointId)>>,
}

#[derive(Debug, Default)]
struct Counters {
    packets: AtomicU64,
    bytes: AtomicU64,
    delivered: AtomicU64,
    lost: AtomicU64,
    queue_full: AtomicU64,
    cut_off: AtomicU64,
    to_away: AtomicU64,
    to_away_bytes: AtomicU64,
    relayed: AtomicU64,
    relayed_bytes: AtomicU64,
    relay_full: AtomicU64,
}

/// An endpoint on the network.
#[derive(Debug)]
struct Port {
    id: EndpointId,
    /// Its node's connection.
    line: Arc<Mutex<Line>>,
    /// Whether everything to or from it goes through the relay, if the
    /// network has one.
    relayed: bool,
    /// What's this endpoint's own: its losses and its share of the relay.
    own: Mutex<PortState>,
    /// Packets on their way in, earliest first, by when they reach this
    /// node's connection.
    arriving: Mutex<BinaryHeap<Arriving>>,
    /// Told when a packet arrives that is due before all the others.
    wake: Notify,
}

/// A node's connection, which all its endpoints share.
#[derive(Debug)]
struct Line {
    link: Link,
    online: bool,
    up: Queue,
    down: Queue,
}

#[derive(Debug)]
struct PortState {
    rng: Rng,
    /// What it may send through the relay.
    relay: Bucket,
}

#[derive(Debug)]
struct Packet {
    from: EndpointId,
    data: Box<[u8]>,
}

#[derive(Debug)]
struct Arriving {
    at: Instant,
    seq: u64,
    packet: Packet,
}

// The earliest first in a `BinaryHeap`, which pops the greatest.
impl Ord for Arriving {
    fn cmp(&self, other: &Self) -> Ordering {
        (other.at, other.seq).cmp(&(self.at, self.seq))
    }
}

impl PartialOrd for Arriving {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Arriving {
    fn eq(&self, other: &Self) -> bool {
        (self.at, self.seq) == (other.at, other.seq)
    }
}

impl Eq for Arriving {}

/// One direction of a connection: packets leave one after another, at its
/// speed, after those ahead of them.
#[derive(Debug, Default)]
struct Queue {
    /// When the last packet let in will have left.
    free_at: Option<Instant>,
}

impl Queue {
    /// When a packet of `bytes` that reaches the queue at `now` will have
    /// left it, at `bps`; `None` if the queue is full and drops it.
    fn admit(&mut self, now: Instant, bytes: usize, bps: u64) -> Option<Instant> {
        if bps == 0 {
            return Some(now);
        }
        let start = self.free_at.filter(|t| *t > now).unwrap_or(now);
        if start - now > QUEUE {
            return None;
        }
        let sending = Duration::from_nanos(bytes as u64 * 8 * 1_000_000_000 / bps);
        let left = start + sending;
        self.free_at = Some(left);
        Some(left)
    }
}

/// What one endpoint may send through the relay. A packet waits until the
/// bytes it needs have built up again, after those ahead of it; one that
/// would wait longer than the relay's `queue` is dropped.
#[derive(Debug, Default)]
struct Bucket {
    /// Bytes it may send without waiting; below 0 while packets wait.
    bytes: f64,
    /// When `bytes` was worked out. None before the first packet, when the
    /// bucket is full.
    at: Option<Instant>,
}

impl Bucket {
    /// When a packet of `bytes` that reaches the relay at `now` will have
    /// passed it; `None` if it's dropped. Packets must come in time order.
    fn admit(&mut self, now: Instant, bytes: usize, relay: &Relay) -> Option<Instant> {
        if relay.bps == 0 {
            return Some(now);
        }
        let per_sec = relay.bps as f64 / 8.0;
        let full = relay.burst_bytes as f64;
        let had = match self.at {
            Some(at) => {
                (self.bytes + now.saturating_duration_since(at).as_secs_f64() * per_sec).min(full)
            }
            None => full,
        };
        self.at = Some(now);
        let left = had - bytes as f64;
        let wait = Duration::from_secs_f64(left.min(0.0).abs() / per_sec);
        if wait > relay.queue {
            self.bytes = had;
            return None;
        }
        self.bytes = left;
        Some(now + wait)
    }
}

/// A small random number generator (SplitMix64), so each node's losses
/// follow from the network's seed.
#[derive(Debug)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// True with the chance `p`.
    fn chance(&mut self, p: f64) -> bool {
        // 53 random bits make a number from 0 up to 1.
        p > 0.0 && ((self.next() >> 11) as f64 / (1u64 << 53) as f64) < p
    }
}

impl SimNet {
    /// A new, empty network. Each endpoint's chances of losing packets
    /// follow from `seed` and the endpoint's ID.
    pub fn new(seed: u64) -> Self {
        Self::with(seed, None)
    }

    /// The same, with a relay.
    pub fn with_relay(seed: u64, relay: Relay) -> Self {
        Self::with(seed, Some(relay))
    }

    fn with(seed: u64, relay: Option<Relay>) -> Self {
        Self {
            net: Arc::new(Net {
                ports: RwLock::default(),
                seed,
                relay,
                next_seq: AtomicU64::new(0),
                stats: Counters::default(),
                recording: AtomicBool::new(false),
                sent: Mutex::default(),
            }),
        }
    }

    /// A place on this network with `link`, for one node.
    pub fn link(&self, link: Link) -> SimLink {
        SimLink {
            net: self.clone(),
            link,
            line: Arc::new(Mutex::new(Line {
                link,
                online: true,
                up: Queue::default(),
                down: Queue::default(),
            })),
        }
    }

    /// Cuts a node off, or connects it again, by any of its endpoints'
    /// IDs. While it's cut off, what it sends and what reaches it are lost.
    /// Returns whether the endpoint is on this network.
    pub fn set_online(&self, node: EndpointId, online: bool) -> bool {
        match self.net.port(&node) {
            Some(port) => {
                lock(&port.line).online = online;
                true
            }
            None => false,
        }
    }

    /// From now on, notes each endpoint that sends a packet, and to which,
    /// until `senders` is read. Off by default, as it costs a lock a packet.
    pub fn record_senders(&self) {
        lock(&self.net.sent).clear();
        self.net.recording.store(true, Relaxed);
    }

    /// Who sent packets to whom since `record_senders`, as (from, to).
    /// Through the relay too: these are the endpoints at either end.
    pub fn senders(&self) -> HashSet<(EndpointId, EndpointId)> {
        lock(&self.net.sent).clone()
    }

    /// What the network has done with packets so far.
    pub fn stats(&self) -> NetStats {
        let c = &self.net.stats;
        NetStats {
            packets: c.packets.load(Relaxed),
            bytes: c.bytes.load(Relaxed),
            delivered: c.delivered.load(Relaxed),
            lost: c.lost.load(Relaxed),
            queue_full: c.queue_full.load(Relaxed),
            cut_off: c.cut_off.load(Relaxed),
            to_away: c.to_away.load(Relaxed),
            to_away_bytes: c.to_away_bytes.load(Relaxed),
            relayed: c.relayed.load(Relaxed),
            relayed_bytes: c.relayed_bytes.load(Relaxed),
            relay_full: c.relay_full.load(Relaxed),
        }
    }
}

impl SimLink {
    /// The transport for endpoint `id` to put on its endpoint
    /// (`Builder::add_custom_transport`). The endpoint joins the network
    /// when it binds, and leaves when it closes.
    pub fn transport(&self, id: EndpointId) -> Arc<dyn CustomTransport> {
        self.transport_for(id, false)
    }

    /// The same, for an endpoint with no address of its own: everything to
    /// or from it goes through the network's relay, if it has one.
    pub fn relayed_transport(&self, id: EndpointId) -> Arc<dyn CustomTransport> {
        self.transport_for(id, true)
    }

    fn transport_for(&self, id: EndpointId, relayed: bool) -> Arc<dyn CustomTransport> {
        Arc::new(Transport {
            net: self.net.net.clone(),
            id,
            line: self.line.clone(),
            relayed,
        })
    }

    /// Whether endpoint `id` goes through this place's connection: one of
    /// its node's own endpoints, a viewing endpoint among them, while it's
    /// open. For `osp-sim`, which has a node serve only some nodes
    /// (`SimSettings::serve_only_to`).
    pub fn carries(&self, id: &EndpointId) -> bool {
        self.net
            .net
            .port(id)
            .is_some_and(|port| Arc::ptr_eq(&port.line, &self.line))
    }

    /// Finds the nodes on the network by their IDs
    /// (`Builder::address_lookup`). An endpoint's own address
    /// (`Endpoint::addr`) lists only relays and IP addresses, so what a node
    /// hands out has just its ID, and this finds the rest.
    pub fn lookup(&self) -> impl AddressLookup + use<> {
        Lookup {
            net: self.net.net.clone(),
        }
    }
}

/// Delays like those of Tor's onion services, added to social requests
/// only (M4): to see how messages between nodes cope once they go over
/// Tor. Media isn't delayed, as it won't go over Tor. Works with or
/// without the simulated network. The defaults come from a test between
/// two home machines over Tor, on 2026-10-31.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TorDelay {
    /// A first connection to a node waits a while drawn evenly between
    /// these: both onion services' circuits being set up, one each way.
    /// Later connections reuse those circuits and wait one round trip.
    pub first_connect: (Duration, Duration),
    /// Each pair of nodes has a usual round trip, drawn evenly between
    /// these: some circuits are slower than others.
    pub round_trip: (Duration, Duration),
    /// How fast a reply's bytes arrive, after the round trip.
    pub bytes_per_sec: u64,
}

impl Default for TorDelay {
    fn default() -> Self {
        Self {
            first_connect: (Duration::from_secs(10), Duration::from_secs(25)),
            round_trip: (Duration::from_millis(700), Duration::from_millis(2500)),
            bytes_per_sec: 80_000,
        }
    }
}

impl TorDelay {
    /// How long a first connection takes.
    pub(crate) fn first_connect(&self) -> Duration {
        between(self.first_connect, crate::sync::random_fraction())
    }

    /// How long one request between nodes `a` and `b` takes, with a reply
    /// of `bytes`. Most round trips are near the pair's usual one; one in
    /// ten takes 2 to 4 times as long, and one in fifty 4 to 8 times, as
    /// the test saw.
    pub(crate) fn request(&self, a: &EndpointId, b: &EndpointId, bytes: usize) -> Duration {
        let r = crate::sync::random_fraction();
        let times = match r {
            ..0.02 => 4.0 + 4.0 * crate::sync::random_fraction(),
            ..0.12 => 2.0 + 2.0 * crate::sync::random_fraction(),
            _ => 0.8 + 0.4 * crate::sync::random_fraction(),
        };
        self.round_trip(a, b).mul_f64(times)
            + Duration::from_secs_f64(bytes as f64 / self.bytes_per_sec as f64)
    }

    /// The usual round trip between `a` and `b`, the same both ways.
    pub(crate) fn round_trip(&self, a: &EndpointId, b: &EndpointId) -> Duration {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let mut pair = blake3::Hasher::new();
        pair.update(lo.as_bytes());
        pair.update(hi.as_bytes());
        let bytes: [u8; 8] = pair.finalize().as_bytes()[..8].try_into().expect("8 bytes");
        between(
            self.round_trip,
            u64::from_le_bytes(bytes) as f64 / u64::MAX as f64,
        )
    }
}

/// The point `fraction` of the way from `range.0` to `range.1`.
fn between(range: (Duration, Duration), fraction: f64) -> Duration {
    range.0 + (range.1.saturating_sub(range.0)).mul_f64(fraction)
}

#[derive(Debug)]
struct Lookup {
    net: Arc<Net>,
}

impl AddressLookup for Lookup {
    fn publish(&self, _data: &EndpointData) {}

    fn resolve(&self, node: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
        self.net.port(&node)?;
        let found = EndpointAddr::from_parts(node, [TransportAddr::Custom(addr(node))]);
        let item = Item::new(EndpointInfo::from(found), "simulated network", None);
        Some(Box::pin(n0_future::stream::once(Ok(item))))
    }
}

/// A node's address on the network.
pub fn addr(node: EndpointId) -> CustomAddr {
    CustomAddr::from_parts(TRANSPORT_ID, node.as_bytes())
}

fn node_of(addr: &CustomAddr) -> Option<EndpointId> {
    if addr.id() != TRANSPORT_ID {
        return None;
    }
    EndpointId::from_bytes(addr.data().try_into().ok()?).ok()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Net {
    fn port(&self, node: &EndpointId) -> Option<Arc<Port>> {
        let ports = self.ports.read().unwrap_or_else(|e| e.into_inner());
        ports.get(node).cloned()
    }

    /// Sends one packet from `from` to `to`, through `from`'s upload queue
    /// and both delays, and the relay if either end goes through it. It goes
    /// through `to`'s download queue when it reaches `to` (`deliver`).
    fn send(&self, from: &Port, to: EndpointId, data: &[u8]) {
        let c = &self.stats;
        c.packets.fetch_add(1, Relaxed);
        c.bytes.fetch_add(data.len() as u64, Relaxed);
        if self.recording.load(Relaxed) {
            lock(&self.sent).insert((from.id, to));
        }
        let port = self.port(&to);
        let relay = self
            .relay
            .filter(|_| from.relayed || port.as_ref().is_some_and(|p| p.relayed));
        let left = {
            let mut own = lock(&from.own);
            let mut line = lock(&from.line);
            if !line.online {
                c.cut_off.fetch_add(1, Relaxed);
                return;
            }
            let loss = line.link.loss;
            if own.rng.chance(loss) {
                c.lost.fetch_add(1, Relaxed);
                return;
            }
            let up_bps = line.link.up_bps;
            let left = match line.up.admit(Instant::now(), data.len(), up_bps) {
                Some(left) => left + line.link.delay,
                None => {
                    c.queue_full.fetch_add(1, Relaxed);
                    return;
                }
            };
            drop(line);
            // Under the same lock as the upload queue, so the relay gets
            // each endpoint's packets in the order they left.
            match relay {
                Some(relay) if port.is_some() => {
                    match own.relay.admit(left + relay.delay, data.len(), &relay) {
                        Some(passed) => {
                            c.relayed.fetch_add(1, Relaxed);
                            c.relayed_bytes.fetch_add(data.len() as u64, Relaxed);
                            passed + relay.delay
                        }
                        None => {
                            c.relay_full.fetch_add(1, Relaxed);
                            return;
                        }
                    }
                }
                _ => left,
            }
        };
        let Some(port) = port else {
            c.cut_off.fetch_add(1, Relaxed);
            c.to_away.fetch_add(1, Relaxed);
            c.to_away_bytes.fetch_add(data.len() as u64, Relaxed);
            return;
        };
        let at = left + lock(&port.line).link.delay;
        let packet = Packet {
            from: from.id,
            data: data.into(),
        };
        let seq = self.next_seq.fetch_add(1, Relaxed);
        let mut arriving = lock(&port.arriving);
        let earliest = arriving.peek().is_none_or(|a| at < a.at);
        arriving.push(Arriving { at, seq, packet });
        drop(arriving);
        if earliest {
            port.wake.notify_one();
        }
    }

    /// Hands a node the packets that reach it, once they're through its
    /// download queue. Runs until the node's endpoint closes.
    async fn deliver(&self, port: Arc<Port>, tx: mpsc::Sender<Packet>) {
        let c = &self.stats;
        // Through the download queue, in the order they leave it.
        let mut leaving: VecDeque<(Instant, Packet)> = VecDeque::new();
        loop {
            let now = Instant::now();
            let next_arrival = {
                let mut arriving = lock(&port.arriving);
                let mut own = lock(&port.own);
                let mut line = lock(&port.line);
                while arriving.peek().is_some_and(|a| a.at <= now) {
                    let Some(a) = arriving.pop() else { break };
                    if !line.online {
                        c.cut_off.fetch_add(1, Relaxed);
                        c.to_away.fetch_add(1, Relaxed);
                        c.to_away_bytes
                            .fetch_add(a.packet.data.len() as u64, Relaxed);
                        continue;
                    }
                    let loss = line.link.loss;
                    if own.rng.chance(loss) {
                        c.lost.fetch_add(1, Relaxed);
                        continue;
                    }
                    // From when it arrived, however late this task woke.
                    let down_bps = line.link.down_bps;
                    match line.down.admit(a.at, a.packet.data.len(), down_bps) {
                        Some(left) => leaving.push_back((left, a.packet)),
                        None => {
                            c.queue_full.fetch_add(1, Relaxed);
                        }
                    }
                }
                arriving.peek().map(|a| a.at)
            };
            while leaving.front().is_some_and(|(left, _)| *left <= now) {
                let Some((_, packet)) = leaving.pop_front() else {
                    break;
                };
                match tx.try_send(packet) {
                    Ok(()) => c.delivered.fetch_add(1, Relaxed),
                    Err(mpsc::error::TrySendError::Full(_)) => c.queue_full.fetch_add(1, Relaxed),
                    Err(mpsc::error::TrySendError::Closed(_)) => return,
                };
            }
            let next = match (next_arrival, leaving.front().map(|(left, _)| *left)) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let sleep = async {
                match next {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = port.wake.notified() => {}
                _ = sleep => {}
                _ = tx.closed() => return,
            }
        }
    }
}

#[derive(Debug)]
struct Transport {
    net: Arc<Net>,
    id: EndpointId,
    line: Arc<Mutex<Line>>,
    relayed: bool,
}

impl CustomTransport for Transport {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(self.join()))
    }
}

impl Transport {
    /// Puts the endpoint on the network.
    fn join(&self) -> Endpoint {
        let id_bytes: [u8; 8] = self.id.as_bytes()[..8].try_into().expect("8 bytes");
        let port = Arc::new(Port {
            id: self.id,
            line: self.line.clone(),
            relayed: self.relayed,
            own: Mutex::new(PortState {
                rng: Rng(self.net.seed ^ u64::from_le_bytes(id_bytes)),
                relay: Bucket::default(),
            }),
            arriving: Mutex::default(),
            wake: Notify::new(),
        });
        // A node started again takes over from its last endpoint, even if
        // iroh hasn't dropped that one yet.
        let mut ports = self.net.ports.write().unwrap_or_else(|e| e.into_inner());
        ports.insert(self.id, port.clone());
        drop(ports);
        let (tx, rx) = mpsc::channel(RECEIVE_BUFFER);
        let net = self.net.clone();
        let delivering = port.clone();
        let task = tokio::spawn(async move { net.deliver(delivering, tx).await });
        Endpoint {
            net: self.net.clone(),
            port,
            rx,
            addrs: n0_watcher::Watchable::new(vec![addr(self.id)]),
            task,
        }
    }
}

#[derive(Debug)]
struct Endpoint {
    net: Arc<Net>,
    port: Arc<Port>,
    rx: mpsc::Receiver<Packet>,
    addrs: n0_watcher::Watchable<Vec<CustomAddr>>,
    task: JoinHandle<()>,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.task.abort();
        let mut ports = self.net.ports.write().unwrap_or_else(|e| e.into_inner());
        if ports
            .get(&self.port.id)
            .is_some_and(|p| Arc::ptr_eq(p, &self.port))
        {
            ports.remove(&self.port.id);
        }
    }
}

impl CustomEndpoint for Endpoint {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.addrs.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(Sender {
            net: self.net.clone(),
            port: self.port.clone(),
        })
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        recv_infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let slots = bufs.len().min(metas.len()).min(recv_infos.len());
        let mut filled = 0;
        while filled < slots {
            let packet = match self.rx.poll_recv(cx) {
                Poll::Ready(Some(packet)) => packet,
                Poll::Ready(None) if filled == 0 => {
                    return Poll::Ready(Err(io::Error::other("left the simulated network")));
                }
                Poll::Ready(None) | Poll::Pending => break,
            };
            let len = packet.data.len();
            // Too big for the buffer: lost, as a datagram would be.
            if len > bufs[filled].len() {
                continue;
            }
            bufs[filled][..len].copy_from_slice(&packet.data);
            metas[filled].len = len;
            metas[filled].stride = len;
            recv_infos[filled] = RecvInfo::new(addr(packet.from), Some(addr(self.port.id)));
            filled += 1;
        }
        if filled == 0 && slots > 0 {
            Poll::Pending
        } else {
            Poll::Ready(Ok(filled))
        }
    }
}

#[derive(Debug)]
struct Sender {
    net: Arc<Net>,
    port: Arc<Port>,
}

impl CustomSender for Sender {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == TRANSPORT_ID
    }

    fn poll_send(
        &self,
        _cx: &mut Context,
        dst: &CustomAddr,
        _src: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        let Some(to) = node_of(dst) else {
            return Poll::Ready(Err(io::Error::other(
                "not an address on the simulated network",
            )));
        };
        let contents = transmit.contents;
        let size = transmit.segment_size.unwrap_or(contents.len()).max(1);
        for datagram in contents.chunks(size) {
            self.net.send(&self.port, to, datagram);
        }
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MBPS: u64 = 1_000_000;

    #[test]
    fn packets_leave_one_after_another_at_the_links_speed() {
        let now = Instant::now();
        let mut q = Queue::default();
        // 1,250 bytes is 10,000 bits: 1 ms at 10 Mbit/s.
        let ms = Duration::from_millis(1);
        assert_eq!(q.admit(now, 1_250, 10 * MBPS), Some(now + ms));
        assert_eq!(q.admit(now, 1_250, 10 * MBPS), Some(now + 2 * ms));
        // One that comes once the queue is empty leaves straight away.
        let later = now + Duration::from_secs(1);
        assert_eq!(q.admit(later, 1_250, 10 * MBPS), Some(later + ms));
        // No limit: no wait, and nothing is queued.
        let mut q = Queue::default();
        assert_eq!(q.admit(now, 1_250, 0), Some(now));
        assert_eq!(q.free_at, None);
    }

    #[test]
    fn a_full_queue_drops_packets() {
        let now = Instant::now();
        let mut q = Queue::default();
        // 1 ms each, so 100 fill the queue's 100 ms; the next would wait
        // longer and is dropped, while one that waits exactly that long isn't.
        for _ in 0..100 {
            assert!(q.admit(now, 1_250, 10 * MBPS).is_some());
        }
        assert_eq!(q.free_at, Some(now + QUEUE));
        assert_eq!(
            q.admit(now, 1_250, 10 * MBPS),
            Some(now + QUEUE + Duration::from_millis(1))
        );
        assert_eq!(q.admit(now, 1_250, 10 * MBPS), None);
        // Once some have left, there's room again.
        let later = now + Duration::from_millis(10);
        assert!(q.admit(later, 1_250, 10 * MBPS).is_some());
    }

    #[test]
    fn the_relay_lets_a_burst_through_then_holds_an_endpoint_to_its_limit() {
        let now = Instant::now();
        // 1,250 bytes a millisecond, after 12,500 at once.
        let relay = Relay {
            delay: Duration::ZERO,
            bps: 10 * MBPS,
            burst_bytes: 12_500,
            queue: QUEUE,
        };
        let ms = Duration::from_millis(1);
        let mut b = Bucket::default();
        for _ in 0..10 {
            assert_eq!(b.admit(now, 1_250, &relay), Some(now));
        }
        assert_eq!(b.admit(now, 1_250, &relay), Some(now + ms));
        assert_eq!(b.admit(now, 1_250, &relay), Some(now + 2 * ms));
        // Waiting up to the queue's 100 ms is fine; longer is dropped.
        for _ in 0..98 {
            assert!(b.admit(now, 1_250, &relay).is_some());
        }
        assert_eq!(b.admit(now, 1_250, &relay), None);
        // It builds up again at its limit, and no more than a burst.
        let later = now + Duration::from_secs(10);
        for _ in 0..10 {
            assert_eq!(b.admit(later, 1_250, &relay), Some(later));
        }
        assert_eq!(b.admit(later, 1_250, &relay), Some(later + ms));
        // No limit: nothing waits.
        let free = Relay { bps: 0, ..relay };
        let mut b = Bucket::default();
        assert!((0..1_000).all(|_| b.admit(now, 1_250, &free) == Some(now)));
        // A longer queue, as a VPN's and relay's: a second's wait still
        // goes, a little more doesn't.
        let deep = Relay {
            queue: Duration::from_secs(1),
            ..relay
        };
        let mut b = Bucket::default();
        for _ in 0..1_010 {
            assert!(b.admit(now, 1_250, &deep).is_some());
        }
        assert_eq!(b.admit(now, 1_250, &deep), None);
    }

    #[test]
    fn losses_follow_the_chance_and_the_seed() {
        let mut rng = Rng(1);
        assert!((0..1_000).all(|_| !rng.chance(0.0)));
        assert!((0..1_000).all(|_| rng.chance(1.0)));
        let lost = (0..100_000).filter(|_| rng.chance(0.01)).count();
        assert!((800..1_200).contains(&lost), "{lost}");
        let draws = |seed| {
            let mut rng = Rng(seed);
            (0..64).map(|_| rng.chance(0.5)).collect::<Vec<_>>()
        };
        assert_eq!(draws(7), draws(7));
        assert_ne!(draws(7), draws(8));
    }

    /// A node on `net` with no delay or limits.
    fn join(net: &SimNet) -> Endpoint {
        let id = iroh::SecretKey::generate().public();
        let line = net.link(Link::default()).line;
        let net = net.net.clone();
        let relayed = false;
        Transport {
            net,
            id,
            line,
            relayed,
        }
        .join()
    }

    #[tokio::test]
    async fn a_node_cut_off_neither_sends_nor_receives() {
        let net = SimNet::new(1);
        let mut a = join(&net);
        let mut b = join(&net);
        let (a_id, b_id) = (a.port.id, b.port.id);
        net.net.send(&a.port, b_id, b"hello");
        assert_eq!(&b.rx.recv().await.unwrap().data[..], b"hello");

        assert!(net.set_online(a_id, false));
        net.net.send(&a.port, b_id, b"out");
        net.net.send(&b.port, a_id, b"in");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(b.rx.try_recv().is_err(), "nothing it sends gets out");
        assert!(a.rx.try_recv().is_err(), "nothing sent to it gets in");
        assert_eq!(net.stats().cut_off, 2);
        // Only "in" went to a node away.
        assert_eq!((net.stats().to_away, net.stats().to_away_bytes), (1, 2));

        net.set_online(a_id, true);
        net.net.send(&b.port, a_id, b"back");
        assert_eq!(&a.rx.recv().await.unwrap().data[..], b"back");
        let stats = net.stats();
        assert_eq!((stats.packets, stats.delivered), (4, 2));
    }

    #[test]
    fn tor_delays_stay_in_their_ranges() {
        let tor = TorDelay::default();
        let a = iroh::SecretKey::generate().public();
        let b = iroh::SecretKey::generate().public();
        let usual = tor.round_trip(&a, &b);
        assert_eq!(usual, tor.round_trip(&b, &a), "the same both ways");
        assert!((tor.round_trip.0..=tor.round_trip.1).contains(&usual));
        for _ in 0..1_000 {
            let first = tor.first_connect();
            assert!((tor.first_connect.0..=tor.first_connect.1).contains(&first));
            let took = tor.request(&a, &b, 0);
            assert!(took >= usual.mul_f64(0.8) && took <= usual * 8, "{took:?}");
        }
        // A reply's bytes add their time.
        let bytes = tor.bytes_per_sec as usize;
        assert!(tor.request(&a, &b, bytes) >= usual.mul_f64(0.8) + Duration::from_secs(1));
    }

    #[test]
    fn addresses_name_nodes() {
        let node = iroh::SecretKey::generate().public();
        assert_eq!(node_of(&addr(node)), Some(node));
        let other = CustomAddr::from_parts(TRANSPORT_ID + 1, node.as_bytes());
        assert_eq!(node_of(&other), None);
        assert_eq!(
            node_of(&CustomAddr::from_parts(TRANSPORT_ID, &[1, 2])),
            None
        );
    }
}
