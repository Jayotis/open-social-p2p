//! Watching a found post without showing who you are (ADR 0024).
//!
//! Alice found Kim's post through a directory and follows nobody. Her node
//! fetches its media from a viewing endpoint: a new key, relay-only, never
//! bound to her public ID and never named to anyone. Kim's node sees an
//! endpoint it doesn't know fetch a public file, as any stranger's.
//!
//! This is a path of its own, not the usual one with a flag: nothing here
//! asks the nodes Alice follows, sends `WhoHosts` over Tor, or connects from
//! her public, media or direct endpoint. When no public source can be
//! reached this way, the fetch fails and says why; it never fills in from
//! her own identity.
//!
//! Not anonymity: the relay sees her node's IP address and what it fetched,
//! as for every relayed transfer.

use std::{
    collections::VecDeque,
    pin::pin,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use iroh::{Endpoint, EndpointAddr, PublicKey, SecretKey};
use iroh_blobs::util::connection_pool::ConnectionPool;
use osp_proto::{BlobHash, Note, ObjectId, social::CircuitOffer};
use tokio::{sync::Notify, time::Instant};
use tracing::{debug, info};

use crate::{
    db::BlobClass,
    node::{Core, endpoint_builder_unpublished, on_simulated_network},
    store::{self, Source, Sources},
    sync::random_fraction,
};

/// How long a viewing endpoint takes new requests, from when it was made. A
/// starting value. After that, anything new from that author gets a new key.
/// A transfer under way goes on past it.
pub(crate) const REUSE_FOR: Duration = Duration::from_secs(10 * 60);

/// Longest a viewing endpoint lives, whatever it's doing.
pub(crate) const MAX_LIFE: Duration = Duration::from_secs(60 * 60);

/// Most viewing endpoints at once. A starting value. Another author's post
/// waits for one to be free, rather than sharing one.
pub(crate) const MAX_VIEWING: usize = 4;

/// Most sources of one post a viewing fetch takes from the listings held
/// (ADR 0025), besides its author's own nodes.
pub(crate) const MAX_FOUND_HOSTS: usize = 16;

/// How long after a download from listed hosts starts its author's media
/// endpoint may still answer with a `Delete`, if the download is done first.
/// An author who's on answers in under a second through the relay.
pub(crate) const DELETE_GRACE: Duration = Duration::from_secs(3);

/// Most strangers' profile pictures fetched in an hour (ADR 0032), so
/// opening profiles one after another can't make the node fetch without end.
pub(crate) const MAX_ICONS_PER_HOUR: usize = 200;
const AN_HOUR: Duration = Duration::from_secs(60 * 60);

/// What the person is told when no public source could be reached privately.
pub(crate) const NO_PRIVATE_SOURCE: &str = "no public source of this post could be reached \
     without showing who you are; try again later, or follow its author";

/// What the person is told when a stranger's picture couldn't be fetched
/// privately.
pub(crate) const NO_PRIVATE_PICTURE: &str = "this profile picture couldn't be fetched \
     without showing who you are; try again later";

/// One viewing endpoint: its key is new, and it connects only through the
/// relay.
pub(crate) struct ViewingEndpoint {
    pub endpoint: Endpoint,
    pub pool: ConnectionPool,
}

struct Slot {
    /// Whose media it fetches: an author's, or a community peer's.
    of: ViewingFor,
    made: Instant,
    /// Fetches using it now.
    users: Arc<AtomicUsize>,
    inner: Arc<ViewingEndpoint>,
}

impl Slot {
    fn takes_new_requests(&self, reuse_for: Duration) -> bool {
        self.made.elapsed() < reuse_for
    }

    fn in_use(&self) -> bool {
        self.users.load(Ordering::Acquire) > 0
    }
}

/// What a viewing endpoint is for. A private viewing of an author's posts,
/// a community's automatic distribution from a peer, and the community
/// files its owner opened never share one, even for the same key, so what
/// one does can't be tied to another through the endpoint (ADR 0047, part
/// E and the route's correction). Timing and the relay's view still can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewingFor {
    /// Watching an author's posts privately (ADR 0024).
    Author(PublicKey),
    /// A community's automatic distribution from one node's media
    /// endpoint: its records, `have` questions, and the files the node
    /// fetches on its own, new posts' and a newcomer's fill.
    Peer(iroh::EndpointId),
    /// The community files the owner opened, or asked for, from one node's
    /// media endpoint, and the `have` questions about them (ADR 0047,
    /// amended 2026-12-17). A thread she opened there is read through it
    /// too (ADR 0049, 6.4).
    Opened(iroh::EndpointId),
    /// Reading a community the owner doesn't subscribe to, from one
    /// node's media endpoint (ADR 0049, 6.4).
    Visit(iroh::EndpointId),
}

/// The node's viewing endpoints.
pub(crate) struct Viewing {
    slots: tokio::sync::Mutex<Vec<Slot>>,
    freed: Notify,
    /// Leases waiting for one of the `MAX_VIEWING` to be free.
    waiting: AtomicUsize,
    made: AtomicUsize,
    reuse_for: Duration,
    max_life: Duration,
    /// When each stranger's picture fetched in the last hour was asked for.
    icons_fetched: std::sync::Mutex<VecDeque<Instant>>,
    /// Where each connection their downloads open is counted, if anywhere
    /// (`community_traffic`).
    traffic: Option<Arc<crate::community_traffic::Counters>>,
}

/// A fetch's hold on a viewing endpoint. Dropping it lets the endpoint go
/// once nothing else uses it.
pub(crate) struct Lease<'a> {
    viewing: &'a Viewing,
    users: Arc<AtomicUsize>,
    pub inner: Arc<ViewingEndpoint>,
    /// How long it waited for one of the `MAX_VIEWING` to be free: zero if
    /// one was.
    pub waited: Duration,
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.users.fetch_sub(1, Ordering::AcqRel);
        self.viewing.freed.notify_waiters();
    }
}

/// A lease that is waiting for a viewing endpoint, counted while it does:
/// until it has one, or gives up.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn begin(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Viewing {
    pub fn new(reuse_for: Duration, max_life: Duration) -> Self {
        Self {
            slots: tokio::sync::Mutex::new(Vec::new()),
            freed: Notify::new(),
            waiting: AtomicUsize::new(0),
            made: AtomicUsize::new(0),
            reuse_for,
            max_life,
            icons_fetched: std::sync::Mutex::new(VecDeque::new()),
            traffic: None,
        }
    }

    /// Counts each connection the viewing endpoints' downloads open in
    /// `traffic`, as the store's own are.
    pub fn counting(mut self, traffic: Arc<crate::community_traffic::Counters>) -> Self {
        self.traffic = Some(traffic);
        self
    }

    /// Whether another stranger's picture may be fetched now, and if so,
    /// counts it.
    fn icon_turn(&self) -> bool {
        let mut fetched = self.icons_fetched.lock().unwrap_or_else(|e| e.into_inner());
        take_turn(&mut fetched, Instant::now(), MAX_ICONS_PER_HOUR)
    }

    /// How many viewing endpoints have been made since the node started.
    pub fn made(&self) -> usize {
        self.made.load(Ordering::Relaxed)
    }

    /// The viewing endpoint for a new request `of` an author's media, or of
    /// a community peer's: the one made for it in the last `reuse_for`, or
    /// a new one. With `MAX_VIEWING` in use for others, waits for one to be
    /// free.
    pub(crate) async fn lease<F>(&self, of: ViewingFor, make: impl Fn() -> F) -> Result<Lease<'_>>
    where
        F: Future<Output = Result<Endpoint>>,
    {
        let asked = Instant::now();
        // Counted from its first wait until it has an endpoint, so what
        // gives way (`lease_giving_way`) sees it all that time.
        let mut waiting: Option<Waiting<'_>> = None;
        loop {
            // Registered before looking, so a lease dropped meanwhile wakes it.
            let mut freed = pin!(self.freed.notified());
            freed.as_mut().enable();
            let mut slots = self.slots.lock().await;
            let waited = waiting.is_some().then(|| asked.elapsed());
            if let Some(lease) = self.take(&mut slots, of, &make, waited).await? {
                return Ok(lease);
            }
            drop(slots);
            debug!("all viewing endpoints are in use; waiting for one");
            waiting.get_or_insert_with(|| Waiting::begin(&self.waiting));
            freed.await;
        }
    }

    /// `lease`, for what gives way to every other use (ADR 0047, amended
    /// 2026-12-22, part 3: a check's ask for a founding record): the
    /// endpoint if one is free now and no other lease is waiting for one,
    /// and None otherwise. It never waits, so it's never waited behind, and
    /// it takes nothing from a transfer.
    pub(crate) async fn lease_giving_way<F>(
        &self,
        of: ViewingFor,
        make: impl Fn() -> F,
    ) -> Result<Option<Lease<'_>>>
    where
        F: Future<Output = Result<Endpoint>>,
    {
        let mut slots = self.slots.lock().await;
        if self.waiting.load(Ordering::Acquire) > 0 {
            return Ok(None);
        }
        self.take(&mut slots, of, &make, None).await
    }

    /// The endpoint for a new request `of`, if there is or can be one now:
    /// the one made for it, or a new one, in the place of an unused one if
    /// all `MAX_VIEWING` are there. None if every one is in use for others.
    async fn take<F>(
        &self,
        slots: &mut Vec<Slot>,
        of: ViewingFor,
        make: &impl Fn() -> F,
        waited: Option<Duration>,
    ) -> Result<Option<Lease<'_>>>
    where
        F: Future<Output = Result<Endpoint>>,
    {
        // Past their life, or not taking new requests and unused: gone.
        let (gone, kept): (Vec<Slot>, Vec<Slot>) = slots.drain(..).partition(|slot| {
            slot.made.elapsed() >= self.max_life
                || (!slot.takes_new_requests(self.reuse_for) && !slot.in_use())
        });
        *slots = kept;
        close(gone);
        if let Some(slot) = slots
            .iter()
            .find(|s| s.of == of && s.takes_new_requests(self.reuse_for))
        {
            return Ok(Some(self.hold(slot, waited)));
        }
        if slots.len() >= MAX_VIEWING
            && let Some(idle) = slots.iter().position(|slot| !slot.in_use())
        {
            // Unused, but still taking requests for its author: it gives
            // way to someone waiting.
            close(vec![slots.remove(idle)]);
        }
        if slots.len() >= MAX_VIEWING {
            return Ok(None);
        }
        let endpoint = make().await?;
        self.made.fetch_add(1, Ordering::Relaxed);
        let pool = match &self.traffic {
            Some(traffic) => store::counted_pool(&endpoint, traffic),
            None => store::new_pool(&endpoint),
        };
        let inner = Arc::new(ViewingEndpoint { pool, endpoint });
        self.end_at_life(&inner);
        slots.push(Slot {
            of,
            made: Instant::now(),
            users: Arc::default(),
            inner,
        });
        let slot = slots.last().expect("just pushed");
        Ok(Some(self.hold(slot, waited)))
    }

    fn hold(&self, slot: &Slot, waited: Option<Duration>) -> Lease<'_> {
        slot.users.fetch_add(1, Ordering::AcqRel);
        Lease {
            viewing: self,
            users: slot.users.clone(),
            inner: slot.inner.clone(),
            waited: waited.unwrap_or_default(),
        }
    }

    /// Closes the endpoint once it has lived `max_life`, transfers or not.
    fn end_at_life(&self, inner: &Arc<ViewingEndpoint>) {
        let weak: Weak<ViewingEndpoint> = Arc::downgrade(inner);
        let life = self.max_life;
        tokio::spawn(async move {
            tokio::time::sleep(life).await;
            if let Some(inner) = weak.upgrade() {
                debug!("a viewing endpoint reached its longest life");
                inner.endpoint.close().await;
            }
        });
    }

    /// Closes them all, when the node stops.
    pub async fn close_all(&self) {
        let gone: Vec<Slot> = self.slots.lock().await.drain(..).collect();
        for slot in gone {
            slot.inner.endpoint.close().await;
        }
    }
}

fn close(slots: Vec<Slot>) {
    for slot in slots {
        tokio::spawn(async move { slot.inner.endpoint.close().await });
    }
}

/// Takes one of `limit` turns an hour, if one is free at `now`. `taken` holds
/// when each turn in the last hour was taken, oldest first.
fn take_turn(taken: &mut VecDeque<Instant>, now: Instant, limit: usize) -> bool {
    while taken
        .front()
        .is_some_and(|at| now.saturating_duration_since(*at) >= AN_HOUR)
    {
        taken.pop_front();
    }
    if taken.len() >= limit {
        return false;
    }
    taken.push_back(now);
    true
}

/// Shuffles `list`: a viewer takes hosts in an order of its own.
pub(crate) fn in_own_order<T>(list: &mut [T]) {
    for i in (1..list.len()).rev() {
        let j = ((random_fraction() * (i + 1) as f64) as usize).min(i);
        list.swap(i, j);
    }
}

impl Core {
    /// Fetches media of `note`, a found post that its owner hasn't followed or
    /// shared, through a viewing endpoint, from public sources only: the
    /// media endpoints its author's profile gives, then those of resharers a
    /// directory listed as hosting it (ADR 0025), each from the newest
    /// profile held. Never through this node's own endpoints.
    pub(crate) async fn watch_found(
        &self,
        blob: &BlobHash,
        (id, note): &(ObjectId, Note),
        class: BlobClass,
        declared: u64,
    ) -> Result<u64> {
        let mut sources: Vec<Source> = Vec::new();
        let add = |sources: &mut Vec<Source>, source: Source| {
            if !sources.iter().any(|s| s.endpoint == source.endpoint) {
                sources.push(source);
            }
        };
        let authors = self.db.media_endpoints_of(&note.actor)?;
        // In this viewer's own order, so viewers spread over the hosts rather
        // than all taking the same first 3 (ADR 0025, amended after step 5).
        let mut hosts = self.db.found_hosts_of(id)?;
        in_own_order(&mut hosts);
        for person in hosts.into_iter().take(MAX_FOUND_HOSTS) {
            for bound in self.db.media_endpoints_of(&person)? {
                add(&mut sources, Source::media(&bound));
            }
        }
        if sources.is_empty() && authors.is_empty() {
            bail!("{NO_PRIVATE_SOURCE} (no profile held gives a media endpoint for it)");
        }
        let lease = self
            .viewing
            .lease(ViewingFor::Author(note.actor), || self.viewing_endpoint())
            .await
            .context(NO_PRIVATE_SOURCE)?;
        // The resharers its author names (ADR 0025), asked through the
        // viewing endpoint too. A deleted post stops here.
        let ask = async {
            match authors.first() {
                Some(author) => {
                    self.ask_author_for_hosts(
                        &lease.inner.endpoint,
                        EndpointAddr::new(author.endpoint),
                        (id, note),
                        blob,
                    )
                    .await
                }
                None => Ok((Vec::new(), None)),
            }
        };
        // The author's node through its hop, if it offers a way and this
        // node fetches through carriers (ADR 0043); otherwise, or if that
        // fails, the relays as before.
        let author_node = authors.first().map(|bound| bound.public);
        let over_circuit = |offer: Option<CircuitOffer>| async move {
            match author_node {
                Some(node) => {
                    self.try_over_circuit(blob, node, offer.as_ref(), class.into(), declared)
                        .await
                }
                None => None,
            }
        };
        // Then the sources not yet tried: those its author named, and its
        // author's own last, as they're the ones to spare.
        let then = |mut named: Vec<Source>, tried: &[Source]| {
            in_own_order(&mut named);
            let mut rest = tried.to_vec();
            for source in named {
                if source.node != self.endpoint.id()
                    && !self.nodes_of(&note.actor).contains(&source.node)
                {
                    add(&mut rest, source);
                }
            }
            for bound in &authors {
                add(&mut rest, Source::media(bound));
            }
            rest.split_off(tried.len())
        };
        // A large file comes from the first 3 at once (ADR 0025), so one
        // listed host doesn't serve every viewer alone; its author's own are
        // still asked only after the rest, one at a time.
        let author_nodes: Vec<_> = authors.iter().map(|bound| bound.public).collect();
        // A resharer with a hop of its own is reached through it, and by
        // the relay only if that fails (ADR 0043). Asked only for a large
        // file, which is what crawls through a relay.
        let download = async |sources: Vec<Source>| {
            let mut offers = Vec::new();
            if declared > store::SMALL_BLOB && self.fetches_through_carriers() {
                let resharers: Vec<Source> = sources
                    .iter()
                    .filter(|s| !author_nodes.contains(&s.node))
                    .cloned()
                    .collect();
                offers = self
                    .ask_hosts_for_offers(&lease.inner.endpoint, &resharers, id, blob)
                    .await;
            }
            let mut sources = Sources {
                at_once: sources,
                in_turn: Vec::new(),
            };
            sources.spare(&author_nodes);
            self.download_offered(
                blob,
                sources,
                offers,
                (class.into(), declared),
                Some(&lease.inner.pool),
            )
            .await
        };
        let fetched = if sources.is_empty() {
            // Nothing to start with: hear the author out first.
            let (named, offer) = ask.await?;
            match over_circuit(offer).await {
                Some(size) => Ok(size),
                None => download(then(named, &[])).await,
            }
        } else {
            // Start with the listed hosts while the author is asked, so an
            // author who's off costs no wait (real nodes: 10 s of 11.8 s).
            let started = Instant::now();
            let mut ask = pin!(ask);
            let mut listed = pin!(download(sources.clone()));
            tokio::select! {
                biased;
                asked = &mut ask => {
                    // A `Delete` drops the download under way.
                    let (named, offer) = asked?;
                    match listed.await {
                        Ok(size) => Ok(size),
                        Err(e) => match over_circuit(offer).await {
                            Some(size) => Ok(size),
                            None => match then(named, &sources) {
                                rest if rest.is_empty() => Err(e),
                                rest => download(rest).await,
                            },
                        },
                    }
                }
                done = &mut listed => match done {
                    // The author still has a moment to say it's deleted.
                    Ok(size) => match tokio::time::timeout_at(started + DELETE_GRACE, ask).await {
                        Ok(Err(e)) => {
                            self.still_named(blob, size).await?;
                            Err(e)
                        }
                        _ => Ok(size),
                    },
                    Err(e) => {
                        let (named, offer) = ask.await?;
                        match over_circuit(offer).await {
                            Some(size) => Ok(size),
                            None => match then(named, &sources) {
                                rest if rest.is_empty() => Err(e),
                                rest => download(rest).await,
                            },
                        }
                    }
                },
            }
        };
        drop(lease);
        match fetched {
            Ok(size) => {
                info!(blob = %blob.fmt_short(), "fetched a found post's media through a viewing endpoint");
                Ok(size)
            }
            Err(e) => Err(e.context(NO_PRIVATE_SOURCE)),
        }
    }

    /// Fetches the picture of `actor`, someone this node doesn't follow,
    /// through a viewing endpoint (ADR 0032), from the media endpoints their
    /// profile gives, so their node never learns who opened their profile.
    /// At most `MAX_ICONS_PER_HOUR` an hour.
    pub(crate) async fn watch_icon(
        &self,
        blob: &BlobHash,
        actor: &PublicKey,
        class: BlobClass,
        declared: u64,
    ) -> Result<u64> {
        let mut sources: Vec<Source> = Vec::new();
        for bound in self.db.media_endpoints_of(actor)? {
            if !sources.iter().any(|s| s.endpoint == bound.endpoint) {
                sources.push(Source::media(&bound));
            }
        }
        if sources.is_empty() {
            bail!("{NO_PRIVATE_PICTURE} (their profile gives no media endpoint)");
        }
        ensure!(
            self.viewing.icon_turn(),
            "this node has fetched {MAX_ICONS_PER_HOUR} profile pictures in the last hour; \
             try again later"
        );
        let lease = self
            .viewing
            .lease(ViewingFor::Author(*actor), || self.viewing_endpoint())
            .await
            .context(NO_PRIVATE_PICTURE)?;
        let sources = Sources {
            at_once: Vec::new(),
            in_turn: sources,
        };
        let fetched = self
            .store
            .download_through(blob, sources, class, declared, &lease.inner.pool)
            .await;
        drop(lease);
        let size = fetched.context(NO_PRIVATE_PICTURE)?;
        info!(blob = %blob.fmt_short(), "fetched a profile picture through a viewing endpoint");
        Ok(size)
    }

    /// A new viewing endpoint: a key made for it, relay-only, published
    /// nowhere. It finds sources by their IDs but doesn't publish its own.
    pub(crate) async fn viewing_endpoint(&self) -> Result<Endpoint> {
        let net = &self.config.network;
        if net.relay == crate::config::RelayChoice::Disabled && !on_simulated_network(&self.sim) {
            bail!("viewing endpoints need a relay, and relays are off");
        }
        let key = SecretKey::generate();
        let relays = self.tracker.relays().relay_only();
        let fallback = relays.fallback().cloned();
        let builder = endpoint_builder_unpublished(net, &self.lookup, &relays)?
            .hooks(self.tracker.with_relays(relays))
            .clear_ip_transports();
        let endpoint = crate::endpoints::sim_network(builder, &self.sim, &key, true)
            .secret_key(key)
            .bind()
            .await
            .context("starting a viewing endpoint")?;
        if let Some(fallback) = fallback {
            fallback.follow(&endpoint);
        }
        Ok(endpoint)
    }
}

#[cfg(test)]
mod tests {
    use iroh::{RelayMode, endpoint::presets};

    use super::*;

    async fn endpoint() -> Result<Endpoint> {
        Ok(Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0".parse::<std::net::SocketAddr>()?)?
            .bind()
            .await?)
    }

    fn author(byte: u8) -> PublicKey {
        SecretKey::from_bytes(&[byte; 32]).public()
    }

    fn id(lease: &Lease<'_>) -> iroh::EndpointId {
        lease.inner.endpoint.id()
    }

    #[test]
    fn strangers_pictures_take_turns_of_an_hour() {
        let start = Instant::now();
        let mut taken = VecDeque::new();
        for i in 0..3 {
            assert!(take_turn(&mut taken, start + Duration::from_secs(i), 3));
        }
        assert!(!take_turn(&mut taken, start + Duration::from_secs(60), 3));
        // An hour after the first, its turn is free again, and only its.
        assert!(take_turn(&mut taken, start + AN_HOUR, 3));
        assert!(!take_turn(&mut taken, start + AN_HOUR, 3));
        assert!(take_turn(
            &mut taken,
            start + AN_HOUR + Duration::from_secs(1),
            3
        ));
    }

    #[test]
    fn each_viewer_takes_the_hosts_in_an_order_of_its_own() {
        let listed: Vec<usize> = (0..16).collect();
        let mut first = std::collections::HashSet::new();
        for _ in 0..200 {
            let mut hosts = listed.clone();
            super::in_own_order(&mut hosts);
            first.insert(hosts[0]);
            hosts.sort();
            assert_eq!(hosts, listed);
        }
        // Each comes first 1 time in 16, so one is missing from 200 draws
        // about once in 25,000 runs, and 5 missing never in practice. In the
        // listed order, only the first would ever come first.
        assert!(first.len() >= 12, "{first:?}");
    }

    #[tokio::test]
    async fn one_author_shares_an_endpoint_and_another_gets_their_own() {
        let viewing = Viewing::new(REUSE_FOR, MAX_LIFE);
        let thumbnail = viewing
            .lease(ViewingFor::Author(author(1)), endpoint)
            .await
            .unwrap();
        let video = viewing
            .lease(ViewingFor::Author(author(1)), endpoint)
            .await
            .unwrap();
        assert_eq!(id(&thumbnail), id(&video));
        // And after both are done, for that author's other posts.
        let first = id(&thumbnail);
        drop((thumbnail, video));
        assert_eq!(
            id(&viewing
                .lease(ViewingFor::Author(author(1)), endpoint)
                .await
                .unwrap()),
            first
        );
        let other = viewing
            .lease(ViewingFor::Author(author(2)), endpoint)
            .await
            .unwrap();
        assert_ne!(id(&other), first);
        assert_eq!(viewing.made(), 2);
        viewing.close_all().await;
    }

    /// A community's fetches from a peer never share an endpoint with a
    /// private viewing, even of the same key: they're kept apart by what
    /// they're for.
    #[tokio::test]
    async fn community_fetches_and_private_viewing_never_share_an_endpoint() {
        let viewing = Viewing::new(REUSE_FOR, MAX_LIFE);
        let key = author(1);
        let watching = viewing
            .lease(ViewingFor::Author(key), endpoint)
            .await
            .unwrap();
        let fetching = viewing
            .lease(ViewingFor::Peer(key), endpoint)
            .await
            .unwrap();
        assert_ne!(id(&watching), id(&fetching));
        let again = viewing
            .lease(ViewingFor::Peer(key), endpoint)
            .await
            .unwrap();
        assert_eq!(id(&again), id(&fetching));
        viewing.close_all().await;
    }

    #[tokio::test]
    async fn a_new_request_after_the_reuse_time_gets_a_new_key_and_a_transfer_goes_on() {
        let viewing = Viewing::new(Duration::from_millis(200), MAX_LIFE);
        let under_way = viewing
            .lease(ViewingFor::Author(author(1)), endpoint)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let later = viewing
            .lease(ViewingFor::Author(author(1)), endpoint)
            .await
            .unwrap();
        assert_ne!(id(&later), id(&under_way));
        // The transfer under way keeps its endpoint.
        assert!(!under_way.inner.endpoint.is_closed());
        // Once it's done, its endpoint goes, at the next look.
        let old = under_way.inner.clone();
        drop(under_way);
        drop(
            viewing
                .lease(ViewingFor::Author(author(2)), endpoint)
                .await
                .unwrap(),
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(old.endpoint.is_closed());
        viewing.close_all().await;
    }

    #[tokio::test]
    async fn a_fifth_author_waits_for_a_free_endpoint() {
        let viewing = Arc::new(Viewing::new(REUSE_FOR, MAX_LIFE));
        let mut held = Vec::new();
        for byte in 1..=MAX_VIEWING as u8 {
            held.push(
                viewing
                    .lease(ViewingFor::Author(author(byte)), endpoint)
                    .await
                    .unwrap(),
            );
        }
        let fifth = viewing.lease(ViewingFor::Author(author(9)), endpoint);
        let waited = tokio::time::timeout(Duration::from_millis(300), fifth).await;
        assert!(
            waited.is_err(),
            "a fifth author shared or went over the limit"
        );
        assert_eq!(viewing.made(), MAX_VIEWING);

        // One finishing frees a place, and the fifth gets a key of its own.
        let ids: Vec<_> = held.iter().map(id).collect();
        let waiting = {
            let viewing = viewing.clone();
            tokio::spawn(async move {
                let lease = viewing
                    .lease(ViewingFor::Author(author(9)), endpoint)
                    .await
                    .unwrap();
                id(&lease)
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished());
        drop(held.remove(0));
        let fifth = tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("the fifth went on waiting")
            .unwrap();
        assert!(!ids.contains(&fifth));
        drop(held);
        viewing.close_all().await;
    }

    /// What gives way takes an endpoint only when one is free and nobody
    /// waits for one: it takes none from a transfer, and one that waits
    /// goes first.
    #[tokio::test]
    async fn what_gives_way_takes_only_a_free_endpoint_nobody_waits_for() {
        let viewing = Arc::new(Viewing::new(REUSE_FOR, MAX_LIFE));
        let giving_way = |byte: u8| {
            let viewing = viewing.clone();
            async move {
                viewing
                    .lease_giving_way(ViewingFor::Peer(author(byte)), endpoint)
                    .await
                    .unwrap()
                    .map(|lease| id(&lease))
            }
        };
        // Free: it has one, and lets it go when it's done.
        assert!(giving_way(20).await.is_some());
        let mut held = Vec::new();
        for byte in 1..=MAX_VIEWING as u8 {
            held.push(
                viewing
                    .lease(ViewingFor::Author(author(byte)), endpoint)
                    .await
                    .unwrap(),
            );
        }
        // The unused one it had made gave way to the fourth transfer, and
        // with all four in use it gets none, and none is closed for it.
        assert_eq!(viewing.made(), 1 + MAX_VIEWING);
        assert!(giving_way(21).await.is_none());
        assert_eq!(viewing.made(), 1 + MAX_VIEWING);
        assert!(held.iter().all(|l| !l.inner.endpoint.is_closed()));

        // A fifth transfer waits for one. A transfer finishes: the place
        // is the waiter's, and what gives way gets none, before the waiter
        // has it and after.
        let (has_it, had_it) = tokio::sync::oneshot::channel();
        let (finish, finished) = tokio::sync::oneshot::channel::<()>();
        let waiter = {
            let viewing = viewing.clone();
            tokio::spawn(async move {
                let lease = viewing
                    .lease(ViewingFor::Author(author(9)), endpoint)
                    .await
                    .unwrap();
                let _ = has_it.send(());
                let _ = finished.await;
                drop(lease);
            })
        };
        while viewing.waiting.load(Ordering::Acquire) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(giving_way(21).await.is_none());
        drop(held.remove(0));
        assert!(giving_way(21).await.is_none());
        had_it.await.unwrap();
        assert_eq!(viewing.waiting.load(Ordering::Acquire), 0);
        assert!(giving_way(21).await.is_none());
        // Another finishes, and nobody waits: it has one.
        drop(held.remove(0));
        assert!(giving_way(21).await.is_some());
        // A place is free, and a transfer is counted as waiting for one:
        // it still gets none. That's the moment between a transfer's end
        // and the waiter's turn.
        let waiting = Waiting::begin(&viewing.waiting);
        assert!(giving_way(21).await.is_none());
        drop(waiting);
        assert!(giving_way(21).await.is_some());
        let _ = finish.send(());
        waiter.await.unwrap();
        drop(held);
        viewing.close_all().await;
    }

    #[tokio::test]
    async fn an_endpoint_ends_at_its_longest_life_even_in_use() {
        let viewing = Viewing::new(REUSE_FOR, Duration::from_millis(200));
        let lease = viewing
            .lease(ViewingFor::Author(author(1)), endpoint)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(lease.inner.endpoint.is_closed());
        let next = viewing
            .lease(ViewingFor::Author(author(1)), endpoint)
            .await
            .unwrap();
        assert_ne!(id(&next), id(&lease));
        viewing.close_all().await;
    }
}
