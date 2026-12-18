//! Wiring: the node's iroh endpoints, the protocols on them, and the
//! background tasks.

use std::{
    collections::{HashMap, HashSet},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant, UNIX_EPOCH},
};

use crate::store::ServedBlobs;
use anyhow::{Context, Result, bail, ensure};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, PublicKey, RelayMap, RelayMode, SecretKey,
    address_lookup::{DnsAddressLookup, MemoryLookup, PkarrPublisher, PkarrResolver},
    endpoint::{Builder, Connection, QuicTransportConfig, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_proto::{
    BlobHash, BlobRef, EarlierKeys, EndpointBinding, EndpointKind, ObjectId, Payload, Person,
    ProfileLink, SignedObject,
    rpc::{BackupInfo, ClientRequest, ClientResponse},
};
use tokio::{
    sync::{Notify, Semaphore, mpsc, watch},
    task::JoinHandle,
};
use tracing::{debug, info, warn};

/// Most streams a peer may have open on one connection at a time. A phone
/// loading a feed full of images uses the most; extra streams wait their turn.
pub(crate) const MAX_STREAMS_PER_CONN: u32 = 32;

/// Most relays and IP addresses accepted in one node address (see `check_addr`).
const MAX_ADDRS: usize = 16;

use crate::{
    backup,
    carrier::CarrierSide,
    client::ClientProtocol,
    config::{Config, NetworkConfig, RelayChoice},
    control::{self, Origin},
    db::{BlobClass, Db},
    directory::{self, DirectoryLists},
    endpoints::{DirectGate, OwnEndpoints, Pairings, PeerEndpoints},
    health,
    home::Home,
    hosting,
    keys::{self, NewKey, Signer},
    machine::MachineSide,
    media,
    meet::{self, Acquaintance, IntroductionCounts, MeetingTimes},
    network::{self, ConnTracker},
    relays::{self, Checked, RelayPolicy},
    replying,
    social::{self, Heard, NamedHosts, PerHour, SocialProtocol},
    store::{self, ContentStore, Sources},
    strangers::Limited,
    sync, threads,
    tor::TorSide,
    trust,
    uploads::{LiveUpload, UploadKey},
    viewing::{self, Viewing},
    vouches::{self, Gathered},
};

/// Limits that only the simulated network harness (`osp-sim`) changes,
/// through `Node::spawn_sim`. A real node always has the defaults: nothing
/// in `config.toml` or the CLI sets them.
/// A question `worker` as a dishonest endpoint sees it: who asked (the
/// asking node's viewing endpoint, a key new every few minutes that names
/// nobody), and for which community and day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerQuestion {
    pub asker: EndpointId,
    pub community: osp_proto::CommunityId,
    pub day: i64,
}

/// What a dishonest endpoint answers a question: the identity it names,
/// or None for the honest answer.
pub type WorkerAnswerFn = dyn Fn(&WorkerQuestion) -> Option<iroh::PublicKey> + Send + Sync;

/// Whether a dishonest node claims, in its `have` answers, a community's
/// file it doesn't hold.
pub type FalseClaimFn = dyn Fn(&osp_proto::CommunityId, &osp_proto::BlobHash) -> bool + Send + Sync;

/// `SimSettings::false_claims`.
#[derive(Clone)]
pub struct FalseClaims(pub Arc<FalseClaimFn>);

impl std::fmt::Debug for FalseClaims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FalseClaims(..)")
    }
}

/// `SimSettings::serve_only_to`: the places on the simulated network whose
/// nodes a node answers `ids`, `get` and `have` for, by any of their
/// endpoints, viewing endpoints among them. Shared with the harness, which
/// fills it once those nodes have started.
#[cfg(feature = "sim")]
pub type ServeOnlyTo = Arc<std::sync::RwLock<Vec<crate::simnet::SimLink>>>;

/// `SimSettings::worker_answer`.
#[derive(Clone)]
pub struct WorkerAnswer(pub Arc<WorkerAnswerFn>);

impl std::fmt::Debug for WorkerAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WorkerAnswer(..)")
    }
}

#[derive(Debug, Clone)]
pub struct SimSettings {
    /// New followers accepted per hour. The harness starts a creator with
    /// hundreds of followers at once, as if they had come over months.
    pub new_followers_per_hour: usize,
    /// New requests to be a trusted follower accepted per hour (ADR 0013).
    /// The harness has many followers ask at once.
    pub trust_requests_per_hour: usize,
    /// How long a prefetch refused as busy waits before it is tried again;
    /// later waits are longer. Tests shorten it.
    pub first_retry_wait: Duration,
    /// A node in the follower swarm waits a random while, up to this long,
    /// before fetching a large file. Tests shorten it.
    pub prefetch_spread: Duration,
    /// A node in the follower swarm that couldn't tell a node keeping track
    /// of copies that it holds one tells it again after about this long.
    /// Tests shorten it.
    pub tell_again_after: Duration,
    /// Longest a post is held back from the feed while its media is on its
    /// way. Tests shorten it.
    pub max_hold: Duration,
    /// Most nodes a file is fetched from at once, each sending a part of
    /// it. The harness sets 1 to compare with fetching from one at a time.
    pub download_sources: usize,
    /// Whether a swarm download tries partners first (ADR 0023). The
    /// harness turns it off to compare with the rules before.
    pub partners_first: bool,
    /// A follower that sent a request within this long is named as a host
    /// before those that didn't. Tests shorten it.
    pub heard_lately: Duration,
    /// New listings a directory accepts per hour. Tests lower it.
    pub new_listings_per_hour: usize,
    /// How often a directory reads each listed node. Tests shorten it.
    pub listed_read_every: Duration,
    /// How long a node waits, at most, before first asking to be listed. Tests
    /// shorten it.
    pub ask_listing_wait: Duration,
    /// How long a node waits, at most, before first reading its directories.
    /// Tests shorten it.
    pub first_read_wait: Duration,
    /// How often a node reads its directories. Tests shorten it.
    pub read_every: Duration,
    /// Soonest a search or the feed starts another read of directories.
    /// Tests shorten it.
    pub use_read_gap: Duration,
    /// How long none of the node's own relays may fail to let it in before
    /// it turns to its fallback relays. Tests shorten it.
    pub relay_fallback_after: Duration,
    /// How often a node on its fallback relays checks its own. Tests
    /// shorten it.
    pub relay_probe_every: Duration,
    /// Below this much free disk, a node holds nobody from directories. Tests
    /// raise it.
    pub found_needs_free: u64,
    /// Most people a node keeps from directories. Tests lower it.
    pub max_found_people: usize,
    /// Machines a directory greets back per hour. Tests lower it.
    pub greets_back_per_hour: u32,
    /// How long things take among machines (ADR 0015's step 3). The
    /// simulator and tests run them faster.
    pub meeting: MeetingTimes,
    /// How long a viewing endpoint takes new requests, and longest it lives
    /// (ADR 0024). Tests shorten them.
    pub viewing_reuse: Duration,
    pub viewing_life: Duration,
    /// How often a directory checks again a listed resharer's copy (ADR
    /// 0025). Tests shorten it.
    pub reshare_recheck_every: Duration,
    /// Most hosting reshares of one post a directory lists. Tests lower it.
    pub max_hosting_reshares: usize,
    /// Most of those from people listed for less than `new_name_for`.
    pub max_new_name_hosts: usize,
    /// How long someone is listed before a hosting reshare of theirs can be
    /// marked, and how long they count as a new name (ADR 0025). Tests
    /// shorten them.
    pub hosting_after_listed: Duration,
    pub new_name_for: Duration,
    /// The least time between two questions from one stranger's key about
    /// one file at the media endpoint (ADR 0024). Tests that poll set none.
    pub stranger_question_every: Duration,
    /// How often the emerging groups pass runs (ADR 0046 §3.3), and how
    /// long after the node starts the first does. Tests shorten it.
    pub groups_every: Duration,
    /// Copies of a community's file confirmed elsewhere that the node aims
    /// for, and longest a copy waits before it's checked again and let go
    /// (ADR 0047 §4.4, choice 2). The exploratory run (§4.6) varies them;
    /// tests shorten the wait.
    pub community_copies: usize,
    pub community_release_delay: Duration,
    /// Wanted files a community's plan may hold room for at once, while
    /// copies are let go for them: 8 as built, as many as copies may wait
    /// (ADR 0047 §4.4, amended 2026-12-09). Tests and the simulator may set
    /// fewer.
    pub community_room_files: usize,
    /// Below this much free disk, community copies go at once. Tests raise
    /// it.
    pub community_disk_floor: u64,
    /// How long a copy stays after the node told a peer it holds it, or
    /// after the node started. None by default (ADR 0047 §4.4, amended
    /// 2026-12-10): every `have` answer naming the copy starts it again, so
    /// a node asked often could seldom let anything go. Tests of the
    /// mechanism set 11 minutes, a minute past the 10 in which a peer takes
    /// "not held" for a lie (ADR 0051).
    pub community_claim_hold: Duration,
    /// Most whole copies of one community file the node sends an hour, to
    /// nodes other than its owner's followers and devices; past them it
    /// answers busy, so later fetchers copy from the first copies. 0, as
    /// built, for no such limit. A sim setting until the maintainer
    /// chooses (ADR 0047 §4.4, 2026-12-09).
    pub community_file_copies_an_hour: usize,
    /// Whether a holder's new posts' files have a first spread of their
    /// own (ADR 0047, amended 2026-12-13, item 5): with a per-file limit,
    /// up to 8 copies of one an hour in the node's first hour holding it.
    /// A variant the small worlds try; off, as built.
    pub community_holder_first_spread: bool,
    /// Whether the node counts copies of its communities' files: the timed
    /// `have` survey, the estimating checks, fetching the scarcest first and
    /// the checked, delayed releases (ADR 0047 §4.4 as first built). Off by
    /// default since ADR 0047's amendment of 2026-12-10: ordinary
    /// subscribers fetch new posts and let go of what was used least lately
    /// (`community_distribution`), and counting comes back for preservation
    /// (stage 9b). Tests of the counting, and the simulator's runs of it,
    /// turn it on.
    pub community_counting: bool,
    /// How long after it's published a community post's files count as new,
    /// fetched as their records arrive (ADR 0047, amended 2026-12-10).
    pub community_new_for: Duration,
    /// How long a part a stopped community fetch left may go without new
    /// bytes before it's the first to go for room (ADR 0047, amended
    /// 2026-12-11): a starting value the small worlds choose.
    pub community_part_stall: Duration,
    /// A file's own wait (ADR 0047, amended 2026-12-11): how many sources
    /// one fetch of a community file asks at most; how long the file waits
    /// after a fetch no source sent anything for and none was busy, doubled
    /// after each such fetch up to the cap. Starting values the small
    /// worlds choose.
    pub community_cycle_sources: usize,
    pub community_file_wait: Duration,
    pub community_file_wait_cap: Duration,
    /// Short waits (amended 2026-12-11, choice 4): while a new post's file
    /// is known to exist, a peer's "not held" makes it wait this long
    /// instead of the 2 hours, this many times at most for one file.
    /// Starting values the small worlds choose.
    pub community_short_wait: Duration,
    pub community_short_waits: u32,
    /// A newcomer's first fill (ADR 0047, amended 2026-12-10): how many
    /// peers are asked about a file before what they said counts. A file
    /// asked of fewer is unknown, not scarce. 4.6's spec sets it.
    pub community_fill_peers: usize,
    /// How much of the node's online time after subscribing its first fill
    /// may take, at most. 4.6's spec sets it.
    pub community_fill_for: Duration,
    /// Whether a subscriber's node sends hosting notifications and asks a
    /// busy author's node `who_hosts` (ADR 0047, part E). On, as built; off
    /// for 4.6's control.
    pub community_hosting_notes: bool,
    /// Whether holders announce new posts' files to some of their peers,
    /// a node that missed every announcement of one recovers a source by
    /// asking, and a new post's file is fetched only from sources known to
    /// hold it, never from peers asked at random (ADR 0047, amended
    /// 2026-12-13). On, as built; off, the node does as before the
    /// amendment: the comparison.
    pub community_announce: bool,
    /// Peer recovery (ADR 0047, amended 2026-12-13, second, part 4): a
    /// wanted new post's file with no known source but its authors' nodes
    /// is due recovery's question at once, the first time, rather than 30
    /// minutes after its record came. On since the maintainer kept it,
    /// 2026-12-15; off for the comparison's controls and for tests of what
    /// the fetch does without it.
    pub community_recover_early: bool,
    /// The author's help, a variant (ADR 0047, amended 2026-12-13, second,
    /// part 5): for new posts' files, an author's node checks announced
    /// copies in order of need and names one checked holder to a node
    /// about to ask it for the file, never the same name twice to one
    /// asker in a day; that node asks `who_hosts` first and tells it of its
    /// copy at once. It needs `community_hosting_notes`. Off, as built;
    /// the comparison's runs turn it on.
    pub community_author_assist: bool,
    /// Fetches community files from the node's own media endpoint, as
    /// before the route's correction (ADR 0047, 2026-12-14), rather than
    /// from viewing endpoints: automatic distribution's apart from the
    /// files the owner opened. Only the control of the correction's cost
    /// turns it on.
    pub community_fetch_from_media: bool,
    /// The longest random wait before a hosting notification goes, after
    /// the copy is kept, to blur its timing (ADR 0047, part E): an hour.
    /// Tests set none.
    pub community_hosting_delay: Duration,
    /// Which of ADR 0051's exploratory scarcity variants the node runs:
    /// A, as built, unless the exploratory runs set another. A sim setting
    /// until the maintainer chooses one.
    pub scarcity: crate::scarcity::Scarcity,
    /// A partial-file host for the exploratory run (ADR 0047 §4.6): the
    /// node serves only this share of each file's chunks, a fixed random
    /// set of its own, and refuses any request that asks for another. It
    /// holds and claims the files as any node does.
    pub serve_share: Option<f64>,
    /// A dishonest node for ADR 0051's fault world: its `have` answers
    /// also claim each file this says, held or not. Downloads and piece
    /// checks are answered honestly, from what it holds.
    pub false_claims: Option<FalseClaims>,
    /// Places for strangers' connections at once (`strangers.rs`): fewer
    /// than `MAX_CONNECTIONS` makes a node that often answers busy, for
    /// ADR 0051's fault world.
    pub stranger_places: usize,
    /// Keep a record of the node's community fetch, release and check
    /// decisions, with the estimates they used, for `osp-sim`
    /// (`Node::take_community_decisions`).
    pub record_community_decisions: bool,
    /// With `record_community_decisions`, also keep each wanted file
    /// ordinary distribution passed over in a round, and why
    /// (`CommunityDecision::Passed`): many a round, so only to trace a slow
    /// file.
    pub record_passed: bool,
    /// Keep the standing event log, for the measured run of ADR 0048 §5.6
    /// (`Node::take_standing_events`).
    pub record_standing_events: bool,
    /// Ask the endpoints of waiting work whose day it was. `osp-sim` turns
    /// it off to measure what the questions cost a round (ADR 0048 §5.6,
    /// part 5); off, no work is ever credited.
    pub ask_workers: bool,
    /// Bind the media endpoint in the owner's profile (ADR 0024). `osp-sim`
    /// turns it off for an endpoint no profile binds, as a host circuit's,
    /// whose work credits nobody (§5.6, part 6).
    pub bind_media_endpoint: bool,
    /// A dishonest shared endpoint (§5.6, parts 3 and 4): asked `worker`,
    /// it names whoever this says, signed with its own key as an honest
    /// answer is, and not the day's fixed worker. None, or the hook
    /// answering None: the honest answer.
    pub worker_answer: Option<WorkerAnswer>,
    /// A dishonest Writer signing sponsorships past the issuing limits
    /// (§5.6, part 12). Nodes don't enforce them on intake.
    pub ignore_sponsoring_limits: bool,
    /// A pushy peer: every `get` answer also carries the community's
    /// founding record when it wasn't asked for. The receiver logs it as
    /// unasked and drops it (ADR 0048 §5.6, the standing event log).
    pub send_unasked: bool,
    /// Identities whose `fixture_note`s the node takes in any community,
    /// though the founding record doesn't name them members (ADR 0048
    /// §5.6, part 7): the circle's newcomers and Sam, who post. It gives
    /// them no standing, as being named there does. Empty, as built.
    pub fixture_posters: Vec<iroh::PublicKey>,
    /// Answer `ids`, `get` and `have` with the owner's own records only,
    /// and nothing else of a community (§5.6, part 7: Sam, who serves only
    /// her own posts).
    pub serve_own_only: bool,
    /// Answer `ids`, `get` and `have` only from the nodes at these places
    /// on the simulated network, and any other as a node holding nothing
    /// (§5.6, part 7: the circle, who serve each other and never a
    /// member). A node asks from viewing endpoints, which nobody else can
    /// tie to it, so only the network knows whose they are. None, as
    /// built: anyone.
    #[cfg(feature = "sim")]
    pub serve_only_to: Option<ServeOnlyTo>,
    /// Run a community round every few minutes of real time. `osp-sim`
    /// turns it off to run every round itself, on the test clock.
    pub own_community_rounds: bool,
    /// Gather the owner's side once a day on its own, first at a random
    /// moment within 10 minutes of starting. Tests that see what asking does
    /// turn it off, as it may come within their first second.
    pub gather_side_daily: bool,
    /// The node sends and receives through this simulated network instead
    /// of IP sockets (`simnet`). Its config should have relays disabled.
    #[cfg(feature = "sim")]
    pub network: Option<crate::simnet::SimLink>,
    /// Social requests are delayed as if they went over Tor.
    #[cfg(feature = "sim")]
    pub tor_delay: Option<crate::simnet::TorDelay>,
    /// Give the node a machine name on the simulated network, which has no
    /// Tor. Off by default, as a run of hundreds of nodes needn't carry them.
    #[cfg(feature = "sim")]
    pub machine_names: bool,
}

impl Default for SimSettings {
    fn default() -> Self {
        Self {
            new_followers_per_hour: social::MAX_NEW_FOLLOWERS_PER_HOUR,
            trust_requests_per_hour: trust::MAX_NEW_REQUESTS_PER_HOUR,
            first_retry_wait: sync::FIRST_RETRY_WAIT,
            prefetch_spread: sync::PREFETCH_SPREAD,
            tell_again_after: sync::TELL_AGAIN_AFTER,
            max_hold: sync::MAX_HOLD,
            download_sources: store::MAX_SOURCES,
            partners_first: true,
            heard_lately: social::HEARD_LATELY,
            new_listings_per_hour: directory::MAX_NEW_LISTINGS_PER_HOUR,
            listed_read_every: directory::LISTED_READ_EVERY,
            ask_listing_wait: directory::ASK_LISTING_WAIT,
            first_read_wait: directory::FIRST_READ_WAIT,
            read_every: directory::READ_EVERY,
            use_read_gap: directory::USE_READ_GAP,
            relay_fallback_after: relays::FALLBACK_AFTER,
            relay_probe_every: relays::PROBE_EVERY,
            found_needs_free: health::LOW_DISK_BYTES,
            max_found_people: directory::MAX_FOUND_PEOPLE,
            greets_back_per_hour: directory::MAX_GREETS_BACK_PER_HOUR,
            meeting: MeetingTimes::default(),
            viewing_reuse: viewing::REUSE_FOR,
            viewing_life: viewing::MAX_LIFE,
            reshare_recheck_every: directory::RESHARE_RECHECK_EVERY,
            max_hosting_reshares: directory::MAX_HOSTING_RESHARES,
            max_new_name_hosts: directory::MAX_NEW_NAME_HOSTS,
            hosting_after_listed: directory::HOSTING_AFTER_LISTED,
            new_name_for: directory::NEW_NAME_FOR,
            groups_every: crate::groups::PASS_EVERY,
            community_copies: crate::community_copies::TARGET_COPIES,
            community_release_delay: crate::community_copies::RELEASE_DELAY,
            community_room_files: crate::community_copies::ROOM_FILES,
            community_disk_floor: health::LOW_DISK_BYTES,
            community_claim_hold: Duration::ZERO,
            community_file_copies_an_hour: 0,
            community_holder_first_spread: false,
            community_counting: false,
            community_new_for: crate::community_distribution::NEW_FOR,
            community_part_stall: crate::community_distribution::PART_STALL,
            community_cycle_sources: crate::community_file_wait::CYCLE_SOURCES,
            community_file_wait: crate::community_file_wait::FILE_WAIT,
            community_file_wait_cap: crate::community_file_wait::FILE_WAIT_CAP,
            community_short_wait: crate::community_file_wait::SHORT_WAIT,
            community_short_waits: crate::community_file_wait::SHORT_WAITS,
            community_fill_peers: crate::community_fill::FILL_PEERS,
            community_fill_for: crate::community_fill::FILL_FOR,
            community_hosting_notes: true,
            community_announce: true,
            community_recover_early: true,
            community_author_assist: false,
            community_fetch_from_media: false,
            community_hosting_delay: Duration::from_secs(60 * 60),
            scarcity: crate::scarcity::Scarcity::A,
            serve_share: None,
            false_claims: None,
            stranger_places: crate::strangers::MAX_CONNECTIONS,
            record_community_decisions: false,
            record_passed: false,
            record_standing_events: false,
            ask_workers: true,
            bind_media_endpoint: true,
            worker_answer: None,
            ignore_sponsoring_limits: false,
            send_unasked: false,
            fixture_posters: Vec::new(),
            serve_own_only: false,
            #[cfg(feature = "sim")]
            serve_only_to: None,
            own_community_rounds: true,
            gather_side_daily: true,
            stranger_question_every: crate::strangers::QUESTION_EVERY,
            #[cfg(feature = "sim")]
            network: None,
            #[cfg(feature = "sim")]
            tor_delay: None,
            #[cfg(feature = "sim")]
            machine_names: false,
        }
    }
}

/// Serves blobs on an endpoint that isn't the last to stop. `ServedBlobs`
/// shuts its store down when its router stops, and a store shuts down once.
#[derive(Debug, Clone)]
pub(crate) struct SharedBlobs(pub ServedBlobs);

impl ProtocolHandler for SharedBlobs {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        self.0.accept(conn).await
    }
}

/// A running home node.
pub struct Node {
    pub(crate) core: Arc<Core>,
    router: Router,
    /// The media and direct endpoints' and the machine name's, when they're on.
    endpoint_routers: Vec<Router>,
    tasks: Vec<JoinHandle<()>>,
    serving_socket: bool,
    /// Locked for as long as the node runs; the lock goes when the file closes.
    _lock: std::fs::File,
}

/// State shared by the protocol handlers and background tasks.
pub(crate) struct Core {
    pub home: Home,
    pub config: Config,
    /// What our objects are signed with (ADR 0010).
    pub signer: Signer,
    /// The node's public endpoint, whose ID the profile lists: on Tor when
    /// that's on. With other endpoints it carries only messages between nodes.
    pub endpoint: Endpoint,
    /// Addresses we learned out of band (tickets, subscriptions, WhoHosts),
    /// so peers can be dialled by ID without a lookup service.
    pub lookup: MemoryLookup,
    /// Which relays in other people's addresses we may use.
    pub relays: RelayPolicy,
    pub db: Arc<Db>,
    pub store: ContentStore,
    /// Our signed profile, served to anyone who asks. `SetProfile` replaces
    /// it (ADR 0032); read it with `profile()`.
    pub own_profile: RwLock<SignedObject>,
    /// Held while a new profile is made, so two edits can't interleave.
    pub profile_edit: tokio::sync::Mutex<()>,
    /// Open `osp/social/2` connections, reused across requests.
    pub conns: Arc<Mutex<HashMap<EndpointId, Connection>>>,
    /// Those being set up in the background.
    pub readying: social::Readying,
    /// Every live connection in either direction, for `status`.
    pub tracker: ConnTracker,
    /// Only one sync runs at a time.
    pub sync_lock: tokio::sync::Mutex<()>,
    /// Wakes the sync loop early (on a push notification or a new follow).
    pub sync_now: Notify,
    /// Number of prefetch jobs still downloading, so `Sync` can wait for them.
    pub prefetch_jobs: watch::Sender<usize>,
    /// Prefetches put off, for `sync::later_loop`.
    pub prefetch_later: mpsc::Sender<sync::Later>,
    /// Posts held back from the feed while their media is on its way.
    pub holds: Mutex<HashMap<ObjectId, sync::Hold>>,
    /// Pairing secrets handed out and not used yet. Kept in memory only.
    pub pairings: Pairings,
    /// Uploads from devices that streams are using now (`uploads.rs`).
    pub uploads: Mutex<HashMap<UploadKey, Arc<LiveUpload>>>,
    /// Media a device opened that is still on its way here, so devices
    /// reading it at the same time share one download.
    pub opening: Mutex<HashMap<BlobHash, watch::Receiver<store::Download>>>,
    /// When we last asked each followed identity's node to notify us.
    pub subscribed: Mutex<HashMap<PublicKey, Instant>>,
    /// Over Tor, followed identities' nodes that couldn't be reached: how many
    /// times in a row, and when to try again.
    pub sync_retries: Mutex<HashMap<PublicKey, (u32, Instant)>>,
    /// Followers given samples of the swarm (`WhoHosts`) this hour.
    pub swarm_samples: PerHour,
    /// Followers and resharers whose copies were checked (`Hosting`) this hour.
    pub hosting_checks: PerHour,
    /// New replies each node sent this hour (ADR 0028).
    pub reply_senders: PerHour,
    /// New resharers this hour, from everyone together, under this node's
    /// own ID (ADR 0029).
    pub new_resharers: PerHour,
    /// Found-early credits each node sent this hour (ADR 0029).
    pub credit_senders: PerHour,
    /// Questions about who vouched for the owner each node asked this hour
    /// (ADR 0029).
    pub vouch_questions: PerHour,
    /// Questions about whom the owner's world places each node asked this
    /// hour (ADR 0029).
    pub place_questions: PerHour,
    /// The owner's "How are we connected?" taps that asked someone's node
    /// this hour (ADR 0037), all counted under this node's own ID.
    pub connected_asks: PerHour,
    /// New likes taken this hour (ADR 0038): each node's, and everyone's
    /// together under this node's own ID.
    pub like_senders: PerHour,
    /// Throwaway keys made to ask someone's node who vouched for them.
    pub throwaways_made: std::sync::atomic::AtomicUsize,
    /// Shared posts this node fetched to open, this hour (ADR 0039 §4).
    pub opened_asks: PerHour,
    /// Wakes the telling of credits given and reshares made (ADR 0029).
    pub tell_vouches_now: Notify,
    /// How often each host was named in `WhoHosts` (ADR 0025).
    pub named_hosts: NamedHosts,
    /// When followers last sent us a request, and how.
    pub heard: Heard,
    /// Followers are told we moved by one task at a time.
    pub tell_moved_lock: tokio::sync::Mutex<()>,
    pub started: Instant,
    /// Whether ffmpeg ran at startup; without it, posts with media fail.
    pub media_tools: bool,
    /// Whether heif-convert ran at startup; without it, HEIC photos fail.
    pub heic_tool: bool,
    /// Places for posts with media in progress (`control::MAX_MEDIA_POSTS`).
    pub media_posts: Semaphore,
    /// Only one transcode runs at a time, so many posts at once can't start
    /// many ffmpegs. Posts waiting for it take their turn in order.
    pub transcode_lock: tokio::sync::Mutex<()>,
    /// The node's Tor and its endpoint there, when it's on (ADR 0014).
    pub tor: Option<TorSide>,
    /// The node's media and direct endpoints, when they're on (ADR 0014).
    pub endpoints: Option<OwnEndpoints>,
    /// The node's machine name, when it's on (ADR 0015).
    pub machine: Option<MachineSide>,
    /// The node's carrier, when it carries (ADR 0043).
    pub carrier: Option<CarrierSide>,
    /// The node's link to its hop, which viewers' circuits reach its media
    /// through (ADR 0043), when seed carriers are known.
    pub host_circuit: Option<crate::host_circuit::HostCircuit>,
    /// The seed carriers' descriptors, as their records last gave them.
    pub seed_descriptors: crate::hops::SeedDescriptors,
    /// The link kept to this node's own hop, between circuits.
    pub own_link: crate::hops::OwnLink,
    /// The day this node last gave a fresh machine the middle (ADR 0017).
    pub fresh_turns: crate::picks::FreshTurns,
    /// Asks for work offers, when this node has room (ADR 0043 part 4d-2).
    pub work_asks: crate::work_offers::WorkAsks,
    /// Files whose hosts are being asked for circuit offers now.
    pub offers_asked: crate::hops::OffersAsked,
    /// Wakes a directory's reading of listed nodes, for someone new.
    pub listed_now: Notify,
    /// The day a directory last picked its listed posts' hosts (ADR 0025).
    pub hosts_picked_day: std::sync::atomic::AtomicI64,
    /// Directories are read by one task at a time. It holds those whose last
    /// read failed, so that a directory that's gone is warned of once.
    pub reading_directories: tokio::sync::Mutex<HashSet<EndpointId>>,
    /// Wakes the reading of directories, when the machines met all fail.
    pub read_directories_now: Notify,
    /// When the last read of directories started, however it was started.
    pub directories_read_at: Mutex<Option<Instant>>,
    /// When a directory last answered a read, since the node started: an
    /// empty Universe after that has been looked at, not yet to be.
    pub directories_answered_at: Mutex<Option<Instant>>,
    /// Whether the project's hide list is applied: unless the owner turned
    /// it off (ADR 0042 §6).
    pub hide_list_on: std::sync::atomic::AtomicBool,
    /// Wakes the hide list's fetch, when it's turned on.
    pub fetch_hide_list_now: Notify,
    /// What strangers may have of the media endpoint, all together (ADR 0024).
    pub strangers: crate::strangers::Strangers,
    /// Endpoints that answered busy lately, not asked again until their
    /// wait ends (ADR 0047 §4.2, busy peers).
    pub busy: crate::busy::BusyPeers,
    /// When this node introduces itself to its reachable peers, and what
    /// they answered (ADR 0047 §4.2, amended for run E).
    pub introductions: crate::introductions::Introductions,
    /// The owner's answer on whether the hops this node picks may see its
    /// address (ADR 0043 §8): only with yes do its own fetches and its media
    /// go through hops. Unset, it wasn't asked yet.
    pub hops: tokio::sync::watch::Sender<Option<bool>>,
    /// Endpoints for fetching found posts' media unseen (ADR 0024).
    pub viewing: Viewing,
    /// Held while the owner's side is gathered (ADR 0029), one at a time.
    pub gathering: tokio::sync::Mutex<()>,
    /// Held while subscribed communities are pulled, so two rounds never
    /// move the same cursor (ADR 0045 §2.4).
    pub pulling_communities: tokio::sync::Mutex<()>,
    /// Held while a subscription changes state and its declaration is
    /// signed, so an unsubscription never misses the declaration it
    /// withdraws (ADR 0047 §4.1). Never held across the network.
    pub subscribing: std::sync::Mutex<()>,
    /// Files whose last hold went with a community record's delete, whose
    /// bytes the next pull round lets go (ADR 0047 §4.3). The database has
    /// forgotten them already, so they're refused meanwhile.
    pub letting_go: std::sync::Mutex<Vec<osp_proto::BlobHash>>,
    /// What stopped community fetches left of their files, kept for their
    /// next tries and counted in their communities' budgets (ADR 0047,
    /// amended 2026-12-11). In memory, as a follower's fetch keeps its
    /// part: after a restart the store collects them.
    pub(crate) community_parts: std::sync::Mutex<
        std::collections::HashMap<osp_proto::BlobHash, crate::community_distribution::Part>,
    >,
    /// The community budget and what the owner is told of it (ADR 0047
    /// §4.4).
    pub community_room: crate::community_copies::Room,
    /// Hosting notifications (ADR 0047, part E): an author's node's piece
    /// checks this hour and the names it gave each asker today.
    pub hosting: crate::community_hosting::HostingState,
    /// Holders' announcements (ADR 0047, amended 2026-12-13): the files
    /// taken this hour by sender, community and node, and the pulls
    /// brought forward.
    pub announce: crate::community_announce::AnnounceState,
    /// Each community's rounds with failed files waiting, for the
    /// starvation guard (ADR 0047, part F).
    pub failed_rounds: std::sync::Mutex<HashMap<osp_proto::CommunityId, u64>>,
    /// Each community's author whose new post's file took the last turn
    /// (ADR 0047, amended 2026-12-12): the next round's turns start after
    /// them. One key a community.
    pub author_turns: std::sync::Mutex<HashMap<osp_proto::CommunityId, iroh::PublicKey>>,
    /// The replies being sent now (ADR 0028), each by one try at a time.
    pub trying_replies: crate::replying::InFlight,
    pub sim: SimSettings,
    /// With `SimSettings::tor_delay`: when the Tor-like circuits to each
    /// node are, or will be, ready.
    #[cfg(feature = "sim")]
    pub tor_ready: Mutex<HashMap<EndpointId, Instant>>,
    /// Every meeting of a replier's side, for the simulator (ADR 0029).
    #[cfg(feature = "sim")]
    pub meetings: Mutex<Vec<crate::admission::Meeting>>,
    /// The endpoints that asked this node who vouched for its owner, for
    /// tests (ADR 0037).
    #[cfg(feature = "sim")]
    pub who_vouched_askers: Mutex<Vec<EndpointId>>,
    /// With `SimSettings::record_community_decisions`, the community
    /// decisions not yet taken by the simulator (ADR 0047 §4.6).
    pub community_decisions: Mutex<Vec<crate::community_copies::CommunityDecision>>,
    /// What the community rounds did, counted (P12 4.6's diagnostic).
    pub community_diag: crate::community_diag::Diag,
    /// The identities this node carries each community for, besides its
    /// owner's own: set only by `osp-sim`, for a shared node (ADR 0048
    /// §5.6). Empty: the owner alone.
    pub day_worker_candidates: Mutex<HashMap<osp_proto::CommunityId, Vec<iroh::PublicKey>>>,
    /// The Universe's tree and places, kept between snapshots (ADR 0034).
    pub atlas: crate::world::Atlas,
}

impl Node {
    /// Creates a node home for a new identity: keys, config and database.
    /// Returns the identity's recovery words, the only copy of its key
    /// (ADR 0010).
    pub fn init(home: &Path, config: &Config) -> Result<Vec<&'static str>> {
        let words = backup::new_identity_words();
        Self::init_with_words(home, config, &words.join(" "))?;
        Ok(words)
    }

    /// Creates a node home for the new identity that `words` stand for
    /// (`backup::new_identity_words`), once its owner has written them down.
    pub fn init_with_words(home: &Path, config: &Config, words: &str) -> Result<()> {
        let key = NewKey {
            published: osp_proto::now_rfc3339(),
            earlier_keys: EarlierKeys::Retired,
        };
        create_home(
            &Home::new(home),
            config,
            &backup::identity_from_words(words)?,
            key,
        )
    }

    /// Creates a node home for an existing identity, given its recovery
    /// words and optionally a backup file (ADR 0009). The node gets a new
    /// node key, so the network sees a new node speaking for the same
    /// identity; when it starts, it tells the followers in the backup.
    ///
    /// It also gets a new signing key (ADR 0010). `earlier_keys` says what
    /// happens to the old one: `Retired` if nobody else can have it, so
    /// what it signed stays valid; `Revoked` if someone might, so readers
    /// refuse it, and the posts in the backup are signed again when the
    /// node starts. Its certificate is dated after any in the backup.
    ///
    /// An empty `config.name` takes the name from the backed-up profile.
    /// If restoring the file fails, what was created is removed again.
    pub fn restore(
        home: &Path,
        config: &Config,
        words: &str,
        backup_file: Option<&Path>,
        earlier_keys: EarlierKeys,
    ) -> Result<Restored> {
        let identity = backup::identity_from_words(words)?;
        let home = Home::new(home);
        // Check the file before creating anything.
        let file = backup_file
            .map(|path| backup::BackupFile::open(path, &identity))
            .transpose()?;
        let mut config = config.clone();
        let backed_up = file.as_ref().and_then(|f| f.person());
        if config.name.is_empty() {
            config.name = backed_up
                .as_ref()
                .map_or_else(|| Config::default().name, |person| person.name.clone());
        }
        // What the profile said it goes on saying, as nobody took it back.
        if let Some(person) = backed_up {
            config.summary = config.summary.or(person.summary);
            config.directory.list_me |= person.discoverable;
            // A backup without media has no picture; the node leaves it
            // out when it starts.
            if config.links.is_empty() {
                config.links = person.attachment;
            }
            config.icon = config.icon.or(person.icon);
        }
        let key = NewKey {
            published: keys::certificate_date(
                file.as_ref().and_then(|f| f.newest_certificate_ms()),
            ),
            earlier_keys,
        };
        let existed = home.root().exists();
        create_home(&home, &config, &identity, key)?;
        let from_file = match file.map(|f| f.restore(&home, &identity)).transpose() {
            Ok(info) => info,
            Err(e) => {
                remove_new_home(&home, existed);
                return Err(e);
            }
        };
        Ok(Restored {
            identity: identity.public(),
            from_file,
        })
    }

    /// Takes the identity key off a home made before ADR 0010: makes a
    /// signing key and its certificate, then deletes `identity.key`.
    /// `confirm` gets the recovery words first, to show them and check they
    /// were written down; if it fails, nothing changes. The node must not be
    /// running, and can't start until this is done. When it next starts, it
    /// signs its profile with the new key.
    pub fn protect_keys(
        home: &Path,
        confirm: impl FnOnce(&[&'static str]) -> Result<()>,
    ) -> Result<()> {
        let home = Home::new(home);
        let _lock = lock_home(&home)?;
        ensure!(
            home.identity_key().exists(),
            "this node doesn't keep its identity key; there's nothing to protect"
        );
        confirm(&backup::recovery_words(home.root())?)?;
        keys::protect(&home)
    }

    /// Replaces the signing key, when someone may have copied it but the
    /// owner still has the node (ADR 0010). `words` is asked for the
    /// recovery words once the home is known to be stopped. The new key's
    /// certificate revokes the keys before it. The node can't start until
    /// this is done; when it next starts, it signs its outbox again with
    /// the new key, so none of the owner's posts are lost, and tells its
    /// followers.
    pub fn replace_keys(home: &Path, words: impl FnOnce() -> Result<String>) -> Result<()> {
        let home = Home::new(home);
        let _lock = lock_home(&home)?;
        ensure!(
            !home.identity_key().exists(),
            "this node still keeps its identity key; run `osp keys protect` first"
        );
        keys::replace(&home, &backup::identity_from_words(&words()?)?)
    }

    /// Forgets the node's machine name. It makes a new one when it next starts,
    /// and starts again among machines as a stranger (ADR 0015). The node must
    /// not be running.
    pub fn forget_machine_name(home: &Path) -> Result<()> {
        let home = Home::new(home);
        if !home.is_initialized() {
            bail!("no node in {}; run `osp init` first", home.root().display());
        }
        let _lock = lock_home(&home)?;
        // Its start and its carrier's key go with it, so nothing ties the
        // new name to the old.
        crate::machine::remove_if_there(&home.machine_key())?;
        crate::machine::remove_if_there(&home.machine_started())?;
        crate::machine::remove_if_there(&home.carrier_key())
    }

    /// Starts the node stored in `home`.
    pub async fn spawn(home: &Path) -> Result<Self> {
        Self::start(home, SimSettings::default()).await
    }

    /// Starts the node stored in `home` with limits changed for the
    /// simulated network harness.
    #[cfg(feature = "sim")]
    pub async fn spawn_sim(home: &Path, sim: SimSettings) -> Result<Self> {
        Self::start(home, sim).await
    }

    async fn start(home: &Path, sim: SimSettings) -> Result<Self> {
        let home = Home::new(home);
        if !home.is_initialized() {
            bail!("no node in {}; run `osp init` first", home.root().display());
        }
        let lock = lock_home(&home)?;
        let config = Config::load(&home.config())?;
        check_network_config(&config)?;
        let signer = Signer::load(&home)?;
        let node_key = keys::load(&home.node_key())?;
        let db = Arc::new(Db::open(&home.db())?);
        db.standing_log().set(sim.record_standing_events);
        db.set_fixture_posters(sim.fixture_posters.clone());
        // Posts held back from the feed waited for prefetches the last run
        // planned, which are forgotten now: show them.
        db.show_all_held()?;
        // Sides shown while the last run stopped, before their meeting
        // ended: the replier's node shows them again (ADR 0029).
        db.untake_unmet_sides()?;
        // Transcodes and uploads a stopped node left part way: the uploads
        // that can be resumed are kept in `home.uploads()` instead.
        let _ = std::fs::remove_dir_all(home.work());
        std::fs::create_dir_all(home.work())?;

        let lookup = MemoryLookup::new();
        let relays = RelayPolicy::from_config(&config.network)?;
        let tracker = ConnTracker::new(relays.clone());
        let tor = match config.tor.enabled {
            true => Some(TorSide::start(&home, &config.tor, node_key.clone(), &tracker).await?),
            false => None,
        };
        let machine = MachineSide::start(&home, &config, tor.as_ref(), &db, &sim).await?;
        ensure!(
            !config.directory.serve || machine.is_some(),
            "a directory needs a machine name: set enabled = true under [tor] and under [machine] in config.toml"
        );
        // Carrying never stops the node starting.
        let carrier = match &machine {
            Some(machine) => CarrierSide::start(&home, &config, machine, &relays, &db)
                .await
                .unwrap_or_else(|e| {
                    warn!("not carrying for other nodes: {e:#}");
                    None
                }),
            None => None,
        };
        // A review code outlives restarts; the others last minutes.
        let pairings: Pairings = Arc::new(std::sync::Mutex::new(
            crate::client::stored_review_pairing(&db)?
                .into_iter()
                .collect(),
        ));
        let endpoints = match config.endpoints.enabled {
            true => {
                let gate = DirectGate::new(db.clone(), config.endpoints.direct, pairings.clone());
                let own = OwnEndpoints::start(
                    &home, &config, &node_key, &lookup, &relays, &tracker, gate, &sim,
                )
                .await?;
                Some(own)
            }
            false => None,
        };
        // Hosting through a carrier never stops the node starting.
        let host_circuit = match crate::host_circuit::why_not(
            machine.is_some(),
            endpoints.as_ref().is_some_and(|e| e.media.is_some())
                && config.network.relay != RelayChoice::Disabled,
            config.carrier.known.len(),
        ) {
            Some(why) => {
                debug!("media isn't reached through a carrier: {why}");
                None
            }
            None => crate::host_circuit::HostCircuit::load(&home)
                .inspect_err(|e| warn!("media isn't reached through a carrier: {e:#}"))
                .ok(),
        };
        // With Tor on, the node's ID is on Tor only: it connects nowhere else.
        let endpoint = match &tor {
            Some(tor) => tor.endpoint.clone(),
            None => {
                bind_endpoint(&config, node_key, &lookup, &relays, tracker.clone(), &sim).await?
            }
        };
        if let Some(fallback) = relays.fallback() {
            // Off Tor, the node's own endpoint uses the relays; on Tor,
            // the direct endpoint is the one that always runs.
            let main = match &endpoints {
                Some(own) if tor.is_some() => &own.direct.endpoint,
                _ => &endpoint,
            };
            if tor.is_none() {
                fallback.follow(&endpoint);
            }
            if let Some(own) = &endpoints {
                fallback.follow(&own.direct.endpoint);
                if let Some(media) = &own.media {
                    fallback.follow(&media.endpoint);
                }
            }
            fallback.watch(
                main,
                own_relay_map(&config.network)?,
                sim.relay_fallback_after,
                sim.relay_probe_every,
            );
        }
        for follow in db.follows()? {
            remember(&lookup, &follow.addr);
        }
        for addr in db.followers()? {
            remember(&lookup, &addr);
        }
        for bound in db.endpoints()? {
            remember(&lookup, &bound.addr);
        }

        // Media is fetched from the media endpoint, which has no address to
        // show. Without relays there's none, and the node's address isn't
        // hidden anyway: its tickets name it.
        let fetch_from = match &endpoints {
            Some(own) => own.media.as_ref().unwrap_or(&own.direct).endpoint.clone(),
            None => endpoint.clone(),
        };
        let store = ContentStore::open(
            &home.blobs(),
            &fetch_from,
            db.clone(),
            &config.storage,
            store::GC_INTERVAL,
            sim.download_sources,
        )
        .await?;
        let store = match &endpoints {
            Some(own) => store.with_direct_endpoint(&own.direct.endpoint),
            None => store,
        };

        import_restored_media(&home, &store).await?;
        resign_own_objects(&signer, &db)?;
        // The media endpoint's binding goes in the profile (ADR 0024); a
        // direct endpoint's never does.
        let media_binding = endpoints
            .as_ref()
            .and_then(|own| own.media.as_ref())
            .map(|m| m.binding.clone())
            .filter(|_| sim.bind_media_endpoint);
        let mut fields = ProfileFields::from_config(&config);
        // A picture is our own blob; one edited into config.toml by hand
        // may not be here.
        if let Some(icon) = &fields.icon
            && !store.has(&icon.blob).await?
        {
            warn!("the profile picture in config.toml isn't stored here; leaving it out");
            fields.icon = None;
        }
        let profile = own_profile(&signer, &fields, endpoint.id(), media_binding, &db)?;
        let media_tools = media::tools_available(&config.media).await;
        let heic_tool = media::heic_tool_available(&config.media).await;
        if matches!(signer, Signer::Identity(_)) {
            warn!("this node keeps your identity key; run `osp keys protect` (ADR 0010)");
        }
        info!(
            identity = %signer.identity().fmt_short(),
            node = %endpoint.id().fmt_short(),
            "node started"
        );

        let (prefetch_later, later) = mpsc::channel(sync::MAX_WAITING);
        let hide_on = config.lists.hide != Some(false);
        let hops = config.carrier.hops;
        let community_room = crate::community_copies::Room::new(&config.storage);
        let seed_descriptors = crate::hops::SeedDescriptors::load(
            home.seed_descriptors(),
            config.carrier.known.iter().map(|s| s.machine).collect(),
        );
        let viewing_traffic = store.traffic.clone();
        let core = Arc::new(Core {
            home,
            config,
            signer,
            endpoint: endpoint.clone(),
            lookup,
            relays,
            db,
            store,
            own_profile: RwLock::new(profile),
            profile_edit: tokio::sync::Mutex::new(()),
            conns: Arc::default(),
            readying: Arc::new(Mutex::new(HashSet::new())),
            tracker,
            sync_lock: tokio::sync::Mutex::new(()),
            sync_now: Notify::new(),
            prefetch_jobs: watch::Sender::new(0),
            prefetch_later,
            holds: Mutex::new(HashMap::new()),
            pairings,
            uploads: Mutex::new(HashMap::new()),
            opening: Mutex::new(HashMap::new()),
            subscribed: Mutex::new(HashMap::new()),
            sync_retries: Mutex::new(HashMap::new()),
            swarm_samples: PerHour::default(),
            hosting_checks: PerHour::default(),
            reply_senders: PerHour::default(),
            new_resharers: PerHour::default(),
            credit_senders: PerHour::default(),
            vouch_questions: PerHour::default(),
            place_questions: PerHour::default(),
            connected_asks: PerHour::default(),
            like_senders: PerHour::default(),
            throwaways_made: Default::default(),
            opened_asks: PerHour::default(),
            tell_vouches_now: Notify::new(),
            named_hosts: NamedHosts::default(),
            heard: Heard::default(),
            tell_moved_lock: tokio::sync::Mutex::new(()),
            started: Instant::now(),
            media_tools,
            heic_tool,
            media_posts: Semaphore::new(control::MAX_MEDIA_POSTS),
            transcode_lock: tokio::sync::Mutex::new(()),
            tor,
            endpoints,
            machine,
            carrier,
            host_circuit,
            seed_descriptors,
            own_link: Default::default(),
            fresh_turns: Default::default(),
            work_asks: Default::default(),
            offers_asked: Default::default(),
            listed_now: Notify::new(),
            hosts_picked_day: std::sync::atomic::AtomicI64::new(-1),
            reading_directories: tokio::sync::Mutex::new(HashSet::new()),
            read_directories_now: Notify::new(),
            directories_read_at: Mutex::new(None),
            directories_answered_at: Mutex::new(None),
            hide_list_on: std::sync::atomic::AtomicBool::new(hide_on),
            fetch_hide_list_now: Notify::new(),
            strangers: crate::strangers::Strangers::with_places(sim.stranger_places),
            busy: Default::default(),
            introductions: Default::default(),
            hops: tokio::sync::watch::Sender::new(hops),
            viewing: Viewing::new(sim.viewing_reuse, sim.viewing_life).counting(viewing_traffic),
            gathering: tokio::sync::Mutex::new(()),
            pulling_communities: tokio::sync::Mutex::new(()),
            subscribing: std::sync::Mutex::new(()),
            letting_go: std::sync::Mutex::new(Vec::new()),
            community_parts: std::sync::Mutex::new(std::collections::HashMap::new()),
            community_room,
            hosting: Default::default(),
            announce: Default::default(),
            failed_rounds: Default::default(),
            author_turns: Default::default(),
            trying_replies: Default::default(),
            sim,
            #[cfg(feature = "sim")]
            tor_ready: Mutex::new(HashMap::new()),
            #[cfg(feature = "sim")]
            meetings: Mutex::new(Vec::new()),
            #[cfg(feature = "sim")]
            who_vouched_askers: Mutex::new(Vec::new()),
            community_decisions: Mutex::new(Vec::new()),
            community_diag: Default::default(),
            day_worker_candidates: Default::default(),
            atlas: Default::default(),
        });

        core.community_room.set_floor(core.sim.community_disk_floor);
        if let Some(share) = core.sim.serve_share {
            core.store.serve_only(share);
        }
        if core.sim.community_file_copies_an_hour > 0 {
            core.store
                .limit_file_copies(core.sim.community_file_copies_an_hour);
        }
        if core.sim.community_holder_first_spread {
            core.store.holder_first_spread();
        }
        // Each community's room for records, before any record comes in
        // (ADR 0047 §4.5).
        core.refresh_rooms_now()?;
        core.start_uploads()?;
        let (blobs, serving_rules) = core
            .store
            .protocol(&core.config.serving, &core.config.swarm);
        let blobs_for_circuits = blobs.clone();
        let social = SocialProtocol::new(core.clone());
        let client = ClientProtocol::new(core.clone());
        // Messages between nodes go on neither of these, so if Tor is down
        // they wait; they never go direct (ADR 0014).
        let mut endpoint_routers = Vec::new();
        if let Some(own) = &core.endpoints {
            if let Some(media) = &own.media {
                endpoint_routers.push(
                    // Strangers share a limit there, whatever their keys
                    // (ADR 0024).
                    Router::builder(media.endpoint.clone())
                        .accept(
                            iroh_blobs::ALPN,
                            Limited::new(core.clone(), SharedBlobs(blobs.clone())),
                        )
                        .accept(
                            osp_proto::social::MEDIA_HOSTS_ALPN,
                            Limited::new(
                                core.clone(),
                                hosting::MediaHostsProtocol::new(core.clone()),
                            ),
                        )
                        .accept(
                            osp_proto::social::REPLIES_ALPN,
                            Limited::new(core.clone(), threads::RepliesProtocol::new(core.clone())),
                        )
                        .accept(
                            osp_proto::community::COMMUNITY_ALPN,
                            Limited::new(
                                core.clone(),
                                crate::community::CommunityProtocol::new(
                                    core.clone(),
                                    Some(media.endpoint.secret_key().clone()),
                                ),
                            ),
                        )
                        .spawn(),
                );
            }
            let gate = own.gate.clone();
            endpoint_routers.push(
                Router::builder(own.direct.endpoint.clone())
                    .incoming_filter(Arc::new(move |incoming| gate.check_first_packet(incoming)))
                    .accept(iroh_blobs::ALPN, blobs.clone())
                    .accept(osp_proto::CLIENT_ALPN, client.clone())
                    .spawn(),
            );
        }
        // Carrying takes its share of the fastest measured serving, when
        // that's the only figure for the upload.
        if let Some(carrier) = &core.carrier {
            let weak = Arc::downgrade(&core);
            let _ = carrier.measured.set(Arc::new(move || {
                weak.upgrade().and_then(|core| core.store.serving().1)
            }));
        }
        let mut directory_tasks = Vec::new();
        // A machine name answers its own protocol and nothing else (ADR 0015).
        if let Some(machine) = &core.machine {
            let lists = core.config.directory.serve.then(|| {
                let (greeted, greetings) = mpsc::channel(directory::GREETINGS_WAITING);
                directory_tasks.push(tokio::spawn(directory::listed_loop(core.clone())));
                directory_tasks.push(tokio::spawn(directory::greet_back_loop(
                    core.clone(),
                    greetings,
                )));
                DirectoryLists::new(core.db.clone(), greeted)
            });
            endpoint_routers.push(
                Router::builder(machine.endpoint.clone())
                    .accept(osp_proto::MACHINE_ALPN, machine.protocol(lists))
                    .spawn(),
            );
            directory_tasks.push(tokio::spawn(meet::meet_loop(core.clone())));
        }
        if !core.config.directory.known.is_empty() {
            if core.config.directory.list_me {
                directory_tasks.push(tokio::spawn(directory::ask_listing_loop(core.clone())));
            }
            if core.machine.is_some() {
                directory_tasks.push(tokio::spawn(directory::read_loop(core.clone())));
            }
        }
        let router = Router::builder(endpoint).accept(osp_proto::SOCIAL_ALPN, social);
        // With other endpoints, media and phones go through them.
        let router = match core.endpoints {
            Some(_) => router,
            None => router
                .accept(iroh_blobs::ALPN, blobs)
                .accept(osp_proto::CLIENT_ALPN, client),
        }
        .spawn();
        let sync_loop = tokio::spawn(sync::run_loop(core.clone()));
        let later = tokio::spawn(sync::later_loop(core.clone(), later));
        let tell_moved = tokio::spawn(control::tell_moved_loop(core.clone()));
        let replicas = {
            let core = core.clone();
            tokio::spawn(async move { core.refetch_replicas().await })
        };
        let sweep_uploads = tokio::spawn(core.clone().sweep_uploads_loop());
        let reshares = tokio::spawn(sync::reshares_loop(core.clone()));
        let communities = tokio::spawn({
            let core = core.clone();
            async move {
                if core.sim.own_community_rounds {
                    crate::community::pull_loop(core).await;
                }
            }
        });
        let resharers = tokio::spawn(hosting::resharers_loop(core.clone()));
        let replies = tokio::spawn(replying::send_loop(core.clone()));
        let vouches = tokio::spawn(vouches::vouches_loop(core.clone()));
        let side = tokio::spawn({
            let core = core.clone();
            async move {
                if core.sim.gather_side_daily {
                    vouches::gather_loop(core).await;
                }
            }
        });
        let opened = tokio::spawn(crate::opened::sweep_loop(core.clone()));
        let hide_list = tokio::spawn(crate::hide_list::fetch_loop(core.clone()));
        let tag_groups = tokio::spawn(crate::groups::pass_loop(core.clone()));
        let mut tasks = vec![
            serving_rules,
            sync_loop,
            later,
            tell_moved,
            replicas,
            sweep_uploads,
            reshares,
            resharers,
            replies,
            vouches,
            side,
            opened,
            hide_list,
            communities,
            tag_groups,
        ];
        tasks.extend(directory_tasks);
        if core.machine.is_some() {
            tasks.push(tokio::spawn(crate::work_offers::ask_loop(core.clone())));
        }
        if core.machine.is_some() && !core.config.carrier.known.is_empty() {
            tasks.push(tokio::spawn(crate::hops::keep_own_link(core.clone())));
        }
        if core.host_circuit.is_some() {
            tasks.push(tokio::spawn(crate::host_circuit::keep_linked(
                core.clone(),
                blobs_for_circuits,
            )));
        }
        if core.config.network.relay != RelayChoice::Disabled {
            tasks.push(tokio::spawn(network::log_nat_changes(
                core.endpoint_on_the_network().clone(),
            )));
        }

        Ok(Self {
            core,
            router,
            endpoint_routers,
            tasks,
            serving_socket: false,
            _lock: lock,
        })
    }

    /// Accepts commands from the local `osp` tool on the home's Unix socket.
    pub async fn serve_local_socket(&mut self) -> Result<()> {
        let task = control::serve_unix(self.core.clone(), self.core.home.socket()).await?;
        self.tasks.push(task);
        self.serving_socket = true;
        Ok(())
    }

    /// Runs a command as if it came from the local socket.
    pub async fn handle(&self, req: ClientRequest) -> ClientResponse {
        self.core.handle_client(req, Origin::Local).await
    }

    pub fn identity(&self) -> PublicKey {
        self.core.signer.identity()
    }

    pub fn node_id(&self) -> EndpointId {
        self.core.endpoint.id()
    }

    /// The address other nodes should use to reach this one.
    pub async fn addr(&self) -> EndpointAddr {
        self.core.shareable_addr().await
    }

    /// How many viewing endpoints this node has made since it started (ADR
    /// 0024).
    /// What its carrier has carried, while it carries (ADR 0043). For tests
    /// until the node's status shows it.
    pub async fn carrier_stats(&self) -> Option<osp_carrier::Stats> {
        self.core.carrier.as_ref()?.carrier()?.stats().await.ok()
    }

    /// How many circuits went on the link kept to this node's own hop since
    /// it started.
    pub fn own_link_used(&self) -> usize {
        self.core.own_link.used()
    }

    pub fn viewing_endpoints_made(&self) -> usize {
        self.core.viewing.made()
    }

    /// How many throwaway keys this node has made since it started, to ask
    /// someone's node who vouched for them (ADR 0037).
    pub fn throwaways_made(&self) -> usize {
        self.core
            .throwaways_made
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The endpoints that asked this node who vouched for its owner.
    #[cfg(feature = "sim")]
    pub fn who_vouched_askers(&self) -> Vec<EndpointId> {
        self.core
            .who_vouched_askers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// This node's own signed profile, as it gives it to others.
    pub fn profile(&self) -> SignedObject {
        self.core.profile()
    }

    /// How to reach the media endpoint, when it's on.
    pub async fn media_addr(&self) -> Option<EndpointAddr> {
        let media = self.core.endpoints.as_ref()?.media.as_ref()?;
        Some(self.core.shareable_addr_of(&media.endpoint).await)
    }

    /// How to reach the direct endpoint, when it's on.
    pub async fn direct_addr(&self) -> Option<EndpointAddr> {
        let own = self.core.endpoints.as_ref()?;
        Some(self.core.shareable_addr_of(&own.direct.endpoint).await)
    }

    /// Every endpoint's ID, the public one first. A node on the simulated
    /// network is on it by each of them.
    pub fn endpoint_ids(&self) -> Vec<EndpointId> {
        let mut ids = vec![self.core.endpoint.id()];
        if let Some(own) = &self.core.endpoints {
            ids.extend(own.media.as_ref().map(|media| media.endpoint.id()));
            ids.push(own.direct.endpoint.id());
        }
        ids.extend(self.machine_id());
        ids
    }

    /// Asks the directories this node knows to list its owner, as it does in
    /// the background. Says whether all of them answered. For tests and
    /// diagnostics.
    pub async fn ask_to_be_listed(&self) -> bool {
        self.core.ask_to_be_listed().await
    }

    /// The node's machine name, if it has one. For tests and diagnostics.
    pub fn machine_id(&self) -> Option<EndpointId> {
        self.core.machine.as_ref().map(|machine| machine.id())
    }

    /// The machines its machine name knows (ADR 0015). For tests and the
    /// simulator: this is the record that never leaves the node.
    pub fn acquaintances(&self) -> Vec<Acquaintance> {
        self.core
            .machine
            .as_ref()
            .map(|machine| machine.acquaintances.acquaintances())
            .unwrap_or_default()
    }

    /// The machines its table names as carriers, with a start held here:
    /// those that may have a fresh middle turn. For tests: a machine is met
    /// before its record names its carrier.
    pub fn carriers_in_table(&self) -> Vec<EndpointId> {
        let Some(machine) = self.core.machine.as_ref() else {
            return Vec::new();
        };
        machine
            .acquaintances
            .carriers(crate::hops::unix_now())
            .into_iter()
            .filter(|c| c.start.is_some())
            .map(|c| c.machine)
            .collect()
    }

    /// How its machine name's introductions went (ADR 0016). For tests and
    /// the simulator.
    pub fn introductions(&self) -> IntroductionCounts {
        self.core
            .machine
            .as_ref()
            .map(|machine| machine.acquaintances.introduction_counts())
            .unwrap_or_default()
    }

    /// Estimated Tor circuits its machine name has built, with Tor-like
    /// delays on the simulated network.
    #[cfg(feature = "sim")]
    pub fn machine_circuits(&self) -> Option<u64> {
        self.core.machine.as_ref()?.circuits()
    }

    /// Asks another node for its media and direct endpoints, offering this
    /// node's direct one if its rule allows that node. The node does this
    /// itself as it syncs. For tests and diagnostics.
    pub async fn ask_endpoints(&self, node: &EndpointAddr) -> Result<PeerEndpoints> {
        self.core.ask_endpoints(node).await
    }

    /// Connects from the direct endpoint. For tests and diagnostics.
    pub async fn connect_from_direct(&self, node: EndpointAddr, alpn: &[u8]) -> Result<Connection> {
        let own = self
            .core
            .endpoints
            .as_ref()
            .context("the direct endpoint is off")?;
        Ok(own.direct.endpoint.connect(node, alpn).await?)
    }

    pub fn blob_class(&self, hash: &BlobHash) -> Result<Option<BlobClass>> {
        self.core.db.blob_class(hash)
    }

    /// This node's partners for `author`'s swarm (ADR 0023), the most work
    /// first. For tests and `osp-sim`.
    pub fn partners_of(&self, author: &PublicKey) -> Result<Vec<EndpointId>> {
        let partners = self.core.db.partners(author, crate::db::now_ms())?;
        Ok(partners.into_iter().map(|(node, _)| node).collect())
    }

    /// The nodes this node remembers as hosts of `hash`. For tests.
    pub fn hosts_of(&self, hash: &BlobHash) -> Result<Vec<EndpointId>> {
        Ok(self
            .core
            .db
            .hosts(hash)?
            .into_iter()
            .map(|a| a.id)
            .collect())
    }

    /// Whether this node keeps a tombstone for `id`: its author deleted it
    /// (ADR 0019). For tests.
    pub fn knows_deleted(&self, id: &ObjectId) -> Result<bool> {
        self.core.db.is_tombstoned(id)
    }

    /// The authors whose found-early credits for this node's owner it holds,
    /// still valid (ADR 0029). For tests.
    pub fn found_early_credits(&self) -> Result<Vec<PublicKey>> {
        self.core
            .db
            .held_from(osp_proto::VouchKind::FoundEarly, crate::db::now_ms())
    }

    /// Those whose vouches for resharing this node holds for its owner,
    /// still valid (ADR 0029). For tests.
    pub fn held_reshare_vouches(&self) -> Result<Vec<PublicKey>> {
        self.core
            .db
            .held_from(osp_proto::VouchKind::Reshare, crate::db::now_ms())
    }

    /// A vouch by the owner for `of`, valid 30 days, signed but not sent
    /// (ADR 0029). For tests.
    pub fn sign_vouch_for(&self, of: PublicKey) -> Result<SignedObject> {
        let now = crate::db::now_ms();
        self.core
            .signer
            .sign(&osp_proto::Payload::Vouch(osp_proto::Vouch {
                actor: self.core.signer.identity(),
                subject: of,
                kind: osp_proto::VouchKind::Reshare,
                valid_until: osp_proto::rfc3339_from_ms(
                    (now + crate::vouches::VOUCH_VALID.as_millis() as i64) as u64,
                ),
                published: osp_proto::rfc3339_from_ms(now as u64),
            }))
    }

    /// Signs the owner's vouches due at `now_ms`, as the node does when the
    /// next is due, and sends those not taken yet. `now_ms` may be ahead of
    /// the clock, so a test needn't wait 10 minutes or 20 days. Returns how
    /// many were taken (ADR 0029). For tests.
    pub async fn vouch_now(&self, now_ms: i64) -> Result<usize> {
        self.core.issue_vouches(now_ms)?;
        self.core.tell_vouched(now_ms).await
    }

    /// Signs the owner's vouches due at `now_ms`, as `vouch_now` does, but
    /// sends none (ADR 0029). For tests.
    pub fn sign_vouches_at(&self, now_ms: i64) -> Result<()> {
        self.core.issue_vouches(now_ms).map(|_| ())
    }

    /// The owner's vouches: each person, kind, and when it runs out and is
    /// renewed, in Unix milliseconds (ADR 0029). For tests.
    pub fn given_vouches(&self) -> Result<Vec<(PublicKey, osp_proto::VouchKind, i64, i64)>> {
        Ok(self
            .core
            .db
            .given_vouches()?
            .into_iter()
            .map(|g| (g.subject, g.kind, g.valid_until_ms, g.renew_ms))
            .collect())
    }

    /// Gathers the owner's side now, as the node does once a day (ADR 0029).
    /// For tests.
    pub async fn gather_side_now(&self) -> Result<Gathered> {
        self.core.gather_side().await
    }

    /// The owner's side as last gathered: each voucher and how many steps
    /// back from the owner, nearest first (ADR 0029). For tests.
    pub fn side(&self) -> Result<Vec<(PublicKey, u8)>> {
        Ok(self
            .core
            .db
            .side()?
            .into_iter()
            .map(|v| (v.voucher, v.step))
            .collect())
    }

    /// Tells authors' nodes of reshares, and signs and sends the owner's
    /// vouches due, as the node does each day for those it couldn't tell at
    /// once (ADR 0029). For tests.
    pub fn tell_vouches_now(&self) {
        self.core.tell_vouches_now.notify_one();
    }

    /// The machines this node holds on probation as carriers, and those
    /// with standing with it (ADR 0017). For tests.
    pub fn carrier_picks(&self) -> Result<(Vec<EndpointId>, Vec<EndpointId>)> {
        let probation = self.core.db.probationers()?.into_iter().map(|p| p.machine);
        let standing = self.core.db.carriers_at_standing(crate::db::now_ms())?;
        Ok((probation.collect(), standing))
    }

    /// Notes jobs by `machine` on each of the last `days` days, as if it had
    /// carried for this node then. For tests: standing takes 3 days.
    pub fn credit_carrier_on_days(&self, machine: &EndpointId, days: i64) -> Result<()> {
        let now = crate::db::now_ms();
        for day in 0..days {
            self.core
                .db
                .credit_carrier(machine, now - day * crate::db::DAY_MS)?;
        }
        Ok(())
    }

    /// Asks for a work offer now if there's room, as the node does after a
    /// fetch through hops (ADR 0043 part 4d-2). For tests.
    pub async fn ask_for_work_now(&self) -> Result<()> {
        self.core.ask_for_work().await
    }

    /// The machines offered to this node for work that it holds. For tests.
    pub fn work_offers_held(&self) -> Result<Vec<EndpointId>> {
        let held = self.core.db.suggestions(crate::db::now_ms())?;
        Ok(held.into_iter().map(|(machine, _)| machine).collect())
    }

    /// Runs a round of meeting machines now, as the node does about every
    /// `MeetingTimes::round`. For tests.
    pub async fn meet_round_now(&self) -> Result<()> {
        self.core.meet_round().await
    }

    /// Every meeting of a replier's side this node made, oldest first (ADR
    /// 0029). For the simulator.
    #[cfg(feature = "sim")]
    pub fn meetings(&self) -> Vec<crate::admission::Meeting> {
        self.core
            .meetings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Whom this node's owner credited with finding `post` early (ADR 0029).
    /// For tests.
    pub fn credited_finders(&self, post: &ObjectId) -> Result<Vec<PublicKey>> {
        self.core.db.credits_for(post)
    }

    /// Asks the authors this node's owner reshared but doesn't follow whether
    /// they deleted those posts, as the node does once a day. For tests.
    pub async fn check_reshares_now(&self) -> Result<usize> {
        self.core.check_unfollowed_reshares().await
    }

    /// How many of this node's blobs the follower `node` is noted as holding
    /// a copy of (doc 13). For tests.
    pub fn swarm_copies(&self, node: &EndpointId) -> Result<usize> {
        self.core.db.swarm_copies(node)
    }

    /// Whether the node `resharer` is noted as hosting this node's post
    /// `post` (ADR 0025). For tests.
    pub fn notes_resharer(&self, post: &ObjectId, resharer: &EndpointId) -> Result<bool> {
        self.core.db.is_resharer_host(post, resharer)
    }

    /// Whether a hosting resharer's `Announce` and profile are signed by keys
    /// it hasn't revoked, as this node checks before noting one (ADR 0025).
    /// For tests.
    pub fn check_resharer_keys(&self, reshare: &osp_proto::social::HostingReshare) -> Result<()> {
        self.core.resharer_keys_current(reshare)
    }

    /// Lets go of a stored blob, whatever it's kept for, as if it were lost.
    /// For tests.
    pub async fn let_go_of_blob(&self, hash: &BlobHash) -> Result<()> {
        self.core.db.remove_blob(hash)?;
        self.core.store.let_go(&[*hash]).await;
        Ok(())
    }

    /// Opens a blob as one of the node's devices does: from here if it's
    /// stored, otherwise fetched, by the size its post declares.
    pub async fn open_blob(&self, hash: &BlobHash) -> Result<u64> {
        let declared = self
            .core
            .db
            .declared_size(hash)?
            .context("no post on this node includes it")?;
        self.core
            .ensure_blob(hash, BlobClass::Cache, declared)
            .await
    }

    /// Downloads a blob of at most `size` bytes from specific nodes into
    /// the cache, asking them one at a time. For tests and diagnostics.
    pub async fn download_blob_from(
        &self,
        hash: &BlobHash,
        size: u64,
        providers: &[EndpointAddr],
    ) -> Result<u64> {
        for addr in providers {
            remember(&self.core.lookup, addr);
        }
        let sources = providers.iter().map(|a| a.id.into()).collect();
        self.core
            .store
            .download(
                hash,
                Sources::one_at_a_time(sources),
                BlobClass::Cache,
                size,
            )
            .await
    }

    /// Downloads a blob as `download_blob_from` does, then keeps it only if a
    /// post here names it, as every download for a post does: one whose post
    /// was deleted while it came is let go (ADR 0019). For tests.
    pub async fn download_if_named(
        &self,
        hash: &BlobHash,
        size: u64,
        providers: &[EndpointAddr],
    ) -> Result<u64> {
        let size = self.download_blob_from(hash, size, providers).await?;
        self.core.still_named(hash, size).await
    }

    /// Promises `bytes` of disk space, as an upload in progress does, until
    /// the returned guard is dropped. For tests: it fills the disk as far
    /// as the node can tell, without writing anything.
    pub async fn reserve_disk_space(&self, bytes: u64) -> Result<store::Reservation<'_>> {
        self.core.store.reserve_upload(bytes).await
    }

    /// Disk space promised to uploads and downloads in progress. For tests:
    /// whether a transfer gave its room back.
    pub fn disk_promised(&self) -> u64 {
        self.core.store.promised()
    }

    /// Drops unfinished uploads from devices that nobody has touched for
    /// `keep`, as the node does after a day. For tests.
    pub fn expire_uploads(&self, keep: Duration) -> Result<()> {
        self.core.expire_uploads(keep)
    }

    /// `shutdown`, ending the standing event log's session with `Stopped`
    /// and handing back every event not yet taken, so a restart loses none
    /// (ADR 0048 §5.6). For `osp-sim`.
    #[cfg(feature = "sim")]
    pub async fn shutdown_taking_events(self) -> Result<Vec<crate::standing_events::Logged>> {
        let core = self.core.clone();
        self.shutdown().await?;
        let log = core.db.standing_log();
        log.push(|| crate::standing_events::StandingEvent::Stopped {
            at_ms: crate::db::now_ms(),
        });
        Ok(log.take())
    }

    /// Stops background work, closes connections and flushes the blob store.
    pub async fn shutdown(self) -> Result<()> {
        // Tor runs on while the connections over it close, but isn't started
        // again if it stops now: a stop signal may have reached it too.
        if let Some(tor) = &self.core.tor {
            tor.stopping();
        }
        for task in &self.tasks {
            task.abort();
        }
        self.core.viewing.close_all().await;
        self.core.own_link.close().await;
        if let Some(carrier) = &self.core.carrier {
            carrier.endpoint.close().await;
        }
        if let Some(circuit) = &self.core.host_circuit {
            circuit.close().await;
        }
        self.router
            .shutdown()
            .await
            .context("shutting down protocols")?;
        for router in self.endpoint_routers {
            router
                .shutdown()
                .await
                .context("shutting down the other endpoints' protocols")?;
        }
        if let Some(tor) = &self.core.tor {
            tor.stop();
        }
        if self.serving_socket {
            let _ = std::fs::remove_file(self.core.home.socket());
        }
        Ok(())
    }
}

impl Core {
    /// Our signed profile as it is now.
    pub fn profile(&self) -> SignedObject {
        self.own_profile
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Our address as we hand it out. With relays we share only the node ID
    /// and relay URL, so tickets don't reveal home IP addresses; without
    /// relays, direct addresses are all there is. Over Tor the ID is enough,
    /// and there is nothing else.
    pub async fn shareable_addr(&self) -> EndpointAddr {
        if self.tor.is_some() {
            return EndpointAddr::new(self.endpoint.id());
        }
        self.shareable_addr_of(&self.endpoint).await
    }

    /// The endpoint with the node's relay and IP sockets, for what `status`
    /// says of them: the direct one, if the node has one.
    pub fn endpoint_on_the_network(&self) -> &Endpoint {
        match &self.endpoints {
            Some(own) => &own.direct.endpoint,
            None => &self.endpoint,
        }
    }

    /// The same, for any of our endpoints.
    pub async fn shareable_addr_of(&self, endpoint: &Endpoint) -> EndpointAddr {
        let addr = self.full_addr_of(endpoint).await;
        if self.config.network.relay == RelayChoice::Disabled {
            return addr;
        }
        EndpointAddr::from_parts(addr.id, addr.addrs.into_iter().filter(|a| a.is_relay()))
    }

    /// Every address an endpoint has, relay and direct. Only for our own devices.
    pub async fn full_addr_of(&self, endpoint: &Endpoint) -> EndpointAddr {
        if self.config.network.relay != RelayChoice::Disabled {
            // Wait briefly for a home relay; without a network we hand out what we have.
            let _ = tokio::time::timeout(Duration::from_secs(10), endpoint.online()).await;
        }
        endpoint.addr()
    }
}

/// What `Node::restore` brought back.
#[derive(Debug, Clone)]
pub struct Restored {
    pub identity: PublicKey,
    /// What came from the backup file, if one was given.
    pub from_file: Option<BackupInfo>,
}

/// Undoes a restore that failed part way, so it can simply be run again.
/// Removes only what the restore created.
fn remove_new_home(home: &Home, existed: bool) {
    let db = home.db();
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    let shm = PathBuf::from(format!("{}-shm", db.display()));
    for file in [
        home.signing_key(),
        home.signing_cert(),
        home.backup_key(),
        home.node_key(),
        home.config(),
        db,
        wal,
        shm,
    ] {
        let _ = std::fs::remove_file(file);
    }
    let _ = std::fs::remove_dir_all(home.restored_media());
    if !existed {
        let _ = std::fs::remove_dir(home.root());
    }
}

/// Moves the media a restore left into the blob store, as media of our own
/// posts. Each file is deleted once it's in; one that fails stays for the
/// next start.
async fn import_restored_media(home: &Home, store: &ContentStore) -> Result<()> {
    let dir = home.restored_media();
    if !dir.exists() {
        return Ok(());
    }
    let mut imported = 0;
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        let expected: BlobHash = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.parse().ok())
            .with_context(|| format!("{} isn't restored media", path.display()))?;
        let (hash, _) = store.import(&path, BlobClass::Own).await?;
        ensure!(
            hash == expected,
            "restored media {} doesn't match its name",
            path.display()
        );
        std::fs::remove_file(&path)?;
        imported += 1;
    }
    std::fs::remove_dir(&dir)?;
    info!(files = imported, "imported the media of a restored backup");
    Ok(())
}

/// Writes a new home's keys, config and database. Refuses to touch a home
/// that already holds a node.
fn create_home(home: &Home, config: &Config, identity: &SecretKey, key: NewKey) -> Result<()> {
    if home.is_initialized() {
        bail!("{} already holds a node", home.root().display());
    }
    std::fs::create_dir_all(home.root())
        .with_context(|| format!("creating {}", home.root().display()))?;
    std::fs::set_permissions(home.root(), std::fs::Permissions::from_mode(0o700))?;
    keys::create_signing_key(home, identity, key)?;
    keys::create(&home.node_key())?;
    config.save(&home.config())?;
    Db::open(&home.db())?;
    Ok(())
}

/// How long `lock_home` keeps trying a lock that's held.
const LOCK_WAIT: Duration = Duration::from_secs(1);

/// Takes the home's lock, so two nodes never share one home (they would
/// otherwise wait on each other's databases without saying why).
///
/// A held lock is tried again for a moment first. A child process that is
/// starting (ffmpeg, say) has a copy of every file its parent has open,
/// the lock too, until it runs. So in a process that runs several nodes,
/// as the tests do, a lock just released can still look held.
fn lock_home(home: &Home) -> Result<std::fs::File> {
    let path = home.lock();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    let give_up = Instant::now() + LOCK_WAIT;
    while rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).is_err() {
        if Instant::now() >= give_up {
            bail!(
                "another node is already running in {} (as a service? see `systemctl --user status osp`)",
                home.root().display()
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(file)
}

/// Adds an address to the lookup table, unless it carries nothing but an ID.
pub(crate) fn remember(lookup: &MemoryLookup, addr: &EndpointAddr) {
    if !addr.is_empty() {
        lookup.add_endpoint_info(addr.clone());
    }
}

/// Refuses a node address that lists more than `MAX_ADDRS` relays and IP
/// addresses. A relay and a few IP addresses is normal; a long list would
/// let a peer make us store, and dial, addresses of its choosing.
pub(crate) fn check_addr(addr: &EndpointAddr) -> Result<()> {
    let n = addr.addrs.len();
    ensure!(
        n <= MAX_ADDRS,
        "node address lists {n} addresses; at most {MAX_ADDRS} are accepted"
    );
    Ok(())
}

/// Refuses settings that can't work together.
fn check_network_config(config: &Config) -> Result<()> {
    let net = &config.network;
    ensure!(
        !config.tor.enabled || config.endpoints.enabled,
        "tor needs endpoints: media and phones can't go over Tor, so set enabled = true under [endpoints] too"
    );
    ensure!(
        net.relay_token.is_none() || matches!(net.relay, RelayChoice::Custom(_)),
        "relay_token is only for your own relays: list them under relay in config.toml, or remove the token"
    );
    ensure!(
        net.relay_fallback == RelayChoice::Disabled || matches!(net.relay, RelayChoice::Custom(_)),
        "relay_fallback is for when your own relays fail: list them under relay in config.toml, or remove relay_fallback"
    );
    if net.relay_only {
        ensure!(
            net.relay != RelayChoice::Disabled,
            "relay_only needs relays: set relay to \"default\" or to your own relays in config.toml"
        );
        ensure!(
            net.bind.is_none(),
            "relay_only and bind can't be used together: a relay-only node has no IP sockets to bind"
        );
    }
    Ok(())
}

/// Whether the node is on the simulated network (`osp-sim`).
pub(crate) fn on_simulated_network(#[allow(unused_variables)] sim: &SimSettings) -> bool {
    #[cfg(feature = "sim")]
    return sim.network.is_some();
    #[cfg(not(feature = "sim"))]
    false
}

/// What every endpoint of the node shares: its limits on streams, and how it
/// finds other nodes and which relays it uses.
pub(crate) fn endpoint_builder(
    net: &NetworkConfig,
    lookup: &MemoryLookup,
    relays: &RelayPolicy,
) -> Result<Builder> {
    builder_publishing(net, lookup, relays, true)
}

/// The same, for an endpoint that finds others but isn't published under its
/// ID, as a viewing endpoint mustn't be (ADR 0024).
pub(crate) fn endpoint_builder_unpublished(
    net: &NetworkConfig,
    lookup: &MemoryLookup,
    relays: &RelayPolicy,
) -> Result<Builder> {
    builder_publishing(net, lookup, relays, false)
}

fn builder_publishing(
    net: &NetworkConfig,
    lookup: &MemoryLookup,
    relays: &RelayPolicy,
    publish: bool,
) -> Result<Builder> {
    let transport = osp_carrier::media_windows(QuicTransportConfig::builder())
        .max_concurrent_bidi_streams(MAX_STREAMS_PER_CONN.into())
        // None of our protocols use one-way streams. Nobody would read them,
        // so whatever a peer sent on them would sit in memory.
        .max_concurrent_uni_streams(0u32.into())
        .build();
    // The lookups are set up again here, as in the N0 preset, so that what
    // they find passes the relay policy first.
    let mut builder = Endpoint::builder(presets::N0)
        .transport_config(transport)
        .dns_resolver(relays.dns().clone())
        .clear_address_lookup()
        .address_lookup(Checked::new(lookup.clone(), relays.clone()));
    if net.address_lookup {
        if publish {
            builder = builder.address_lookup(PkarrPublisher::n0_dns());
        }
        builder = builder
            .address_lookup(Checked::new(PkarrResolver::n0_dns(), relays.clone()))
            .address_lookup(Checked::new(DnsAddressLookup::n0_dns(), relays.clone()));
    }
    builder = match &net.relay {
        RelayChoice::Default => builder,
        RelayChoice::Disabled => builder.relay_mode(RelayMode::Disabled),
        RelayChoice::Custom(_) => builder.relay_mode(RelayMode::Custom(own_relay_map(net)?)),
    };
    Ok(builder)
}

/// The node's own relays, each with the token if it has one.
pub(crate) fn own_relay_map(net: &NetworkConfig) -> Result<RelayMap> {
    let map = RelayMap::from_iter(relays::own_relays(&net.relay)?);
    Ok(match &net.relay_token {
        Some(token) => map.with_auth_token(token),
        None => map,
    })
}

async fn bind_endpoint(
    config: &Config,
    key: SecretKey,
    lookup: &MemoryLookup,
    relays: &RelayPolicy,
    tracker: ConnTracker,
    #[cfg_attr(not(feature = "sim"), allow(unused_variables))] sim: &SimSettings,
) -> Result<Endpoint> {
    let net = &config.network;
    let mut builder = endpoint_builder(net, lookup, relays)?.hooks(tracker);
    if net.relay_only {
        // No IP sockets at all, so there is nothing to connect directly
        // with, and no address to give away. Without a relay, nothing
        // connects: there is no direct path to fall back to.
        builder = builder.clear_ip_transports();
    } else if let Some(addr) = net.bind {
        builder = builder.clear_ip_transports().bind_addr(addr)?;
    }
    // On the simulated network, nodes hand out only their IDs: an
    // endpoint's address leaves out custom transports'. Its own lookup finds
    // them, so no address on it passes through the relay policy.
    #[cfg(feature = "sim")]
    if let Some(network) = &sim.network {
        builder = builder
            .clear_ip_transports()
            .add_custom_transport(network.transport(key.public()))
            .address_lookup(network.lookup());
    }
    builder
        .secret_key(key)
        .bind()
        .await
        .context("starting network endpoint")
}

/// Signs again, with the current signing key, every post and reshare in the
/// outbox that an earlier signing key signed, keeping their IDs. After a key
/// change that revoked the earlier keys, followers can then fetch these
/// copies in place of the ones they drop (ADR 0010). Objects the identity
/// key signed itself, before ADR 0010, are left alone: that key is never
/// revoked. Usually there's nothing to sign, so this is quick.
fn resign_own_objects(signer: &Signer, db: &Db) -> Result<()> {
    let Signer::Certified(key) = signer else {
        return Ok(());
    };
    let mut signed = 0;
    for (_, obj) in db.outbox_since(0, u32::MAX)? {
        match obj.certificate() {
            Some(cert) if cert != key.certificate() => {}
            _ => continue,
        }
        db.replace_signed(&obj.signed_again(key)?)?;
        signed += 1;
    }
    if signed > 0 {
        info!(objects = signed, "signed own posts again with the new key");
    }
    Ok(())
}

/// What the owner shows in their profile: from `config.toml` at start, and
/// from `SetProfile` (ADR 0032), which writes it back there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProfileFields {
    pub name: String,
    pub summary: Option<String>,
    pub links: Vec<ProfileLink>,
    pub icon: Option<BlobRef>,
    pub discoverable: bool,
}

impl ProfileFields {
    pub fn from_config(config: &Config) -> Self {
        let summary = config.summary.as_deref().map(str::trim);
        Self {
            name: config.name.clone(),
            summary: summary.filter(|s| !s.is_empty()).map(String::from),
            links: config.links.clone(),
            icon: config.icon.clone(),
            discoverable: config.directory.list_me,
        }
    }
}

/// Reuses the stored profile if nothing changed, so its ID stays stable.
/// If the stored one lists another node, this node has taken the identity
/// over (ADR 0009), and every follower is marked to be told. One signed
/// with an earlier key is signed again, so it carries the current key's
/// certificate, and followers are told of that too (ADR 0010).
pub(crate) fn own_profile(
    signer: &Signer,
    fields: &ProfileFields,
    node: EndpointId,
    media: Option<EndpointBinding>,
    db: &Db,
) -> Result<SignedObject> {
    debug_assert!(media.as_ref().is_none_or(|b| b.kind == EndpointKind::Media));
    let media_endpoints: Vec<EndpointBinding> = media
        .into_iter()
        .filter(|b| b.kind == EndpointKind::Media)
        .collect();
    let me = signer.identity();
    let previous = match db.profile(&me)?.map(|obj| (obj.verify(), obj)) {
        Some((Ok(Payload::Person(p)), obj)) => Some((p, obj)),
        _ => None,
    };
    if let Some((p, existing)) = &previous
        && p.name == fields.name
        && p.summary == fields.summary
        && p.attachment == fields.links
        && p.icon == fields.icon
        && p.discoverable == fields.discoverable
        && p.nodes == [node]
        && p.media_endpoints == media_endpoints
        && existing.certificate() == signer.certificate()
    {
        return Ok(existing.clone());
    }
    // Followers take the newer profile, so make it later than the one it
    // replaces even if this computer's clock is behind.
    let mut at = osp_proto::clock::now();
    if let Some(ms) = previous
        .as_ref()
        .and_then(|(p, _)| osp_proto::parse_rfc3339_ms(&p.published))
    {
        at = at.max(UNIX_EPOCH + Duration::from_millis(ms as u64 + 1));
    }
    let person = Person {
        actor: me,
        name: fields.name.clone(),
        summary: fields.summary.clone(),
        discoverable: fields.discoverable,
        nodes: vec![node],
        media_endpoints,
        icon: fields.icon.clone(),
        attachment: fields.links.clone(),
        published: humantime::format_rfc3339_millis(at).to_string(),
    };
    let payload = Payload::Person(person.clone());
    payload.check_limits()?;
    let obj = signer.sign(&payload)?;
    db.upsert_profile(&person, &obj)?;
    if let Some((p, existing)) = &previous {
        let moved = !p.nodes.contains(&node);
        let new_key = existing.certificate() != signer.certificate();
        if moved || new_key {
            let followers = db.mark_followers_to_tell_moved()?;
            if moved {
                info!(
                    followers,
                    "this node took over the identity; telling its followers"
                );
            } else {
                info!(
                    followers,
                    "this node has a new signing key; telling its followers"
                );
            }
        }
    }
    Ok(obj)
}
