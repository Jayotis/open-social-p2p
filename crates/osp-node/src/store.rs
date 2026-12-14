//! Content-addressed blob storage and transfer, within the storage quotas
//! and the serving limits.
//!
//! This is the only module that uses iroh-blobs (ADR 0002). It is still
//! pre-1.0, so keeping it behind this small interface means an API change, or
//! a replacement, touches one file.
//!
//! Every blob we keep has a named tag, and iroh-blobs' garbage collector
//! deletes blobs without one. So evicting a blob means forgetting it in the
//! database and removing its tag; the collector frees the disk space on its
//! next run.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fmt,
    ops::Range,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use iroh::{
    Endpoint, EndpointId,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use iroh_blobs::{
    BlobsProtocol, Hash,
    api::{
        TempTag,
        blobs::BlobStatus,
        proto::{Bitfield, ExportRangesItem},
        remote::GetProgressItem,
    },
    get::{
        GetError,
        fsm::{self, AtBlobHeaderNextError, DecodeError},
    },
    protocol::{ChunkRanges, ChunkRangesExt, ERR_INTERNAL, ERR_LIMIT, ERR_PERMISSION, GetRequest},
    provider::events::{
        AbortReason, ConnectMode, EventMask, EventSender, ObserveMode, ProviderMessage,
        RequestMode, RequestUpdate, ThrottleMode,
    },
    store::{
        GcConfig, ProtectCb, ProtectOutcome,
        fs::{FsStore, options::Options},
    },
    util::connection_pool::{self, ConnectionPool, PoolConnectError},
};
use n0_future::{FuturesUnordered, StreamExt, boxed::BoxStream};
use osp_proto::{BlobHash, rpc::BlockTarget, universe::EventWhat};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch},
    task::JoinHandle,
};
use tracing::{debug, info, warn};

use crate::{
    busy::{CloseWatch, PeerBusy},
    community_first_spread::{self as first_spread, FIRST_SPREAD_MS, HOLDER_FIRST_MS, Spread},
    community_traffic::{FirstSpread, Refused},
    config::{ServingConfig, StorageConfig, SwarmConfig},
    db::{BlobClass, BlobHold, Db, ServingList, day_of, now_ms, partners::Way},
    health,
    network::round_trip,
    peers::{self, Event},
};

/// Give up on a node that has sent no new bytes of the blob for this long,
/// and ask the next: its connection may have dropped out. Longer than a busy node takes to
/// refuse (`BUSY_WAIT`), so a refusal is still heard as one.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Give up on a whole download once no new bytes of the blob have come
/// from any node for this long: every node asked has stalled, refused or
/// couldn't be reached for that long. A download still moving, however
/// slowly (a carrier, Tor), goes on.
const DOWNLOAD_IDLE: Duration = Duration::from_secs(10 * 60);
/// Give up on a whole download after this long, however it's going, so a
/// node sending just enough not to stall can't hold it forever. A ten-minute
/// video, about 110 MB at the media profile's cap (ADR 0005), still arrives
/// at 8 KB/s.
const DOWNLOAD_CAP: Duration = Duration::from_secs(4 * 60 * 60);
/// How long to wait for a connection to a node that may have a blob. Long
/// enough for a first connection through a relay, so a node that is merely
/// slow to reach isn't taken for one that can't be reached.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Most nodes one blob is fetched from at once, each sending a part of it
/// (doc 13). A `WhoHosts` reply names up to six followers with a copy;
/// three of them give most of the speed, and leave the others free for
/// other nodes fetching it.
pub(crate) const MAX_SOURCES: usize = 3;
/// Parts are at least this big, so only a blob at least twice this size is
/// fetched in parts. A smaller one takes moments from one node, and each
/// node asked costs a connection and one of its transfer places.
const MIN_PART: u64 = 1 << 20;
/// Parts start on a multiple of this, the blob store's block size: a node
/// always sends whole blocks, so two parts never share one.
const BLOCK: u64 = 16 << 10;
/// A node's rate for its part is judged once it has been sending for this
/// long.
const RATE_AFTER: Duration = Duration::from_millis(500);
/// A node that has sent nothing of its part for this long has stalled, as
/// far as handing its part to another node goes. Longer than a busy node
/// takes to refuse (`BUSY_WAIT`), so a node waiting for a place is heard as
/// busy rather than handed on. Chosen over 2 s from one pair of simulated
/// runs (docs/testing/network-conditions.md, "Switching away from slow
/// hosts"), where it did better but the runs varied more than they
/// differed: if real use shows downloads waiting on silent nodes, try it
/// shorter.
const SLOW_START: Duration = Duration::from_secs(12);
/// A part is split by its node's and the taker's rates only if that brings
/// its end at least this much sooner: equal nodes with little to go aren't
/// worth a new request.
const SPLIT_GAIN: Duration = Duration::from_secs(2);
/// How often a node with nothing to do looks again for a part to take, as
/// the others' rates become known; and how often a node whose part was
/// all taken, while it sends nothing, is checked on.
const RECHECK: Duration = Duration::from_millis(250);
/// Longest a node that says it hosts one of our blobs has to send the piece
/// we ask for (`check_hosting`), connecting included. Its request waits for
/// the answer, for up to 30 s (`REQUEST_TIMEOUT` in `social.rs`).
const HOSTING_CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// How often the garbage collector deletes blobs nothing keeps any more:
/// evicted ones, and the remains of failed downloads.
pub(crate) const GC_INTERVAL: Duration = Duration::from_secs(600);

/// Downloads must leave at least this much free on the disk: the level at
/// which `status` warns.
const MIN_FREE_DISK: u64 = health::LOW_DISK_BYTES;

/// Names of the tags that keep our blobs from the garbage collector.
const TAG_PREFIX: &str = "osp/";

/// Most media transfers served to other nodes at once. Half of them, rounded
/// up, may go to strangers: nodes that neither follow us nor are our
/// devices. A crowd of strangers then can't crowd out our followers.
const MAX_TRANSFERS: usize = 8;
/// One transfer place for each this many megabits a second of upload, the
/// cap's or, with no cap, the fastest measured (`LargePlaces`): the
/// v1-720p video bitrate (ADR 0005). Each transfer then goes fast enough
/// to finish a video in minutes, and early copies become sources for
/// others sooner, rather than every transfer crawling along together until
/// they time out.
const MBPS_PER_TRANSFER: f64 = 1.5;
/// Fewest transfer places, however slow the upload. A node with no upload
/// cap starts with these, until it has measured its upload.
const MIN_TRANSFERS: usize = 2;
/// With no upload cap, the media the node serves is measured over this long
/// at a time. (The owner's phone reads media another way, which isn't.)
const MEASURE_OVER: Duration = Duration::from_secs(5);
/// And over at least this many round trips of the slowest connection that
/// sent in it. What has left the node may still be waiting in a queue
/// along the way, a relay's or a VPN's: up to a round trip's worth, as the
/// round trip includes the wait. Over this many it reads an eighth fast at
/// most. Under 625 ms, as at home and on most relayed paths, 5 s is longer.
const MEASURE_ROUND_TRIPS: u32 = 8;
/// How often what has left on each connection serving media is read. What
/// a transfer hands QUIC isn't what has left: QUIC takes up to the fetcher's
/// window at once, faster than a home connection sends it, and a photo is
/// all handed over before much of it has gone.
const READ_SENT_EVERY: Duration = Duration::from_millis(500);
/// Most at once for any one node.
const MAX_TRANSFERS_PER_NODE: usize = 2;
/// How long a request over one of those limits waits for a place. After
/// that it is refused as busy, and the requester tries another host.
const BUSY_WAIT: Duration = Duration::from_secs(10);
/// A node fetching a blob in parts asks for its next part as soon as one
/// ends. Its places are kept for it this long after a transfer of part of
/// a blob, so that request doesn't wait behind others: to the rest, it's
/// as if the node fetched the whole blob in one transfer.
const KEEP_PLACES: Duration = Duration::from_secs(2);
/// Blobs this small, such as thumbnails, have places of their own, so they
/// aren't held up behind videos. Each takes a moment to send.
pub(crate) const SMALL_BLOB: u64 = 1 << 20;
/// A request for no more than this much of a larger blob takes a moment
/// too, so it takes a small place: a node checking that we host the blob
/// asks for one block of it (`check_hosting`), and a slow node's places
/// may all be busy.
const SMALL_REQUEST: u64 = BLOCK;
/// Most small transfers at once. They don't count toward `MAX_TRANSFERS`.
const MAX_SMALL_TRANSFERS: usize = 8;

/// Which provider events we want to see. Every data request is intercepted so
/// the serving rules can refuse it, with news of its transfer, which says how
/// much was sent to each node (ADR 0011); pushes (writes into our store) are
/// off. `protocol` turns on throttling when there is an upload cap.
/// How often a transfer of a file served only for a community checks that
/// its subscription is still active.
const COMMUNITY_SERVE_CHECK: Duration = Duration::from_secs(1);

const EVENT_MASK: EventMask = EventMask {
    connected: ConnectMode::Intercept,
    get: RequestMode::InterceptLog,
    get_many: RequestMode::InterceptLog,
    push: RequestMode::Disabled,
    observe: ObserveMode::Intercept,
    // Every 16 KiB sent waits for our go-ahead: the pacing for an upload
    // cap, and the only way to stop a transfer under way (a community's
    // file whose subscription stops).
    throttle: ThrottleMode::Intercept,
};

pub(crate) struct ContentStore {
    store: FsStore,
    /// Connections to nodes we download from, reused while they're in use:
    /// from the media endpoint on a node that has one (ADR 0014).
    pool: ConnectionPool,
    /// Those from the direct endpoint, to nodes our rule allows.
    direct_pool: Option<ConnectionPool>,
    db: Arc<Db>,
    /// Where the blobs live, for checking free disk space.
    dir: PathBuf,
    cache_quota: u64,
    replica_quota: u64,
    /// Bytes promised to downloads still running, by class.
    reserved: Mutex<BTreeMap<BlobClass, u64>>,
    /// Most nodes one blob is fetched from at once (`MAX_SOURCES`).
    max_sources: usize,
    /// The places for serving large transfers, once `protocol` has set them up.
    large_places: OnceLock<LargePlaces>,
    /// With `SimSettings::serve_share`: the share of each file's chunks
    /// served, and the salt that picks which.
    serve_share: OnceLock<(f64, u64)>,
    /// With `SimSettings::community_file_copies_an_hour`: the most whole
    /// copies of one community file sent an hour.
    file_copies: OnceLock<usize>,
    /// Set with `SimSettings::community_first_spread` off: the owner's new
    /// files have no first spread (`community_first_spread`).
    no_first_spread: OnceLock<()>,
    /// Set with `SimSettings::community_holder_first_spread` on: a holder's
    /// own first spread, a variant (`community_first_spread`).
    holder_first_spread: OnceLock<()>,
    /// What's been sent for communities, by kind.
    pub(crate) traffic: Arc<crate::community_traffic::Counters>,
}

impl ContentStore {
    /// Opens the store, makes its tags match the database, and trims the
    /// cache to its quota. Evicted blobs are deleted every `gc_every`. A
    /// blob is fetched from up to `max_sources` nodes at once.
    pub async fn open(
        dir: &Path,
        endpoint: &Endpoint,
        db: Arc<Db>,
        quotas: &StorageConfig,
        gc_every: Duration,
        max_sources: usize,
    ) -> Result<Self> {
        // The collector waits until the tags have been checked.
        let ready = Arc::new(AtomicBool::new(false));
        let mut options = Options::new(dir);
        options.gc = Some(GcConfig {
            interval: gc_every,
            add_protected: Some(wait_until(ready.clone())),
        });
        let store = FsStore::load_with_opts(dir.join("blobs.db"), options)
            .await
            .with_context(|| format!("opening blob store in {}", dir.display()))?;
        let traffic = Arc::default();
        let this = Self {
            store,
            pool: counted_pool(endpoint, &traffic),
            direct_pool: None,
            db,
            dir: dir.to_path_buf(),
            cache_quota: quotas.cache_quota_mb << 20,
            replica_quota: quotas.replica_quota_mb << 20,
            reserved: Mutex::new(BTreeMap::new()),
            max_sources: max_sources.max(1),
            large_places: OnceLock::new(),
            serve_share: OnceLock::new(),
            file_copies: OnceLock::new(),
            no_first_spread: OnceLock::new(),
            holder_first_spread: OnceLock::new(),
            traffic,
        };
        this.reconcile().await?;
        let over = this.db.evictable_bytes()?.saturating_sub(this.cache_quota);
        if over > 0 {
            let evicted = this.db.evict_cache(over)?;
            info!(blobs = evicted.len(), "trimmed the cache to its quota");
            this.untag(evicted).await;
        }
        ready.store(true, Ordering::Release);
        Ok(this)
    }

    /// Fetches from sources that say so through `endpoint`, the node's direct
    /// one (ADR 0014).
    pub fn with_direct_endpoint(mut self, endpoint: &Endpoint) -> Self {
        self.direct_pool = Some(counted_pool(endpoint, &self.traffic));
        self
    }

    /// The connections to fetch from `source` on.
    fn pool_for(&self, source: &Source) -> &ConnectionPool {
        match (&self.direct_pool, source.from_direct) {
            (Some(pool), true) => pool,
            _ => &self.pool,
        }
    }

    /// A protocol handler that serves blobs by the rules in ADR 0003, plus the
    /// task that applies those rules. Abort the task when shutting down.
    pub fn protocol(
        &self,
        serving: &ServingConfig,
        swarm: &SwarmConfig,
    ) -> (ServedBlobs, JoinHandle<()>) {
        let pacer = (serving.max_upload_mbps > 0).then(|| Pacer::new(serving.max_upload_mbps));
        let (events, rx) = EventSender::channel(64, EVENT_MASK);
        let mut places = Places::new(serving.max_upload_mbps);
        places.sends = FileSends::new(self.file_copies.get().copied().unwrap_or(0));
        places.first_spread = self.no_first_spread.get().is_none();
        places.holder_first_spread = self.holder_first_spread.get().is_some();
        let _ = self.large_places.set(places.large.clone());
        let connections = Connections::default();
        // With a cap, nothing is measured.
        let measure =
            (pacer.is_none()).then(|| measure_sent(connections.clone(), places.large.clone()));
        // Every endpoint so far serves the public list (ADR 0026).
        let rules = Rules {
            list: ServingList::Public,
            share_prefetched: swarm.share_prefetched,
        };
        let part = self.serve_share.get().copied();
        let rules = enforce_serving_rules(
            rx,
            self.db.clone(),
            pacer,
            places,
            rules,
            part,
            self.traffic.clone(),
        );
        let task = tokio::spawn(async move {
            match measure {
                Some(measure) => {
                    tokio::select! {
                        () = rules => {}
                        () = measure => {}
                    }
                }
                None => rules.await,
            }
        });
        let blobs = BlobsProtocol::new(&self.store, Some(events));
        (ServedBlobs { blobs, connections }, task)
    }

    /// Large transfers served at once, and with no upload cap, the fastest
    /// the node has been measured sending to other nodes, in Mbit/s, once
    /// it has been.
    pub fn serving(&self) -> (usize, Option<f64>) {
        self.large_places.get().map_or((0, None), LargePlaces::now)
    }

    /// Copies a local file into the store and records it under `hold`.
    pub async fn import(&self, path: &Path, hold: impl Into<BlobHold>) -> Result<(BlobHash, u64)> {
        let hold = hold.into();
        let path = path
            .canonicalize()
            .with_context(|| format!("reading {}", path.display()))?;
        let len = std::fs::metadata(&path)?.len();
        if let Some(free) = health::disk_free(&self.dir) {
            let promised: u64 = self.lock_reserved().values().sum();
            ensure!(
                free.saturating_sub(promised) > len,
                "not enough free disk space to store {} ({})",
                path.display(),
                mb(len)
            );
        }
        let temp = self
            .store
            .add_path(&path)
            .temp_tag()
            .await
            .with_context(|| format!("importing {}", path.display()))?;
        let hash = temp.hash();
        let size = self.size(hash).await?.context("imported blob is missing")?;
        self.keep(hash, hold, size).await?;
        Ok((to_blob_hash(hash), size))
    }

    pub async fn has(&self, hash: &BlobHash) -> Result<bool> {
        Ok(self.store.has(to_hash(hash)).await?)
    }

    /// Adds `hold` to a blob stored completely, as when a community's
    /// record uses a file this node has for another reason (ADR 0047 §4.3).
    /// False if it isn't here whole.
    pub(crate) async fn hold_if_complete(&self, hash: &BlobHash, hold: BlobHold) -> Result<bool> {
        let h = to_hash(hash);
        let Some(size) = self.size(h).await? else {
            return Ok(false);
        };
        self.keep(h, hold, size).await?;
        Ok(true)
    }

    /// The blob's size if it is stored completely.
    pub async fn stored_size(&self, hash: &BlobHash) -> Result<Option<u64>> {
        self.size(to_hash(hash)).await
    }

    /// Downloads a blob from `sources`, and records it under `hold`.
    /// Every chunk is verified against the hash before it is stored.
    /// `declared` is the size the blob's post gives: room is made for that
    /// much, and the download stops if more arrives.
    pub async fn download(
        &self,
        hash: &BlobHash,
        sources: Sources,
        hold: impl Into<BlobHold>,
        declared: u64,
    ) -> Result<u64> {
        self.download_with(hash, sources, hold, declared, None)
            .await
    }

    /// As `download`, but connecting only through `pool`, a viewing
    /// endpoint's (ADR 0024), never through the node's own endpoints.
    pub async fn download_through(
        &self,
        hash: &BlobHash,
        sources: Sources,
        hold: impl Into<BlobHold>,
        declared: u64,
        pool: &ConnectionPool,
    ) -> Result<u64> {
        self.download_with(hash, sources, hold, declared, Some(pool))
            .await
    }

    pub(crate) async fn download_with(
        &self,
        hash: &BlobHash,
        sources: Sources,
        hold: impl Into<BlobHold>,
        declared: u64,
        via: Option<&ConnectionPool>,
    ) -> Result<u64> {
        let route = Route {
            pool: via,
            ..Route::default()
        };
        self.download_tallied(hash, sources, hold, declared, route, &mut Tally::default())
            .await
    }

    /// As `download`, with why it failed, if it did, and how each attempt
    /// of an endpoint ended, for the diagnostic of community fetches.
    /// `room`, if given, hears each run of new bytes as they're checked,
    /// and stops the download when it says there's no room for them (ADR
    /// 0047, amended 2026-12-11: copies go as checked bytes come).
    /// `lessor`, if given, leases each attempt a viewing endpoint for its
    /// source, which it connects from rather than the node's own endpoints
    /// (ADR 0047, the route's correction). Either way, what comes is the
    /// node's own work, noted as through its own endpoints.
    pub(crate) async fn download_observed<'r>(
        &self,
        hash: &BlobHash,
        sources: Sources,
        hold: impl Into<BlobHold>,
        declared: u64,
        room: Option<RoomWatch<'r>>,
        lessor: Option<Lessor<'r>>,
    ) -> Observed {
        let mut tally = Tally::default();
        let result = self
            .download_tallied(
                hash,
                sources,
                hold,
                declared,
                Route {
                    pool: None,
                    lessor,
                    room,
                },
                &mut tally,
            )
            .await;
        let failure = result
            .is_err()
            .then(|| tally.failure.unwrap_or(DownloadFailure::Other));
        Observed {
            result,
            failure,
            attempts: tally.attempts,
            per_source: std::mem::take(&mut tally.per_source),
            partial: std::mem::take(&mut tally.partial),
            sent: std::mem::take(&mut tally.sent),
        }
    }

    async fn download_tallied(
        &self,
        hash: &BlobHash,
        sources: Sources,
        hold: impl Into<BlobHold>,
        declared: u64,
        route: Route<'_>,
        tally: &mut Tally,
    ) -> Result<u64> {
        let hold = hold.into();
        let class = hold.class;
        // The owner blocked it (ADR 0042 §5): never fetched again.
        if self.db.is_blocked(&BlockTarget::File { hash: *hash })? {
            tally.failure = Some(DownloadFailure::Refused);
            bail!("the owner blocked this file");
        }
        // The project's hide list holds it (§6), while the list is on, and
        // no post by the owner or someone they excepted names it.
        if self.db.hides_file(hash)? && !self.db.may_fetch_listed(hash)? {
            tally.failure = Some(DownloadFailure::Refused);
            bail!("the project's hide list holds this file");
        }
        let h = to_hash(hash);
        if let Some(size) = self.size(h).await? {
            // Already here. Hosting it for others still has to fit that quota.
            let _room = if class == BlobClass::Replica
                && self.db.blob_class(hash)? < Some(BlobClass::Replica)
            {
                tally.failure = Some(DownloadFailure::NoRoom);
                let room = self.reserve(class, size).await?;
                tally.failure = None;
                Some(room)
            } else {
                None
            };
            self.keep(h, hold, size).await?;
            return Ok(size);
        }
        if sources.is_empty() {
            tally.failure = Some(DownloadFailure::NoSources);
            bail!("no known providers for {hash}");
        }
        tally.failure = Some(DownloadFailure::NoRoom);
        let _room = self.reserve(class, declared).await?;
        tally.failure = None;
        // Keeps the collector off the partial blob until it has its tag.
        let _downloading = self.store.tags().temp_tag(h).await?;
        debug!(%hash, ?sources, "downloading");
        self.fetch(
            h,
            &sources,
            declared,
            &Deadline::new(DOWNLOAD_IDLE, DOWNLOAD_CAP),
            route,
            tally,
        )
        .await
        .with_context(|| format!("download of {} failed", hash.fmt_short()))?;
        let size = self
            .size(h)
            .await?
            .context("downloaded blob is incomplete")?;
        self.keep(h, hold, size).await?;
        // Only what the node fetched by itself: what its owner opened, or
        // watched through a viewing identity, is no event (ADR 0033 §4).
        if route.pool.is_none()
            && matches!(class, BlobClass::Prefetch | BlobClass::Replica)
            && let Err(e) = self.note_fetched(hash, tally)
        {
            debug!("noting a fetch: {e:#}");
        }
        // A community's file, checked whole: work for its partner record
        // (ADR 0047 §4.2), from everyone who sent part of it.
        if route.pool.is_none()
            && class == BlobClass::Community
            && let Some(founding) = hold.post
            && let Err(e) = self.note_community_partners(
                &osp_proto::CommunityId::from_bytes(*founding.as_bytes()),
                hash,
                tally,
            )
        {
            debug!("noting community partners: {e:#}");
        }
        // A file fetched ahead of time for a followed author, with no one
        // waiting, is the swarm's work (ADR 0023).
        if route.pool.is_none()
            && class == BlobClass::Prefetch
            && let Err(e) = self.note_partners(hash, tally)
        {
            debug!("noting partners: {e:#}");
        }
        Ok(size)
    }

    /// Credits the nodes that sent part of `blob`, now complete and
    /// checked, as partners for its author's swarm: the followers among
    /// them. Not the author's nodes, nor the nodes followed and the hosts
    /// their posts name: everyone asks those, so they're asked last.
    fn note_partners(&self, blob: &BlobHash, tally: &Tally) -> Result<()> {
        let Some(author) = self.db.blob_author(blob)? else {
            return Ok(());
        };
        let authors = self.db.nodes_of(&author)?;
        let public: Vec<EndpointId> = self.db.hosts(blob)?.iter().map(|a| a.id).collect();
        let now = now_ms();
        for (node, bytes) in &tally.sent {
            if authors.contains(node) || *node == author || public.contains(node) {
                continue;
            }
            let endpoint = tally
                .reached_at
                .iter()
                .find(|(n, _)| n == node)
                .map_or(*node, |(_, e)| *e);
            self.db
                .credit_partner(&author, node, &endpoint, Way::ServedMe, *bytes, now)?;
        }
        Ok(())
    }

    /// Credits the nodes that sent part of a community's file, now complete
    /// and checked, as partners for the community's swarm, and counts each
    /// as a confirmed copy of it (ADR 0047 §4.4).
    fn note_community_partners(
        &self,
        community: &osp_proto::CommunityId,
        blob: &BlobHash,
        tally: &Tally,
    ) -> Result<()> {
        let now = now_ms();
        self.db.standing_log().push(|| {
            let endpoint = |node: &EndpointId| {
                tally
                    .reached_at
                    .iter()
                    .find(|(n, _)| n == node)
                    .map_or(*node, |(_, e)| *e)
            };
            crate::standing_events::StandingEvent::FileDone {
                community: *community,
                blob: *blob,
                sources: tally.sent.iter().map(|(n, b)| (endpoint(n), *b)).collect(),
                authors: self
                    .db
                    .file_authors(community, blob)
                    .map(|a| a.into_iter().collect())
                    .unwrap_or_default(),
                at_ms: now,
            }
        });
        for (node, bytes) in &tally.sent {
            if *bytes > 0 {
                self.db.note_confirmed(community, blob, node, now)?;
            }
            let endpoint = tally
                .reached_at
                .iter()
                .find(|(n, _)| n == node)
                .map_or(*node, |(_, e)| *e);
            self.db
                .credit_partner(community, node, &endpoint, Way::ServedMe, *bytes, now)?;
            // Work for vouching (ADR 0048 §5.1), from the endpoint that
            // sent it, with the authors of the records naming the file.
            if *bytes > 0 {
                let authors = self.db.file_authors(community, blob)?;
                self.db
                    .note_work(community, &endpoint, crate::db::day_of(now), &authors, now)?;
            }
        }
        Ok(())
    }

    /// Notes a fetch the node made (ADR 0036 §1): whose media, how much
    /// came, who sent most of it (the author's own nodes together, if they
    /// sent at least as much as any other node; or a hosting resharer),
    /// and whether a copy
    /// sent it while the author's node couldn't be reached, in this fetch
    /// or the last sync with them.
    fn note_fetched(&self, blob: &BlobHash, tally: &Tally) -> Result<()> {
        if tally.sent.is_empty() {
            return Ok(());
        }
        let (author, post) = self.db.media_names(blob)?;
        let authors = match &author {
            Some(author) => self.db.nodes_of(author)?,
            None => Vec::new(),
        };
        let from_copies = || tally.sent.iter().filter(|(n, _)| !authors.contains(n));
        // The author's node is asked last, so a copy that sent it all may
        // have left it unasked: then the last sync with the author says.
        let author_away = tally.unreachable.iter().any(|n| authors.contains(n))
            || author
                .as_ref()
                .is_some_and(|a| self.db.last_sync_failed(a).unwrap_or(false));
        let kept_by_copy = from_copies().next().is_some() && author_away;
        // Who sent it, kept beside the event so that summing it with the
        // post's other files counts all their bytes.
        let mut sources = crate::events::Sources::default();
        for (node, bytes) in &tally.sent {
            if authors.contains(node) {
                sources.author = sources.author.saturating_add(*bytes);
            } else {
                let b = sources.others.entry(*node).or_default();
                *b = b.saturating_add(*bytes);
            }
        }
        let from_author = sources.mostly_author();
        // The copy that sent most; on a tie, the lowest endpoint ID, so the
        // order the bytes came in doesn't choose.
        let top = from_copies().max_by(|(a, x), (b, y)| x.cmp(y).then_with(|| b.cmp(a)));
        let host = match top {
            Some((node, _)) if !from_author => self.db.hosting_resharer(blob, node)?,
            _ => None,
        };
        let what = EventWhat::Fetched {
            author,
            post,
            bytes: tally.sent.iter().map(|(_, b)| b).sum(),
            host,
            kept_by_copy,
            from_author,
        };
        self.db.add_fetch_event_at(what, Some(sources), now_ms())
    }

    /// Keeps the collector off what has arrived of `hash`, as a download in
    /// progress does, until the returned guard is dropped: for a fetch that
    /// failed and will be tried again. The collector runs every
    /// `GC_INTERVAL`, and without this it deletes what arrived while the
    /// fetch waits, so the next try fetches all of it again.
    pub async fn keep_partial(&self, hash: &BlobHash) -> Result<KeptPartial> {
        let tag = self.store.tags().temp_tag(to_hash(hash)).await?;
        Ok(KeptPartial(tag))
    }

    /// The checked bytes of `hash` here, all of it or what a stopped fetch
    /// left.
    pub(crate) async fn present_bytes(&self, hash: &BlobHash) -> Result<u64> {
        let request = Arc::new(GetRequest::blob(to_hash(hash)));
        Ok(self
            .store
            .remote()
            .local_for_request(request)
            .await?
            .local_bytes())
    }

    /// Checks that `source` serves a blob we hold, as it says it does (doc
    /// 13): asks it for one 1 KiB chunk picked at random, which is checked
    /// against the hash as it arrives. A node without the blob can't send
    /// it, unless it fetches that chunk from a node with it.
    pub async fn check_hosting(&self, hash: &BlobHash, source: Source) -> Result<()> {
        let size = self
            .size(to_hash(hash))
            .await?
            .context("this node doesn't hold it")?;
        self.check_piece(hash, size, source).await
    }

    /// The same check, of a blob this node doesn't hold, by the size its post
    /// declares: a directory checking a resharer's copy (ADR 0025). The hash
    /// covers the piece and the size, so a node without the blob can't pass.
    pub async fn check_piece(&self, hash: &BlobHash, size: u64, source: Source) -> Result<()> {
        let hash = to_hash(hash);
        let chunks = size.div_ceil(1024).max(1);
        let chunk = ((crate::sync::random_fraction() * chunks as f64) as u64).min(chunks - 1);
        let request = GetRequest::blob_ranges(hash, ChunkRanges::chunk(chunk));
        let stage = std::sync::atomic::AtomicU8::new(CheckStage::Connecting as u8);
        let at = |s: CheckStage| stage.store(s as u8, Ordering::Relaxed);
        // How the connection had closed, if the check failed after connecting.
        let closure = std::sync::Mutex::new(None);
        let check = async {
            let conn = self
                .pool_for(&source)
                .get_or_connect(source.endpoint)
                .await?;
            let mut watch = CloseWatch::new(&conn);
            let asked = async {
                at(CheckStage::Asking);
                let connected = fsm::start((*conn).clone(), request, Default::default())
                    .next()
                    .await?;
                let fsm::ConnectedNext::StartRoot(start) = connected.next().await? else {
                    bail!("it sent no blob");
                };
                at(CheckStage::Answering);
                // The size it gives is checked too: the hash covers it.
                let fsm::EndBlobNext::Closing(closing) = start.next().drain().await?.next() else {
                    bail!("it sent more than the blob");
                };
                closing.next().await?;
                Ok(())
            }
            .await;
            // A node with all its places for strangers taken closes the
            // connection as busy (ADR 0047 §4.2, busy peers).
            asked.map_err(|e| {
                let closed = watch.closure(&conn);
                *closure.lock().unwrap_or_else(|e| e.into_inner()) = Some(closed);
                if closed.busy() {
                    e.context(PeerBusy)
                } else {
                    e
                }
            })
        };
        let checked =
            tokio::time::timeout(crate::community::network_wait(HOSTING_CHECK_TIMEOUT), check)
                .await;
        let stage = CheckStage::from(stage.load(Ordering::Relaxed));
        let closure = *closure.lock().unwrap_or_else(|e| e.into_inner());
        match checked {
            Ok(done) => done.map_err(|e| {
                e.context(CheckFailedAt {
                    stage,
                    timed_out: false,
                    closure,
                })
            }),
            Err(elapsed) => Err(anyhow::Error::new(elapsed)
                .context("it took too long")
                .context(CheckFailedAt {
                    stage,
                    timed_out: true,
                    closure: None,
                })),
        }
    }

    /// Serves only `share` of each file's chunks, a fixed random set, from
    /// now on: a partial-file host for the simulator (ADR 0047 §4.6).
    pub(crate) fn serve_only(&self, share: f64) {
        let salt = (crate::sync::random_fraction() * u64::MAX as f64) as u64;
        let _ = self.serve_share.set((share, salt));
    }

    /// Sends at most `copies` whole copies of one community file an hour
    /// from now on, besides to the owner's followers and devices: past
    /// them, a request is refused as busy (`FileSends`). Before `protocol`.
    pub(crate) fn limit_file_copies(&self, copies: usize) {
        let _ = self.file_copies.set(copies);
    }

    /// Gives the owner's new files no first spread from now on: they're
    /// served as any file is. Before `protocol`.
    pub(crate) fn no_first_spread(&self) {
        let _ = self.no_first_spread.set(());
    }

    /// Gives a new post's file this node came to hold a holder's own first
    /// spread from now on, a variant. Before `protocol`.
    pub(crate) fn holder_first_spread(&self) {
        let _ = self.holder_first_spread.set(());
    }

    /// Space free on the disk the blobs are on, if it can be read.
    pub(crate) fn disk_free(&self) -> Option<u64> {
        health::disk_free(&self.dir)
    }

    /// Promises disk space to a file a device is uploading, until the
    /// returned guard is dropped. Uploads and downloads count each other's
    /// promises, and leave the same space free on the disk.
    pub async fn reserve_upload(&self, bytes: u64) -> Result<Reservation<'_>> {
        self.reserve(BlobClass::Own, bytes).await
    }

    /// Disk space promised to transfers in progress, in bytes.
    pub fn promised(&self) -> u64 {
        self.lock_reserved().values().sum()
    }

    /// Fails if hosting `bytes` more for others would go over the replica
    /// quota. Downloads check this themselves; this is for checking a
    /// whole post before fetching any of it.
    pub fn check_replica_room(&self, bytes: u64) -> Result<()> {
        let reserved = self.lock_reserved();
        self.replica_room(&reserved, bytes)
    }

    /// Writes a stored blob to a file.
    pub async fn export(&self, hash: &BlobHash, target: &Path) -> Result<()> {
        let target: PathBuf = if target.is_absolute() {
            target.to_path_buf()
        } else {
            std::env::current_dir()?.join(target)
        };
        self.store
            .export(to_hash(hash), &target)
            .await
            .with_context(|| format!("exporting {} to {}", hash.fmt_short(), target.display()))?;
        Ok(())
    }

    /// Writes `len` bytes of a stored blob, starting at `offset`, to `out`.
    pub async fn write_range<W: AsyncWrite + Unpin>(
        &self,
        hash: &BlobHash,
        offset: u64,
        len: u64,
        out: &mut W,
    ) -> Result<()> {
        let end = offset.checked_add(len).context("range out of bounds")?;
        let mut items = self
            .store
            .export_ranges(to_hash(hash), offset..end)
            .stream();
        let mut position = offset;
        while let Some(item) = items.next().await {
            match item {
                ExportRangesItem::Size(_) => {}
                ExportRangesItem::Data(leaf) => {
                    ensure!(
                        leaf.offset == position,
                        "blob store returned bytes out of order"
                    );
                    out.write_all(&leaf.data).await?;
                    position += leaf.data.len() as u64;
                }
                ExportRangesItem::Error(e) => bail!("reading {}: {e}", hash.fmt_short()),
            }
        }
        ensure!(position == end, "blob {} is incomplete", hash.fmt_short());
        Ok(())
    }

    /// A blob that may still be on its way here, to read as its bytes
    /// arrive. Each byte was checked against the hash before it was stored.
    pub async fn arriving(&self, hash: &BlobHash) -> Result<Arriving> {
        let hash = to_hash(hash);
        let mut news = self.store.observe(hash).stream().await?.boxed();
        let have = news
            .next()
            .await
            .context("the blob store didn't say what it has")?;
        Ok(Arriving {
            store: self.store.clone(),
            hash,
            news,
            have,
        })
    }

    async fn size(&self, hash: Hash) -> Result<Option<u64>> {
        Ok(match self.store.status(hash).await? {
            BlobStatus::Complete { size } => Some(size),
            _ => None,
        })
    }

    /// Fetches what is still missing of a blob from `sources`, until it is
    /// complete or `deadline` passes (no new bytes for a while, or the
    /// cap: [`Deadline`]). A large one comes in parts from
    /// several of `sources.at_once` (`fetch_in_parts`); then the nodes that
    /// didn't fail there, and `sources.in_turn`, are asked one at a time,
    /// each only for what the ones before it didn't send. How each attempt
    /// ended is logged (ADR 0011). Stops once more than `declared` bytes
    /// have arrived: a provider can't send bytes that don't match the
    /// hash, but the post's author can declare a smaller size than the blob
    /// has. Fails with [`Busy`] if one of them refused as busy.
    async fn fetch(
        &self,
        hash: Hash,
        sources: &Sources,
        declared: u64,
        deadline: &Deadline,
        route: Route<'_>,
        tally: &mut Tally,
    ) -> Result<()> {
        let request = Arc::new(GetRequest::blob(hash));
        let remote = self.store.remote();
        let in_parts = self.max_sources > 1
            && sources.at_once.len() > 1
            && declared >= 2 * MIN_PART
            && !remote
                .local_for_request(request.clone())
                .await?
                .is_complete();
        let failed = if in_parts {
            self.fetch_in_parts(hash, &sources.at_once, declared, deadline, route, tally)
                .await?
        } else {
            Vec::new()
        };
        if failed.iter().any(|(_, o)| *o == Outcome::NoRoom) {
            tally.failure = Some(DownloadFailure::NoRoom);
            bail!("no room left for it: what could go for it is gone");
        }
        let mut busy = failed.iter().any(|(_, outcome)| *outcome == Outcome::Busy);
        let rest = sources
            .at_once
            .iter()
            .chain(&sources.in_turn)
            .filter(|node| !failed.iter().any(|(f, _)| f == *node));
        // A node may be here by two endpoints, for when it can't be reached at
        // the first. One that answered there has said what it would say.
        let mut answered: Vec<EndpointId> = Vec::new();
        for &node in rest {
            if answered.contains(&node.node) {
                continue;
            }
            let local = remote.local_for_request(request.clone()).await?;
            if local.is_complete() {
                return Ok(());
            }
            let stop = Stop::PastDeclared {
                local: local.local_bytes(),
                declared,
            };
            let attempt = self
                .attempt(node, local.missing(), stop, deadline, route)
                .await;
            self.record(hash, &attempt, tally);
            match attempt.outcome {
                Outcome::Completed => return Ok(()),
                Outcome::NoRoom => {
                    tally.failure = Some(DownloadFailure::NoRoom);
                    bail!("no room left for it: what could go for it is gone")
                }
                Outcome::Stopped => {
                    tally.failure = Some(DownloadFailure::Oversized);
                    bail!("it is bigger than its post says ({declared} bytes), so it was stopped")
                }
                Outcome::Busy => busy = true,
                _ => {}
            }
            if !matches!(attempt.outcome, Outcome::Unreachable | Outcome::NotTried) {
                answered.push(node.node);
            }
            if deadline.passed() {
                tally.failure = Some(DownloadFailure::TimedOut);
                return Err(Unsent("it timed out").into());
            }
        }
        // The parts may have brought all of it, with no node left to ask.
        if remote.local_for_request(request).await?.is_complete() {
            return Ok(());
        }
        if busy {
            tally.failure = Some(DownloadFailure::Busy);
            return Err(Busy.into());
        }
        tally.failure = Some(DownloadFailure::NoneSent);
        Err(Unsent("no provider could send it").into())
    }

    /// Fetches what is missing of a blob's first `declared` bytes in parts,
    /// from up to `max_sources` of `nodes` at once, in their order. Each
    /// node is asked for one stretch of the blob, its part, so it keeps
    /// one transfer place throughout, as for a whole blob. A node that
    /// finishes takes over the end of the part that will take longest
    /// (`split_slowest`), and looks again every `RECHECK` while there's
    /// none worth taking. What a node that fails didn't send goes to a node that has
    /// sent its part, whose place is kept for it (`KEEP_PLACES`); only if
    /// none is left fetching does it go to a node not asked yet, which
    /// may well be as busy. So no more nodes fetch at once than the first
    /// few asked. Returns the nodes that failed, and how: they aren't
    /// asked again. Whatever is still missing at the end, `fetch` asks for
    /// from one node at a time.
    async fn fetch_in_parts(
        &self,
        hash: Hash,
        nodes: &[Source],
        declared: u64,
        deadline: &Deadline,
        route: Route<'_>,
        tally: &mut Tally,
    ) -> Result<Vec<(Source, Outcome)>> {
        let have = self.store.observe(hash).await?;
        let sources = nodes.len().min(self.max_sources);
        let mut todo = plan_parts(&missing(&have, declared), sources);
        // Nodes that sent their part, with the rate they sent it at, and
        // nodes not asked yet.
        let mut done: Vec<(Source, Option<f64>)> = Vec::new();
        let mut unasked: VecDeque<Source> = nodes.iter().copied().collect();
        let mut running: Vec<Arc<Part>> = Vec::new();
        let mut attempts = FuturesUnordered::new();
        let mut failed = Vec::new();
        // Nodes that said they don't have it, such as partners that don't
        // yet (ADR 0023): each gives its place to the next node at once.
        let mut not_hosting = 0;
        loop {
            while !deadline.passed() {
                // The first few nodes not asked yet start the parts; after
                // that, one is asked only when no node is fetching.
                let asked = nodes.len() - unasked.len() - not_hosting;
                let next = match done.last() {
                    Some(&(node, rate)) => Some((node, rate)),
                    None if asked < sources || attempts.is_empty() => {
                        unasked.front().map(|node| (*node, None))
                    }
                    None => None,
                };
                let Some((node, rate)) = next else { break };
                let Some(range) = todo.pop_front().or_else(|| split_slowest(&running, rate)) else {
                    break;
                };
                // Off the list it came from.
                if !done.is_empty() {
                    done.pop();
                } else {
                    unasked.pop_front();
                }
                let part = Arc::new(Part::new(range));
                running.push(part.clone());
                attempts.push(self.fetch_part(hash, node, part, deadline, route));
            }
            let next = if done.is_empty() {
                attempts.next().await
            } else {
                match tokio::time::timeout(RECHECK, attempts.next()).await {
                    Ok(next) => next,
                    // A part may be worth taking now.
                    Err(_) => continue,
                }
            };
            let Some((part, attempt)) = next else {
                break;
            };
            running.retain(|p| !Arc::ptr_eq(p, &part));
            self.record(hash, &attempt, tally);
            // No room for more: the other parts stop with it.
            if attempt.outcome == Outcome::NoRoom {
                failed.push((attempt.source, attempt.outcome));
                break;
            }
            if attempt.outcome == Outcome::Completed {
                done.push((attempt.source, attempt.rate()));
            } else {
                // One not tried stays off `failed`, so it's asked in turn.
                if attempt.outcome != Outcome::NotTried {
                    failed.push((attempt.source, attempt.outcome));
                }
                if attempt.outcome == Outcome::NotHosting {
                    not_hosting += 1;
                }
                let rest = part.reached()..part.end();
                if !rest.is_empty() {
                    todo.push_front(rest);
                }
            }
        }
        Ok(failed)
    }

    /// Asks `node` for `part` of a blob.
    async fn fetch_part(
        &self,
        hash: Hash,
        node: Source,
        part: Arc<Part>,
        deadline: &Deadline,
        route: Route<'_>,
    ) -> (Arc<Part>, Attempt) {
        let ranges = ChunkRanges::bytes(part.start..part.end());
        let request = GetRequest::blob_ranges(hash, ranges);
        let attempt = self
            .attempt(node, request, Stop::PastPart(&part), deadline, route)
            .await;
        (part, attempt)
    }

    /// Logs how an attempt ended, and adds it to the node's record (ADR 0011).
    fn record(&self, hash: Hash, attempt: &Attempt, tally: &mut Tally) {
        attempt.log(hash);
        tally.count(attempt);
        peers::record(
            &self.db,
            &attempt.source.node,
            Event::Download {
                outcome: attempt.outcome,
                bytes: attempt.bytes,
                took: attempt.took,
                first_byte: attempt.first_byte,
            },
        );
        // Bad data ends a partner, whatever the fetch was for (ADR 0023).
        if attempt.outcome == Outcome::BadData {
            let source = attempt.source;
            let marked = self
                .db
                .blob_author(&to_blob_hash(hash))
                .and_then(|author| match author {
                    Some(author) => {
                        self.db
                            .bad_partner(&author, &source.node, &source.endpoint, now_ms())
                    }
                    None => Ok(()),
                });
            if let Err(e) = marked {
                debug!("marking a partner that sent bad data: {e:#}");
            }
            // And in each community using the file (ADR 0047 §4.4): no
            // partner of it for 30 days, its claims not taken for 7. Only
            // bytes shown wrong count; a failed connection costs nothing.
            let marked = self
                .db
                .communities_using(&to_blob_hash(hash))
                .and_then(|communities| {
                    let now = now_ms();
                    self.db.standing_log().push(|| {
                        crate::standing_events::StandingEvent::BadData {
                            endpoint: source.endpoint,
                            blob: to_blob_hash(hash),
                            communities: communities.clone(),
                            at_ms: now,
                        }
                    });
                    for c in communities {
                        self.db
                            .bad_partner(&c, &source.node, &source.endpoint, now)?;
                        self.db.doubt_claims(&c, &source.endpoint, now)?;
                        // Its work here stops counting (ADR 0048 §5.1).
                        self.db.work_bad_data(&c, &source.endpoint, now)?;
                    }
                    Ok(())
                });
            if let Err(e) = marked {
                debug!("marking a community partner that sent bad data: {e:#}");
            }
        }
    }

    /// Asks one node for `request`: part or all of what is still missing
    /// of a blob. It goes on until the node has sent all of it, or `stop`
    /// says enough has arrived, or no new bytes of the blob come for
    /// `STALL_TIMEOUT`.
    async fn attempt(
        &self,
        source: Source,
        request: GetRequest,
        stop: Stop<'_>,
        deadline: &Deadline,
        route: Route<'_>,
    ) -> Attempt {
        let started = Instant::now();
        let node = source.node;
        let mut attempt = Attempt {
            source,
            outcome: Outcome::Failed,
            bytes: 0,
            took: Duration::ZERO,
            first_byte: None,
            partial: false,
        };
        // Whether it ended lacking a chunk, past the blob's header.
        let mut lacked_a_chunk = false;
        let left = || deadline.left();
        let blob = request.hash.fmt_short();
        // A viewing endpoint for this source, if the route leases them,
        // waited for within the deadline as a connection is. With none in
        // time, or none made, the source isn't tried, as when our own pool
        // is at one of its limits.
        let lease = match (route.pool, route.lessor) {
            (None, Some(lessor)) => {
                match tokio::time::timeout(left(), lessor(source.endpoint)).await {
                    Ok(Ok(lease)) => Some(lease),
                    Ok(Err(e)) => {
                        debug!(node = %node.fmt_short(), %blob, "no viewing endpoint for it: {e:#}");
                        attempt.outcome = Outcome::NotTried;
                        attempt.took = started.elapsed();
                        return attempt;
                    }
                    Err(_) => {
                        debug!(node = %node.fmt_short(), %blob, "no viewing endpoint free in time");
                        attempt.outcome = Outcome::NotTried;
                        attempt.took = started.elapsed();
                        return attempt;
                    }
                }
            }
            _ => None,
        };
        let pool = match (route.pool, &lease) {
            (Some(pool), _) => pool,
            (None, Some(lease)) => &lease.inner.pool,
            (None, None) => self.pool_for(&source),
        };
        debug!(
            node = %node.fmt_short(),
            %blob,
            carriers = route.pool.is_some(),
            leased = lease.is_some(),
            "download attempt starts"
        );
        let connecting = pool.get_or_connect(source.endpoint);
        attempt.outcome = match tokio::time::timeout(left(), connecting).await {
            Err(_) => {
                self.traffic.connect_failed();
                Outcome::Failed
            }
            Ok(Err(e)) => {
                debug!(node = %node.fmt_short(), "couldn't connect: {e}");
                let outcome = connect_outcome(&e);
                if outcome != Outcome::NotTried {
                    self.traffic.connect_failed();
                }
                outcome
            }
            Ok(Ok(conn)) => {
                let mut watch = CloseWatch::new(&conn);
                // How long the connection took: near nothing when the pool
                // already had one open.
                debug!(
                    node = %node.fmt_short(),
                    %blob,
                    connect_ms = started.elapsed().as_millis() as u64,
                    "download attempt: connected"
                );
                let at_connect = conn.stats();
                let mut progress = self
                    .store
                    .remote()
                    .execute_get(conn.clone(), request)
                    .stream();
                let requested = Instant::now();
                // Only new bytes put this off: a progress item also comes for
                // each 64-byte hash in the stream, so a path trickling those
                // could otherwise hold the download with no data arriving.
                let mut stalls_at = Instant::now() + STALL_TIMEOUT;
                // For the log, if it stalls: items since the last new bytes,
                // and when the last item of any kind came.
                let mut items_without_bytes = 0u64;
                let mut last_item: Option<Instant> = None;
                let outcome = loop {
                    let mut wait = left().min(stalls_at.saturating_duration_since(Instant::now()));
                    if let Stop::PastPart(_) = stop {
                        wait = wait.min(RECHECK);
                    }
                    match tokio::time::timeout(wait, progress.next()).await {
                        Err(_) => {
                            // All of the part was taken from a node that
                            // went quiet: it sent its share, if any.
                            if let Stop::PastPart(part) = stop
                                && part.reached() >= part.end()
                            {
                                break if attempt.bytes > 0 {
                                    Outcome::Completed
                                } else {
                                    Outcome::HandedOn
                                };
                            }
                            // Stalled, or out of time.
                            let stalled = Instant::now() >= stalls_at;
                            if stalled || left().is_zero() {
                                debug!(
                                    node = %node.fmt_short(),
                                    %blob,
                                    bytes = attempt.bytes,
                                    stalled,
                                    items_without_bytes,
                                    last_item_ms_ago =
                                        last_item.map(|t| t.elapsed().as_millis() as u64),
                                    "download attempt: no new bytes"
                                );
                                break Outcome::Failed;
                            }
                        }
                        // It ended without saying how.
                        Ok(None) => break Outcome::Failed,
                        Ok(Some(GetProgressItem::Progress(bytes))) => {
                            if attempt.first_byte.is_none() {
                                debug!(
                                    node = %node.fmt_short(),
                                    %blob,
                                    first_byte_ms = started.elapsed().as_millis() as u64,
                                    after_request_ms = requested.elapsed().as_millis() as u64,
                                    "download attempt: first bytes"
                                );
                            }
                            attempt.first_byte.get_or_insert_with(|| started.elapsed());
                            last_item = Some(Instant::now());
                            let added = bytes.saturating_sub(attempt.bytes);
                            if added > 0 {
                                deadline.moved();
                                stalls_at = Instant::now() + STALL_TIMEOUT;
                                items_without_bytes = 0;
                            } else {
                                items_without_bytes += 1;
                            }
                            attempt.bytes = bytes;
                            // Checked bytes take room as they come; with
                            // none left, it stops here.
                            if added > 0 && route.room.is_some_and(|room| !room(added)) {
                                break Outcome::NoRoom;
                            }
                            match stop {
                                Stop::PastDeclared { local, declared } => {
                                    if local + bytes > declared {
                                        break Outcome::Stopped;
                                    }
                                }
                                // The rest of the part is another node's
                                // now: this one has sent its share.
                                Stop::PastPart(part) => {
                                    if part.arrived(bytes) {
                                        break Outcome::Completed;
                                    }
                                }
                            }
                        }
                        Ok(Some(GetProgressItem::Done(_))) => break Outcome::Completed,
                        Ok(Some(GetProgressItem::Error(e))) => {
                            debug!(node = %node.fmt_short(), "download attempt failed: {e:#}");
                            lacked_a_chunk = partial_copy(&e);
                            break outcome_of(&e);
                        }
                    }
                };
                log_link(&conn, &at_connect, node, blob);
                // A node with all its places for strangers taken closes the
                // connection as busy (ADR 0047 §4.2, busy peers): the stream's error
                // alone says only that the connection is gone.
                match outcome {
                    Outcome::Failed | Outcome::Unreachable | Outcome::NotHosting
                        if watch.busy(&conn) =>
                    {
                        Outcome::Busy
                    }
                    outcome => outcome,
                }
            }
        };
        attempt.took = started.elapsed();
        attempt.partial = lacked_a_chunk && attempt.outcome == Outcome::NotHosting;
        attempt
    }

    /// Promises `bytes` of `class` space to a download until the returned
    /// guard is dropped. Cached and prefetched blobs share the cache quota;
    /// if it is full, they make room (`Db::evict_cache`). Replicas are never
    /// evicted, so a full replica quota is an error. Fails too if the
    /// download would leave the disk too full.
    async fn reserve(&self, class: BlobClass, bytes: u64) -> Result<Reservation<'_>> {
        let evicted = {
            let mut reserved = self.lock_reserved();
            if let Some(free) = health::disk_free(&self.dir) {
                let promised: u64 = reserved.values().sum();
                ensure!(
                    free.saturating_sub(promised) >= bytes.saturating_add(MIN_FREE_DISK),
                    "not enough free disk space: storing {} more would leave less than {} free",
                    mb(bytes),
                    mb(MIN_FREE_DISK)
                );
            }
            let evicted = match class {
                BlobClass::Cache | BlobClass::Prefetch => {
                    ensure!(
                        bytes <= self.cache_quota,
                        "{} is more than the whole media cache ({}, storage.cache_quota_mb)",
                        mb(bytes),
                        mb(self.cache_quota)
                    );
                    let downloading: u64 = reserved
                        .iter()
                        .filter(|(c, _)| c.is_evictable())
                        .map(|(_, n)| n)
                        .sum();
                    ensure!(
                        downloading + bytes <= self.cache_quota,
                        "the media cache is full of downloads in progress; try again shortly"
                    );
                    let stored = self.db.evictable_bytes()?;
                    let over = (stored + downloading + bytes).saturating_sub(self.cache_quota);
                    self.db.evict_cache(over)?
                }
                BlobClass::Replica => {
                    self.replica_room(&reserved, bytes)?;
                    Vec::new()
                }
                BlobClass::Own => Vec::new(),
                // The community budget is kept by each fetch's plan (ADR
                // 0047 §4.5), which never fetches past a share.
                BlobClass::Community => Vec::new(),
                // Its own quota comes with Help Distribute (ADR 0026 step 2).
                BlobClass::Distribute => bail!("helping distribute isn't built yet"),
            };
            *reserved.entry(class).or_default() += bytes;
            evicted
        };
        if !evicted.is_empty() {
            debug!(blobs = evicted.len(), "evicted cache blobs to make room");
        }
        self.untag(evicted).await;
        Ok(Reservation {
            store: self,
            class,
            bytes,
        })
    }

    fn replica_room(&self, reserved: &BTreeMap<BlobClass, u64>, bytes: u64) -> Result<()> {
        let used = self.db.class_bytes(BlobClass::Replica)?
            + reserved.get(&BlobClass::Replica).copied().unwrap_or(0);
        ensure!(
            used + bytes <= self.replica_quota,
            "hosting this would go over your replica quota: {} of {} is used, and this needs {} more. \
             Reshare without hosting, or raise storage.replica_quota_mb in config.toml",
            mb(used),
            mb(self.replica_quota),
            mb(bytes)
        );
        Ok(())
    }

    fn lock_reserved(&self) -> MutexGuard<'_, BTreeMap<BlobClass, u64>> {
        self.reserved.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes the tags match the database: every blob it lists is tagged,
    /// a cached or hosted blob whose data is gone is forgotten (it can be
    /// fetched again), and a tag it doesn't list, left by an eviction that
    /// was cut short, is removed.
    async fn reconcile(&self) -> Result<()> {
        for (hash, class) in self.db.blobs()? {
            let h = to_hash(&hash);
            if self.store.has(h).await? {
                self.tag(h).await?;
            } else if class == BlobClass::Own {
                warn!(hash = %hash.fmt_short(), "media of one of your posts is missing from the blob store");
            } else {
                warn!(hash = %hash.fmt_short(), ?class, "a stored blob is missing; forgetting it");
                self.db.remove_blob(&hash)?;
            }
        }
        let mut stale = Vec::new();
        let mut tags = self.store.tags().list_prefix(TAG_PREFIX).await?;
        while let Some(tag) = tags.next().await {
            let tag = tag?;
            if self.db.blob_class(&to_blob_hash(tag.hash))?.is_none() {
                stale.push(tag.name);
            }
        }
        for name in stale {
            self.store.tags().delete(name).await?;
        }
        Ok(())
    }

    /// Protects the blob with a named tag, so the collector keeps it, and
    /// records why it's kept.
    async fn keep(&self, hash: Hash, hold: BlobHold, size: u64) -> Result<()> {
        self.tag(hash).await?;
        self.db.put_blob(&to_blob_hash(hash), hold, size)
    }

    async fn tag(&self, hash: Hash) -> Result<()> {
        self.store.tags().set(tag_name(hash), hash).await?;
        Ok(())
    }

    /// Lets go of the files of a deleted post (ADR 0019). The database has
    /// forgotten them already, so they're refused from then on, and the
    /// collector deletes them.
    pub(crate) async fn let_go(&self, files: &[BlobHash]) {
        self.untag(files.to_vec()).await;
    }

    /// Lets the collector delete blobs the database has already forgotten.
    /// One that fails keeps its tag until the next start (see `reconcile`).
    async fn untag(&self, hashes: Vec<BlobHash>) {
        for hash in hashes {
            if let Err(e) = self.store.tags().delete(tag_name(to_hash(&hash))).await {
                warn!(hash = %hash.fmt_short(), "releasing an evicted blob failed: {e:#}");
            }
        }
    }
}

/// A node to fetch from: whose it is, which of its endpoints to connect to,
/// and which of ours to connect from (ADR 0014).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Source {
    /// Its public ID, the name for what's measured of it (ADR 0011).
    pub node: EndpointId,
    pub endpoint: EndpointId,
    /// From our direct endpoint, which shows it our address; otherwise from
    /// the media endpoint, or the only one a node without others has.
    pub from_direct: bool,
}

impl Source {
    /// A node's media endpoint, by its binding, connected to from anything
    /// but our direct endpoint.
    pub fn media(binding: &osp_proto::EndpointBinding) -> Self {
        Self {
            node: binding.public,
            endpoint: binding.endpoint,
            from_direct: false,
        }
    }
}

impl From<EndpointId> for Source {
    /// A node without other endpoints.
    fn from(node: EndpointId) -> Self {
        Self {
            node,
            endpoint: node,
            from_direct: false,
        }
    }
}

/// The nodes a download may come from (`ContentStore::download`).
#[derive(Debug, Clone, Default)]
pub(crate) struct Sources {
    /// Nodes that may each send part of a large blob at the same time, up
    /// to `MAX_SOURCES` at once, in this order: followers' copies, named
    /// for this download (doc 13).
    pub at_once: Vec<Source>,
    /// Then, one at a time, for whatever is still missing: the nodes that
    /// everyone asks, such as the author's.
    pub in_turn: Vec<Source>,
}

impl Sources {
    /// Nodes asked one at a time, in this order.
    pub fn one_at_a_time(nodes: Vec<Source>) -> Self {
        Self {
            at_once: Vec::new(),
            in_turn: nodes,
        }
    }

    /// Takes `nodes` out of `at_once`, so they're only asked one at a time,
    /// after the others there: they're the ones to spare, such as the
    /// author's, which everyone asks.
    pub fn spare(&mut self, nodes: &[EndpointId]) {
        let (spared, at_once) = self
            .at_once
            .drain(..)
            .partition(|source| nodes.contains(&source.node));
        self.at_once = at_once;
        for source in spared {
            if !self.contains(&source.node) {
                self.in_turn.push(source);
            }
        }
    }

    pub fn contains(&self, node: &EndpointId) -> bool {
        self.at_once.iter().any(|s| s.node == *node) || self.in_turn.iter().any(|s| s.node == *node)
    }

    pub fn is_empty(&self) -> bool {
        self.at_once.is_empty() && self.in_turn.is_empty()
    }
}

/// Space promised to one download or upload. Given back when dropped, by
/// which time the bytes are on the disk, or abandoned.
/// What has arrived of a blob, kept from the collector while a fetch of it
/// waits to be tried again (`ContentStore::keep_partial`).
pub(crate) struct KeptPartial(#[allow(dead_code)] TempTag);

/// Hears each run of new checked bytes of a download, and says whether
/// there's room for them; false stops it (`Outcome::NoRoom`).
pub(crate) type RoomWatch<'a> = &'a (dyn Fn(u64) -> bool + Sync);

/// A viewing endpoint for a download's attempt from one source, by the
/// source's endpoint (`Route::lessor`). It's held while the attempt lasts.
pub(crate) type Lessor<'a> = &'a (dyn Fn(EndpointId) -> LeaseFuture<'a> + Sync);

/// A `Lessor`'s lease, once a viewing endpoint is free.
pub(crate) type LeaseFuture<'a> =
    Pin<Box<dyn Future<Output = Result<crate::viewing::Lease<'a>>> + Send + 'a>>;

/// How a download runs, and whether what comes is the node's own work.
#[derive(Clone, Copy, Default)]
struct Route<'a> {
    /// Only through this pool, if it's given: a viewing endpoint's (ADR
    /// 0024) or a circuit's (ADR 0043). What comes isn't the node's own
    /// work, and isn't noted.
    pool: Option<&'a ConnectionPool>,
    /// Else, through a viewing endpoint leased for each source, if it's
    /// given, as a community's fetches go (ADR 0047, the route's
    /// correction), rather than through the node's own endpoints. What
    /// comes is the node's own work either way.
    lessor: Option<Lessor<'a>>,
    /// Hears each run of new checked bytes, and stops the download if
    /// there's no room for them (ADR 0047, amended 2026-12-11).
    room: Option<RoomWatch<'a>>,
}

impl fmt::Debug for KeptPartial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeptPartial")
    }
}

pub struct Reservation<'a> {
    store: &'a ContentStore,
    class: BlobClass,
    bytes: u64,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if let Some(n) = self.store.lock_reserved().get_mut(&self.class) {
            *n -= self.bytes;
        }
    }
}

/// How a download that devices wait on is going (see `Arriving`).
#[derive(Clone, Debug)]
pub(crate) enum Download {
    Running,
    Done,
    Failed(String),
}

/// A blob that may still be arriving: what the store has of it, kept up to
/// date while waiting for more.
pub(crate) struct Arriving {
    store: FsStore,
    hash: Hash,
    /// The store's news of what it has, whole each time.
    news: BoxStream<Bitfield>,
    have: Bitfield,
}

impl Arriving {
    /// Waits until the byte at `position` is here, then says where the
    /// bytes stored from there end. Fails if `download` is over first:
    /// with its error, or because the blob is shorter than its post says.
    pub async fn stored_from(
        &mut self,
        position: u64,
        download: &mut watch::Receiver<Download>,
    ) -> Result<u64> {
        loop {
            let end = stored_until(&self.have, position);
            if end > position {
                return Ok(end);
            }
            let state = download.borrow_and_update().clone();
            match state {
                Download::Running => tokio::select! {
                    news = self.news.next() => {
                        self.have = news.context("the blob store stopped saying what it has")?;
                    }
                    changed = download.changed() => {
                        changed.context("the download stopped without saying how")?;
                    }
                },
                Download::Done => {
                    // All of it is here, even if the news hasn't caught up.
                    self.have = self.store.observe(self.hash).await?;
                    let end = stored_until(&self.have, position);
                    ensure!(
                        end > position,
                        "{} ends before byte {position}",
                        to_blob_hash(self.hash).fmt_short()
                    );
                    return Ok(end);
                }
                Download::Failed(e) => bail!("{e}"),
            }
        }
    }
}

/// Where the bytes stored from `position` on end: `position` itself if the
/// byte there hasn't arrived.
fn stored_until(have: &Bitfield, position: u64) -> u64 {
    // Start, end, start, end... in 1 KiB chunks, with no last end when the
    // final range runs on past the end of the blob.
    for range in have.ranges.boundaries().chunks(2) {
        let start = range[0].to_bytes();
        let end = range.get(1).map_or(u64::MAX, |end| end.to_bytes());
        if start <= position && position < end {
            return end.min(have.size()).max(position);
        }
    }
    position
}

/// One node's share of a blob fetched in parts: the bytes from `start` to
/// its end. The end moves earlier when another node takes over the rest.
#[derive(Debug)]
struct Part {
    start: u64,
    /// Where the bytes the node has sent so far end.
    reached: AtomicU64,
    end: AtomicU64,
    /// When the node was asked, and when its first bytes came.
    asked: Instant,
    first_bytes: OnceLock<Instant>,
}

impl Part {
    fn new(range: Range<u64>) -> Self {
        Self {
            start: range.start,
            reached: AtomicU64::new(range.start),
            end: AtomicU64::new(range.end),
            asked: Instant::now(),
            first_bytes: OnceLock::new(),
        }
    }

    /// Bytes a second the node has sent the part at since its first bytes,
    /// or 0 if none came within `SLOW_START`. None while it's too soon to
    /// tell.
    fn rate(&self) -> Option<f64> {
        match self.first_bytes.get() {
            Some(first) => {
                let secs = first.elapsed().as_secs_f64();
                let sent = self.reached() - self.start;
                (secs >= RATE_AFTER.as_secs_f64()).then(|| sent as f64 / secs)
            }
            None => (self.asked.elapsed() >= SLOW_START).then_some(0.0),
        }
    }

    fn reached(&self) -> u64 {
        self.reached.load(Ordering::Relaxed)
    }

    fn end(&self) -> u64 {
        self.end.load(Ordering::Relaxed)
    }

    /// Bytes still to come.
    fn left(&self) -> u64 {
        self.end().saturating_sub(self.reached())
    }

    /// Notes that the node has sent `bytes` of the part. True once they
    /// run past its end. Stopping at the end itself could drop the last
    /// block: its bytes are counted before they're stored.
    fn arrived(&self, bytes: u64) -> bool {
        self.first_bytes.get_or_init(Instant::now);
        let reached = self.start + bytes;
        self.reached.store(reached, Ordering::Relaxed);
        reached > self.end()
    }
}

/// What of a blob's first `declared` bytes isn't here, in runs of whole
/// blocks, so the runs and the parts cut from them start on a block.
fn missing(have: &Bitfield, declared: u64) -> Vec<Range<u64>> {
    let gaps = &ChunkRanges::bytes(0..declared) - &have.ranges;
    let mut runs: Vec<Range<u64>> = Vec::new();
    // Start, end, start, end... in 1 KiB chunks, as in `stored_until`.
    for gap in gaps.boundaries().chunks(2) {
        let start = gap[0].to_bytes() / BLOCK * BLOCK;
        let end = gap
            .get(1)
            .map_or(declared, |end| end.to_bytes().div_ceil(BLOCK) * BLOCK)
            .min(declared);
        match runs.last_mut() {
            Some(last) if start <= last.end => last.end = last.end.max(end),
            _ => runs.push(start..end),
        }
    }
    runs
}

/// Cuts what is `missing` into parts for `sources` nodes, in the blob's
/// order: each about the same size, and at least `MIN_PART` unless a gap
/// is smaller.
fn plan_parts(missing: &[Range<u64>], sources: usize) -> VecDeque<Range<u64>> {
    let total: u64 = missing.iter().map(|gap| gap.end - gap.start).sum();
    let size = (total / sources.max(1) as u64).max(MIN_PART);
    let mut parts = VecDeque::new();
    for gap in missing {
        let len = gap.end - gap.start;
        let count = (len / size).max(1);
        let mut start = gap.start;
        for i in 1..count {
            let end = (gap.start + len * i / count) / BLOCK * BLOCK;
            parts.push_back(start..end);
            start = end;
        }
        parts.push_back(start..gap.end);
    }
    parts
}

/// For a node with nothing to do, which sent its last part at `rate` bytes
/// a second: takes over the end of a part from the node fetching it.
///
/// Once rates are known, that is the part that will take longest, split so
/// both nodes finish together: a node sending at a hundredth of the taker's
/// rate keeps a hundredth of the rest, and a stalled one none of it. Only
/// if that ends the part `SPLIT_GAIN` sooner. Until then, it is the back
/// half of the part with the most still to come, if that is at least two
/// `MIN_PART`s.
fn split_slowest(running: &[Arc<Part>], rate: Option<f64>) -> Option<Range<u64>> {
    let timed = running
        .iter()
        .filter(|part| part.left() > 0)
        .filter_map(|part| Some((part, part.rate()?)))
        .max_by(|(a, a_rate), (b, b_rate)| {
            // Seconds to go at its rate, endless for a stalled node.
            let secs = |part: &Part, rate: f64| {
                if rate > 0.0 {
                    part.left() as f64 / rate
                } else {
                    f64::INFINITY
                }
            };
            secs(a, *a_rate).total_cmp(&secs(b, *b_rate))
        });
    let (part, keep) = match (timed, rate) {
        (Some((part, own)), Some(taker)) if taker > 0.0 => {
            let left = part.left() as f64;
            let gain = left / own - left / (own + taker);
            if gain < SPLIT_GAIN.as_secs_f64() {
                return None;
            }
            (part, (left * own / (own + taker)) as u64)
        }
        _ => {
            let part = running.iter().max_by_key(|part| part.left())?;
            if part.left() < 2 * MIN_PART {
                return None;
            }
            (part, part.left() / 2)
        }
    };
    let (reached, end) = (part.reached(), part.end());
    // A node that keeps next to nothing stops at once; the taker may fetch
    // part of a block again.
    let middle = ((reached + keep) / BLOCK * BLOCK).max(part.start);
    if middle >= end {
        return None;
    }
    part.end.store(middle, Ordering::Relaxed);
    Some(middle..end)
}

/// When a whole download gives up: once `idle` has passed with no new
/// bytes of the blob from any of its nodes, or at `cap`, whichever is
/// sooner. Its attempts, in parts at once or one after another, share it,
/// and each new byte any of them gets puts the idle end off.
#[derive(Debug)]
struct Deadline {
    idle: Duration,
    cap: Instant,
    /// When the last new bytes came, or the download started.
    moved: Mutex<Instant>,
}

impl Deadline {
    fn new(idle: Duration, cap: Duration) -> Self {
        let now = Instant::now();
        Self {
            idle,
            cap: now + cap,
            moved: Mutex::new(now),
        }
    }

    /// Ends at `at`, however the download goes.
    #[cfg(test)]
    fn at(at: Instant) -> Self {
        Self {
            idle: Duration::MAX,
            cap: at,
            moved: Mutex::new(Instant::now()),
        }
    }

    /// New bytes came.
    fn moved(&self) {
        *self.moved.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    fn end(&self) -> Instant {
        let moved = *self.moved.lock().unwrap_or_else(|e| e.into_inner());
        moved
            .checked_add(self.idle)
            .map_or(self.cap, |idle| idle.min(self.cap))
    }

    /// How long until it ends: zero once it has.
    fn left(&self) -> Duration {
        self.end().saturating_duration_since(Instant::now())
    }

    fn passed(&self) -> bool {
        self.left().is_zero()
    }
}

/// When an attempt stops before the node has sent all it was asked for.
#[derive(Debug, Clone, Copy)]
enum Stop<'a> {
    /// Once more than the post declares has arrived, counting the `local`
    /// bytes that were here before.
    PastDeclared { local: u64, declared: u64 },
    /// Once bytes past the end of the part arrive.
    PastPart(&'a Part),
}

/// One node's attempt at sending us (part of) a blob.
#[derive(Debug)]
struct Attempt {
    source: Source,
    outcome: Outcome,
    /// Verified payload bytes it sent.
    bytes: u64,
    /// From asking to the end of the attempt.
    took: Duration,
    /// From asking to the first bytes, if any came.
    first_byte: Option<Duration>,
    /// Not hosting, as it lacked a chunk past the blob's header: it holds
    /// part of it, if anything.
    partial: bool,
}

/// What a fetch's attempts brought, for its event: the bytes each node
/// sent, and the nodes that couldn't be reached.
#[derive(Debug, Default)]
struct Tally {
    sent: Vec<(EndpointId, u64)>,
    unreachable: Vec<EndpointId>,
    /// The endpoint each node in `sent` first sent from.
    reached_at: Vec<(EndpointId, EndpointId)>,
    /// Each attempt, by how it ended.
    attempts: AttemptCounts,
    /// Each attempt's node and how it ended, in order.
    per_source: Vec<(EndpointId, Outcome)>,
    /// The nodes whose "not hosting" was a partial copy (`Attempt::partial`).
    partial: Vec<EndpointId>,
    /// Why the download failed, set where it does.
    failure: Option<DownloadFailure>,
}

/// A download's attempts, one an endpoint asked, by how each ended
/// (`Outcome`, in its order).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AttemptCounts(pub [u64; Outcome::COUNT]);

/// Why a whole download failed, as against how each of its attempts ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DownloadFailure {
    /// The owner blocked it, or the hide list holds it: never asked for.
    Refused,
    /// No sources were given.
    NoSources,
    /// No room was made for it.
    NoRoom,
    /// Every source was asked and none sent it, and one that has it was
    /// busy.
    Busy,
    /// Every source was asked and none sent it.
    NoneSent,
    /// Out of time before every source was asked.
    TimedOut,
    /// More arrived than its post says.
    Oversized,
    /// Anything else: the local store failed, or it was incomplete after
    /// all.
    Other,
}

/// What `Store::download_observed` saw of one download.
#[derive(Debug)]
pub(crate) struct Observed {
    pub result: Result<u64>,
    /// Why it failed, if it did.
    pub failure: Option<DownloadFailure>,
    pub attempts: AttemptCounts,
    /// Each attempt's node and how it ended, in order.
    pub per_source: Vec<(EndpointId, Outcome)>,
    /// Of those that ended "not hosting", the ones that sent the blob's
    /// header and then lacked a chunk: a partial copy, not an attributable
    /// "not hosting" (ADR 0051).
    pub partial: Vec<EndpointId>,
    /// The checked bytes each node that sent any sent.
    pub sent: Vec<(EndpointId, u64)>,
}

impl Tally {
    fn count(&mut self, attempt: &Attempt) {
        self.attempts.0[attempt.outcome as usize] += 1;
        let node = attempt.source.node;
        self.per_source.push((node, attempt.outcome));
        if attempt.partial && !self.partial.contains(&node) {
            self.partial.push(node);
        }
        if attempt.bytes > 0 && !self.reached_at.iter().any(|(n, _)| *n == node) {
            self.reached_at.push((node, attempt.source.endpoint));
        }
        if attempt.bytes > 0 {
            match self.sent.iter_mut().find(|(n, _)| *n == node) {
                Some((_, bytes)) => *bytes += attempt.bytes,
                None => self.sent.push((node, attempt.bytes)),
            }
        }
        if attempt.outcome == Outcome::Unreachable && !self.unreachable.contains(&node) {
            self.unreachable.push(node);
        }
    }
}

/// How an attempt ended (ADR 0011).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// It sent everything we asked for.
    Completed,
    /// It refused because it was busy.
    Busy,
    /// It doesn't have the blob, or won't serve it to us.
    NotHosting,
    /// It sent bytes that don't match the hash.
    BadData,
    /// It couldn't be reached.
    Unreachable,
    /// Anything else: a dropped connection, an error, nothing sent for a
    /// while, or out of time.
    Failed,
    /// It hadn't sent anything when all of its part went to a faster node
    /// (`SLOW_START`). A node merely waiting for a place refuses as busy
    /// before that (`BUSY_WAIT`), so it was slow to start: overloaded, or
    /// on a poor connection.
    HandedOn,
    /// We stopped it: more arrived than the post says the blob has. That
    /// says nothing about the node, which can only send the blob the hash names.
    Stopped,
    /// We stopped it: the community's room for it ran out as its bytes came
    /// (ADR 0047, amended 2026-12-11). That says nothing about the node.
    NoRoom,
    /// We didn't ask it: our own connection pool was at one of its limits
    /// (64 attempts to connect at once, say) or shutting down. That says
    /// nothing about the node, so its record leaves this out.
    NotTried,
}

impl Outcome {
    /// How many there are, for `AttemptCounts`.
    pub(crate) const COUNT: usize = 10;
}

impl Attempt {
    /// Bytes a second, if any came.
    fn rate(&self) -> Option<f64> {
        let secs = self.took.as_secs_f64();
        (self.bytes > 0 && secs > 0.0).then(|| self.bytes as f64 / secs)
    }

    fn log(&self, hash: Hash) {
        let node = self.source.node.fmt_short();
        let blob = to_blob_hash(hash).fmt_short();
        if self.outcome == Outcome::BadData {
            warn!(%node, %blob, "a node sent data that doesn't match the hash; trying the next");
        } else {
            debug!(
                %node,
                %blob,
                outcome = ?self.outcome,
                bytes = self.bytes,
                took_ms = self.took.as_millis() as u64,
                first_byte_ms = self.first_byte.map(|d| d.as_millis() as u64),
                "download attempt"
            );
        }
    }
}

/// Why a download failed when a node that has the blob refused as busy:
/// asking again later may work.
#[derive(Debug)]
pub(crate) struct Busy;

impl fmt::Display for Busy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no provider could send it, and one that has it is busy")
    }
}

impl std::error::Error for Busy {}

/// Whether a download failed because a node that has the blob was busy.
pub(crate) fn is_busy(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| cause.is::<Busy>())
}

/// Why a download failed when none of the nodes asked sent all of the
/// blob, busy or not: they didn't have it, failed, sent nothing for a
/// while, or time ran out. Asking again later may work.
#[derive(Debug)]
pub(crate) struct Unsent(&'static str);

impl fmt::Display for Unsent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Unsent {}

/// Whether a download failed because the nodes asked couldn't send the
/// blob just then (`Busy` or `Unsent`), not for a reason that will last,
/// such as a blob too big for the cache or for its post.
pub(crate) fn may_come_later(e: &anyhow::Error) -> bool {
    e.chain()
        .any(|cause| cause.is::<Busy>() || cause.is::<Unsent>())
}

/// What a failed request says about the node that was asked. A node refuses
/// by closing the stream with an error code; one that ends before sending
/// the whole blob doesn't have it.
fn outcome_of(e: &GetError) -> Outcome {
    match e.iroh_error_code() {
        Some(code) if code == ERR_LIMIT || code == crate::strangers::BUSY => return Outcome::Busy,
        Some(code) if code == ERR_PERMISSION => return Outcome::NotHosting,
        _ => {}
    }
    match e {
        GetError::Decode {
            source: DecodeError::LeafHashMismatch { .. } | DecodeError::ParentHashMismatch { .. },
            ..
        } => Outcome::BadData,
        GetError::AtBlobHeaderNext {
            source: AtBlobHeaderNextError::NotFound { .. },
            ..
        }
        | GetError::Decode {
            source:
                DecodeError::ChunkNotFound { .. }
                | DecodeError::ParentNotFound { .. }
                | DecodeError::LeafNotFound { .. },
            ..
        } => Outcome::NotHosting,
        _ => Outcome::Failed,
    }
}

/// Whether `e` shows a partial copy: the node sent the blob's header, then
/// lacked a chunk. Its refusal of the whole blob, or an answer with none of
/// it, is attributable "not hosting"; this isn't (ADR 0051).
fn partial_copy(e: &GetError) -> bool {
    matches!(
        e,
        GetError::Decode {
            source: DecodeError::ChunkNotFound { .. }
                | DecodeError::ParentNotFound { .. }
                | DecodeError::LeafNotFound { .. },
            ..
        }
    )
}

/// Holds the collector back until `ready` is set.
fn wait_until(ready: Arc<AtomicBool>) -> ProtectCb {
    Arc::new(move |_| {
        let outcome = if ready.load(Ordering::Acquire) {
            ProtectOutcome::Continue
        } else {
            ProtectOutcome::Abort
        };
        Box::pin(async move { outcome })
    })
}

/// An attempt's connection, for telling flow control from congestion: each
/// path's round trip, MTU, and this node's own congestion window and losses
/// (since the connection opened; it mostly sends acks, so the sender's
/// window isn't here), then what the download itself took: bytes received,
/// window updates sent (`MAX_STREAM_DATA`) and packets lost. QUIC's blocked
/// frames aren't counted: noq never sends them.
fn log_link(
    conn: &iroh::endpoint::Connection,
    before: &iroh::endpoint::ConnectionStats,
    node: EndpointId,
    blob: impl std::fmt::Display,
) {
    for path in conn.paths().iter() {
        let s = path.stats();
        debug!(
            node = %node.fmt_short(),
            %blob,
            selected = path.is_selected(),
            relay = path.is_relay(),
            rtt_ms = s.rtt.as_millis() as u64,
            cwnd = s.cwnd,
            congestion_events = s.congestion_events,
            sent_packets = s.sent_packets,
            lost_packets = s.lost_packets,
            lost_bytes = s.lost_bytes,
            mtu = s.current_mtu,
            "download attempt: path"
        );
    }
    let now = conn.stats();
    debug!(
        node = %node.fmt_short(),
        %blob,
        rx_bytes = now.udp_rx.bytes - before.udp_rx.bytes,
        window_updates = now.frame_tx.max_stream_data - before.frame_tx.max_stream_data,
        lost_packets = now.lost_packets - before.lost_packets,
        lost_bytes = now.lost_bytes - before.lost_bytes,
        "download attempt: during the download"
    );
}

/// Why a piece check failed (ADR 0047 §4.4, as built): what a node sent
/// is told apart from whether it could be reached, so a poor connection is
/// never taken for dishonesty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PieceFailure {
    /// It sent bytes that don't match the hash.
    BadData,
    /// It answered that it doesn't have the piece, or won't serve it.
    NotHeld,
    /// It refused because it was busy.
    Busy,
    /// It couldn't be reached, or the connection failed or ran out of time:
    /// says nothing about what it holds.
    Unreachable,
}

/// How far a piece check got (`Store::check_piece`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckStage {
    /// Connecting to the node.
    Connecting = 0,
    /// Connected: opening a stream and sending the request.
    Asking = 1,
    /// Asked: waiting for the answer, or reading it.
    Answering = 2,
}

impl CheckFailedAt {
    /// Where it stopped, in the report's words: "out of time connecting",
    /// "failed later", and so on.
    pub(crate) fn describe(&self) -> String {
        match (self.timed_out, self.stage) {
            (true, CheckStage::Connecting) => "out of time connecting",
            (true, CheckStage::Asking) => "out of time asking",
            (true, CheckStage::Answering) => "out of time answering",
            (false, CheckStage::Connecting) => "failed connecting",
            (false, _) => "failed later",
        }
        .into()
    }
}

impl From<u8> for CheckStage {
    fn from(n: u8) -> Self {
        match n {
            0 => Self::Connecting,
            1 => Self::Asking,
            _ => Self::Answering,
        }
    }
}

/// Where a failed piece check stopped, and whether it ran out of time
/// there: the context of its error, for the diagnostic. It changes nothing
/// `piece_failure` makes of the error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CheckFailedAt {
    pub stage: CheckStage,
    pub timed_out: bool,
    /// How its connection had closed, if it failed after connecting
    /// without running out of time.
    pub closure: Option<crate::busy::Closure>,
}

impl std::fmt::Display for CheckFailedAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = if self.timed_out {
            "out of time"
        } else {
            "failed"
        };
        write!(f, "the piece check {what} at {:?}", self.stage)
    }
}

/// What a failed `check_piece` says of the node.
pub(crate) fn piece_failure(e: &anyhow::Error) -> PieceFailure {
    if crate::busy::is_busy(e) {
        return PieceFailure::Busy;
    }
    for cause in e.chain() {
        if let Some(d) = cause.downcast_ref::<DecodeError>() {
            return match d {
                DecodeError::LeafHashMismatch { .. } | DecodeError::ParentHashMismatch { .. } => {
                    PieceFailure::BadData
                }
                DecodeError::ChunkNotFound { .. }
                | DecodeError::ParentNotFound { .. }
                | DecodeError::LeafNotFound { .. } => PieceFailure::NotHeld,
                DecodeError::Read { source, .. } => reset_failure(source),
                _ => PieceFailure::Unreachable,
            };
        }
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            return reset_failure(io);
        }
    }
    PieceFailure::Unreachable
}

/// A stream the node reset with a reason: busy, or not serving it. A
/// refused range arrives as `ERR_INTERNAL`, as iroh-blobs sends it, which a
/// node's own fault sends too: so not serving it never means dishonest.
fn reset_failure(io: &std::io::Error) -> PieceFailure {
    match io
        .get_ref()
        .and_then(|e| e.downcast_ref::<iroh::endpoint::ReadError>())
    {
        Some(iroh::endpoint::ReadError::Reset(code)) if *code == ERR_LIMIT => PieceFailure::Busy,
        Some(iroh::endpoint::ReadError::Reset(code))
            if *code == ERR_PERMISSION || *code == ERR_INTERNAL =>
        {
            PieceFailure::NotHeld
        }
        _ => PieceFailure::Unreachable,
    }
}

/// What a failed attempt to connect says about the node. The pool's own
/// limits, and its shutting down, say nothing: it didn't try. A node that
/// closed the connection at once as busy is busy.
fn connect_outcome(e: &PoolConnectError) -> Outcome {
    if crate::busy::pool_busy(e) {
        return Outcome::Busy;
    }
    match e {
        PoolConnectError::TooManyPendingConnections { .. }
        | PoolConnectError::TooManyConnections { .. }
        | PoolConnectError::Shutdown { .. }
        | PoolConnectError::Closed { .. } => Outcome::NotTried,
        _ => Outcome::Unreachable,
    }
}

pub(crate) fn new_pool(endpoint: &Endpoint) -> ConnectionPool {
    ConnectionPool::new(endpoint.clone(), iroh_blobs::ALPN, pool_options())
}

fn pool_options() -> connection_pool::Options {
    let mut options = connection_pool::Options::default();
    options.connect_timeout = crate::community::network_wait(CONNECT_TIMEOUT);
    options
}

/// A pool each connection of which is counted in `traffic`, as what the
/// node's downloads cost (P12 4.6): the store's own, and viewing
/// endpoints'.
pub(crate) fn counted_pool(
    endpoint: &Endpoint,
    traffic: &Arc<crate::community_traffic::Counters>,
) -> ConnectionPool {
    let traffic = traffic.clone();
    let options = pool_options().with_on_connected(move |_, _| {
        traffic.connected();
        std::future::ready(Ok(()))
    });
    ConnectionPool::new(endpoint.clone(), iroh_blobs::ALPN, options)
}

fn tag_name(hash: Hash) -> String {
    format!("{TAG_PREFIX}{}", hash.to_hex())
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1 << 20) as f64)
}

fn to_hash(hash: &BlobHash) -> Hash {
    Hash::from_bytes(*hash.as_bytes())
}

fn to_blob_hash(hash: Hash) -> BlobHash {
    BlobHash::from_bytes(*hash.as_bytes())
}

/// Answers the provider's "may I serve this?" questions.
///
/// - `own` and `replica` blobs: anyone.
/// - `prefetch` blobs: anyone if `share_prefetched`, otherwise only my
///   paired devices.
/// - `cache` blobs: only my paired devices.
/// - `distribute` blobs: only on the hosting key's list (ADR 0026), and my
///   paired devices.
/// - a blob held for several reasons: if any of them allows it.
/// - anything else, and any request that would walk a blob as a list of
///   child hashes: refused. (Without that last rule, a crafted request could
///   use a public blob whose bytes happen to be hashes to reach cached blobs,
///   revealing what this node has viewed.)
///
/// A request that may be served still waits for a place within the
/// transfer limits, and is refused as busy if none frees up in time. A
/// small blob, or a block of a large one, needs only a small place
/// (`SMALL_BLOB`, `SMALL_REQUEST`). A node's places are
/// The blobs protocol, keeping each connection it serves for as long as
/// it lasts, so that what has really left on it can be read
/// ([`measure_sent`]).
#[derive(Debug, Clone)]
pub struct ServedBlobs {
    blobs: BlobsProtocol,
    connections: Connections,
}

impl ProtocolHandler for ServedBlobs {
    async fn accept(&self, conn: Connection) -> std::result::Result<(), AcceptError> {
        let id = self.connections.add(&conn);
        let served = self.blobs.accept(conn).await;
        self.connections.remove(id);
        served
    }

    async fn shutdown(&self) {
        self.blobs.shutdown().await;
    }
}

/// The connections being served, by their `stable_id`, with how much of
/// what each sent has been counted.
#[derive(Debug, Clone, Default)]
struct Connections(Arc<Mutex<HashMap<usize, (Connection, u64)>>>);

impl Connections {
    fn add(&self, conn: &Connection) -> usize {
        let id = conn.stable_id();
        let sent = left(conn);
        self.lock().insert(id, (conn.clone(), sent));
        id
    }

    fn remove(&self, id: usize) {
        self.lock().remove(&id);
    }

    /// What has left on all of them since last asked, and the longest round
    /// trip of those it left on.
    fn newly_sent(&self) -> (u64, Duration) {
        let mut connections = self.lock();
        let mut newly = 0;
        let mut slowest = Duration::ZERO;
        for (conn, counted) in connections.values_mut() {
            let now = left(conn);
            let sent = now.saturating_sub(*counted);
            if sent > 0 {
                newly += sent;
                slowest = slowest.max(round_trip(conn).unwrap_or_default());
            }
            // Bytes found lost later were counted when sent; their resending
            // isn't counted again.
            *counted = now.max(*counted);
        }
        (newly, slowest)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<usize, (Connection, u64)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What has left on `conn`: the QUIC packets sent, less those lost.
fn left(conn: &Connection) -> u64 {
    let stats = conn.stats();
    stats.sent_bytes.saturating_sub(stats.lost_bytes)
}

/// Counts what leaves on the connections serving media, for the places
/// (`LargePlaces`), every `READ_SENT_EVERY`.
async fn measure_sent(connections: Connections, large: LargePlaces) {
    let mut every = tokio::time::interval(READ_SENT_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let (sent, round_trip) = connections.newly_sent();
        large.count(sent, round_trip, Instant::now());
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// kept for its next request for a blob it is fetching in parts
/// (`KEEP_PLACES`). With an upload cap, `pacer` spaces out what is sent;
/// with none, what is sent is measured, for the places (`measure_sent`).
async fn enforce_serving_rules(
    mut rx: mpsc::Receiver<ProviderMessage>,
    db: Arc<Db>,
    mut pacer: Option<Pacer>,
    mut places: Places,
    rules: Rules,
    part: Option<(f64, u64)>,
    traffic: Arc<crate::community_traffic::Counters>,
) {
    let mut peers: HashMap<u64, Option<EndpointId>> = HashMap::new();
    // The upload cap in bytes a second, for the refusals' diagnostic.
    let cap_bytes_per_sec = pacer.as_ref().map(|p| p.bytes_per_sec);
    // Transfers to stop, by connection and request: the next go-ahead each
    // asks for is refused, which ends it.
    let stopping: Arc<Mutex<HashSet<(u64, u64)>>> = Arc::default();
    while let Some(msg) = rx.recv().await {
        let mut community_only = false;
        let mut community_file = false;
        let mut request_id = None;
        // The blob's size and the bytes asked for, for `sends`.
        let mut asked = None;
        // Requests for data: who asked, whether the rules allow it, whether
        // it is small, the large blob it is for and whether it asks for
        // only part of it, and the channels for the answer and for news of
        // the transfer; and the blob, if it asks for one, to count what's
        // sent of a shared post.
        let mut check = false;
        let (peer, allowed, small, large, part, answer, updates, served) = match msg {
            ProviderMessage::GetRequestReceived(msg) => {
                let peer = peers.get(&msg.inner.connection_id).copied().flatten();
                let request = &msg.inner.request;
                let serving = request
                    .ranges
                    .is_blob()
                    .then(|| rules.serving(&db, request.hash, peer))
                    .flatten();
                community_only = serving.is_some_and(|s| s.community_only);
                community_file = serving.is_some_and(|s| s.community);
                let size = serving.map(|s| s.size);
                let whole = matches!(request.ranges.as_single(), Some((0, r)) if r.is_all());
                let ranges = request
                    .ranges
                    .as_single()
                    .map_or_else(ChunkRanges::all, |(_, r)| r.clone());
                let small = size.is_some_and(|s| {
                    s <= SMALL_BLOB || sent_between(&ranges, 0, u64::MAX) <= SMALL_REQUEST
                });
                let large = (!small).then_some(request.hash);
                // One chunk of a larger file is what a piece check asks.
                check = size.is_some_and(|s| s > 1024 && sent_between(&ranges, 0, s) <= 1024);
                // A partial-file host in the simulator refuses any chunk it
                // doesn't serve.
                let partial_ok = match (part, size) {
                    (Some((share, salt)), Some(size)) => {
                        serves_all(&ranges, size, &request.hash, share, salt)
                    }
                    _ => true,
                };
                asked = size.map(|s| (s, sent_between(&ranges, 0, s)));
                let (ok, part) = (size.is_some() && partial_ok, !whole);
                let served = ok.then_some(request.hash);
                request_id = Some((msg.inner.connection_id, msg.inner.request_id));
                (peer, ok, small, large, part, msg.tx, msg.rx, served)
            }
            ProviderMessage::GetManyRequestReceived(msg) => {
                let peer = peers.get(&msg.inner.connection_id).copied().flatten();
                let ok = msg
                    .inner
                    .request
                    .hashes
                    .iter()
                    .all(|h| rules.may_serve(&db, *h, peer).is_some());
                (peer, ok, false, None, false, msg.tx, msg.rx, None)
            }
            ProviderMessage::ClientConnected(msg) => {
                peers.insert(msg.inner.connection_id, msg.inner.endpoint_id);
                msg.tx.send(Ok(())).await.ok();
                continue;
            }
            ProviderMessage::ConnectionClosed(msg) => {
                peers.remove(&msg.inner.connection_id);
                continue;
            }
            ProviderMessage::ObserveRequestReceived(msg) => {
                let peer = peers.get(&msg.inner.connection_id).copied().flatten();
                let ok = rules.may_serve(&db, msg.inner.request.hash, peer).is_some();
                msg.tx.send(verdict(ok)).await.ok();
                continue;
            }
            ProviderMessage::PushRequestReceived(msg) => {
                msg.tx.send(Err(AbortReason::Permission)).await.ok();
                continue;
            }
            ProviderMessage::Throttle(msg) => {
                let id = (msg.inner.connection_id, msg.inner.request_id);
                if lock(&stopping).contains(&id) {
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                    continue;
                }
                if pacer.is_some() {
                    traffic.refused(Refused::PacedBytes, msg.inner.size);
                }
                match pacer.as_mut().map(|p| p.wait_for(msg.inner.size)) {
                    // Waiting here would hold up every other request.
                    Some(wait) if !wait.is_zero() => {
                        tokio::spawn(async move {
                            tokio::time::sleep(wait).await;
                            msg.tx.send(Ok(())).await.ok();
                        });
                    }
                    _ => {
                        msg.tx.send(Ok(())).await.ok();
                    }
                }
                continue;
            }
            // Notification-only variants; nothing to decide.
            _ => continue,
        };
        if !allowed {
            answer.send(verdict(false)).await.ok();
            continue;
        }
        // Past the whole copies of a community file it sends an hour, the
        // node is busy for that file at once, and the node fetching asks
        // another holder. A piece check isn't a copy; the owner's
        // followers and devices aren't held to it.
        let to_stranger = match (community_file, check, served, asked) {
            (true, false, Some(hash), Some(asked)) if !is_follower_or_device(&db, peer) => {
                Some((hash, asked))
            }
            _ => None,
        };
        // The owner's own post's file, first posted lately: in its first
        // spread (ADR 0047, amended 2026-12-13, item 4).
        let now = now_ms();
        let first_age = to_stranger
            .filter(|_| places.first_spread)
            .and_then(|(hash, _)| {
                db.first_posted(&to_blob_hash(hash))
                    .ok()
                    .flatten()
                    .map(|first| now - first)
                    .filter(|age| *age < FIRST_SPREAD_MS)
            });
        // Else, with the variant on and a per-file limit, a new post's file
        // this node came to hold lately: a holder's own first spread (item
        // 5).
        let spread = match (first_age, to_stranger) {
            (Some(age_ms), _) => Spread::Author { age_ms },
            (None, Some((hash, _))) if places.holder_first_spread && places.sends.copies > 0 => db
                .held_new_since(&to_blob_hash(hash))
                .ok()
                .flatten()
                .map(|since| now - since)
                .filter(|held| *held < HOLDER_FIRST_MS)
                .map_or(Spread::Ordinary, |held_ms| Spread::Holder { held_ms }),
            _ => Spread::Ordinary,
        };
        if let Some((hash, (size, bytes))) = to_stranger
            && !places.sends.take(hash, size, bytes, now, spread)
        {
            debug!(?peer, hash = %hash.fmt_short(), "busy: the file's copies for the hour are sent");
            match spread {
                Spread::Author { .. } => traffic.first_spread(FirstSpread::OverCopies),
                Spread::Holder { .. } => traffic.first_spread(FirstSpread::HolderOverCopies),
                Spread::Ordinary => {}
            }
            traffic.refused(Refused::FileCopies, 1);
            answer.send(Err(AbortReason::RateLimited)).await.ok();
            if let Some(peer) = peer {
                note_peer(&db, &traffic, peer, Event::RefusedBusy);
            }
            continue;
        }
        let key = peer.zip(large);
        let mut needed = places.needed(peer, small, &db);
        // A file in its first spread takes no more than its even share of
        // the places the first spreads may have together, and they no more
        // than half the strangers': busy at once past its share.
        if let (Some(_), Some(hash)) = (first_age, large) {
            match places.first_spread(hash) {
                Some(first) => {
                    // After the node's own limit, before the rest, as every
                    // transfer takes them in the same order.
                    needed.splice(1..1, first);
                }
                None => {
                    debug!(?peer, hash = %hash.fmt_short(), "busy: the file's share of the first spreads' places is in use");
                    traffic.first_spread(FirstSpread::OverShare);
                    traffic.refused(Refused::FirstSpreadShare, 1);
                    answer.send(Err(AbortReason::RateLimited)).await.ok();
                    if let Some(peer) = peer {
                        note_peer(&db, &traffic, peer, Event::RefusedBusy);
                    }
                    continue;
                }
            }
        }
        match spread {
            Spread::Author { .. } => traffic.first_spread(FirstSpread::Taken),
            Spread::Holder { .. } => traffic.first_spread(FirstSpread::HolderTaken),
            Spread::Ordinary => {}
        }
        let keep = places.kept.clone();
        let (all_places, strangers_places) = places.large.limits();
        let db = db.clone();
        let stopping = stopping.clone();
        let traffic = traffic.clone();
        tokio::spawn(async move {
            let asked = Instant::now();
            let paced_before = traffic.refusal_count(Refused::PacedBytes);
            let held = match key {
                // Places kept for the node's transfer of another part of
                // the blob come first, if there are any or once there are:
                // that transfer may not have ended yet.
                Some(key) => tokio::select! {
                    biased;
                    held = keep.taken(key) => {
                        traffic.refused(Refused::KeptTaken, 1);
                        Ok(held)
                    }
                    held = take_places(needed) => held,
                },
                None => take_places(needed).await,
            };
            let held = match held {
                Ok(held) => {
                    let waited = asked.elapsed();
                    if waited >= Duration::from_millis(100) {
                        traffic.refused(Refused::Waited, 1);
                        traffic.refused(Refused::WaitedMs, waited.as_millis() as u64);
                    }
                    held
                }
                Err(full) => {
                    debug!(?peer, ?full, "busy: refused a blob request");
                    // A diagnostic: which limit was full, and what was free.
                    traffic.refused(full.refused(), 1);
                    let free = |limit: &Semaphore| limit.available_permits() as u64;
                    traffic.refused(Refused::FreeAll, free(&all_places));
                    traffic.refused(Refused::FreeStrangers, free(&strangers_places));
                    traffic.refused(Refused::Kept, keep.len() as u64);
                    if let Some(per_sec) = cap_bytes_per_sec {
                        let sent = traffic.refusal_count(Refused::PacedBytes) - paced_before;
                        let could = (per_sec * asked.elapsed().as_secs_f64()) as u64;
                        traffic.refused(Refused::WaitSentBytes, sent);
                        traffic.refused(Refused::WaitCapBytes, could);
                        if sent as f64 >= 0.9 * could as f64 {
                            traffic.refused(Refused::UploadFull, 1);
                        }
                    }
                    answer.send(Err(AbortReason::RateLimited)).await.ok();
                    if let Some(peer) = peer {
                        note_peer(&db, &traffic, peer, Event::RefusedBusy);
                    }
                    return;
                }
            };
            if answer.send(Ok(())).await.is_ok() {
                // The channel closes when the transfer ends; the places
                // are given back then. The last update has what was sent.
                let mut updates = updates;
                let mut sent = None;
                let mut completed = false;
                // A file served only for a community stops when its
                // subscription does (ADR 0047 §4.1): the transfer is marked
                // to stop, its next go-ahead is refused (within 16 KiB), and
                // its updates end with what was sent.
                let stopped = async {
                    match (community_only, served) {
                        (true, Some(hash)) => loop {
                            tokio::time::sleep(COMMUNITY_SERVE_CHECK).await;
                            if !db
                                .community_file_served(&to_blob_hash(hash))
                                .unwrap_or(false)
                            {
                                break;
                            }
                        },
                        _ => std::future::pending::<()>().await,
                    }
                };
                tokio::pin!(stopped);
                let mut stop_asked = false;
                loop {
                    let update = tokio::select! {
                        update = updates.recv() => update,
                        () = &mut stopped, if !stop_asked => {
                            debug!("a community's file stopped being served mid-transfer");
                            stop_asked = true;
                            if let Some(id) = request_id {
                                lock(&stopping).insert(id);
                            }
                            continue;
                        }
                    };
                    let Ok(Some(update)) = update else { break };
                    match update {
                        RequestUpdate::Completed(done) => {
                            completed = true;
                            sent = Some(done.stats.payload_bytes_sent)
                        }
                        RequestUpdate::Aborted(cut) => sent = Some(cut.stats.payload_bytes_sent),
                        _ => {}
                    }
                }
                drop(updates);
                if stop_asked && let Some(id) = request_id {
                    lock(&stopping).remove(&id);
                }
                if let Some(bytes) = sent
                    && bytes > 0
                {
                    use crate::community_traffic::Sent;
                    let community = served.is_some_and(|hash| {
                        community_only
                            || db
                                .community_file_served(&to_blob_hash(hash))
                                .unwrap_or(false)
                    });
                    let kind = match (check, community) {
                        (true, _) => Sent::Check,
                        (false, true) => Sent::Community {
                            whole: completed && !part,
                        },
                        (false, false) => Sent::Other,
                    };
                    traffic.blob(kind, bytes);
                    // A community file another node took is in use there:
                    // turnover lets it go after those nobody took (ADR
                    // 0047, amended 2026-12-10). A piece check isn't use.
                    if completed
                        && matches!(kind, Sent::Community { .. })
                        && let Some(hash) = served
                        && let Err(e) = db.note_community_served(&to_blob_hash(hash), now_ms())
                    {
                        debug!("noting a community file's use: {e:#}");
                    }
                }
                if let (Some(hash), Some(bytes)) = (served, sent)
                    && bytes > 0
                    && let Err(e) = db.count_shared_served(&to_blob_hash(hash), bytes)
                {
                    debug!("counting what was served of a shared post: {e:#}");
                }
                if let Some(bytes) = sent
                    && bytes > 0
                    && let Err(e) = db.count_served(day_of(now_ms()), bytes)
                {
                    debug!("counting what was served: {e:#}");
                }
                // Which post, never to whom (ADR 0036 §1).
                if let (Some(hash), Some(bytes)) = (served, sent)
                    && bytes > 0
                    && let Err(e) = note_served(&db, &to_blob_hash(hash), bytes)
                {
                    debug!("noting what was served: {e:#}");
                }
                if let (Some(peer), Some(bytes)) = (peer, sent) {
                    note_peer(&db, &traffic, peer, Event::Served { bytes });
                }
                if let (true, Some(hash), Some(peer), Some(bytes)) = (completed, served, peer, sent)
                    && let Err(e) = note_served_partner(&db, &to_blob_hash(hash), peer, bytes)
                {
                    debug!("noting a partner served: {e:#}");
                }
                // The node may ask for another part of the blob now.
                if part && let Some(key) = key {
                    keep.keep(key, held, traffic);
                }
            }
        });
    }
}

/// What's been sent of each community file over the last hour, for the
/// most whole copies of one file a node sends an hour
/// (`ContentStore::limit_file_copies`). Counted when a request is taken,
/// at what it asks for, so a transfer that ends early still counts in
/// full: the limit errs toward refusing.
struct FileSends {
    /// Whole copies of one file an hour; 0 for no limit.
    copies: u64,
    /// By file: when each request was taken, in Unix ms, and its bytes.
    sent: HashMap<Hash, VecDeque<(i64, u64)>>,
}

/// How far back `FileSends` counts.
const FILE_SENDS_OVER_MS: i64 = 60 * 60 * 1000;

impl FileSends {
    fn new(copies: usize) -> Self {
        Self {
            copies: copies as u64,
            sent: HashMap::new(),
        }
    }

    /// Whether `bytes` more of `hash`, a file of `size` bytes, may be sent
    /// at `now`: while less than the limit's whole copies of it were taken
    /// in the hour before, or, in a first spread (`community_first_spread`),
    /// what that allows. If so, they count from now.
    fn take(&mut self, hash: Hash, size: u64, bytes: u64, now: i64, spread: Spread) -> bool {
        if self.copies == 0 {
            return true;
        }
        let since = now - FILE_SENDS_OVER_MS;
        self.sent.retain(|_, taken| {
            while taken.front().is_some_and(|(at, _)| *at <= since) {
                taken.pop_front();
            }
            !taken.is_empty()
        });
        let taken = self.sent.entry(hash).or_default();
        if let Some(copies) = spread.copies_an_hour(self.copies) {
            let total: u64 = taken.iter().map(|(_, b)| b).sum();
            if total >= copies.saturating_mul(size.max(1)) {
                return false;
            }
        }
        taken.push_back((now, bytes));
        true
    }
}

/// Places kept for a moment for nodes whose transfer of part of a blob
/// just ended (`KEEP_PLACES`).
#[derive(Clone, Default)]
struct KeptPlaces(Arc<Kept>);

/// Kept places by node and blob, each with a number that tells one keeping
/// from the next.
type KeptMap = HashMap<(EndpointId, Hash), (u64, Vec<OwnedSemaphorePermit>)>;

#[derive(Default)]
struct Kept {
    places: Mutex<KeptMap>,
    /// Woken whenever places are kept.
    new: Notify,
}

impl KeptPlaces {
    /// Keeps `held` for `key` for `KEEP_PLACES`, then gives them back,
    /// counting those given back unused in `traffic`.
    fn keep(
        &self,
        key: (EndpointId, Hash),
        held: Vec<OwnedSemaphorePermit>,
        traffic: Arc<crate::community_traffic::Counters>,
    ) {
        static KEPT: AtomicU64 = AtomicU64::new(0);
        let number = KEPT.fetch_add(1, Ordering::Relaxed);
        self.lock().insert(key, (number, held));
        self.0.new.notify_waiters();
        let this = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(KEEP_PLACES).await;
            let mut kept = this.lock();
            // Unless they were taken, and maybe kept again since.
            if kept.get(&key).is_some_and(|(n, _)| *n == number) {
                kept.remove(&key);
                traffic.refused(Refused::KeptUnused, 1);
            }
        });
    }

    /// How many transfers' places are kept now.
    fn len(&self) -> usize {
        self.lock().len()
    }

    fn take(&self, key: &(EndpointId, Hash)) -> Option<Vec<OwnedSemaphorePermit>> {
        self.lock().remove(key).map(|(_, held)| held)
    }

    /// Waits until places are kept for `key`, and takes them.
    async fn taken(&self, key: (EndpointId, Hash)) -> Vec<OwnedSemaphorePermit> {
        loop {
            // Listening before looking, so places kept in between aren't missed.
            let new = self.0.new.notified();
            tokio::pin!(new);
            new.as_mut().enable();
            if let Some(held) = self.take(&key) {
                return held;
            }
            new.await;
        }
    }

    fn lock(&self) -> MutexGuard<'_, KeptMap> {
        self.0.places.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The transfer limits. Each limit is a semaphore with one permit per place.
struct Places {
    large: LargePlaces,
    small: Arc<Semaphore>,
    per_node: HashMap<Option<EndpointId>, Arc<Semaphore>>,
    kept: KeptPlaces,
    /// Whole copies of one community file sent an hour.
    sends: FileSends,
    /// Whether the owner's new files have a first spread, and whether a
    /// holder's new posts' files have one of their own.
    first_spread: bool,
    holder_first_spread: bool,
    /// For each file in its first spread being sent, its transfers: each
    /// holds one of its permits.
    spreading: HashMap<Hash, Arc<Semaphore>>,
}

impl Places {
    /// The limits for an upload cap of `max_upload_mbps`, 0 for none.
    fn new(max_upload_mbps: u64) -> Self {
        Self {
            large: LargePlaces::new(max_upload_mbps),
            small: Arc::new(Semaphore::new(MAX_SMALL_TRANSFERS)),
            per_node: HashMap::new(),
            kept: KeptPlaces::default(),
            sends: FileSends::new(0),
            first_spread: true,
            holder_first_spread: false,
            spreading: HashMap::new(),
        }
    }

    /// The limits a stranger's large transfer of `hash`, in its first
    /// spread, takes besides the rest: its file's, which counts its
    /// transfers, and the one the first spreads share. `None` if as many of
    /// its transfers are in progress as its even share of those places
    /// allows.
    fn first_spread(&mut self, hash: Hash) -> Option<Vec<(Limit, Arc<Semaphore>)>> {
        // Forget files with nothing in progress or waiting.
        self.spreading
            .retain(|_, transfers| Arc::strong_count(transfers) > 1);
        let (together, places) = self.large.first_spread();
        let files = self.spreading.len() + usize::from(!self.spreading.contains_key(&hash));
        let transfers = self
            .spreading
            .entry(hash)
            .or_insert_with(|| Arc::new(Semaphore::new(Semaphore::MAX_PERMITS)));
        let in_progress = Semaphore::MAX_PERMITS - transfers.available_permits();
        (in_progress < first_spread::share(places, files)).then(|| {
            vec![
                (Limit::FirstSpread, transfers.clone()),
                (Limit::FirstSpread, together),
            ]
        })
    }

    /// The limits a request from `peer` needs a place in, in the order to
    /// take them. A `small` one needs only a small place, besides its node's.
    fn needed(
        &mut self,
        peer: Option<EndpointId>,
        small: bool,
        db: &Db,
    ) -> Vec<(Limit, Arc<Semaphore>)> {
        // Forget nodes with nothing in progress or waiting.
        self.per_node
            .retain(|_, limit| Arc::strong_count(limit) > 1);
        let own = self
            .per_node
            .entry(peer)
            .or_insert_with(|| Arc::new(Semaphore::new(MAX_TRANSFERS_PER_NODE)));
        let mut needed = vec![(Limit::PerAsker, own.clone())];
        if small {
            needed.push((Limit::Small, self.small.clone()));
            return needed;
        }
        let (all, strangers) = self.large.limits();
        if !is_follower_or_device(db, peer) {
            needed.push((Limit::Strangers, strangers));
        }
        needed.push((Limit::All, all));
        needed
    }
}

/// Which of the transfer limits a place is taken in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    /// The asking endpoint's own (`MAX_TRANSFERS_PER_NODE`).
    PerAsker,
    Small,
    /// A file's in its first spread, or theirs together.
    FirstSpread,
    /// The strangers' half of the large places.
    Strangers,
    /// All the large places.
    All,
}

impl Limit {
    /// The refusals' count for a request refused as this limit stayed full.
    fn refused(self) -> Refused {
        match self {
            Self::PerAsker => Refused::PerAsker,
            Self::Small => Refused::Small,
            Self::FirstSpread => Refused::FirstSpreadPlaces,
            Self::Strangers => Refused::Strangers,
            Self::All => Refused::All,
        }
    }
}

/// The places for large transfers. With an upload cap there are as many as
/// suit it. With none, there are the fewest until the node has measured
/// what it sends to other nodes, then as many as a cap at the fastest it
/// has sent would give. So a slow connection takes on only what it can
/// send in good time and refuses the rest as busy, sooner than sending
/// everything slowly, while a fast one soon serves as many as ever.
///
/// Places are only ever added. A measurement only shows the upload is at
/// least that fast, since the nodes fetching may have been the slower end,
/// or too few to keep it busy.
#[derive(Clone)]
struct LargePlaces(Arc<Mutex<Large>>);

struct Large {
    all: Arc<Semaphore>,
    /// Half of them, rounded up, for strangers.
    strangers: Arc<Semaphore>,
    /// Half of those, rounded up, for files in their first spread together
    /// (`community_first_spread`).
    first_spread: Arc<Semaphore>,
    /// How many places `all` has.
    places: usize,
    /// `None` with an upload cap.
    meter: Option<Meter>,
}

/// What the node has sent to other nodes, measured over `MEASURE_OVER` at
/// a time, or `MEASURE_ROUND_TRIPS` if longer. A measurement that spans a
/// quiet spell reads slow, so it adds no places.
#[derive(Default)]
struct Meter {
    /// When the current measurement began.
    since: Option<Instant>,
    /// Bytes sent since then.
    bytes: u64,
    /// The longest round trip of the connections they were sent on.
    slowest: Duration,
    /// The fastest measured, in Mbit/s.
    fastest: Option<f64>,
}

impl LargePlaces {
    /// The places for an upload cap of `max_upload_mbps`, 0 for none.
    fn new(max_upload_mbps: u64) -> Self {
        let (places, meter) = if max_upload_mbps > 0 {
            (transfer_places(max_upload_mbps as f64), None)
        } else {
            (MIN_TRANSFERS, Some(Meter::default()))
        };
        Self(Arc::new(Mutex::new(Large {
            all: Arc::new(Semaphore::new(places)),
            strangers: Arc::new(Semaphore::new(places.div_ceil(2))),
            first_spread: Arc::new(Semaphore::new(first_spread::places_for_first_spread(
                places.div_ceil(2),
            ))),
            places,
            meter,
        })))
    }

    /// The limits for all large transfers, and for strangers'.
    fn limits(&self) -> (Arc<Semaphore>, Arc<Semaphore>) {
        let large = self.lock();
        (large.all.clone(), large.strangers.clone())
    }

    /// The limit for files in their first spread together, and its places.
    fn first_spread(&self) -> (Arc<Semaphore>, usize) {
        let large = self.lock();
        (
            large.first_spread.clone(),
            first_spread::places_for_first_spread(large.places.div_ceil(2)),
        )
    }

    /// How many large transfers are served at once, and the fastest the
    /// node has been measured sending, in Mbit/s, once it has been.
    fn now(&self) -> (usize, Option<f64>) {
        let large = self.lock();
        (large.places, large.meter.as_ref().and_then(|m| m.fastest))
    }

    /// Counts `bytes` sent to other nodes, at `now`, on connections whose
    /// longest round trip is `round_trip`. Adds places if a measurement ends
    /// faster than any before.
    fn count(&self, bytes: u64, round_trip: Duration, now: Instant) {
        if bytes == 0 {
            return;
        }
        let mut large = self.lock();
        let measured = large.meter.as_mut();
        let Some(mbps) = measured.and_then(|m| m.count(bytes, round_trip, now)) else {
            return;
        };
        let places = transfer_places(mbps);
        if places > large.places {
            large.all.add_permits(places - large.places);
            large
                .strangers
                .add_permits(places.div_ceil(2) - large.places.div_ceil(2));
            let first = |places: usize| first_spread::places_for_first_spread(places.div_ceil(2));
            large
                .first_spread
                .add_permits(first(places) - first(large.places));
            info!(
                mbps = %format!("{mbps:.1}"),
                places, "measured the upload: serving more media transfers at once"
            );
            large.places = places;
        }
    }

    fn lock(&self) -> MutexGuard<'_, Large> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Meter {
    /// Counts `bytes` sent at `now` on connections whose longest round trip
    /// is `round_trip`. When a measurement ends faster than any before, its
    /// speed in Mbit/s.
    fn count(&mut self, bytes: u64, round_trip: Duration, now: Instant) -> Option<f64> {
        self.slowest = self.slowest.max(round_trip);
        let Some(since) = self.since else {
            // The first bytes start the clock: when they began isn't known.
            self.since = Some(now);
            return None;
        };
        self.bytes += bytes;
        let took = now.duration_since(since);
        if took < MEASURE_OVER.max(self.slowest * MEASURE_ROUND_TRIPS) {
            return None;
        }
        let mbps = self.bytes as f64 * 8.0 / took.as_secs_f64() / 1e6;
        self.since = Some(now);
        self.bytes = 0;
        self.slowest = round_trip;
        if self.fastest.is_some_and(|fastest| fastest >= mbps) {
            return None;
        }
        self.fastest = Some(mbps);
        Some(mbps)
    }
}

/// How many bytes a transfer of `ranges` of a blob sends to get from
/// `from` in the blob to `to`: those of `ranges` between the two. A
/// transfer of ranges with gaps between them skips the gaps, and a node
/// that has fetched most of a blob asks for what is left that way.
fn sent_between(ranges: &ChunkRanges, from: u64, to: u64) -> u64 {
    // Start, end, start, end... in 1 KiB chunks, with no last end when the
    // final range runs on to the end of the blob.
    ranges
        .boundaries()
        .chunks(2)
        .map(|range| {
            let start = range[0].to_bytes().max(from);
            let end = range.get(1).map_or(u64::MAX, |end| end.to_bytes()).min(to);
            end.saturating_sub(start)
        })
        .sum()
}

/// Whether a partial-file host serving `share` of each file's chunks,
/// picked by `salt`, serves every chunk of `ranges` of a `size`-byte blob.
fn serves_all(ranges: &ChunkRanges, size: u64, hash: &Hash, share: f64, salt: u64) -> bool {
    let chunks = size.div_ceil(1024).max(1);
    ranges.boundaries().chunks(2).all(|range| {
        let start = range[0].to_bytes() / 1024;
        let end = range
            .get(1)
            .map_or(chunks, |end| end.to_bytes() / 1024)
            .min(chunks);
        (start..end).all(|chunk| {
            let mut h = blake3::Hasher::new();
            h.update(&salt.to_le_bytes())
                .update(hash.as_bytes())
                .update(&chunk.to_le_bytes());
            let mut first = [0u8; 8];
            first.copy_from_slice(&h.finalize().as_bytes()[..8]);
            (u64::from_le_bytes(first) as f64) < share * u64::MAX as f64
        })
    })
}

/// Media transfers served at once for an upload of `mbps`.
fn transfer_places(mbps: f64) -> usize {
    let places = (mbps / MBPS_PER_TRANSFER) as usize;
    places.clamp(MIN_TRANSFERS, MAX_TRANSFERS)
}

/// Waits up to `BUSY_WAIT` for a place in each limit. If one stayed full,
/// which. The places are given back when the permits are dropped.
async fn take_places(
    needed: Vec<(Limit, Arc<Semaphore>)>,
) -> Result<Vec<OwnedSemaphorePermit>, Limit> {
    // The limit being waited on, for a refusal.
    let mut waiting = needed.first().map_or(Limit::All, |(limit, _)| *limit);
    let all = async {
        let mut held = Vec::new();
        for (limit, places) in needed {
            waiting = limit;
            held.push(places.acquire_owned().await.map_err(|_| limit)?);
        }
        Ok(held)
    };
    let held = tokio::time::timeout(BUSY_WAIT, all).await;
    held.unwrap_or(Err(waiting))
}

/// Notes `event` in the peers table for the node `peer` serves for,
/// counting the write and its time in `traffic` (a diagnostic).
fn note_peer(
    db: &Db,
    traffic: &crate::community_traffic::Counters,
    peer: EndpointId,
    event: Event,
) {
    let started = Instant::now();
    let new = peers::record(db, &public_of(db, peer), event);
    traffic.refused(Refused::PeerWrites, 1);
    traffic.refused(Refused::PeerWritesNew, u64::from(new));
    traffic.refused(Refused::PeerWriteUs, started.elapsed().as_micros() as u64);
}

pub(crate) fn is_follower_or_device(db: &Db, peer: Option<EndpointId>) -> bool {
    peer.is_some_and(|p| {
        db.is_follower(&public_of(db, p)).unwrap_or(false) || db.is_device(&p).unwrap_or(false)
    })
}

/// Credits `peer`, which was just sent all it asked for of `blob`, as a
/// partner for the swarm of the followed author whose media it is (ADR
/// 0023): only media this node fetched ahead of time or hosts for that
/// author, never its own or what its owner opened, and never to its own
/// devices. The endpoint it connected from is where it's fetched from later.
fn note_served_partner(db: &Db, blob: &BlobHash, peer: EndpointId, bytes: u64) -> Result<()> {
    if bytes == 0 || db.is_device(&peer)? {
        return Ok(());
    }
    // Any hold counts, not only the strongest: a prefetched copy is swarm
    // media even while it's held for distributing too (ADR 0026).
    let held = db.holds(blob)?.map(|(held, _)| held).unwrap_or_default();
    let swarm_media = !held.contains(&BlobClass::Own)
        && held
            .iter()
            .any(|c| matches!(c, BlobClass::Prefetch | BlobClass::Replica));
    let Some(author) = db.blob_author(blob)? else {
        return Ok(());
    };
    if !swarm_media || !db.is_following(&author)? {
        return Ok(());
    }
    let node = public_of(db, peer);
    if node == author || db.nodes_of(&author)?.contains(&node) {
        return Ok(());
    }
    db.credit_partner(&author, &node, &peer, Way::ServedIt, bytes, now_ms())
}

/// The public ID of the node a connecting endpoint serves for, if it told us
/// (ADR 0014). A node that didn't is a stranger, known by the endpoint.
fn public_of(db: &Db, endpoint: EndpointId) -> EndpointId {
    db.endpoint_owner(&endpoint)
        .ok()
        .flatten()
        .unwrap_or(endpoint)
}

/// Spaces out what the node sends so it stays under `max_upload_mbps`.
struct Pacer {
    bytes_per_sec: f64,
    /// When everything let through so far will have gone out at the cap.
    next: Instant,
}

impl Pacer {
    fn new(mbps: u64) -> Self {
        Self {
            bytes_per_sec: mbps as f64 * 1_000_000.0 / 8.0,
            next: Instant::now(),
        }
    }

    /// How long to hold back the next `bytes`.
    fn wait_for(&mut self, bytes: u64) -> Duration {
        let now = Instant::now();
        let start = self.next.max(now);
        self.next = start + Duration::from_secs_f64(bytes as f64 / self.bytes_per_sec);
        start - now
    }
}

fn verdict(ok: bool) -> Result<(), AbortReason> {
    if ok {
        Ok(())
    } else {
        Err(AbortReason::Permission)
    }
}

/// The blob's size, if `peer` may download it.
fn note_served(db: &Db, blob: &BlobHash, bytes: u64) -> Result<()> {
    let (author, post) = db.media_names(blob)?;
    db.add_event(EventWhat::Served {
        author,
        post,
        bytes,
    })
}

/// The public list's answer, for tests.
#[cfg(test)]
fn may_serve(db: &Db, hash: Hash, peer: Option<EndpointId>, share_prefetched: bool) -> Option<u64> {
    let rules = Rules {
        list: ServingList::Public,
        share_prefetched,
    };
    rules.may_serve(db, hash, peer)
}

/// What an endpoint's blobs protocol serves: its list (ADR 0026), and
/// whether prefetched copies are shared.
#[derive(Debug, Clone, Copy)]
struct Rules {
    list: ServingList,
    share_prefetched: bool,
}

impl Rules {
    /// The blob's size, if `peer` may download it. A refusal is the same
    /// whether the blob is held or not.
    fn may_serve(&self, db: &Db, hash: Hash, peer: Option<EndpointId>) -> Option<u64> {
        self.serving(db, hash, peer).map(|s| s.size)
    }

    /// As `may_serve`, and how a community holds it.
    fn serving(&self, db: &Db, hash: Hash, peer: Option<EndpointId>) -> Option<Serving> {
        // A blocked file is let go, but one still in the store isn't served.
        let blob = to_blob_hash(hash);
        if db
            .is_blocked(&BlockTarget::File { hash: blob })
            .unwrap_or(true)
        {
            debug!(hash = %hash.fmt_short(), ?peer, "refused a blocked blob");
            return None;
        }
        // Nor one the project's hide list holds, the owner's own included.
        if db.hides_file(&blob).unwrap_or(true) {
            debug!(hash = %hash.fmt_short(), ?peer, "refused a blob the hide list holds");
            return None;
        }
        let (held, size) = match db.holds(&blob) {
            Ok(Some(found)) => found,
            Ok(None) => (Vec::new(), 0),
            Err(e) => {
                warn!("serving check failed: {e:#}");
                return None;
            }
        };
        // My own devices get anything held, through the public list's
        // endpoints; the hosting key serves its list and nothing else.
        let listed = self.list.serves(&held, self.share_prefetched)
            || (self.list == ServingList::Public
                && !held.is_empty()
                && peer.is_some_and(|p| db.is_device(&p).unwrap_or(false)));
        // A community's file, while its subscription is active.
        let for_community = !listed
            && self.list == ServingList::Public
            && held.contains(&BlobClass::Community)
            && db.community_file_served(&blob).unwrap_or(false);
        if !listed && !for_community {
            debug!(hash = %hash.fmt_short(), ?peer, ?held, list = ?self.list, "refused blob request");
            return None;
        }
        Some(Serving {
            size,
            community_only: for_community,
            community: held.contains(&BlobClass::Community),
        })
    }
}

/// A file a request may have (`Rules::serving`).
#[derive(Debug, Clone, Copy)]
struct Serving {
    size: u64,
    /// Served only because a community this node actively subscribes to
    /// holds it (ADR 0047 §4.3), so the transfer stops if the subscription
    /// is paused or ended meanwhile.
    community_only: bool,
    /// Held for a community, whatever else holds it: the author's own
    /// files of a community post are too, and the copies of one file sent
    /// an hour count them (`FileSends`).
    community: bool,
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use iroh::{
        RelayMode, SecretKey,
        address_lookup::MemoryLookup,
        endpoint::{Connection, presets},
        protocol::{AcceptError, ProtocolHandler, Router},
    };
    use iroh_blobs::store::mem::MemStore;
    use osp_proto::rpc::PeerCounts;

    use super::*;

    /// A node with all its places for strangers taken: it closes each
    /// connection as busy at once (`strangers::Limited`).
    #[derive(Debug)]
    struct Full;
    impl ProtocolHandler for Full {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            conn.close(crate::strangers::BUSY, b"busy");
            Ok(())
        }
    }

    #[test]
    fn a_blocked_file_is_never_served() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        let blob = BlobHash::from_bytes([3; 32]);
        let hash = to_hash(&blob);
        db.put_blob(&blob, BlobClass::Own, 10).unwrap();
        assert_eq!(may_serve(&db, hash, None, false), Some(10));
        let me = SecretKey::generate().public();
        db.block(&BlockTarget::File { hash: blob }, &me).unwrap();
        // Recorded again, say by an upload under way: still refused.
        db.put_blob(&blob, BlobClass::Own, 10).unwrap();
        assert_eq!(may_serve(&db, hash, None, false), None);
    }

    const PUBLIC: Rules = Rules {
        list: ServingList::Public,
        share_prefetched: true,
    };
    const HOSTING: Rules = Rules {
        list: ServingList::Hosting,
        share_prefetched: true,
    };

    /// Each endpoint serves from its own list (ADR 0026): the media
    /// endpoint never a file held only for distribution, which would tie it
    /// to the public ID; the hosting key never one held only in the cache,
    /// nor any of the node's own or hosted media.
    #[test]
    fn each_list_serves_only_its_own_holds() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        let stranger = Some(SecretKey::generate().public());
        let post = osp_proto::ObjectId::from_bytes([9; 32]);
        let [distributed, cached, own, hosted, both] =
            [1u8, 2, 3, 4, 5].map(|b| BlobHash::from_bytes([b; 32]));
        db.put_blob(&distributed, BlobHold::distribute(post), 10)
            .unwrap();
        db.put_blob(&cached, BlobClass::Cache, 10).unwrap();
        db.put_blob(&own, BlobClass::Own, 10).unwrap();
        db.put_blob(&hosted, BlobHold::replica(post), 10).unwrap();
        db.put_blob(&both, BlobHold::replica(post), 10).unwrap();
        db.put_blob(&both, BlobHold::distribute(post), 10).unwrap();
        let serves =
            |rules: Rules, blob: &BlobHash| rules.may_serve(&db, to_hash(blob), stranger).is_some();

        assert!(!serves(PUBLIC, &distributed));
        assert!(serves(HOSTING, &distributed));
        assert!(!serves(HOSTING, &cached));
        assert!(!serves(HOSTING, &own));
        assert!(!serves(HOSTING, &hosted));
        // Held for both, each serves it for its own reason.
        assert!(serves(PUBLIC, &both));
        assert!(serves(HOSTING, &both));
        // Withdrawing from distributing leaves the reshare's serving as it was.
        assert!(!db.drop_hold(&both, BlobHold::distribute(post)).unwrap());
        assert!(serves(PUBLIC, &both));
        assert!(!serves(HOSTING, &both));
    }

    /// Serving a followed author's media makes a partner by any of its
    /// holds, not only the strongest: a prefetched copy also held for
    /// distributing still counts. One that's also the node's own never does.
    #[test]
    fn a_partner_is_credited_by_any_swarm_hold() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        let author = SecretKey::generate();
        db.upsert_follow(&author.public(), &author.public().into())
            .unwrap();
        let post = osp_proto::ObjectId::from_bytes([9; 32]);
        let [both, own] = [1u8, 2].map(|b| BlobHash::from_bytes([b; 32]));
        let (obj, payload) = crate::db::tests::note_with_media(&author, &[(both, 10), (own, 10)]);
        db.insert_object(&obj, &payload).unwrap();
        db.put_blob(&both, BlobClass::Prefetch, 10).unwrap();
        db.put_blob(&both, BlobHold::distribute(post), 10).unwrap();
        db.put_blob(&own, BlobClass::Own, 10).unwrap();
        db.put_blob(&own, BlobClass::Prefetch, 10).unwrap();
        let peer = SecretKey::generate().public();

        note_served_partner(&db, &own, peer, 10).unwrap();
        assert!(db.partners(&author.public(), now_ms()).unwrap().is_empty());
        note_served_partner(&db, &both, peer, 10).unwrap();
        assert_eq!(
            db.partners(&author.public(), now_ms()).unwrap(),
            vec![(peer, peer)]
        );
    }

    /// Asked for a file not on its list, an endpoint answers as for one it
    /// doesn't have, so it can't be used to learn what the node holds.
    #[test]
    fn a_refused_file_looks_like_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        let stranger = Some(SecretKey::generate().public());
        let post = osp_proto::ObjectId::from_bytes([9; 32]);
        let [cached, distributed, missing] = [1u8, 2, 3].map(|b| BlobHash::from_bytes([b; 32]));
        db.put_blob(&cached, BlobClass::Cache, 10).unwrap();
        db.put_blob(&distributed, BlobHold::distribute(post), 10)
            .unwrap();
        let answer = |rules: Rules, blob: &BlobHash| rules.may_serve(&db, to_hash(blob), stranger);

        let none = answer(PUBLIC, &missing);
        assert_eq!(none, None);
        assert_eq!(answer(HOSTING, &missing), none);
        assert_eq!(answer(PUBLIC, &cached), none);
        assert_eq!(answer(HOSTING, &cached), none);
        assert_eq!(answer(PUBLIC, &distributed), none);
        // And on the wire, every refusal is the same `Permission`.
        assert_eq!(
            format!("{:?}", verdict(answer(PUBLIC, &cached).is_some())),
            format!("{:?}", verdict(answer(PUBLIC, &missing).is_some()))
        );
    }

    const KB: u64 = 1 << 10;
    /// Short, so a test sees the collector run.
    const GC_SOON: Duration = Duration::from_millis(100);

    /// Nodes without other endpoints to fetch from.
    fn plain_sources(at_once: Vec<EndpointId>, in_turn: Vec<EndpointId>) -> Sources {
        Sources {
            at_once: at_once.into_iter().map(Source::from).collect(),
            in_turn: in_turn.into_iter().map(Source::from).collect(),
        }
    }

    /// Free places for all large transfers, and for strangers'.
    fn free(large: &LargePlaces) -> (usize, usize) {
        let (all, strangers) = large.limits();
        (all.available_permits(), strangers.available_permits())
    }

    #[test]
    fn a_slow_upload_offers_fewer_transfers_at_once() {
        let places = |mbps| free(&Places::new(mbps).large);
        // A cap: one per 1.5 Mbit/s, within limits. No cap: the fewest, for
        // now.
        assert_eq!(places(1), (2, 1));
        assert_eq!(places(5), (3, 2));
        assert_eq!(places(10), (6, 3));
        assert_eq!(places(12), (8, 4));
        assert_eq!(places(1000), (8, 4));
        assert_eq!(places(0), (2, 1));
        // Small files keep their own places.
        assert_eq!(Places::new(1).small.available_permits(), 8);
    }

    /// With room for 2 whole copies of a file an hour, a third is refused
    /// until the first is an hour old; parts count by their bytes; other
    /// files count apart; with no limit, nothing is refused.
    #[test]
    fn whole_copies_of_one_file_an_hour_are_limited() {
        let (one, two) = (Hash::new(b"one"), Hash::new(b"two"));
        let min = 60_000;
        let mut sends = FileSends::new(2);
        assert!(sends.take(one, 100, 100, 0, Spread::Ordinary));
        assert!(sends.take(one, 100, 50, 10 * min, Spread::Ordinary));
        assert!(sends.take(one, 100, 50, 20 * min, Spread::Ordinary));
        assert!(
            !sends.take(one, 100, 100, 30 * min, Spread::Ordinary),
            "2 copies sent"
        );
        assert!(sends.take(two, 100, 100, 30 * min, Spread::Ordinary));
        // The first copy is an hour old: one copy's room again.
        assert!(sends.take(one, 100, 100, 60 * min, Spread::Ordinary));
        assert!(!sends.take(one, 100, 1, 61 * min, Spread::Ordinary));
        let mut none = FileSends::new(0);
        for at in 0..10 {
            assert!(none.take(one, 100, 100, at, Spread::Ordinary));
        }
    }

    /// A file in its first spread, with a limit of 3 copies an hour: no
    /// copy count for 30 minutes; then 64 an hour, what went in the first
    /// 30 minutes counting; then 32, with the burst an hour old.
    #[test]
    fn a_first_spread_sends_freely_then_by_the_schedule() {
        let one = Hash::new(b"one");
        let min = 60_000;
        let mut sends = FileSends::new(3);
        for at in 0..100 {
            assert!(sends.take(one, 100, 100, at, Spread::Author { age_ms: at }));
        }
        assert!(!sends.take(one, 100, 100, 31 * min, Spread::Author { age_ms: 31 * min }));
        for at in 0..32 {
            assert!(sends.take(
                one,
                100,
                100,
                61 * min + at,
                Spread::Author {
                    age_ms: 61 * min + at
                }
            ));
        }
        assert!(!sends.take(one, 100, 100, 62 * min, Spread::Author { age_ms: 62 * min }));
        // An ordinary file: 3.
        let two = Hash::new(b"two");
        for at in 0..3 {
            assert!(sends.take(two, 100, 100, at, Spread::Ordinary));
        }
        assert!(!sends.take(two, 100, 100, 3, Spread::Ordinary));
    }

    /// With 8 places, 4 for strangers: the files in their first spread
    /// have 2 together. One alone may have both; with a second being sent,
    /// each has 1, and one past its share is refused until a transfer of
    /// its own ends.
    #[tokio::test]
    async fn first_spreads_share_half_the_strangers_places_evenly() {
        let mut places = Places::new(12);
        let (a, b) = (Hash::new(b"a"), Hash::new(b"b"));
        let a1 = take_places(places.first_spread(a).unwrap()).await.unwrap();
        let a2 = take_places(places.first_spread(a).unwrap()).await.unwrap();
        assert!(places.first_spread(a).is_none(), "a has both places");
        let for_b = places.first_spread(b).expect("b's share");
        drop(a1);
        let _b1 = take_places(for_b).await.unwrap();
        assert!(places.first_spread(a).is_none(), "a has its share of 1");
        assert!(places.first_spread(b).is_none(), "b has its share of 1");
        drop(a2);
        let _a3 = take_places(places.first_spread(a).unwrap()).await.unwrap();
    }

    /// A request refused after its wait says which limit stayed full, and
    /// gives back the places it had taken; places kept for a part's next
    /// request and never asked for are counted as given back unused.
    #[tokio::test(start_paused = true)]
    async fn a_refusal_names_the_limit_that_stayed_full() {
        let own = Arc::new(Semaphore::new(2));
        let strangers = Arc::new(Semaphore::new(0));
        let all = Arc::new(Semaphore::new(8));
        let needed = vec![
            (Limit::PerAsker, own.clone()),
            (Limit::Strangers, strangers),
            (Limit::All, all.clone()),
        ];
        assert_eq!(take_places(needed).await.unwrap_err(), Limit::Strangers);
        assert_eq!(own.available_permits(), 2, "its own place is given back");
        assert_eq!(Limit::Strangers.refused(), Refused::Strangers);

        let traffic = Arc::new(crate::community_traffic::Counters::default());
        let held = take_places(vec![(Limit::All, all)]).await.unwrap();
        let kept = KeptPlaces::default();
        let key = (SecretKey::generate().public(), Hash::new(b"a"));
        kept.keep(key, held, traffic.clone());
        assert_eq!(kept.len(), 1);
        tokio::time::sleep(KEEP_PLACES + Duration::from_millis(10)).await;
        assert_eq!(kept.len(), 0);
        assert_eq!(traffic.now().refusals.kept_unused, 1);
    }

    #[test]
    fn with_no_cap_places_follow_the_fastest_upload_measured() {
        const MB_PER_MBIT: u64 = 1_000_000 / 8;
        let large = LargePlaces::new(0);
        let start = Instant::now();
        let at = |tenths: u64| start + Duration::from_millis(tenths * 100);
        // `mbps` sent for `tenths` of a second from `from`, counted every
        // tenth.
        let send = |mbps: u64, from: u64, tenths: u64| {
            for tenth in from + 1..=from + tenths {
                large.count(mbps * MB_PER_MBIT / 10, Duration::ZERO, at(tenth));
            }
        };
        // Nothing sent doesn't start the clock; the first bytes do.
        large.count(0, Duration::ZERO, at(0));
        large.count(10_000_000, Duration::ZERO, at(10));
        assert_eq!(large.now(), (2, None));

        // Not until a measurement has taken `MEASURE_OVER`.
        send(6, 10, 49);
        assert_eq!(large.now(), (2, None));
        send(6, 59, 1);
        let (places, measured) = large.now();
        assert_eq!(places, 4, "6 Mbit/s is four transfers at 1.5");
        assert!((measured.unwrap() - 6.0).abs() < 0.01, "{measured:?}");
        assert_eq!(free(&large), (4, 2));

        // Slower afterwards: no fewer places, and still the fastest.
        send(1, 60, 100);
        assert_eq!(large.now(), (4, measured));
        // A measurement over a quiet spell reads slow: still four.
        send(6, 610, 1);
        assert_eq!(large.now().0, 4);

        // Faster: more, up to the most.
        send(9, 611, 50);
        assert_eq!(free(&large), (6, 3));
        send(100, 661, 50);
        assert_eq!(free(&large), (8, 4));
        assert!(large.now().1.unwrap() > 99.0);

        // Places in use are added to as well.
        let large = LargePlaces::new(0);
        let (all, strangers) = large.limits();
        let held = (
            all.try_acquire_many(2).unwrap(),
            strangers.try_acquire().unwrap(),
        );
        large.count(1, Duration::ZERO, at(0));
        large.count(20 * MB_PER_MBIT * 5, Duration::ZERO, at(50));
        assert_eq!(free(&large), (6, 3));
        drop(held);
        assert_eq!(free(&large), (8, 4));
    }

    #[test]
    fn over_a_slow_path_a_measurement_lasts_its_round_trips() {
        const MB_PER_MBIT: u64 = 1_000_000 / 8;
        let large = LargePlaces::new(0);
        let start = Instant::now();
        let at = |halves: u64| start + Duration::from_millis(halves * 500);
        let round_trip = Duration::from_secs(10);
        // `mbps` sent for `halves` of a second from `from`, counted every
        // half second.
        let send = |mbps: u64, from: u64, halves: u64| {
            for half in from + 1..=from + halves {
                large.count(mbps * MB_PER_MBIT / 2, round_trip, at(half));
            }
        };
        large.count(1, round_trip, at(0));
        // 12 Mbit/s leave in the first 5 s, filling a relay's queue, then 3
        // as the relay passes them. Over 5 s, that would be 12.
        send(12, 0, 10);
        assert_eq!(large.now(), (2, None));
        // Eight round trips, 80 s: not yet a second before.
        send(3, 10, 149);
        assert_eq!(large.now(), (2, None));
        send(3, 159, 1);
        let (places, measured) = large.now();
        let measured = measured.unwrap();
        assert!((measured - 3.5625).abs() < 0.01, "{measured}");
        assert_eq!(places, 2);
    }

    #[test]
    fn with_a_cap_nothing_is_measured() {
        let large = LargePlaces::new(5);
        let start = Instant::now();
        large.count(1, Duration::ZERO, start);
        large.count(100_000_000, Duration::ZERO, start + MEASURE_OVER);
        assert_eq!(large.now(), (3, None));
    }

    #[test]
    fn a_transfer_with_gaps_sends_only_its_ranges() {
        const MB: u64 = 1 << 20;
        let all = ChunkRanges::all();
        assert_eq!(sent_between(&all, 0, 5 * MB), 5 * MB);
        assert_eq!(sent_between(&all, 3 * MB, 5 * MB), 2 * MB);
        // A part, and what is left of a blob after two parts arrived.
        let part = ChunkRanges::bytes(10 * MB..20 * MB);
        assert_eq!(sent_between(&part, 10 * MB, 11 * MB), MB);
        let left = ChunkRanges::bytes(0..2 * MB) | ChunkRanges::bytes(40 * MB..42 * MB);
        assert_eq!(sent_between(&left, 0, MB), MB);
        // Across the gap: only what's either side of it.
        assert_eq!(sent_between(&left, MB, 40 * MB + 16 * KB), MB + 16 * KB);
        assert_eq!(sent_between(&left, 40 * MB, 42 * MB), 2 * MB);
        // Progress that seems to go back, as when a request for several
        // blobs moves on to the next: nothing.
        assert_eq!(sent_between(&all, 5 * MB, MB), 0);
    }

    #[test]
    fn stored_bytes_run_to_the_first_gap() {
        use iroh_blobs::protocol::{ChunkRanges, ChunkRangesExt};
        // A 10,000-byte blob with its first two and fifth and sixth chunks.
        let have = Bitfield::new(
            ChunkRanges::bytes(0..2 * KB) | ChunkRanges::bytes(4 * KB..6 * KB),
            10_000,
        );
        assert_eq!(stored_until(&have, 0), 2 * KB);
        assert_eq!(stored_until(&have, 2 * KB - 1), 2 * KB);
        assert_eq!(stored_until(&have, 2 * KB), 2 * KB);
        assert_eq!(stored_until(&have, 5000), 6 * KB);
        assert_eq!(stored_until(&have, 6 * KB), 6 * KB);
        // A run with the last chunk ends at the blob's end.
        let have = Bitfield::new(ChunkRanges::bytes(9 * KB..10_000), 10_000);
        assert_eq!(stored_until(&have, 9500), 10_000);
        assert_eq!(stored_until(&have, 10_000), 10_000);
        assert_eq!(stored_until(&Bitfield::complete(10_000), 3), 10_000);
        assert_eq!(stored_until(&Bitfield::empty(), 0), 0);
    }

    struct Fixture {
        dir: tempfile::TempDir,
        endpoint: Endpoint,
        /// Where the endpoint finds the nodes a test downloads from.
        lookup: MemoryLookup,
        db: Arc<Db>,
    }

    impl Fixture {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Arc::new(Db::open(&dir.path().join("node.db")).unwrap());
            let lookup = MemoryLookup::new();
            let endpoint = local_endpoint(Some(&lookup)).await;
            Self {
                dir,
                endpoint,
                lookup,
                db,
            }
        }

        /// Opens the store with quotas of 1 MB each.
        async fn open(&self) -> ContentStore {
            self.open_with_quotas(1).await
        }

        /// Opens the store with quotas of `mb` each.
        async fn open_with_quotas(&self, mb: u64) -> ContentStore {
            let quotas = StorageConfig {
                replica_quota_mb: mb,
                cache_quota_mb: mb,
                community_quota_mb: mb,
            };
            let blobs = self.dir.path().join("blobs");
            ContentStore::open(
                &blobs,
                &self.endpoint,
                self.db.clone(),
                &quotas,
                GC_SOON,
                MAX_SOURCES,
            )
            .await
            .unwrap()
        }

        /// What this node recorded about downloading from `node` (ADR 0011).
        fn record(&self, node: EndpointId) -> PeerCounts {
            let peers = self.db.peers(crate::db::now_ms()).unwrap();
            let row = peers.into_iter().find(|p| p.node == node);
            row.map(|p| p.counts).unwrap_or_default()
        }

        /// Stores `size` bytes of `fill` under `class`.
        async fn add(
            &self,
            store: &ContentStore,
            fill: u8,
            size: u64,
            class: BlobClass,
        ) -> BlobHash {
            let path = self.dir.path().join(format!("file-{fill}"));
            std::fs::write(&path, vec![fill; size as usize]).unwrap();
            store.import(&path, class).await.unwrap().0
        }

        /// Starts a node that keeps `data`, and refuses every request for
        /// `refuse` if it is given. Returns its ID and the data's hash.
        async fn provider(&self, data: &[u8], refuse: Option<AbortReason>) -> (Provider, Hash) {
            let events = refuse.map(|reason| {
                let mask = EventMask {
                    get: RequestMode::Intercept,
                    ..EventMask::DEFAULT
                };
                let (events, mut rx) = EventSender::channel(8, mask);
                tokio::spawn(async move {
                    while let Some(msg) = rx.recv().await {
                        if let ProviderMessage::GetRequestReceived(msg) = msg {
                            msg.tx.send(Err(reason)).await.ok();
                        }
                    }
                });
                events
            });
            self.provider_with(data, events).await
        }

        /// Starts a node that keeps `data` and sends it slowly: each block
        /// waits `delay` before it goes.
        async fn slow_provider(&self, data: &[u8], delay: Duration) -> (Provider, Hash) {
            let mask = EventMask {
                throttle: ThrottleMode::Intercept,
                ..EventMask::DEFAULT
            };
            let (events, mut rx) = EventSender::channel(8, mask);
            tokio::spawn(async move {
                while let Some(msg) = rx.recv().await {
                    if let ProviderMessage::Throttle(msg) = msg {
                        tokio::spawn(async move {
                            tokio::time::sleep(delay).await;
                            msg.tx.send(Ok(())).await.ok();
                        });
                    }
                }
            });
            self.provider_with(data, Some(events)).await
        }

        /// Starts a node that keeps `data`, sends its first `blocks` blocks,
        /// then sends nothing more and keeps the stream open, as a node
        /// whose path went silent mid-blob.
        async fn stopping_provider(&self, data: &[u8], blocks: usize) -> (Provider, Hash) {
            let mask = EventMask {
                throttle: ThrottleMode::Intercept,
                ..EventMask::DEFAULT
            };
            let (events, mut rx) = EventSender::channel(8, mask);
            tokio::spawn(async move {
                let mut held = Vec::new();
                while let Some(msg) = rx.recv().await {
                    if let ProviderMessage::Throttle(msg) = msg {
                        if held.len() < blocks {
                            msg.tx.send(Ok(())).await.ok();
                            held.push(None);
                        } else {
                            // Never answered, never dropped.
                            held.push(Some(msg));
                        }
                    }
                }
            });
            self.provider_with(data, Some(events)).await
        }

        /// Like a busy node, holds each request for `wait` before it sends
        /// anything.
        async fn waiting_provider(&self, data: &[u8], wait: Duration) -> (Provider, Hash) {
            let mask = EventMask {
                get: RequestMode::Intercept,
                ..EventMask::DEFAULT
            };
            let (events, mut rx) = EventSender::channel(8, mask);
            tokio::spawn(async move {
                while let Some(msg) = rx.recv().await {
                    if let ProviderMessage::GetRequestReceived(msg) = msg {
                        tokio::spawn(async move {
                            tokio::time::sleep(wait).await;
                            msg.tx.send(Ok(())).await.ok();
                        });
                    }
                }
            });
            self.provider_with(data, Some(events)).await
        }

        async fn provider_with(
            &self,
            data: &[u8],
            events: Option<EventSender>,
        ) -> (Provider, Hash) {
            let media = MemStore::new();
            let hash = media.add_bytes(data.to_vec()).await.unwrap().hash;
            let blobs = BlobsProtocol::new(&media, events);
            let provider = self.serve(blobs).await;
            (
                Provider {
                    _media: media,
                    ..provider
                },
                hash,
            )
        }

        /// Starts a node answering blob requests with `handler`, and tells
        /// our endpoint where it is.
        async fn serve(&self, handler: impl ProtocolHandler) -> Provider {
            let endpoint = local_endpoint(None).await;
            self.lookup.add_endpoint_info(endpoint.addr());
            let router = Router::builder(endpoint)
                .accept(iroh_blobs::ALPN, handler)
                .spawn();
            Provider {
                router,
                _media: MemStore::new(),
            }
        }
    }

    /// A node serving blobs, until dropped.
    struct Provider {
        router: Router,
        _media: MemStore,
    }

    impl Provider {
        fn id(&self) -> EndpointId {
            self.router.endpoint().id()
        }
    }

    /// Answers every blob request with the same bytes, then ends the stream.
    #[derive(Debug)]
    struct Fake(Vec<u8>);

    impl Fake {
        /// The size of a 1 KB blob, then 1 KB of bytes that don't match its hash.
        fn liar() -> Self {
            let mut reply = KB.to_le_bytes().to_vec();
            reply.extend([0xff; KB as usize]);
            Self(reply)
        }
    }

    impl ProtocolHandler for Fake {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                recv.read_to_end(4 * KB as usize).await.ok();
                send.write_all(&self.0).await.ok();
                send.finish().ok();
            }
            Ok(())
        }
    }

    /// Answers every blob request with a blob's encoding, its size at once,
    /// then 64 bytes at a time with the wait between: one hash, or a
    /// sliver of a block.
    #[derive(Debug)]
    struct Trickle(Vec<u8>, Duration);

    impl ProtocolHandler for Trickle {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                recv.read_to_end(4 * KB as usize).await.ok();
                let (size, rest) = self.0.split_at(8);
                send.write_all(size).await.ok();
                for piece in rest.chunks(64) {
                    tokio::time::sleep(self.1).await;
                    if send.write_all(piece).await.is_err() {
                        break;
                    }
                }
                send.finish().ok();
            }
            Ok(())
        }
    }

    async fn local_endpoint(lookup: Option<&MemoryLookup>) -> Endpoint {
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::generate())
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0".parse::<SocketAddr>().unwrap())
            .unwrap();
        if let Some(lookup) = lookup {
            builder = builder.address_lookup(lookup.clone());
        }
        builder.bind().await.unwrap()
    }

    #[tokio::test]
    async fn a_node_our_own_pool_had_no_room_for_isnt_held_against_it() {
        let endpoint = local_endpoint(None).await;
        let nowhere = SecretKey::generate().public();
        let mut options = connection_pool::Options::default();
        options.max_pending_connections = 0;
        let full = ConnectionPool::new(endpoint.clone(), iroh_blobs::ALPN, options);
        let Err(e) = full.get_or_connect(nowhere).await else {
            panic!("a pool with no room connected");
        };
        assert_eq!(connect_outcome(&e), Outcome::NotTried, "{e}");

        let pool = new_pool(&endpoint);
        let Err(e) = pool.get_or_connect(nowhere).await else {
            panic!("connected to nobody");
        };
        assert_eq!(connect_outcome(&e), Outcome::Unreachable, "{e}");
    }

    #[tokio::test]
    async fn each_download_attempt_says_how_it_ended() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let data = vec![7; KB as usize];
        let (honest, hash) = f.provider(&data, None).await;
        let (busy, _) = f.provider(&data, Some(AbortReason::RateLimited)).await;
        let (refusing, _) = f.provider(&data, Some(AbortReason::Permission)).await;
        let (without_it, _) = f.provider(b"something else", None).await;
        let liar = f.serve(Fake::liar()).await;
        let silent = f.serve(Fake(Vec::new())).await;
        let just_the_size = f.serve(Fake(KB.to_le_bytes().to_vec())).await;
        let nowhere = SecretKey::generate().public();
        let full = f.serve(Full).await;

        let soon = Deadline::at(Instant::now() + Duration::from_secs(30));
        let attempt = async |node: EndpointId, declared: u64| {
            let stop = Stop::PastDeclared { local: 0, declared };
            store
                .attempt(
                    node.into(),
                    GetRequest::blob(hash),
                    stop,
                    &soon,
                    Route::default(),
                )
                .await
        };
        assert_eq!(attempt(busy.id(), KB).await.outcome, Outcome::Busy);
        // Closed as busy, which the pool's own close mustn't hide: again,
        // on a new connection.
        for _ in 0..2 {
            assert_eq!(attempt(full.id(), KB).await.outcome, Outcome::Busy);
        }
        assert_eq!(
            attempt(refusing.id(), KB).await.outcome,
            Outcome::NotHosting
        );
        // Our nodes refuse what they don't keep, as above. iroh-blobs' own
        // provider says it failed instead.
        assert_eq!(attempt(without_it.id(), KB).await.outcome, Outcome::Failed);
        assert_eq!(attempt(liar.id(), KB).await.outcome, Outcome::BadData);
        // It ended without sending the blob, or all of it.
        assert_eq!(attempt(silent.id(), KB).await.outcome, Outcome::NotHosting);
        assert_eq!(
            attempt(just_the_size.id(), KB).await.outcome,
            Outcome::NotHosting
        );
        // A refusal, or none of the blob, is "not hosting" from the node
        // asked; one that sent the header and then lacked a chunk holds
        // part of it, if anything (ADR 0051).
        assert!(!attempt(refusing.id(), KB).await.partial);
        assert!(!attempt(silent.id(), KB).await.partial);
        assert!(attempt(just_the_size.id(), KB).await.partial);
        assert_eq!(attempt(nowhere, KB).await.outcome, Outcome::Unreachable);
        assert_eq!(attempt(honest.id(), KB / 2).await.outcome, Outcome::Stopped);

        let done = attempt(honest.id(), KB).await;
        assert_eq!(done.outcome, Outcome::Completed);
        assert_eq!(done.bytes, KB);
        assert!(done.first_byte.is_some_and(|t| t <= done.took), "{done:?}");
    }

    #[tokio::test]
    async fn a_node_that_says_it_hosts_a_blob_must_send_a_piece_of_it() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let data = vec![7; 40 * KB as usize];
        let ours = f.add(&store, 7, 40 * KB, BlobClass::Own).await;
        let (honest, _) = f.provider(&data, None).await;
        // A piece picked at random each time.
        for _ in 0..5 {
            store
                .check_hosting(&ours, honest.id().into())
                .await
                .unwrap();
        }

        let (busy, _) = f.provider(&data, Some(AbortReason::RateLimited)).await;
        let (refusing, _) = f.provider(&data, Some(AbortReason::Permission)).await;
        let (without_it, _) = f.provider(b"something else", None).await;
        let silent = f.serve(Fake(Vec::new())).await;
        let nowhere = SecretKey::generate().public();
        // Smaller sizes, so that the chunk asked for is past the end: one
        // with nothing more, and one with the first byte of ours.
        let just_a_size = f.serve(Fake(KB.to_le_bytes().to_vec())).await;
        let one_byte = f
            .serve(Fake([&1u64.to_le_bytes()[..], &[7]].concat()))
            .await;
        let full = f.serve(Full).await;
        // Each failure says what it shows of the node: busy, not holding
        // it, not reachable, or bytes that don't match: a size and a byte
        // the hash doesn't cover.
        for (node, why) in [
            (busy.id(), PieceFailure::Busy),
            (full.id(), PieceFailure::Busy),
            (full.id(), PieceFailure::Busy),
            (refusing.id(), PieceFailure::NotHeld),
            (without_it.id(), PieceFailure::NotHeld),
            (silent.id(), PieceFailure::NotHeld),
            (nowhere, PieceFailure::Unreachable),
            (just_a_size.id(), PieceFailure::NotHeld),
            (one_byte.id(), PieceFailure::BadData),
        ] {
            let checked = store.check_hosting(&ours, node.into()).await;
            let e = checked.expect_err(&node.fmt_short().to_string());
            assert_eq!(piece_failure(&e), why, "{}: {e:#}", node.fmt_short());
            // Where it stopped rides along, and changes nothing above.
            let at = e.downcast_ref::<CheckFailedAt>().copied();
            assert!(at.is_some_and(|a| !a.timed_out), "{e:#}");
            if node == nowhere {
                assert_eq!(at.map(|a| a.stage), Some(CheckStage::Connecting));
            } else {
                assert_ne!(at.map(|a| a.stage), Some(CheckStage::Connecting));
            }
            // So does how its connection had closed: none before connecting,
            // busy where the node closed it as busy.
            let closure = at.and_then(|a| a.closure);
            if node == nowhere {
                assert_eq!(closure, None);
            } else if node == full.id() {
                assert!(closure.is_some_and(|c| c.busy()), "{closure:?}");
            }
        }
        // The liar sends 1 KB that doesn't match the hash, and the right
        // size for a 1 KB blob.
        let small = f.add(&store, 8, KB, BlobClass::Own).await;
        let liar = f.serve(Fake::liar()).await;
        let checked = store.check_hosting(&small, liar.id().into()).await;
        let e = checked.unwrap_err();
        let error = format!("{e:#}");
        assert!(error.contains("hash mismatch"), "{error}");
        assert_eq!(piece_failure(&e), PieceFailure::BadData);
        // A blob we don't hold can't be checked.
        let (other, hash) = f.provider(b"not ours", None).await;
        let checked = store
            .check_hosting(&to_blob_hash(hash), other.id().into())
            .await;
        assert!(checked.is_err());

        // One that takes too long fails too.
        let (slow, _) = f.waiting_provider(&data, Duration::from_secs(20)).await;
        let started = Instant::now();
        let e = store
            .check_hosting(&ours, slow.id().into())
            .await
            .unwrap_err();
        assert_eq!(piece_failure(&e), PieceFailure::Unreachable);
        assert!(started.elapsed() < Duration::from_secs(19));
        // It connected and was asked, and ran out of time answering.
        assert_eq!(
            e.downcast_ref::<CheckFailedAt>().copied(),
            Some(CheckFailedAt {
                stage: CheckStage::Answering,
                timed_out: true,
                closure: None,
            })
        );
    }

    /// A community's fetches connect from a viewing endpoint leased for
    /// each source (ADR 0047, the route's correction): the node sending
    /// sees that endpoint, never ours, and the files the owner opened come
    /// through another one than automatic distribution's. With none to be
    /// had, the source isn't tried.
    #[tokio::test]
    async fn a_leased_route_connects_from_a_viewing_endpoint_of_its_kind() {
        use crate::viewing::{MAX_LIFE, REUSE_FOR, Viewing, ViewingFor};
        let f = Fixture::new().await;
        let store = f.open().await;
        // A node that notes the endpoint each connection comes from.
        let media = MemStore::new();
        let automatic = media.add_bytes(vec![1; KB as usize]).await.unwrap().hash;
        let opened = media.add_bytes(vec![2; KB as usize]).await.unwrap().hash;
        let mask = EventMask {
            connected: ConnectMode::Intercept,
            ..EventMask::DEFAULT
        };
        let (events, mut rx) = EventSender::channel(8, mask);
        let from = Arc::new(Mutex::new(Vec::new()));
        let noted = from.clone();
        tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if let ProviderMessage::ClientConnected(msg) = msg {
                    lock(&noted).push(msg.inner.endpoint_id);
                    msg.tx.send(Ok(())).await.ok();
                }
            }
        });
        let provider = f.serve(BlobsProtocol::new(&media, Some(events))).await;
        let in_turn = || plain_sources(Vec::new(), vec![provider.id()]);

        let viewing = Viewing::new(REUSE_FOR, MAX_LIFE);
        let lookup = &f.lookup;
        let make = move || async move { Ok(local_endpoint(Some(lookup)).await) };
        let v = &viewing;
        let peer = move |source: EndpointId| -> LeaseFuture<'_> {
            Box::pin(v.lease(ViewingFor::Peer(source), make))
        };
        let own = move |source: EndpointId| -> LeaseFuture<'_> {
            Box::pin(v.lease(ViewingFor::Opened(source), make))
        };
        let seen = store
            .download_observed(
                &to_blob_hash(automatic),
                in_turn(),
                BlobClass::Cache,
                KB,
                None,
                Some(&peer),
            )
            .await;
        assert_eq!(seen.result.unwrap(), KB);
        let seen = store
            .download_observed(
                &to_blob_hash(opened),
                in_turn(),
                BlobClass::Cache,
                KB,
                None,
                Some(&own),
            )
            .await;
        assert_eq!(seen.result.unwrap(), KB);
        assert_eq!(seen.per_source, vec![(provider.id(), Outcome::Completed)]);
        // The two leases are still taking requests: the same keys again.
        let keys = [
            viewing
                .lease(ViewingFor::Peer(provider.id()), make)
                .await
                .unwrap()
                .inner
                .endpoint
                .id(),
            viewing
                .lease(ViewingFor::Opened(provider.id()), make)
                .await
                .unwrap()
                .inner
                .endpoint
                .id(),
        ];
        assert_ne!(keys[0], keys[1]);
        assert_eq!(*lock(&from), keys.map(Some).to_vec());
        assert!(!lock(&from).contains(&Some(f.endpoint.id())));
        assert_eq!(viewing.made(), 2);

        // No viewing endpoint to be had: not tried, and nothing connects.
        let none = |_: EndpointId| -> LeaseFuture<'_> {
            Box::pin(async { Err(anyhow::anyhow!("no viewing endpoint")) })
        };
        let other = to_blob_hash(media.add_bytes(vec![3; KB as usize]).await.unwrap().hash);
        let seen = store
            .download_observed(&other, in_turn(), BlobClass::Cache, KB, None, Some(&none))
            .await;
        assert!(seen.result.is_err());
        assert_eq!(seen.per_source, vec![(provider.id(), Outcome::NotTried)]);
        assert_eq!(lock(&from).len(), 2);
        viewing.close_all().await;
    }

    #[tokio::test]
    async fn a_download_moves_on_from_nodes_that_cant_send_it() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let data = vec![7; KB as usize];
        let (honest, hash) = f.provider(&data, None).await;
        let (busy, _) = f.provider(&data, Some(AbortReason::RateLimited)).await;
        let liar = f.serve(Fake::liar()).await;
        let nowhere = SecretKey::generate().public();

        let blob = to_blob_hash(hash);
        let in_turn = |nodes| plain_sources(Vec::new(), nodes);
        let providers = vec![busy.id(), liar.id(), nowhere, honest.id()];
        let seen = store
            .download_observed(&blob, in_turn(providers), BlobClass::Cache, KB, None, None)
            .await;
        assert_eq!(seen.result.unwrap(), KB);
        // Each endpoint asked is one attempt, by how it ended.
        assert_eq!(seen.failure, None);
        let a = seen.attempts.0;
        assert_eq!(a.iter().sum::<u64>(), 4, "{a:?}");
        assert_eq!(
            (
                a[Outcome::Busy as usize],
                a[Outcome::Unreachable as usize],
                a[Outcome::Completed as usize]
            ),
            (1, 1, 1)
        );
        // And each, in order, with its node.
        let nodes: Vec<EndpointId> = seen.per_source.iter().map(|(n, _)| *n).collect();
        assert_eq!(nodes, vec![busy.id(), liar.id(), nowhere, honest.id()]);
        assert_eq!(
            seen.per_source.last().map(|(_, o)| *o),
            Some(Outcome::Completed)
        );
        assert_eq!(f.db.blob_class(&blob).unwrap(), Some(BlobClass::Cache));

        // None of them could send it. One was only busy, so it's worth
        // trying again later.
        let (other_provider, other) = f.provider(&[8; KB as usize], None).await;
        let other_blob = to_blob_hash(other);
        let err = store
            .download(
                &other_blob,
                in_turn(vec![busy.id(), liar.id()]),
                BlobClass::Cache,
                KB,
            )
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("no provider could send it"),
            "{err:#}"
        );
        assert!(is_busy(&err), "{err:#}");
        let seen = store
            .download_observed(
                &other_blob,
                in_turn(vec![busy.id(), liar.id()]),
                BlobClass::Cache,
                KB,
                None,
                None,
            )
            .await;
        assert_eq!(seen.failure, Some(DownloadFailure::Busy));
        let seen = store
            .download_observed(
                &other_blob,
                in_turn(vec![liar.id(), nowhere]),
                BlobClass::Cache,
                KB,
                None,
                None,
            )
            .await;
        let err = seen.result.unwrap_err();
        assert!(!is_busy(&err), "{err:#}");
        assert_eq!(seen.failure, Some(DownloadFailure::NoneSent));
        assert_eq!(seen.attempts.0[Outcome::Unreachable as usize], 1);
        // No sources: nothing asked.
        let seen = store
            .download_observed(
                &other_blob,
                in_turn(Vec::new()),
                BlobClass::Cache,
                KB,
                None,
                None,
            )
            .await;
        assert_eq!(seen.failure, Some(DownloadFailure::NoSources));
        assert_eq!(seen.attempts, AttemptCounts::default());

        // Bigger than its post says: no other node can send a smaller one.
        let providers = in_turn(vec![other_provider.id(), honest.id()]);
        let mut tally = Tally::default();
        let err = store
            .fetch(
                other,
                &providers,
                KB / 2,
                &Deadline::at(Instant::now() + Duration::from_secs(30)),
                Route::default(),
                &mut tally,
            )
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("bigger than its post says"),
            "{err:#}"
        );
        assert_eq!(tally.failure, Some(DownloadFailure::Oversized));
        assert_eq!(tally.attempts.0[Outcome::Stopped as usize], 1);

        // Out of time: the next node isn't asked.
        let (late, unseen) = f.provider(&[9; KB as usize], None).await;
        let providers = in_turn(vec![late.id(), late.id()]);
        let mut tally = Tally::default();
        let err = store
            .fetch(
                unseen,
                &providers,
                KB,
                &Deadline::at(Instant::now()),
                Route::default(),
                &mut tally,
            )
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("timed out"), "{err:#}");
        assert_eq!(tally.failure, Some(DownloadFailure::TimedOut));
        assert_eq!(tally.attempts.0.iter().sum::<u64>(), 1);
    }

    /// `MB` bytes that are different in every block, so a part sent from
    /// the wrong place can't pass for the right one.
    fn noise(mb: u64) -> Vec<u8> {
        (0..mb << 20)
            .map(|i: u64| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect()
    }

    #[test]
    fn parts_are_cut_in_whole_blocks() {
        use iroh_blobs::protocol::ChunkRanges;
        const MB: u64 = 1 << 20;
        // Nothing here: three parts of about a third each, ending at the
        // size the post declares.
        let size = 10 * MB + 500;
        let gaps = missing(&Bitfield::empty(), size);
        assert_eq!((gaps.len(), &gaps[0]), (1, &(0..size)));
        let parts = plan_parts(&gaps, 3);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].start, 0);
        assert_eq!(parts[2].end, size);
        for pair in parts.iter().collect::<Vec<_>>().windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
            assert_eq!(pair[1].start % BLOCK, 0);
        }
        // Parts are at least 1 MiB: 2.5 MB makes only two.
        let parts_of = |len| plan_parts(std::slice::from_ref(&(0..len)), 3).len();
        assert_eq!(parts_of(5 * MB / 2), 2);
        assert_eq!(parts_of(MB), 1);

        // What is here is left out, and the gaps widen to whole blocks.
        let have = Bitfield::new(
            ChunkRanges::bytes(0..3 * MB + 4 * KB) | ChunkRanges::bytes(3 * MB + 20 * KB..8 * MB),
            size,
        );
        assert_eq!(
            missing(&have, size),
            [3 * MB..3 * MB + 32 * KB, 8 * MB..size]
        );
        // A small gap stays one part, before the parts of a large one.
        let parts = plan_parts(&missing(&have, size), 3);
        assert_eq!(parts[0], 3 * MB..3 * MB + 32 * KB);
        assert_eq!(parts.len(), 3);
        assert!(missing(&Bitfield::complete(size), size).is_empty());
    }

    #[test]
    fn before_rates_are_known_a_node_takes_half_of_the_largest_part() {
        const MB: u64 = 1 << 20;
        let slow = Arc::new(Part::new(0..10 * MB));
        let fast = Arc::new(Part::new(10 * MB..12 * MB));
        assert!(!slow.arrived(MB));
        assert_eq!(slow.rate(), None, "too soon to tell");
        let running = [slow.clone(), fast.clone()];
        // 9 MB left of one part: the back half goes.
        let taken = split_slowest(&running, Some(1e9)).unwrap();
        assert_eq!(taken.start % BLOCK, 0);
        assert_eq!(taken.end, 10 * MB);
        assert_eq!(slow.end(), taken.start);
        assert!(taken.start > MB + 4 * MB && taken.start <= MB + 9 * MB / 2);
        // The node stops once its bytes run past the new end.
        assert!(!slow.arrived(taken.start - MB));
        assert!(!slow.arrived(taken.start));
        assert!(slow.arrived(taken.start + BLOCK));
        // Under 2 MiB left anywhere isn't worth splitting.
        assert!(!fast.arrived(MB / 2));
        assert_eq!(split_slowest(&[fast], None), None);
        assert_eq!(split_slowest(&[], None), None);
    }

    /// A part whose node was asked `secs` ago and has sent `sent` bytes of
    /// it, at an even rate from the start.
    fn part_sending(range: Range<u64>, sent: u64, secs: u64) -> Arc<Part> {
        let ago = Instant::now() - Duration::from_secs(secs);
        let part = Part {
            asked: ago,
            ..Part::new(range)
        };
        if sent > 0 {
            part.first_bytes.set(ago).unwrap();
            assert!(!part.arrived(sent));
        }
        Arc::new(part)
    }

    #[test]
    fn a_node_takes_the_slowest_part_by_the_rates() {
        const MB: u64 = 1 << 20;
        // 1 MB in 8 s, 9 MB to go: 72 s more. 2 MB to go at 8 MB/s.
        let slow = part_sending(0..10 * MB, MB, 8);
        let fast = part_sending(10 * MB..20 * MB, 8 * MB, 1);
        let running = [fast.clone(), slow.clone()];
        // A taker at 10 MB/s takes all but about 1/77 of the slow rest.
        let taken = split_slowest(&running, Some(10.0 * MB as f64)).unwrap();
        assert_eq!(taken.end, 10 * MB);
        assert_eq!(slow.end(), taken.start);
        assert_eq!(taken.start % BLOCK, 0);
        assert!(
            taken.start > MB + 96 * 1024 && taken.start <= MB + 128 * 1024,
            "{taken:?}"
        );
        assert_eq!(fast.end(), 20 * MB, "untouched");

        // Equal fast nodes with little to go: not worth a new request.
        let fast = part_sending(0..10 * MB, 8 * MB, 1);
        assert_eq!(split_slowest(&[fast], Some(8.0 * MB as f64)), None);
    }

    #[test]
    fn a_stalled_nodes_part_is_all_taken() {
        const MB: u64 = 1 << 20;
        let stalled = part_sending(4 * MB..8 * MB, 0, SLOW_START.as_secs() + 1);
        assert_eq!(stalled.rate(), Some(0.0));
        let taken = split_slowest(std::slice::from_ref(&stalled), Some(1e6)).unwrap();
        assert_eq!(taken, 4 * MB..8 * MB);
        assert!(stalled.reached() >= stalled.end(), "nothing left to it");
        // Emptied, it isn't picked again over a part with something to go.
        let slow = part_sending(0..4 * MB, MB, 8);
        let taken = split_slowest(&[stalled.clone(), slow], Some(1e7)).unwrap();
        assert_eq!(taken.end, 4 * MB);
        // Asked a moment ago, it may just be starting.
        let starting = part_sending(4 * MB..8 * MB, 0, 0);
        assert_eq!(starting.rate(), None);
    }

    #[tokio::test]
    async fn a_large_blob_comes_in_parts_from_several_nodes_at_once() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(6);
        let size = data.len() as u64;
        let mut nodes = Vec::new();
        let mut providers = Vec::new();
        for _ in 0..4 {
            let (provider, hash) = f.provider(&data, None).await;
            nodes.push(provider.id());
            providers.push((provider, hash));
        }
        let blob = to_blob_hash(providers[0].1);
        let sources = plain_sources(nodes.clone(), Vec::new());
        assert_eq!(
            store
                .download(&blob, sources, BlobClass::Replica, size)
                .await
                .unwrap(),
            size
        );
        // Three at once, each sending a share; the fourth wasn't needed.
        let mut received = 0.0;
        for node in &nodes[..3] {
            let counts = f.record(*node);
            assert!(counts.completed.round() >= 1.0, "{counts:?}");
            // One slow to start may send less than `MIN_PART`, as the others
            // take the end of its part.
            assert!(counts.received_bytes > 0.0, "{counts:?}");
            received += counts.received_bytes;
        }
        assert!(received < (size + 3 * BLOCK) as f64, "{received} bytes");
        assert_eq!(f.record(nodes[3]).tries, 0.0);
        // Every byte is the one the hash names.
        let out = f.dir.path().join("out");
        store.export(&blob, &out).await.unwrap();
        assert!(std::fs::read(&out).unwrap() == data);

        // A blob under two parts comes from one node.
        let small = noise(1);
        let (first, hash) = f.provider(&small, None).await;
        let (second, _) = f.provider(&small, None).await;
        let sources = plain_sources(vec![first.id(), second.id()], Vec::new());
        store
            .download(
                &to_blob_hash(hash),
                sources,
                BlobClass::Cache,
                2 * MIN_PART - 1,
            )
            .await
            .unwrap();
        assert_eq!(f.record(first.id()).completed.round(), 1.0);
        assert_eq!(f.record(second.id()).tries, 0.0);
    }

    #[tokio::test]
    async fn an_upload_cap_holds_serving_to_its_rate() {
        // Kim's node serves her own 2 MiB file with an 8 Mbit/s cap.
        let kim = Fixture::new().await;
        let kims_store = kim.open_with_quotas(64).await;
        let path = kim.dir.path().join("video");
        let data = noise(2);
        std::fs::write(&path, &data).unwrap();
        let (blob, size) = kims_store.import(&path, BlobClass::Own).await.unwrap();
        let serving = ServingConfig {
            max_upload_mbps: 8,
            ..ServingConfig::default()
        };
        let (blobs, rules) = kims_store.protocol(&serving, &SwarmConfig::default());
        let router = Router::builder(kim.endpoint.clone())
            .accept(iroh_blobs::ALPN, blobs)
            .spawn();

        // Alice fetches it over loopback, which on its own takes milliseconds.
        let alice = Fixture::new().await;
        alice.lookup.add_endpoint_info(kim.endpoint.addr());
        let store = alice.open_with_quotas(64).await;
        let sources = plain_sources(vec![kim.endpoint.id()], Vec::new());
        let started = Instant::now();
        let got = store
            .download(&blob, sources, BlobClass::Cache, size)
            .await
            .unwrap();
        let took = started.elapsed();
        assert_eq!(got, size);

        // At 1 MB/s, all but the first 16 KiB block take at least 2.08 s.
        // An upper bound only says it wasn't stuck.
        let at_cap = Duration::from_secs_f64((size - 16 * KB) as f64 / 1_000_000.0);
        assert!(took >= at_cap.mul_f64(0.95), "{took:?} for {size} bytes");
        assert!(took < Duration::from_secs(15), "{took:?}");
        rules.abort();
        router.shutdown().await.unwrap();
    }

    /// ADR 0023: partners go first, and may not hold the file yet. Each
    /// that says so gives its place at once, so the nodes after them still
    /// fetch side by side.
    #[tokio::test]
    async fn a_node_without_the_blob_gives_its_place_to_the_next_at_once() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(6);
        let size = data.len() as u64;
        let (first, _) = f.provider(&data, Some(AbortReason::Permission)).await;
        let (second, _) = f.provider(&data, Some(AbortReason::Permission)).await;
        let (alice, hash) = f.provider(&data, None).await;
        let (bob, _) = f.provider(&data, None).await;
        let sources = plain_sources(
            vec![first.id(), second.id(), alice.id(), bob.id()],
            Vec::new(),
        );
        store
            .download(&to_blob_hash(hash), sources, BlobClass::Cache, size)
            .await
            .unwrap();
        for refused in [first.id(), second.id()] {
            assert_eq!(f.record(refused).not_hosting.round(), 1.0);
        }
        for node in [alice.id(), bob.id()] {
            let counts = f.record(node);
            assert!(counts.received_bytes >= MIN_PART as f64, "{counts:?}");
        }
    }

    #[tokio::test]
    async fn the_part_a_node_cant_send_goes_to_another() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(4);
        let size = data.len() as u64;
        let (busy, _) = f.provider(&data, Some(AbortReason::RateLimited)).await;
        let (refusing, _) = f.provider(&data, Some(AbortReason::Permission)).await;
        let (honest, hash) = f.provider(&data, None).await;
        let (spare, _) = f.provider(&data, None).await;
        let blob = to_blob_hash(hash);
        let nowhere = SecretKey::generate().public();
        let sources = plain_sources(
            vec![busy.id(), nowhere, refusing.id(), honest.id()],
            vec![spare.id()],
        );
        store
            .download(&blob, sources, BlobClass::Cache, size)
            .await
            .unwrap();
        // The honest node sent the parts of the three that couldn't, each
        // as soon as it was free.
        // Records fade with time, so all of it reads as a little less by the
        // time it's checked (4,194,303.2 of 4,194,304 bytes on a slow CI run).
        let counts = f.record(honest.id());
        assert!(counts.received_bytes >= 0.999 * size as f64, "{counts:?}");
        assert_eq!(counts.completed.round(), 3.0, "{counts:?}");
        assert_eq!(f.record(busy.id()).busy.round(), 1.0);
        assert_eq!(f.record(refusing.id()).not_hosting.round(), 1.0);
        assert_eq!(f.record(nowhere).unreached.round(), 1.0);
        // Each was asked once, and the node to spare not at all.
        assert_eq!(f.record(spare.id()).tries, 0.0);
        assert_eq!(f.record(busy.id()).tries.round(), 1.0);

        // When none of them can, the nodes asked in turn are, after them,
        // each for all that's missing; the busy node isn't asked again.
        let other = noise(3);
        let (spare, hash) = f.provider(&other, None).await;
        let (busy, _) = f.provider(&other, Some(AbortReason::RateLimited)).await;
        let liar = f.serve(Fake::liar()).await;
        let sources = plain_sources(vec![busy.id(), liar.id()], vec![spare.id()]);
        let blob = to_blob_hash(hash);
        store
            .download(&blob, sources, BlobClass::Cache, other.len() as u64)
            .await
            .unwrap();
        let counts = f.record(spare.id());
        assert!(counts.received_bytes >= 0.999 * other.len() as f64);
        assert_eq!(counts.tries.round(), 1.0, "{counts:?}");
        assert_eq!(f.record(busy.id()).tries.round(), 1.0);
    }

    /// ADR 0047 §4.4 for a community's file: bytes that don't match cost
    /// the sender its partner standing in the community and its claims
    /// there; a node out of reach loses nothing.
    #[cfg(feature = "community-fixtures")]
    #[tokio::test]
    async fn bad_data_of_a_community_file_marks_its_sender_in_the_community() {
        use osp_proto::{
            CommunityBody, CommunityRecord, Payload, SignedObject,
            community::{CommunityId, CommunityMedia, FixtureFounding, FixtureNote},
        };
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(1);
        let size = data.len() as u64;
        let (honest, hash) = f.provider(&data, None).await;
        let blob = to_blob_hash(hash);
        let alice = SecretKey::generate();
        let sign = |community, body| {
            let record = CommunityRecord {
                actor: alice.public(),
                published: osp_proto::rfc3339_from_ms(now_ms() as u64),
                community,
                body,
            };
            SignedObject::sign(&alice, &Payload::Community(record)).unwrap()
        };
        let founded = sign(
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: vec![alice.public()],
                rules: String::new(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        );
        let c = CommunityId::of_founding(founded.id());
        let uses = sign(
            Some(c),
            CommunityBody::FixtureNote(FixtureNote {
                content: "a file".into(),
                media: vec![CommunityMedia { blob, size }],
            }),
        );
        for obj in [&founded, &uses] {
            f.db.receive_community(obj, None, now_ms(), |o| o.verify())
                .unwrap();
        }
        let liar = f.serve(Fake::liar()).await;
        let nowhere = SecretKey::generate().public();
        let now = now_ms();
        for peer in [liar.id(), nowhere, honest.id()] {
            f.db.credit_partner(&c, &peer, &peer, Way::ServedMe, 1_000, now)
                .unwrap();
        }
        let sources = plain_sources(Vec::new(), vec![liar.id(), nowhere, honest.id()]);
        store
            .download(&blob, sources, BlobHold::community(&c), size)
            .await
            .unwrap();
        let now = now_ms();
        let partners: Vec<EndpointId> =
            f.db.partners(&c, now)
                .unwrap()
                .into_iter()
                .map(|(node, _)| node)
                .collect();
        assert!(!partners.contains(&liar.id()), "{partners:?}");
        assert!(partners.contains(&nowhere));
        assert!(f.db.claims_doubted(&c, &liar.id(), now).unwrap());
        assert!(!f.db.claims_doubted(&c, &nowhere, now).unwrap());
    }

    #[tokio::test]
    async fn what_arrived_is_kept_while_a_fetch_waits_to_be_tried_again() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let deadline = &Deadline::at(Instant::now() + Duration::from_secs(30));
        // A fetch that got the first half of a file and failed, then waits
        // while the collector runs, before it's tried again.
        let got_half_then_waited = |keep: bool| {
            let (f, store) = (&f, &store);
            async move {
                let data = noise(if keep { 4 } else { 3 });
                let size = data.len() as u64;
                let (first, hash) = f.provider(&data, None).await;
                let blob = to_blob_hash(hash);
                let kept = match keep {
                    true => Some(store.keep_partial(&blob).await.unwrap()),
                    false => None,
                };
                let half = Arc::new(Part::new(0..size / 2));
                let (_, attempt) = store
                    .fetch_part(
                        hash,
                        Source::from(first.id()),
                        half,
                        deadline,
                        Route::default(),
                    )
                    .await;
                assert_eq!(attempt.outcome, Outcome::Completed);
                tokio::time::sleep(GC_SOON * 10).await;
                let (second, _) = f.provider(&data, None).await;
                let sources = plain_sources(vec![second.id()], Vec::new());
                store
                    .download(&blob, sources, BlobClass::Cache, size)
                    .await
                    .unwrap();
                drop(kept);
                f.record(second.id()).received_bytes / size as f64
            }
        };
        // Not kept, the collector deleted the half, and it came again.
        let again = got_half_then_waited(false).await;
        assert!(again > 0.9, "{again}");
        // Kept, only the half still missing came.
        let again = got_half_then_waited(true).await;
        assert!(again < 0.6, "{again}");
    }

    /// A download in progress holds its promised space: the collector runs
    /// and another download makes room in the cache while it goes on, and
    /// neither touches what has arrived of it. (The blob store keeps a blob
    /// that's being written out of the collector's sweep by itself, so this
    /// passes without the download's temp tag too; that tag covers the
    /// moments between writes, as before `keep` gives the blob its class.)
    /// A slow download that keeps moving goes on past the idle time, as
    /// each new byte puts the idle end off (a carrier or Tor path); the cap
    /// still ends it, however it's going.
    #[tokio::test]
    async fn a_download_still_moving_outlasts_the_idle_time_until_the_cap() {
        let f = Fixture::new().await;
        let store = f.open().await;
        // 16 blocks of 16 KiB at 150 ms each: about 2.4 s, almost five
        // times the idle time.
        let size = 256 * KB;
        // A different blob each time: the first one is here after.
        let fetch = async |byte: u8, cap: Duration| {
            let data = vec![byte; size as usize];
            let (slow, hash) = f.slow_provider(&data, Duration::from_millis(150)).await;
            let sources = plain_sources(Vec::new(), vec![slow.id()]);
            let deadline = Deadline::new(Duration::from_millis(500), cap);
            store
                .fetch(
                    hash,
                    &sources,
                    size,
                    &deadline,
                    Route::default(),
                    &mut Tally::default(),
                )
                .await
        };
        let started = Instant::now();
        fetch(1, Duration::from_secs(30)).await.unwrap();
        assert!(started.elapsed() > Duration::from_millis(1500));

        let started = Instant::now();
        let err = fetch(2, Duration::from_secs(1)).await.unwrap_err();
        assert!(format!("{err:#}").contains("timed out"), "{err:#}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_download_deadline_moves_with_new_bytes_up_to_its_cap() {
        let idle = Duration::from_millis(200);
        let deadline = Deadline::new(idle, Duration::from_secs(60));
        let first = deadline.end();
        std::thread::sleep(Duration::from_millis(20));
        deadline.moved();
        assert!(deadline.end() > first);
        assert!(!deadline.passed());
        std::thread::sleep(idle + Duration::from_millis(20));
        assert!(deadline.passed(), "nothing new for the idle time");

        let capped = Deadline::new(Duration::from_secs(60), Duration::from_millis(50));
        std::thread::sleep(Duration::from_millis(60));
        capped.moved();
        assert!(capped.passed(), "new bytes don't put off the cap");

        let fixed = Deadline::at(Instant::now());
        assert!(fixed.passed());
    }

    #[tokio::test]
    async fn a_download_in_progress_survives_the_collector_and_a_full_cache() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(4).await;
        let old = f.add(&store, 1, 1 << 20, BlobClass::Cache).await;
        // 128 blocks of 16 KiB at 30 ms each: about 4 s.
        let data = noise(2);
        let size = data.len() as u64;
        let (slow, hash) = f.slow_provider(&data, Duration::from_millis(30)).await;
        let blob = to_blob_hash(hash);
        let sources = plain_sources(vec![slow.id()], Vec::new());
        let downloading = store.download(&blob, sources, BlobClass::Cache, size);
        let meanwhile = async {
            tokio::time::sleep(Duration::from_millis(500)).await;
            // The 2 MB in flight count: 3 MB more is over the 4 MB quota.
            let err = store.reserve(BlobClass::Cache, 3 << 20).await.err();
            let err = format!("{:#}", err.expect("refused"));
            assert!(err.contains("downloads in progress"), "{err}");
            // 2 MB more fits only if the older cached file goes, not the
            // download's partial, which has no class yet.
            drop(store.reserve(BlobClass::Cache, 2 << 20).await.unwrap());
            assert_eq!(f.db.blob_class(&old).unwrap(), None);
            assert!(collected(&store, &old).await, "the collector ran");
            tokio::time::sleep(GC_SOON * 10).await;
            assert!(!store.has(&blob).await.unwrap(), "still downloading");
        };
        let (got, ()) = tokio::join!(downloading, meanwhile);
        assert_eq!(got.unwrap(), size);
        // Nothing that arrived was deleted and fetched again.
        let sent = f.record(slow.id()).received_bytes / size as f64;
        assert!(sent < 1.05, "{sent}");
        assert_eq!(f.db.blob_class(&blob).unwrap(), Some(BlobClass::Cache));
        assert_eq!(store.lock_reserved().values().sum::<u64>(), 0);
    }

    /// Stage D's n0 step (2026-11-22, 23): a node sent 83.7 MB of a video,
    /// then no more of it, and the download waited out its then 30 minutes on it
    /// without asking the next node. One node here stops sending mid-blob;
    /// the other trickles the blob's hashes and never a block of it, so
    /// progress items come with no new bytes. Each is left for the next
    /// node after `STALL_TIMEOUT`, which sends only what is missing.
    #[tokio::test]
    async fn a_node_that_stops_sending_new_bytes_is_left_for_the_next() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let quiet = async |data: Vec<u8>, stopping: Provider, hash: Hash| {
            let size = data.len() as u64;
            let (next, _) = f.provider(&data, None).await;
            let sources = plain_sources(Vec::new(), vec![stopping.id(), next.id()]);
            let started = Instant::now();
            store
                .download(&to_blob_hash(hash), sources, BlobClass::Cache, size)
                .await
                .unwrap();
            let took = started.elapsed();
            assert!(took < STALL_TIMEOUT + Duration::from_secs(15), "{took:?}");
            assert_eq!(f.record(stopping.id()).failed.round(), 1.0);
            let next = f.record(next.id());
            assert_eq!(next.completed.round(), 1.0, "{next:?}");
            next.received_bytes / size as f64
        };
        // 64 blocks of 16 KiB, a quarter of it.
        let stops_data = noise(4);
        let (stops, stops_hash) = f.stopping_provider(&stops_data, 64).await;
        // Its eight hashes before the first block, one every 8 s, would put
        // the stall off past a minute if any item counted.
        let trickles_data = noise(4).into_iter().rev().collect::<Vec<_>>();
        let media = MemStore::new();
        let trickles_hash = media.add_bytes(trickles_data.clone()).await.unwrap().hash;
        let encoded = media
            .export_bao(trickles_hash, ChunkRanges::all())
            .bao_to_vec()
            .await
            .unwrap();
        let trickles = f.serve(Trickle(encoded, Duration::from_secs(8))).await;
        let (after_stop, after_trickle) = tokio::join!(
            quiet(stops_data, stops, stops_hash),
            quiet(trickles_data, trickles, trickles_hash),
        );
        // What the first node sent was kept.
        assert!(after_stop < 0.8, "{after_stop}");
        assert!(after_trickle > 0.9, "{after_trickle}");
    }

    /// With no node left to ask, which happens when every node that sent
    /// parts failed at the end, a fetch ends on what it holds.
    #[tokio::test]
    async fn a_fetch_with_no_node_left_ends_on_what_arrived() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let deadline = &Deadline::at(Instant::now() + Duration::from_secs(30));
        let nobody = Sources::default();

        // All of it is here.
        let whole = f.add(&store, 7, 3 * KB, BlobClass::Cache).await;
        store
            .fetch(
                to_hash(&whole),
                &nobody,
                3 * KB,
                deadline,
                Route::default(),
                &mut Tally::default(),
            )
            .await
            .unwrap();

        // Half of it.
        let data = noise(1);
        let size = data.len() as u64;
        let (node, hash) = f.provider(&data, None).await;
        let _kept = store.keep_partial(&to_blob_hash(hash)).await.unwrap();
        let half = Arc::new(Part::new(0..size / 2));
        let (_, attempt) = store
            .fetch_part(
                hash,
                Source::from(node.id()),
                half,
                deadline,
                Route::default(),
            )
            .await;
        assert_eq!(attempt.outcome, Outcome::Completed);
        let err = store
            .fetch(
                hash,
                &nobody,
                size,
                deadline,
                Route::default(),
                &mut Tally::default(),
            )
            .await
            .unwrap_err();
        assert!(err.downcast_ref::<Unsent>().is_some(), "{err:#}");
        assert!(!is_busy(&err), "{err:#}");
    }

    #[tokio::test]
    async fn a_part_refused_as_busy_waits_for_a_node_that_sent_its_own() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(6);
        let size = data.len() as u64;
        let (busy, hash) = f.provider(&data, Some(AbortReason::RateLimited)).await;
        // Slow enough that the busy node refuses while these two send.
        let (first, _) = f.slow_provider(&data, Duration::from_millis(2)).await;
        let (second, _) = f.slow_provider(&data, Duration::from_millis(2)).await;
        let (unasked, _) = f.provider(&data, None).await;
        let sources = plain_sources(
            vec![busy.id(), first.id(), second.id(), unasked.id()],
            Vec::new(),
        );
        store
            .download(&to_blob_hash(hash), sources, BlobClass::Cache, size)
            .await
            .unwrap();
        // The busy node's part went to one of the other two once it had
        // sent its own, not to a node not asked yet, which could be busy too.
        assert_eq!(f.record(busy.id()).busy.round(), 1.0);
        assert_eq!(f.record(unasked.id()).tries, 0.0);
        let completed = f.record(first.id()).completed + f.record(second.id()).completed;
        assert!(completed.round() >= 3.0, "{completed}");
    }

    #[tokio::test]
    async fn a_node_that_finishes_its_part_takes_over_most_of_a_slow_one() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(12);
        let size = data.len() as u64;
        // 16 KiB every 40 ms: its 4 MiB part would take 10 seconds, half of
        // it 5.
        let (slow, hash) = f.slow_provider(&data, Duration::from_millis(40)).await;
        let (fast, _) = f.provider(&data, None).await;
        let (also_fast, _) = f.provider(&data, None).await;
        let (unasked, _) = f.provider(&data, None).await;
        let blob = to_blob_hash(hash);
        let sources = plain_sources(
            vec![slow.id(), fast.id(), also_fast.id(), unasked.id()],
            Vec::new(),
        );
        let started = Instant::now();
        store
            .download(&blob, sources, BlobClass::Cache, size)
            .await
            .unwrap();
        let took = started.elapsed();
        // The slow node sent a small share of its part, and stopped once
        // its rate showed how slow it was.
        let counts = f.record(slow.id());
        assert!(counts.completed.round() >= 1.0, "{counts:?}");
        assert!(counts.received_bytes < (1 << 20) as f64, "{counts:?}");
        // Half its part would have taken it over 5 s more.
        assert!(took < Duration::from_secs(4), "{took:?}");
        // The rest went to nodes that had just sent their parts, not to one
        // not asked yet.
        let completed = f.record(fast.id()).completed + f.record(also_fast.id()).completed;
        assert!(completed.round() >= 3.0, "{completed}");
        assert_eq!(f.record(unasked.id()).tries, 0.0);
        let out = f.dir.path().join("out");
        store.export(&blob, &out).await.unwrap();
        assert!(std::fs::read(&out).unwrap() == data);
    }

    #[tokio::test]
    async fn a_node_that_goes_quiet_has_its_whole_part_taken() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(12);
        let size = data.len() as u64;
        // After its first block, the next would come a minute later.
        let (silent, hash) = f.slow_provider(&data, Duration::from_secs(60)).await;
        let (fast, _) = f.provider(&data, None).await;
        let (also_fast, _) = f.provider(&data, None).await;
        let blob = to_blob_hash(hash);
        let sources = plain_sources(vec![silent.id(), fast.id(), also_fast.id()], Vec::new());
        let started = Instant::now();
        store
            .download(&blob, sources, BlobClass::Cache, size)
            .await
            .unwrap();
        // Once its rate showed, all the rest of its part went to the
        // others, and it wasn't waited for until it stalled (30 s).
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "{took:?}");
        let counts = f.record(silent.id());
        // On a busy machine it may be asked again while the others are still
        // fetching, and send another block.
        assert!(counts.received_bytes < (1 << 20) as f64, "{counts:?}");
        assert!(counts.completed.round() >= 1.0, "{counts:?}");
        let out = f.dir.path().join("out");
        store.export(&blob, &out).await.unwrap();
        assert!(std::fs::read(&out).unwrap() == data);
    }

    #[tokio::test]
    async fn a_node_still_waiting_to_send_is_handed_on_not_failed() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(12);
        let size = data.len() as u64;
        let (waiting, hash) = f.waiting_provider(&data, Duration::from_secs(60)).await;
        let (fast, _) = f.provider(&data, None).await;
        let (also_fast, _) = f.provider(&data, None).await;
        let blob = to_blob_hash(hash);
        let sources = plain_sources(vec![waiting.id(), fast.id(), also_fast.id()], Vec::new());
        let started = Instant::now();
        store
            .download(&blob, sources, BlobClass::Cache, size)
            .await
            .unwrap();
        // After `SLOW_START` with nothing sent, the rest of its part went
        // to the others; its record says so, not that it failed.
        let took = started.elapsed();
        // Not before a busy node would have refused, so that refusal is
        // heard as one.
        assert!(took > BUSY_WAIT, "{took:?}");
        assert!(took < SLOW_START + Duration::from_secs(8), "{took:?}");
        let counts = f.record(waiting.id());
        assert_eq!(counts.handed_on.round(), 1.0, "{counts:?}");
        assert_eq!(counts.failed, 0.0, "{counts:?}");
        assert_eq!(counts.received_bytes, 0.0, "{counts:?}");
        let out = f.dir.path().join("out");
        store.export(&blob, &out).await.unwrap();
        assert!(std::fs::read(&out).unwrap() == data);
    }

    #[tokio::test]
    async fn parts_stop_at_the_size_the_post_declares() {
        let f = Fixture::new().await;
        let store = f.open_with_quotas(64).await;
        let data = noise(3);
        let size = data.len() as u64;
        let (a, hash) = f.provider(&data, None).await;
        let (b, _) = f.provider(&data, None).await;
        let blob = to_blob_hash(hash);
        let both = || plain_sources(vec![a.id(), b.id()], Vec::new());
        // Bigger than its post says: nothing past the declared size comes.
        let err = store
            .download(&blob, both(), BlobClass::Cache, size - 600 * KB)
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("bigger than its post says"),
            "{err:#}"
        );
        let received = f.record(a.id()).received_bytes + f.record(b.id()).received_bytes;
        assert!(received <= (size - 500 * KB) as f64, "{received} bytes");

        // Smaller than it says: what there is comes, and that's all of it.
        let (c, other) = f.provider(&data[..2 << 20], None).await;
        let (d, _) = f.provider(&data[..2 << 20], None).await;
        let sources = plain_sources(vec![c.id(), d.id()], Vec::new());
        let got = store
            .download(&to_blob_hash(other), sources, BlobClass::Cache, size)
            .await
            .unwrap();
        assert_eq!(got, 2 << 20);
    }

    /// Waits up to five seconds for the collector to delete `hash`.
    async fn collected(store: &ContentStore, hash: &BlobHash) -> bool {
        for _ in 0..50 {
            if !store.has(hash).await.unwrap() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        false
    }

    #[tokio::test]
    async fn a_full_cache_evicts_what_was_used_longest_ago_and_the_bytes_go() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let own = f.add(&store, 1, 600 * KB, BlobClass::Own).await;
        let stale = f.add(&store, 2, 400 * KB, BlobClass::Cache).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
        let recent = f.add(&store, 3, 400 * KB, BlobClass::Cache).await;

        // 800 KB cached; another 400 KB needs the oldest one gone.
        let room = store.reserve(BlobClass::Cache, 400 * KB).await.unwrap();
        drop(room);
        assert_eq!(f.db.blob_class(&stale).unwrap(), None);
        assert!(collected(&store, &stale).await, "the collector deletes it");
        assert!(store.has(&recent).await.unwrap());
        assert!(store.has(&own).await.unwrap(), "own media is never evicted");
        assert_eq!(f.db.blob_class(&own).unwrap(), Some(BlobClass::Own));
    }

    #[tokio::test]
    async fn prefetched_and_cached_media_share_the_cache_quota() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let prefetched = f.add(&store, 1, 400 * KB, BlobClass::Prefetch).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
        let cached = f.add(&store, 2, 400 * KB, BlobClass::Cache).await;

        // Room for another 400 KB: the cached blob goes first, though newer.
        let room = store.reserve(BlobClass::Prefetch, 400 * KB).await.unwrap();
        assert_eq!(f.db.blob_class(&cached).unwrap(), None);
        assert!(collected(&store, &cached).await);
        assert_eq!(
            f.db.blob_class(&prefetched).unwrap(),
            Some(BlobClass::Prefetch)
        );

        // Downloads in progress of either kind count against the quota.
        let err = store
            .reserve(BlobClass::Cache, 700 * KB)
            .await
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains("in progress"), "{err:#}");
        drop(room);
        store.reserve(BlobClass::Cache, 700 * KB).await.unwrap();
        assert_eq!(f.db.blob_class(&prefetched).unwrap(), None);

        // Over the quota at startup, as after lowering it: trimmed to fit.
        let older = f.add(&store, 3, 700 * KB, BlobClass::Prefetch).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
        let newer = f.add(&store, 4, 500 * KB, BlobClass::Prefetch).await;
        store.store.shutdown().await.unwrap();
        drop(store);
        f.open().await;
        assert_eq!(f.db.blob_class(&older).unwrap(), None);
        assert_eq!(f.db.blob_class(&newer).unwrap(), Some(BlobClass::Prefetch));
    }

    #[tokio::test]
    async fn what_doesnt_fit_is_refused_with_a_reason() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let err = store
            .reserve(BlobClass::Cache, 2 << 20)
            .await
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains("whole media cache"), "{err:#}");

        // Replicas are a promise to others, so they're never evicted.
        let hosted = f.add(&store, 1, 700 * KB, BlobClass::Replica).await;
        let err = store
            .reserve(BlobClass::Replica, 400 * KB)
            .await
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains("replica quota"), "{err:#}");
        assert!(store.check_replica_room(400 * KB).is_err());
        assert!(store.check_replica_room(300 * KB).is_ok());
        assert_eq!(f.db.blob_class(&hosted).unwrap(), Some(BlobClass::Replica));

        // Room promised to a download counts until it finishes.
        let room = store.reserve(BlobClass::Replica, 324 * KB).await.unwrap();
        assert!(store.check_replica_room(KB).is_err());
        drop(room);
        assert!(store.check_replica_room(KB).is_ok());
    }

    #[tokio::test]
    async fn promised_space_counts_toward_the_free_disk_floor() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let free = health::disk_free(&store.dir).expect("free space is known");
        // Wide, as other tests may write or delete files on the same disk
        // meanwhile. A promise writes nothing, so it costs nothing.
        let margin = 1 << 30;
        let Some(spare) = free.checked_sub(MIN_FREE_DISK + margin) else {
            eprintln!("skipped: less than {} free", mb(MIN_FREE_DISK + margin));
            return;
        };
        // A promise is only bookkeeping, so nearly all the free space can be
        // promised without writing anything.
        let upload = store.reserve_upload(spare).await.unwrap();
        let err = store.reserve_upload(2 * margin).await.err().unwrap();
        assert!(format!("{err:#}").contains("free disk space"), "{err:#}");
        drop(upload);
        store.reserve_upload(2 * margin).await.unwrap();
    }

    #[tokio::test]
    async fn tags_are_made_to_match_the_database_at_startup() {
        let f = Fixture::new().await;
        let store = f.open().await;
        let untagged = f.add(&store, 1, 100 * KB, BlobClass::Cache).await;
        let forgotten = f.add(&store, 2, 100 * KB, BlobClass::Cache).await;
        // As if a crash came between the database and the tags.
        store
            .store
            .tags()
            .delete(tag_name(to_hash(&untagged)))
            .await
            .unwrap();
        f.db.remove_blob(&forgotten).unwrap();
        store.store.shutdown().await.unwrap();
        drop(store);

        let store = f.open().await;
        assert!(collected(&store, &forgotten).await);
        // Several collections later, the blob the database lists is still there.
        tokio::time::sleep(GC_SOON * 5).await;
        assert!(store.has(&untagged).await.unwrap());
    }
}
