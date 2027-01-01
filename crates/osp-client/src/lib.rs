//! What a paired phone runs: one iroh endpoint that talks only to its own
//! home node, over `osp/client/0` (ADR 0001, ADR 0008).
//!
//! The Android app calls this through flutter_rust_bridge. Tests and desktop
//! tools can use it directly. Everything the client keeps lives in one
//! directory: the pairing, the last feed it saw, what was read last in
//! communities, a post still on its way to the node, and its device key, unless the app keeps that in the phone's
//! secure storage (`open_with_key`).

mod media;
mod read_lately;
mod relays;

use std::{
    fs::OpenOptions,
    io::{SeekFrom, Write},
    net::SocketAddr,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::{
    Endpoint, EndpointAddr, PublicKey,
    address_lookup::{DnsAddressLookup, MemoryLookup, PkarrResolver},
    endpoint::{
        ConnectOptions, ConnectWithOptsError, ConnectingError, Connection, ConnectionError,
        RecvStream, SendStream, TransportErrorCode, VarInt, presets,
    },
};
use osp_proto::{
    BlobHash, CLIENT_ALPN, CODE_TURNED_DOWN, CommunityId, NOT_ALLOWED, NOT_PAIRED, ObjectId,
    PairingRelays, PairingTicket, connected,
    framing::{read_frame, write_frame},
    rpc::{
        ClientRequest, ClientResponse, DismissedGroup, EmergingGroup, FeedItem, GroupAnswer,
        IconChange, PersonInfo, ProfileInfo, ProfileItemKind, Upload, UploadId, UploadStatus,
    },
    types::ProfileLink,
    universe::{Event, Layer, Level, Snapshot},
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tracing::{debug, info};

pub use iroh::SecretKey;
pub use osp_proto;
pub use read_lately::{LastRead, ReadLately};

use crate::media::MediaServer;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long to wait for an ordinary reply.
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);
/// How long to wait where the node asks a community's other nodes first. It
/// gives itself a minute for that.
const ASKING_REPLY_TIMEOUT: Duration = Duration::from_secs(90);
/// How long to wait for a post with media: the node transcodes before replying.
const POST_REPLY_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How long to wait for a blob the node may first have to fetch, and for
/// `Fetch` and `Sync`, which can also wait on other nodes.
const BLOB_REPLY_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long to wait for "How are we connected?": the node may first wait
/// for its Tor, which can take minutes after a start to reach anyone
/// (`osp-node`'s `connected.rs`), and then dial over a new circuit.
const CONNECTED_REPLY_TIMEOUT: Duration = Duration::from_secs(180);
/// Waits between tries to reach the home node again during a post. The
/// last one repeats.
const POST_RETRY_WAITS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
/// A post whose bytes stop moving for this long is carried on over a new
/// connection.
const POST_STALL: Duration = Duration::from_secs(30);
/// After sending fails, how long to wait for the node's reply, which says
/// why if the node refused the post part way.
const REFUSAL_WAIT: Duration = Duration::from_secs(5);
/// How long discarding a post waits for the home node. Past that, the node
/// drops what it has of the post itself within a day.
const DISCARD_WAIT: Duration = Duration::from_secs(10);
/// Largest photo `set_profile` sends, as the node's own limit. The app
/// shrinks it to about 1,024 px first, a few hundred kilobytes.
const MAX_PROFILE_PHOTO: u64 = 16 << 20;
/// How many times `set_profile` tries before giving up on a broken
/// connection.
const PROFILE_TRIES: usize = 3;
/// Where the post still on its way to the home node is kept.
const PENDING_POST: &str = "pending-post.json";
/// Where the last Universe snapshot is kept.
const UNIVERSE: &str = "universe.json";

/// Why a post stopped when it gave up for lack of contact with the home
/// node: the post is kept, to carry on later. Find it with
/// `error.downcast_ref::<NoContact>()`.
#[derive(Debug, Clone, Copy)]
pub struct NoContact;

impl std::fmt::Display for NoContact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "no contact with your home node for a while; the post is kept, to carry on later",
        )
    }
}

/// Whether the home node answers (`Client::check_node`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeCheck {
    /// It does, whatever it said: an error it answers with is an answer.
    Answered,
    /// It does, but doesn't know this device any more, as after `osp unpair`.
    NotPaired,
    /// No connection to it, or none that brought an answer, and why.
    NoAnswer(String),
}

/// Why the home node wasn't heard, kept apart from every other error, as one
/// of this device's own or one the node answered with. Its words are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NotHeard {
    /// It turned this device away.
    NotPaired,
    NoAnswer(String),
}

impl std::fmt::Display for NotHeard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPaired => f.write_str(NOT_PAIRED),
            Self::NoAnswer(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for NotHeard {}

/// How the client reaches the network.
#[derive(Debug, Clone)]
pub struct ClientOptions {
    /// Use relays, so the node can be reached from anywhere: n0's public
    /// ones, or the node's own if its pairing code names them (ADR 0044).
    pub relays: bool,
    /// Look the node up by its ID (n0's DNS service) if its relay changes
    /// after pairing. The client never publishes its own address.
    pub address_lookup: bool,
    /// Bind to this address only (for example `127.0.0.1:0` in tests).
    pub bind: Option<SocketAddr>,
    /// A post gives up after this long without contact with the home node.
    /// Ten minutes covers the usual short breaks (a lift, Wi-Fi to mobile
    /// data, the home computer restarting); past that, something needs the
    /// owner's attention.
    pub post_give_up: Duration,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            relays: true,
            address_lookup: true,
            bind: None,
            post_give_up: Duration::from_secs(10 * 60),
        }
    }
}

impl ClientOptions {
    /// Loopback only, no relays or lookups: for tests against local nodes.
    pub fn local_test() -> Self {
        Self {
            relays: false,
            address_lookup: false,
            bind: Some("127.0.0.1:0".parse().expect("valid address")),
            ..Self::default()
        }
    }
}

/// The home node this device is paired with. Saved as `pairing.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pairing {
    pub node: EndpointAddr,
    /// The identity the node speaks for.
    pub identity: PublicKey,
    /// The node owner's display name.
    pub name: String,
    /// When pairing happened (RFC 3339).
    pub paired: String,
    /// The node's own relays and their token, used instead of n0's (ADR
    /// 0044). Absent from pairings made before them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<PairingRelays>,
}

/// The feed as last fetched, for when the home node can't be reached.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedFeed {
    pub items: Vec<FeedItem>,
    /// When it was fetched (RFC 3339).
    pub saved: String,
}

/// A post whose files are on their way to the home node. Saved as
/// `pending-post.json` until the node publishes it or the owner discards
/// it, so it can be carried on after a broken connection or a restart of
/// the app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPost {
    /// Names the upload to the node (`ResumeUpload`).
    pub upload: UploadId,
    pub content: String,
    pub files: Vec<PendingFile>,
    /// When the post was started (RFC 3339).
    pub started: String,
    /// The communities it goes to as well (Doc 46, R4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub communities: Vec<CommunityId>,
    /// The node said why it didn't take it: tried again, one it couldn't
    /// publish starts over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
}

/// A file of a pending post, with what it looked like when the post began.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingFile {
    pub path: PathBuf,
    pub size: u64,
    /// When the file last changed, in milliseconds since 1970.
    pub modified_ms: u64,
}

impl PendingPost {
    fn new(content: String, files: &[PathBuf], communities: Vec<CommunityId>) -> Result<Self> {
        let mut id = [0u8; 32];
        getrandom::fill(&mut id)
            .map_err(|e| anyhow::anyhow!("no secure random numbers available: {e}"))?;
        Ok(Self {
            upload: UploadId::from_bytes(id),
            content,
            files: files
                .iter()
                .map(|path| PendingFile::read(path))
                .collect::<Result<_>>()?,
            started: osp_proto::now_rfc3339(),
            communities,
            refused: false,
        })
    }

    /// The files as the node knows them.
    fn uploads(&self) -> Vec<Upload> {
        self.files
            .iter()
            .map(|f| Upload {
                name: f.name(),
                size: f.size,
            })
            .collect()
    }

    fn total(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// Stops a post from carrying on with files that changed since it
    /// began, as their bytes would no longer line up with what was sent.
    fn check_files(&self) -> Result<()> {
        for file in &self.files {
            let now = PendingFile::read(&file.path).with_context(|| {
                format!(
                    "{} can't be read any more; discard the post and post it again",
                    file.name()
                )
            })?;
            ensure!(
                (now.size, now.modified_ms) == (file.size, file.modified_ms),
                "{} changed since the post began; discard the post and post it again",
                file.name()
            );
        }
        Ok(())
    }
}

impl PendingFile {
    fn read(path: &Path) -> Result<Self> {
        let meta =
            std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64);
        Ok(Self {
            path: path.to_path_buf(),
            size: meta.len(),
            modified_ms,
        })
    }

    fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// How a post is getting on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostProgress {
    /// `sent` of `total` bytes are on their way to the home node.
    Sending { sent: u64, total: u64 },
    /// The node has all of it, and publishes the post whether or not this
    /// device is there.
    Received,
    /// Lost contact with the home node; trying again.
    Waiting,
}

/// What `set_profile` does with the profile picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfilePicture {
    /// Keeps the one there is, if any.
    Keep,
    /// Takes it off the profile.
    Remove,
    /// A new one, made by the node from this photo on the device.
    Photo(PathBuf),
}

/// How one try at sending a post ended, short of a broken connection.
enum Attempt {
    Posted(ObjectId),
    /// The node said no, and why.
    Refused(String),
}

/// How the device is connected to its home node right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionInfo {
    /// `direct`, `relay`, or `none` if the connection has no open path.
    pub path: String,
    pub rtt_ms: Option<u64>,
}

/// A dial's failure, for those that waited for it: an error can't be copied.
#[derive(Debug, Clone)]
enum DialFailed {
    NotHeard(NotHeard),
    Other(String),
}

pub struct Client {
    dir: PathBuf,
    endpoint: Endpoint,
    relays: relays::Relays,
    lookup: MemoryLookup,
    pairing: Mutex<Option<Pairing>>,
    /// The open connection to the home node, if any. Held across a connect
    /// so two callers don't dial at once.
    conn: tokio::sync::Mutex<Option<Connection>>,
    /// When a dial last failed, and why: the answer for callers that were
    /// waiting for it.
    dial_failed: Mutex<Option<(Instant, DialFailed)>>,
    /// Wakes a dial in progress, to give it up.
    stop_dial: tokio::sync::Notify,
    media: tokio::sync::OnceCell<MediaServer>,
    post_give_up: Duration,
}

impl Client {
    /// Opens (or creates) the client state in `dir` and starts its endpoint.
    /// The device key is kept in `dir` too, as a file.
    pub async fn open(dir: &Path, options: ClientOptions) -> Result<Arc<Self>> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let key = load_or_create_key(&dir.join("device.key"))?;
        Self::open_with_key(dir, key, options).await
    }

    /// Like `open`, with a device key kept somewhere safer than a file,
    /// such as the phone's secure storage. Nothing about the key is
    /// written to `dir`.
    pub async fn open_with_key(
        dir: &Path,
        key: SecretKey,
        options: ClientOptions,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let pairing: Option<Pairing> = read_json(&dir.join("pairing.json"))?;

        let own_relays = pairing.as_ref().and_then(|p| p.relays.as_ref());
        let lookup = MemoryLookup::new();
        if let Some(p) = &pairing {
            lookup.add_endpoint_info(p.node.clone());
        }
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(key)
            .address_lookup(lookup.clone())
            .relay_mode(relays::initial_mode(options.relays, own_relays)?);
        if options.address_lookup {
            builder = builder
                .address_lookup(PkarrResolver::n0_dns())
                .address_lookup(DnsAddressLookup::n0_dns());
        }
        if let Some(addr) = options.bind {
            builder = builder.clear_ip_transports().bind_addr(addr)?;
        }
        let endpoint = builder.bind().await.context("starting network endpoint")?;
        let relays = relays::Relays::new(endpoint.clone(), options.relays, own_relays)?;

        Ok(Arc::new(Self {
            dir: dir.to_path_buf(),
            endpoint,
            relays,
            lookup,
            pairing: Mutex::new(pairing),
            conn: tokio::sync::Mutex::new(None),
            dial_failed: Mutex::new(None),
            stop_dial: tokio::sync::Notify::new(),
            media: tokio::sync::OnceCell::new(),
            post_give_up: options.post_give_up,
        }))
    }

    /// This device's ID, as the home node lists it.
    pub fn device_id(&self) -> PublicKey {
        self.endpoint.id()
    }

    pub fn pairing(&self) -> Option<Pairing> {
        self.lock_pairing().clone()
    }

    /// Pairs with the node in `ticket` and remembers it.
    pub async fn pair(&self, ticket: &str, device_name: &str) -> Result<Pairing> {
        let ticket: PairingTicket = ticket.parse()?;
        self.disconnect().await;
        self.lookup.add_endpoint_info(ticket.node.clone());
        // The node's relays may let in only those with its token: switch to
        // them before dialing, and back if pairing fails.
        self.relays.set(ticket.relays.as_ref()).await?;
        let (identity, name, conn) = match self.pair_on(&ticket, device_name).await {
            Ok(paired) => paired,
            Err(e) => {
                let before = self.pairing().and_then(|p| p.relays);
                if let Err(e) = self.relays.set(before.as_ref()).await {
                    debug!("couldn't go back to the relays from before: {e:#}");
                }
                return Err(e);
            }
        };
        let pairing = Pairing {
            node: ticket.node,
            identity,
            name,
            paired: osp_proto::now_rfc3339(),
            relays: ticket.relays,
        };
        write_json(&self.dir.join("pairing.json"), &pairing)?;
        *self.lock_pairing() = Some(pairing.clone());
        *self.conn.lock().await = Some(conn);
        Ok(pairing)
    }

    /// Dials the node in `ticket` and pairs: the node's identity and name.
    async fn pair_on(
        &self,
        ticket: &PairingTicket,
        device_name: &str,
    ) -> Result<(PublicKey, String, Connection)> {
        let conn = self.dial(&ticket.node, Some(ticket.pass())).await?;
        let req = ClientRequest::Pair {
            secret: data_encoding::HEXLOWER.encode(&ticket.secret),
            name: device_name.to_string(),
        };
        // Straight to the node's address, a code it doesn't hold is turned
        // away just after the handshake.
        let resp = match request_on(&conn, &req, REPLY_TIMEOUT).await {
            Err(_) if conn.close_reason().is_some_and(|why| turned_away(&why)) => {
                bail!(CODE_TURNED_DOWN)
            }
            resp => resp?,
        };
        let ClientResponse::Paired { identity, name } = check(resp)? else {
            bail!("unexpected reply to Pair");
        };
        Ok((identity, name, conn))
    }

    /// Takes the relays and token the home node gives its phones now, if they
    /// changed since pairing (ADR 0044): saved in `pairing.json`, and the
    /// endpoint moves to them. Whether they changed. A node from before this
    /// request changes nothing.
    pub async fn update_relays(&self) -> Result<bool> {
        let Some(before) = self.pairing() else {
            return Ok(false);
        };
        let relays = match self.request(&ClientRequest::PhoneRelays).await {
            Ok(ClientResponse::PhoneRelays { relays }) => relays,
            Ok(_) => bail!("unexpected reply to PhoneRelays"),
            Err(e) if e.to_string() == osp_proto::framing::UPDATE_YOUR_NODE => return Ok(false),
            Err(e) => return Err(e),
        };
        if relays == before.relays {
            return Ok(false);
        }
        let pairing = {
            let mut paired = self.lock_pairing();
            // Forgotten, or paired with another node, while asking.
            match paired.as_mut() {
                Some(p) if p.node.id == before.node.id => {
                    p.relays = relays.clone();
                    p.clone()
                }
                _ => return Ok(false),
            }
        };
        write_json(&self.dir.join("pairing.json"), &pairing)?;
        self.relays.set(relays.as_ref()).await?;
        info!(
            relays = ?relays.as_ref().map(|r| &r.urls),
            "took the relays the home node gives its phones now"
        );
        Ok(true)
    }

    /// Forgets the home node and everything saved from it. The device key
    /// stays, so pairing again shows up as the same device.
    pub async fn forget(&self) -> Result<()> {
        // In this order, so nothing waiting for the connection dials next, and
        // a node that isn't answering doesn't hold this up.
        *self.lock_pairing() = None;
        self.stop_dial.notify_waiters();
        self.disconnect().await;
        self.relays.set(None).await?;
        for file in ["pairing.json", "feed.json", UNIVERSE, PENDING_POST] {
            match std::fs::remove_file(self.dir.join(file)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        self.read_lately().forget()
    }

    /// What the owner read last in her communities, kept on this device.
    pub fn read_lately(&self) -> ReadLately {
        ReadLately::in_dir(self.dir.join("communities-read"))
    }

    /// Sends one request to the home node and waits for its reply. A reply
    /// of `Error` becomes an `Err` with the node's message, and a node that
    /// turned this device away is said to with `NOT_PAIRED`.
    pub async fn request(&self, req: &ClientRequest) -> Result<ClientResponse> {
        check(self.reply_to(req).await?)
    }

    /// Whether the home node answers, asked for its status. A node that
    /// can't be reached is told from one that answers, whatever it answers,
    /// and from a fault of this device's own, which is the `Err`.
    pub async fn check_node(&self) -> Result<NodeCheck> {
        ensure!(self.pairing().is_some(), "not paired with a home node");
        let e = match self.reply_to(&ClientRequest::Status).await {
            // It can say so in a reply too, just after it forgot the device.
            Ok(ClientResponse::Error { message }) if message == NOT_PAIRED => {
                return Ok(NodeCheck::NotPaired);
            }
            Ok(_) => return Ok(NodeCheck::Answered),
            Err(e) => e,
        };
        if let Some(why) = e.downcast_ref::<NotHeard>() {
            return Ok(match why {
                NotHeard::NotPaired => NodeCheck::NotPaired,
                NotHeard::NoAnswer(why) => NodeCheck::NoAnswer(why.clone()),
            });
        }
        // Bytes came that this side can't read, as from a newer node.
        if e.chain().any(|cause| cause.is::<serde_json::Error>()) {
            return Ok(NodeCheck::Answered);
        }
        // The connection broke before the answer was in.
        if e.chain()
            .any(|cause| cause.is::<ConnectionError>() || cause.is::<std::io::Error>())
        {
            return Ok(NodeCheck::NoAnswer(format!("{e:#}")));
        }
        Err(e)
    }

    /// The home node's reply to `req`, an `Error` one as any other.
    async fn reply_to(&self, req: &ClientRequest) -> Result<ClientResponse> {
        let timeout = match req {
            // Someone else's thread is read from their node (ADR 0028),
            // which can take a while.
            ClientRequest::Fetch { .. } | ClientRequest::Sync | ClientRequest::Thread { .. } => {
                BLOB_REPLY_TIMEOUT
            }
            ClientRequest::HowConnected { .. } => CONNECTED_REPLY_TIMEOUT,
            ClientRequest::CommunityThreadOpen { .. }
            | ClientRequest::CommunityLinked { .. }
            | ClientRequest::CommunityVisit { .. }
            | ClientRequest::CommunityVisitThread { .. } => ASKING_REPLY_TIMEOUT,
            _ => REPLY_TIMEOUT,
        };
        let replied = async {
            let (mut send, mut recv) = self.send_request(req).await?;
            send.finish()?;
            read_reply(&mut recv, timeout).await
        }
        .await;
        // A node reached straight at its address closes the connection just
        // after the handshake, so the request is what fails.
        if replied.is_err() && self.closed_as_unknown() {
            return Err(NotHeard::NotPaired.into());
        }
        replied
    }

    /// Fetches the feed and saves a copy for offline use.
    pub async fn feed(&self, limit: u32) -> Result<Vec<FeedItem>> {
        let ClientResponse::Feed { items } = self.request(&ClientRequest::Feed { limit }).await?
        else {
            bail!("unexpected reply to Feed");
        };
        let cached = CachedFeed {
            items: items.clone(),
            saved: osp_proto::now_rfc3339(),
        };
        if let Err(e) = write_json(&self.dir.join("feed.json"), &cached) {
            debug!("couldn't save the feed: {e:#}");
        }
        Ok(items)
    }

    /// The feed as last fetched, if any.
    pub fn cached_feed(&self) -> Option<CachedFeed> {
        read_json(&self.dir.join("feed.json")).ok().flatten()
    }

    /// What the Universe may show (ADR 0033): the part of the world
    /// `region` opens (ADR 0034 §6; none for the top), as one snapshot.
    /// With `since` the version of the one the device holds, `None` means
    /// it's still the node's. `lit` is a layer that lights up (ADR 0035
    /// §1: `Posts`, `Video`, `Shared`), or none for people alone. A new
    /// top without one is saved for the next start, so the Universe shows
    /// at once.
    pub async fn universe(
        &self,
        region: Option<String>,
        lit: Option<Layer>,
        since: Option<String>,
    ) -> Result<Option<Snapshot>> {
        let top = region.as_deref().is_none_or(str::is_empty) && lit.is_none();
        let req = ClientRequest::Universe {
            level: Level::default(),
            region,
            // Asking for one names it, with People and the rest, as
            // asking for none gets.
            layers: match lit {
                Some(layer) => {
                    ensure!(layer.lights(), "{layer:?} isn't a layer that lights up");
                    let mut all = osp_proto::universe::ALL_LAYERS.to_vec();
                    all.push(layer);
                    all
                }
                None => vec![],
            },
            since,
        };
        let snapshot = match self.request(&req).await? {
            ClientResponse::Universe { snapshot } => *snapshot,
            ClientResponse::UniverseUnchanged => return Ok(None),
            _ => bail!("unexpected reply to Universe"),
        };
        if top && let Err(e) = write_json(&self.dir.join(UNIVERSE), &snapshot) {
            debug!("couldn't save the Universe: {e:#}");
        }
        Ok(Some(snapshot))
    }

    /// What the node did or saw lately (ADR 0036 §1), oldest first: its
    /// events after `since`, the highest `seq` the device holds, or all it
    /// keeps (the last day) with none.
    pub async fn universe_events(&self, since: Option<u64>) -> Result<Vec<Event>> {
        match self
            .request(&ClientRequest::UniverseEvents { since })
            .await?
        {
            ClientResponse::UniverseEvents { events } => Ok(events),
            _ => bail!("unexpected reply to UniverseEvents"),
        }
    }

    /// "How are we connected?" (ADR 0037): the paths the node knows to
    /// `actor`. Only for the owner's own tap: it may ask `actor`'s node once.
    /// The card "Share my Universe" shares (ADR 0039), naming only `named`.
    pub async fn share_card(&self, named: Vec<PublicKey>) -> Result<osp_proto::share::ShareCard> {
        match self.request(&ClientRequest::ShareCard { named }).await? {
            ClientResponse::ShareCard { card } => Ok(card),
            _ => bail!("unexpected reply to ShareCard"),
        }
    }

    pub async fn how_connected(&self, actor: PublicKey) -> Result<connected::Connection> {
        match self.request(&ClientRequest::HowConnected { actor }).await? {
            ClientResponse::Connected { connection } => Ok(connection),
            _ => bail!("unexpected reply to HowConnected"),
        }
    }

    /// The top of the Universe as last fetched, if any.
    pub fn cached_universe(&self) -> Option<Snapshot> {
        read_json(&self.dir.join(UNIVERSE)).ok().flatten()
    }

    /// Looks through the posts and profiles the node has received.
    pub async fn search(
        &self,
        words: &str,
        limit: u32,
    ) -> Result<(Vec<PersonInfo>, Vec<FeedItem>)> {
        let req = ClientRequest::Search {
            words: words.to_string(),
            limit,
        };
        let ClientResponse::Found { people, posts } = self.request(&req).await? else {
            bail!("unexpected reply to Search");
        };
        Ok((people, posts))
    }

    /// Everyone the node holds a profile of but its owner, newest post first.
    /// A group's or sky cell's people and posts, newest first (ADR 0035
    /// §2). `region` is `g:` or `sky:`, as a snapshot names them.
    pub async fn region_items(
        &self,
        region: &str,
        limit: u32,
    ) -> Result<(Vec<PersonInfo>, Vec<FeedItem>)> {
        let req = ClientRequest::RegionItems {
            region: region.to_string(),
            limit,
        };
        let ClientResponse::Found { people, posts } = self.request(&req).await? else {
            bail!("unexpected reply to RegionItems");
        };
        Ok((people, posts))
    }

    /// One page of Discover's emerging groups (ADR 0046 §3.5), or with
    /// `dismissed` of the groups answered No, and whether there's a next
    /// page.
    pub async fn emerging_groups(
        &self,
        dismissed: bool,
        page: u32,
    ) -> Result<(Vec<EmergingGroup>, Vec<DismissedGroup>, bool)> {
        let req = ClientRequest::EmergingGroups { dismissed, page };
        let ClientResponse::EmergingGroups {
            groups,
            dismissed,
            more,
        } = self.request(&req).await?
        else {
            bail!("unexpected reply to EmergingGroups");
        };
        Ok((groups, dismissed, more))
    }

    /// Answers the emerging group `handle`, or takes the answer back.
    pub async fn answer_group(&self, handle: u64, answer: Option<GroupAnswer>) -> Result<()> {
        let req = ClientRequest::AnswerGroup { handle, answer };
        let ClientResponse::Ok = self.request(&req).await? else {
            bail!("unexpected reply to AnswerGroup");
        };
        Ok(())
    }

    /// Takes back a No by its record.
    pub async fn take_back_group(&self, record: u64) -> Result<()> {
        let req = ClientRequest::TakeBackGroup { record };
        let ClientResponse::Ok = self.request(&req).await? else {
            bail!("unexpected reply to TakeBackGroup");
        };
        Ok(())
    }

    pub async fn people(&self, limit: u32) -> Result<Vec<PersonInfo>> {
        let req = ClientRequest::People { limit };
        let ClientResponse::People { people } = self.request(&req).await? else {
            bail!("unexpected reply to People");
        };
        Ok(people)
    }

    /// One person's profile, and what the node holds of them (ADR 0032).
    /// Their picture, if the node doesn't hold it, is fetched by reading it
    /// (`media_url`): a stranger's through a viewing identity.
    pub async fn profile(&self, actor: PublicKey) -> Result<ProfileInfo> {
        let ClientResponse::Profile { profile } =
            self.request(&ClientRequest::Profile { actor }).await?
        else {
            bail!("unexpected reply to Profile");
        };
        Ok(*profile)
    }

    /// One page of a person's posts, media or reshares that the node holds,
    /// newest first, and the `before` for the next page, if there may be one.
    pub async fn profile_items(
        &self,
        actor: PublicKey,
        kind: ProfileItemKind,
        before: Option<ObjectId>,
        limit: u32,
    ) -> Result<(Vec<FeedItem>, Option<ObjectId>)> {
        let req = ClientRequest::ProfileItems {
            actor,
            kind,
            before,
            limit,
        };
        let ClientResponse::ProfileItems { items, next } = self.request(&req).await? else {
            bail!("unexpected reply to ProfileItems");
        };
        Ok((items, next))
    }

    /// Publishes a new profile for the node's owner (ADR 0032). A new
    /// picture's photo is sent after the request on the same stream; shrink
    /// it first, it's sent whole. After a broken connection it's sent again,
    /// up to `PROFILE_TRIES` times in all: publishing the same profile twice
    /// does no harm.
    pub async fn set_profile(
        &self,
        name: &str,
        summary: Option<&str>,
        links: Vec<ProfileLink>,
        picture: ProfilePicture,
    ) -> Result<ProfileInfo> {
        let (icon, photo) = match picture {
            ProfilePicture::Keep => (IconChange::Keep, None),
            ProfilePicture::Remove => (IconChange::Remove, None),
            ProfilePicture::Photo(path) => {
                let bytes = tokio::fs::read(&path)
                    .await
                    .with_context(|| format!("reading {}", path.display()))?;
                ensure!(!bytes.is_empty(), "the photo is empty");
                ensure!(
                    bytes.len() as u64 <= MAX_PROFILE_PHOTO,
                    "the photo is too big for a profile picture; choose a smaller one"
                );
                let file = Upload {
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    size: bytes.len() as u64,
                };
                (IconChange::Upload { file }, Some(bytes))
            }
        };
        let req = ClientRequest::SetProfile {
            name: name.to_string(),
            summary: summary.map(str::to_string),
            links,
            icon,
        };
        let mut tries = 0;
        loop {
            tries += 1;
            let attempt = async {
                let (mut send, mut recv) = self.send_request(&req).await?;
                if let Some(photo) = &photo {
                    tokio::time::timeout(POST_STALL, send.write_all(photo))
                        .await
                        .context("the photo stopped moving")??;
                }
                send.finish()?;
                // The node may have to wait for a video being prepared
                // before it makes the picture.
                read_reply(&mut recv, POST_REPLY_TIMEOUT).await
            }
            .await;
            match attempt {
                Ok(ClientResponse::Profile { profile }) => return Ok(*profile),
                Ok(ClientResponse::Error { message }) => bail!(message),
                Ok(other) => bail!("unexpected reply to SetProfile: {other:?}"),
                Err(e) if tries < PROFILE_TRIES => {
                    debug!("profile not sent, trying again: {e:#}");
                    self.disconnect().await;
                    tokio::time::sleep(POST_RETRY_WAITS[tries - 1]).await;
                }
                Err(e) => return Err(e.context("sending the profile to the home node")),
            }
        }
    }

    /// Publishes a post with files from this device. The node transcodes
    /// them before replying. `progress` is called with bytes sent and total.
    pub async fn post(
        &self,
        content: String,
        files: &[PathBuf],
        progress: impl Fn(u64, u64),
    ) -> Result<ObjectId> {
        self.post_with(content, files, |p| {
            if let PostProgress::Sending { sent, total } = p {
                progress(sent, total);
            }
        })
        .await
    }

    /// Publishes a post with files from this device, carrying on where it
    /// stopped after a broken connection, until `ClientOptions::post_give_up`
    /// passes without contact with the home node. The post is saved first and
    /// kept until the node publishes it, so if this fails, or the app
    /// stops, `continue_post` picks it up. Replaces any post still pending.
    pub async fn post_with(
        &self,
        content: String,
        files: &[PathBuf],
        progress: impl Fn(PostProgress),
    ) -> Result<ObjectId> {
        self.post_in(content, files, Vec::new(), progress).await
    }

    /// `post_with`, for a post that goes to `communities` as well. They're
    /// kept with it, and go to the node with it.
    pub async fn post_in(
        &self,
        content: String,
        files: &[PathBuf],
        communities: Vec<CommunityId>,
        progress: impl Fn(PostProgress),
    ) -> Result<ObjectId> {
        let pending = PendingPost::new(content, files, communities)?;
        write_json(&self.dir.join(PENDING_POST), &pending)?;
        self.send_post(&pending, true, progress).await
    }

    /// The post still on its way to the home node, if any: one that failed
    /// or was interrupted by the app stopping.
    pub fn pending_post(&self) -> Option<PendingPost> {
        read_json(&self.dir.join(PENDING_POST)).ok().flatten()
    }

    /// Asks the home node how far the pending post got, without sending any
    /// of it: `None` if no post is pending. One the node has published is
    /// forgotten on this device, as if it had been sent from here. Fails on
    /// a node from before this request.
    pub async fn pending_post_status(&self) -> Result<Option<UploadStatus>> {
        let Some(pending) = self.pending_post() else {
            return Ok(None);
        };
        let req = ClientRequest::UploadStatus {
            upload: pending.upload,
        };
        let ClientResponse::UploadStatus { status } = self.request(&req).await? else {
            bail!("unexpected reply to UploadStatus");
        };
        if matches!(status, UploadStatus::Posted { .. })
            && self
                .pending_post()
                .is_some_and(|p| p.upload == pending.upload)
        {
            std::fs::remove_file(self.dir.join(PENDING_POST)).ok();
        }
        Ok(Some(status))
    }

    /// Carries on with the pending post where it stopped.
    pub async fn continue_post(&self, progress: impl Fn(PostProgress)) -> Result<ObjectId> {
        let pending = self
            .pending_post()
            .context("no post is waiting to be sent")?;
        self.send_post(&pending, false, progress).await
    }

    /// Forgets the pending post on this device, and asks the home node to
    /// drop what it has of it and take nothing more of it. Whether the node
    /// said so within `DISCARD_WAIT`. If not, one it has all of is published
    /// all the same, and it drops the rest within a day. Fails with the
    /// node's reason if the post is already being prepared or was published.
    pub async fn discard_post(&self) -> Result<bool> {
        let Some(pending) = self.pending_post() else {
            return Ok(true);
        };
        let req = ClientRequest::CancelUpload {
            upload: pending.upload,
        };
        let reply = tokio::time::timeout(DISCARD_WAIT, async {
            let (mut send, mut recv) = self.send_request(&req).await?;
            send.finish()?;
            read_reply(&mut recv, REPLY_TIMEOUT).await
        })
        .await
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the home node didn't answer in time")));
        std::fs::remove_file(self.dir.join(PENDING_POST))?;
        match reply {
            Ok(ClientResponse::Error { message }) => bail!(message),
            Ok(_) => Ok(true),
            Err(e) => {
                debug!("couldn't tell the home node to drop the post: {e:#}");
                Ok(false)
            }
        }
    }

    /// Sends a pending post until the node publishes or refuses it, or
    /// there's no contact for `post_give_up`. The first try of a new post
    /// is a `Post`; later ones are `ResumeUpload`s.
    async fn send_post(
        &self,
        pending: &PendingPost,
        mut first: bool,
        progress: impl Fn(PostProgress),
    ) -> Result<ObjectId> {
        let mut lost_since: Option<Instant> = None;
        let mut tries = 0;
        loop {
            if !first {
                pending.check_files()?;
            }
            let mut contact = false;
            let tried = Instant::now();
            let attempt = self.try_post(pending, first, &progress, &mut contact).await;
            if contact {
                lost_since = None;
                tries = 0;
            }
            let e = match attempt {
                Ok(Attempt::Posted(id)) => {
                    std::fs::remove_file(self.dir.join(PENDING_POST)).ok();
                    return Ok(id);
                }
                Ok(Attempt::Refused(message)) => {
                    let refused = PendingPost {
                        refused: true,
                        ..pending.clone()
                    };
                    if let Err(e) = write_json(&self.dir.join(PENDING_POST), &refused) {
                        debug!("couldn't note that the node refused a post: {e:#}");
                    }
                    bail!(message)
                }
                Err(e) => e,
            };
            debug!("post interrupted, trying again: {e:#}");
            // The next try dials again, in case this connection is dead.
            self.disconnect().await;
            // Without contact since this try began, or since it broke.
            let since = *lost_since.get_or_insert(if contact { Instant::now() } else { tried });
            if since.elapsed() >= self.post_give_up {
                return Err(e.context(NoContact));
            }
            progress(PostProgress::Waiting);
            tokio::time::sleep(POST_RETRY_WAITS[tries.min(POST_RETRY_WAITS.len() - 1)]).await;
            tries += 1;
            first = false;
        }
    }

    /// One try at sending a post. An `Err` is a broken connection, worth
    /// another try. `contact` is set once the node is heard from or bytes
    /// go out.
    async fn try_post(
        &self,
        pending: &PendingPost,
        first: bool,
        progress: &impl Fn(PostProgress),
        contact: &mut bool,
    ) -> Result<Attempt> {
        let content = pending.content.clone();
        let (uploads, communities) = (pending.uploads(), pending.communities.clone());
        let req = match (first, communities.is_empty()) {
            (true, true) => ClientRequest::Post {
                content,
                attachments: Vec::new(),
                uploads,
                upload: Some(pending.upload),
            },
            (true, false) => ClientRequest::PostIn {
                communities,
                content,
                attachments: Vec::new(),
                uploads,
                upload: Some(pending.upload),
            },
            (false, true) => ClientRequest::ResumeUpload {
                upload: pending.upload,
                content,
                uploads,
                again: pending.refused,
            },
            (false, false) => ClientRequest::ResumePostIn {
                communities,
                upload: pending.upload,
                content,
                uploads,
                again: pending.refused,
            },
        };
        let (mut send, mut recv) = self.send_request(&req).await?;
        let from = if first {
            0
        } else {
            let reply = read_reply(&mut recv, REPLY_TIMEOUT).await?;
            *contact = true;
            match reply {
                ClientResponse::Resume { received } => received,
                ClientResponse::Posted { id } => return Ok(Attempt::Posted(id)),
                ClientResponse::Error { message } => return Ok(Attempt::Refused(message)),
                other => {
                    let message = format!("unexpected reply to ResumeUpload: {other:?}");
                    return Ok(Attempt::Refused(message));
                }
            }
        };
        progress(PostProgress::Sending {
            sent: from,
            total: pending.total(),
        });
        // The node said that it has every byte there is.
        let mut received = !first && from == pending.total();
        if received {
            progress(PostProgress::Received);
        }
        let sent = send_files(pending, from, &mut send, progress, contact).await;
        // If the node refuses the post part way, it stops reading and its
        // reply says why, so read the reply even when sending failed.
        let wait = if sent.is_ok() {
            POST_REPLY_TIMEOUT
        } else {
            REFUSAL_WAIT
        };
        let answer = {
            let answer = read_reply(&mut recv, wait);
            tokio::pin!(answer);
            loop {
                tokio::select! {
                    answer = &mut answer => break answer,
                    // What was written is only in this device's buffers
                    // until the other side has said that it came.
                    got = send.stopped(), if sent.is_ok() && !received => {
                        received = true;
                        if matches!(got, Ok(None)) {
                            *contact = true;
                            progress(PostProgress::Received);
                        }
                    }
                }
            }
        };
        match (sent, answer) {
            (_, Ok(ClientResponse::Posted { id })) => Ok(Attempt::Posted(id)),
            (_, Ok(ClientResponse::Error { message })) => Ok(Attempt::Refused(message)),
            (Err(e), _) => Err(e.context("sending files to the home node")),
            (Ok(()), Err(e)) => Err(e),
            (Ok(()), Ok(other)) => Ok(Attempt::Refused(format!(
                "unexpected reply to Post: {other:?}"
            ))),
        }
    }

    /// A URL on 127.0.0.1 that serves a blob from the home node, for the
    /// video player and image widgets. Supports range requests.
    pub async fn media_url(self: &Arc<Self>, blob: &BlobHash, media_type: &str) -> Result<String> {
        self.media_url_in(None, blob, media_type).await
    }

    /// `media_url`, for a blob opened in a post of `community`: one the node
    /// lacks comes from that community's nodes, and nobody else hears of it.
    pub async fn media_url_in(
        self: &Arc<Self>,
        community: Option<&CommunityId>,
        blob: &BlobHash,
        media_type: &str,
    ) -> Result<String> {
        let server = self
            .media
            .get_or_try_init(|| MediaServer::start(Arc::downgrade(self)))
            .await?;
        Ok(server.url(community, blob, media_type))
    }

    /// Waits until the home node has the start of a blob, fetching it if
    /// it doesn't, so a player opened next has bytes to read at once. Fails
    /// with the node's reason if it can't get it. A node from before
    /// streaming answers only once it has the whole blob.
    pub async fn wait_for_media(&self, blob: &BlobHash) -> Result<()> {
        self.wait_for_media_in(None, blob).await
    }

    /// `wait_for_media`, for a blob opened in a post of `community`.
    pub async fn wait_for_media_in(
        &self,
        community: Option<CommunityId>,
        blob: &BlobHash,
    ) -> Result<()> {
        self.read_blob(community, blob, 0, Some(1)).await?;
        Ok(())
    }

    /// Opens a `ReadBlob` stream: the blob's total size, and a stream of
    /// `len` bytes (or up to the end) from `offset`.
    pub(crate) async fn read_blob(
        &self,
        community: Option<CommunityId>,
        blob: &BlobHash,
        offset: u64,
        len: Option<u64>,
    ) -> Result<(u64, RecvStream)> {
        let req = ClientRequest::ReadBlob {
            blob: *blob,
            offset,
            len,
            community,
        };
        let (mut send, mut recv) = self.send_request(&req).await?;
        send.finish()?;
        match check(read_reply(&mut recv, BLOB_REPLY_TIMEOUT).await?)? {
            ClientResponse::Blob { size } => Ok((size, recv)),
            other => bail!("unexpected reply to ReadBlob: {other:?}"),
        }
    }

    /// How the device reaches its home node right now, without connecting.
    pub async fn connection_info(&self) -> Option<ConnectionInfo> {
        let guard = self.conn.lock().await;
        let conn = guard.as_ref().filter(|c| c.close_reason().is_none())?;
        let paths = conn.paths();
        let selected = paths.iter().find(|p| p.is_selected());
        let path = match &selected {
            Some(p) if p.is_relay() => "relay",
            Some(p) if p.is_ip() => "direct",
            _ => "none",
        };
        Some(ConnectionInfo {
            path: path.to_string(),
            rtt_ms: selected.map(|p| p.rtt().as_millis() as u64),
        })
    }

    /// Tells the network stack the phone's network may have changed (Wi-Fi
    /// to mobile data, for example). Android doesn't let native code watch
    /// for this itself.
    pub async fn network_change(&self) {
        self.endpoint.network_change().await;
    }

    /// Call when the app comes back to the foreground: iOS may have taken
    /// back the media server's socket while the app was suspended.
    pub fn resumed(&self) {
        if let Some(media) = self.media.get() {
            media.reopen();
        }
    }

    /// Closes the connection to the home node, for example while the app is
    /// in the background. The next request reconnects.
    pub async fn disconnect(&self) {
        if let Some(conn) = self.conn.lock().await.take() {
            conn.close(0u32.into(), b"bye");
        }
    }

    /// Closes the endpoint. Call before dropping the client.
    pub async fn shutdown(&self) {
        self.disconnect().await;
        self.endpoint.close().await;
    }

    /// Opens a stream and writes `req` to it. If the cached connection
    /// turns out to be dead before the request is sent, reconnects once; a
    /// request that may have reached the node is never sent twice.
    async fn send_request(&self, req: &ClientRequest) -> Result<(SendStream, RecvStream)> {
        let mut retried = false;
        loop {
            let conn = self.connection().await?;
            let sent = async {
                let (mut send, recv) = conn.open_bi().await?;
                write_frame(&mut send, req).await?;
                anyhow::Ok((send, recv))
            }
            .await;
            match sent {
                Ok(streams) => return Ok(streams),
                Err(e) if !retried => {
                    debug!("connection to home node failed, reconnecting: {e:#}");
                    self.conn.lock().await.take();
                    retried = true;
                }
                Err(e) => return Err(e.context("sending to the home node")),
            }
        }
    }

    async fn connection(&self) -> Result<Connection> {
        let asked = Instant::now();
        let mut guard = self.conn.lock().await;
        if let Some(conn) = guard.as_ref()
            && conn.close_reason().is_none()
        {
            return Ok(conn.clone());
        }
        // A dial that failed while this caller waited is its answer too, or
        // a queue of requests would each take the whole wait in turn.
        if let Some((at, why)) = &*self.lock_dial_failed()
            && *at >= asked
        {
            return Err(match why {
                DialFailed::NotHeard(why) => why.clone().into(),
                DialFailed::Other(why) => anyhow!("{why}"),
            });
        }
        let node = self.pairing().context("not paired with a home node")?.node;
        let dialled = tokio::select! {
            dialled = self.dial(&node, None) => dialled,
            () = self.stop_dial.notified() => Err(anyhow::anyhow!("stopped connecting to the home node")),
        };
        match dialled {
            Ok(conn) => {
                *guard = Some(conn.clone());
                Ok(conn)
            }
            Err(e) => {
                let why = match e.downcast_ref::<NotHeard>() {
                    Some(why) => DialFailed::NotHeard(why.clone()),
                    None => DialFailed::Other(format!("{e:#}")),
                };
                *self.lock_dial_failed() = Some((Instant::now(), why));
                Err(e)
            }
        }
    }

    /// Connects to the home node. `pass` is a pairing ticket's, offered with
    /// the protocol: a node doesn't otherwise know a phone that is pairing.
    async fn dial(&self, node: &EndpointAddr, pass: Option<Vec<u8>>) -> Result<Connection> {
        let pairing = pass.is_some();
        let options = ConnectOptions::new().with_additional_alpns(pass.into_iter().collect());
        let connect = async {
            let connecting = self
                .endpoint
                .connect_with_opts(node.clone(), CLIENT_ALPN, options)
                .await?;
            Ok(connecting.await)
        };
        let connected = tokio::time::timeout(CONNECT_TIMEOUT, connect)
            .await
            .map_err(|_| {
                NotHeard::NoAnswer(format!(
                    "the home node didn't answer within {} seconds",
                    CONNECT_TIMEOUT.as_secs()
                ))
            })?;
        let connected = match connected {
            Ok(connected) => connected,
            // Nothing says where it is now.
            Err(e @ ConnectWithOptsError::NoAddress { .. }) => {
                return Err(cant_reach(&e).into());
            }
            Err(e) => return Err(anyhow::Error::new(e).context("can't reach the home node")),
        };
        match connected {
            Ok(conn) => Ok(conn),
            // Reached, and turned away: with a code, the code; without one, a
            // device the node forgot.
            Err(ConnectingError::ConnectionError { source, .. }) if turned_away(&source) => {
                if pairing {
                    bail!(CODE_TURNED_DOWN)
                }
                Err(NotHeard::NotPaired.into())
            }
            // This side ended it.
            Err(ConnectingError::ConnectionError {
                source: ConnectionError::LocallyClosed,
                ..
            }) => bail!("stopped connecting to the home node"),
            Err(e @ ConnectingError::ConnectionError { .. }) => Err(cant_reach(&e).into()),
            Err(e) => Err(anyhow::Error::new(e).context("can't reach the home node")),
        }
    }

    /// Whether the home node closed the last connection as one from a device
    /// it doesn't know. Not while another request is dialing: that one finds
    /// out.
    fn closed_as_unknown(&self) -> bool {
        let Ok(conn) = self.conn.try_lock() else {
            return false;
        };
        conn.as_ref()
            .and_then(Connection::close_reason)
            .is_some_and(|why| turned_away(&why))
    }

    fn lock_pairing(&self) -> std::sync::MutexGuard<'_, Option<Pairing>> {
        self.pairing.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_dial_failed(&self) -> std::sync::MutexGuard<'_, Option<(Instant, DialFailed)>> {
        self.dial_failed.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Sends a pending post's files from byte `from` on, counting them back to
/// back, then finishes the stream. Fails if the bytes stop moving for
/// `POST_STALL`.
async fn send_files(
    pending: &PendingPost,
    from: u64,
    send: &mut SendStream,
    progress: &impl Fn(PostProgress),
    contact: &mut bool,
) -> Result<()> {
    let total = pending.total();
    let mut done = from;
    let mut start = 0;
    let mut buf = vec![0u8; 256 * 1024];
    for file in &pending.files {
        let end = start + file.size;
        if from < end {
            let skip = from.saturating_sub(start);
            let mut f = tokio::fs::File::open(&file.path)
                .await
                .with_context(|| format!("reading {}", file.path.display()))?;
            f.seek(SeekFrom::Start(skip)).await?;
            let mut f = f.take(file.size - skip);
            loop {
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                tokio::time::timeout(POST_STALL, send.write_all(&buf[..n]))
                    .await
                    .context("the upload stopped moving")??;
                *contact = true;
                done += n as u64;
                progress(PostProgress::Sending { sent: done, total });
            }
        }
        start = end;
    }
    ensure!(done == total, "a file got shorter while it was being sent");
    send.finish()?;
    Ok(())
}

async fn request_on(
    conn: &Connection,
    req: &ClientRequest,
    timeout: Duration,
) -> Result<ClientResponse> {
    let (mut send, mut recv) = conn.open_bi().await?;
    write_frame(&mut send, req).await?;
    send.finish()?;
    read_reply(&mut recv, timeout).await
}

async fn read_reply(recv: &mut RecvStream, timeout: Duration) -> Result<ClientResponse> {
    // The timeout's own error says only "deadline has elapsed", so replace it.
    tokio::time::timeout(timeout, read_frame(recv))
        .await
        .map_err(|_| {
            NotHeard::NoAnswer(format!(
                "the home node didn't reply within {} seconds",
                timeout.as_secs()
            ))
        })?
}

/// No connection to the home node came about, and every cause of it.
fn cant_reach(e: &(dyn std::error::Error + 'static)) -> NotHeard {
    let mut why = "can't reach the home node".to_string();
    let mut cause = Some(e);
    while let Some(e) = cause {
        why = format!("{why}: {e}");
        cause = e.source();
    }
    NotHeard::NoAnswer(why)
}

/// Whether a connection ended as the home node's direct endpoint ends one from
/// a key it doesn't let in (`endpoints.rs` in osp-node): refused at the first
/// packet through a relay, or closed with `NOT_ALLOWED` just after the
/// handshake when it came straight to an address. The node always lets in
/// its own devices, so this is one it forgot, as after `osp unpair`.
fn turned_away(why: &ConnectionError) -> bool {
    match why {
        ConnectionError::ApplicationClosed(close) => {
            close.error_code == VarInt::from_u32(NOT_ALLOWED)
        }
        ConnectionError::ConnectionClosed(close) => {
            close.error_code == TransportErrorCode::CONNECTION_REFUSED
        }
        _ => false,
    }
}

/// Turns an `Error` reply into an `Err`.
fn check(resp: ClientResponse) -> Result<ClientResponse> {
    match resp {
        ClientResponse::Error { message } => bail!(message),
        resp => Ok(resp),
    }
}

/// A new device key, written as 64 hex digits for storing outside the client.
pub fn new_device_key() -> String {
    device_key_to_hex(&SecretKey::generate())
}

/// Random bytes for a reply in a community, in hexadecimal: its salt, by
/// which the home node knows the same reply when it's sent again.
pub fn new_reply_salt() -> Result<String> {
    let mut salt = [0u8; osp_proto::reply::SALT_BYTES];
    getrandom::fill(&mut salt).map_err(|e| anyhow!("no secure random numbers available: {e}"))?;
    Ok(data_encoding::HEXLOWER.encode(&salt))
}

/// Reads a device key written as 64 hex digits.
pub fn device_key_from_hex(text: &str) -> Result<SecretKey> {
    let bytes = data_encoding::HEXLOWER
        .decode(text.trim().as_bytes())
        .context("the device key is not hex")?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("the device key must be 32 bytes"))?;
    Ok(SecretKey::from_bytes(&bytes))
}

fn device_key_to_hex(key: &SecretKey) -> String {
    data_encoding::HEXLOWER.encode(&key.to_bytes())
}

/// The device key file: 32 bytes as hex, readable only by the app.
fn load_or_create_key(path: &Path) -> Result<SecretKey> {
    if path.exists() {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        return device_key_from_hex(&text).with_context(|| format!("in {}", path.display()));
    }
    let key = SecretKey::generate();
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    file.write_all(device_key_to_hex(&key).as_bytes())?;
    Ok(key)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(
            serde_json::from_slice(&bytes)
                .with_context(|| format!("parsing {}", path.display()))?,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_bytes(path, &serde_json::to_vec(value)?)
}

/// Writes through a temporary file, so a crash never leaves half a file.
fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}
