//! The exploratory run of community hosting (ADR 0047 §4.6), as
//! `docs/testing/p12-hosting.md` sets it out: real subscriber nodes on the
//! simulated network keep a community's files within their budgets, while
//! the test clock moves 3 minutes a round, as the node's own loop does.
//! The harness knows who holds what, so it can set each node's estimate of
//! the copies against the copies there are. `osp-hosting` runs it.
//!
//! - `growth`: part 1, one community growing to 1,000 subscribers.
//! - `fails`: part 8, asks that fail: growth's world with more authors,
//!   run as is, with a troll, and with the author's outage.
//! - `founders`: parts 3, 5 and 7: the founders away, subscribers telling
//!   lies, and leaving and coming back.
//!
//! Each run writes its headline numbers to `key.json`; `compare` sets the
//! runs under a directory side by side.
//!
//! The worlds of the design tried first (`grid`, `scale` and `faults`:
//! copy counting and ADR 0051's scarcity variants) were removed with it,
//! after stage 4.6. Their reports are in `docs/testing/p12-hosting.md`.

pub mod diagnostic;
pub mod estimates;
pub mod fails;
pub mod founders;
pub mod graph;
pub mod growth;
pub mod late;
pub mod selection;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimLink, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, PublicKey, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

use crate::month::rng::Rng;

pub const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
pub const DAY_MS: i64 = 24 * HOUR_MS;
/// The cap on every node's wait for a peer that doesn't answer
/// (`osp_node::community::set_network_wait`): a peer away drops everything,
/// and each try would otherwise wait out its 10 to 20 s in real time. The
/// simulated links have no delay, so a live peer answers well within it;
/// each report counts checks that timed out against a peer online, to show
/// it did.
pub const NETWORK_WAIT: Duration = Duration::from_secs(1);

/// The test clock's step between rounds: the node's own loop's.
pub const ROUND_MS: i64 = 3 * MINUTE_MS;

/// Moves the test clock forward to `ms`, if it isn't there yet.
pub fn clock_to(ms: i64) {
    let now = osp_proto::clock::now_ms();
    if ms > now {
        osp_proto::clock::advance(Duration::from_millis((ms - now) as u64));
    }
}

/// A subscriber's node, which can go away and come back. Away, it's cut
/// off the simulated network: nothing it sends or is sent arrives, and the
/// harness runs no rounds on it, as if it were switched off with its home
/// kept. Its time online is kept on the test clock, for the marks with a
/// deadline.
pub struct Peer {
    pub name: String,
    pub node: Arc<Node>,
    /// Its media endpoint, which others reach it by and count copies by.
    pub media: EndpointId,
    pub home: PathBuf,
    net: SimNet,
    away: bool,
    /// Test-clock spans online: each start, and its end once it went away.
    spans: Vec<(i64, Option<i64>)>,
    /// Its place on the network, which all its endpoints go through.
    link: SimLink,
}

impl Peer {
    /// A new node home named `name` under `root`, with a community budget
    /// of `quota_mb`, started on `net`.
    pub async fn start(
        root: &Path,
        net: &SimNet,
        name: &str,
        quota_mb: u64,
        settings: SimSettings,
    ) -> Result<Self> {
        Self::start_with(root, net, name, quota_mb, 0, settings).await
    }

    /// The same, sending files at most `upload_mbps` (its
    /// `serving.max_upload_mbps`; 0 for no cap).
    pub async fn start_with(
        root: &Path,
        net: &SimNet,
        name: &str,
        quota_mb: u64,
        upload_mbps: u64,
        settings: SimSettings,
    ) -> Result<Self> {
        let link = net.link(Link::default());
        Self::start_linked(root, net, link, name, quota_mb, upload_mbps, settings).await
    }

    /// The same as `start`, on `link`, a place on `net` that other nodes
    /// may share: nodes started on clones of one link go through one
    /// connection, up and down, as nodes on one machine do (part 3 of
    /// stage 5's measured run).
    pub async fn start_on(
        root: &Path,
        net: &SimNet,
        link: SimLink,
        name: &str,
        quota_mb: u64,
        settings: SimSettings,
    ) -> Result<Self> {
        Self::start_linked(root, net, link, name, quota_mb, 0, settings).await
    }

    async fn start_linked(
        root: &Path,
        net: &SimNet,
        link: SimLink,
        name: &str,
        quota_mb: u64,
        upload_mbps: u64,
        settings: SimSettings,
    ) -> Result<Self> {
        let (home, config) = Self::new_home(root, name, quota_mb, upload_mbps);
        Node::init(&home, &config)?;
        Self::spawned(home, net, link, name, settings).await
    }

    /// The same as `start_on`, for the identity `words` stand for, made
    /// ahead (`osp_node::backup::new_identity_words`): part 7 of stage 5's
    /// measured run has every node take posts from identities no founding
    /// record names, so they're known before any node starts.
    pub async fn start_as(
        root: &Path,
        net: &SimNet,
        link: SimLink,
        name: &str,
        quota_mb: u64,
        words: &str,
        settings: SimSettings,
    ) -> Result<Self> {
        let (home, config) = Self::new_home(root, name, quota_mb, 0);
        Node::init_with_words(&home, &config, words)?;
        Self::spawned(home, net, link, name, settings).await
    }

    /// Starts the node whose home is `home`, made before: part 5 of stage
    /// 5's measured run starts copies of a world's nodes from copies of
    /// their homes.
    pub async fn open(
        home: PathBuf,
        net: &SimNet,
        name: &str,
        settings: SimSettings,
    ) -> Result<Self> {
        Self::spawned(home, net, net.link(Link::default()), name, settings).await
    }

    /// A node home's place under `root`, and its config.
    fn new_home(root: &Path, name: &str, quota_mb: u64, upload_mbps: u64) -> (PathBuf, Config) {
        let home = root.join(name.to_lowercase());
        let mut config = Config::local_test(name);
        config.endpoints.enabled = true;
        config.storage.community_quota_mb = quota_mb;
        config.serving.max_upload_mbps = upload_mbps;
        (home, config)
    }

    /// Starts the node made at `home`, on `link`.
    async fn spawned(
        home: PathBuf,
        net: &SimNet,
        link: SimLink,
        name: &str,
        settings: SimSettings,
    ) -> Result<Self> {
        let settings = SimSettings {
            network: Some(link.clone()),
            ..settings
        };
        let node = Node::spawn_sim(&home, settings).await?;
        let media = node.media_addr().await.context("no media endpoint")?.id;
        Ok(Self {
            name: name.into(),
            node: Arc::new(node),
            media,
            home,
            net: net.clone(),
            away: false,
            spans: vec![(osp_proto::clock::now_ms(), None)],
            link,
        })
    }

    /// Its place on the network: whether an endpoint is one of its node's
    /// own, a viewing endpoint among them, is `SimLink::carries`. For part
    /// 3's oracle-assisted way of stage 5's measured run, whose harness
    /// tells a dishonest endpoint which node asks.
    pub fn link(&self) -> &SimLink {
        &self.link
    }

    /// A second handle on the same running node, for a harness laid over
    /// the one that started it (stage 6.5's world D runs talk on stage
    /// 4.6's nodes). It asks the node and reads it. The harness that
    /// started the node goes on owning it: a lent handle is never
    /// stopped, restarted or taken off the network, and is dropped before
    /// the node shuts down.
    pub fn lend(&self) -> Peer {
        Peer {
            name: self.name.clone(),
            node: self.node.clone(),
            media: self.media,
            home: self.home.clone(),
            net: self.net.clone(),
            away: self.away,
            spans: self.spans.clone(),
            link: self.link.clone(),
        }
    }

    pub fn online(&self) -> bool {
        !self.away
    }

    /// Cuts the node off, or connects it again.
    pub fn set_online(&mut self, online: bool) {
        if online == self.online() {
            return;
        }
        let now = osp_proto::clock::now_ms();
        if online {
            self.spans.push((now, None));
        } else if let Some(last) = self.spans.last_mut() {
            last.1 = Some(now);
        }
        self.net.set_online(self.media, online);
        self.away = !online;
    }

    /// Its time online, in test-clock ms, between `from` and `to`.
    pub fn online_between(&self, from: i64, to: i64) -> i64 {
        let now = osp_proto::clock::now_ms();
        self.spans
            .iter()
            .map(|&(a, b)| {
                let (a, b) = (a.max(from), b.unwrap_or(now).min(to));
                (b - a).max(0)
            })
            .sum()
    }

    pub async fn shutdown(self) -> Result<()> {
        match Arc::try_unwrap(self.node) {
            Ok(node) => node.shutdown().await,
            Err(_) => bail!("{}'s node is still in use", self.name),
        }
    }

    /// `shutdown`, ending the node's standing event log with `Stopped` and
    /// handing back the events not yet taken.
    pub async fn shutdown_taking_events(self) -> Result<Vec<osp_node::community::Logged>> {
        match Arc::try_unwrap(self.node) {
            Ok(node) => node.shutdown_taking_events().await,
            Err(_) => bail!("{}'s node is still in use", self.name),
        }
    }

    /// Stops the node in order and starts it again from the same home, as
    /// a restart does: the same identity and endpoints, and nothing it
    /// kept only in memory. Hands back the standing events the stopped
    /// session hadn't given yet, its `Stopped` the last.
    pub async fn restart(
        self,
        settings: SimSettings,
    ) -> Result<(Self, Vec<osp_node::community::Logged>)> {
        let (parked, events) = self.park().await?;
        Ok((parked.start(settings).await?, events))
    }

    /// Stops the node in order, to start again from its home later
    /// (`Parked::start`). Hands back the standing events the stopped
    /// session hadn't given yet, its `Stopped` the last.
    pub async fn park(self) -> Result<(Parked, Vec<osp_node::community::Logged>)> {
        let Self {
            name,
            node,
            media,
            home,
            net,
            away,
            spans,
            link: _,
        } = self;
        let Ok(node) = Arc::try_unwrap(node) else {
            bail!("{name}'s node is still in use");
        };
        let events = node.shutdown_taking_events().await?;
        Ok((
            Parked {
                name,
                media,
                home,
                net,
                away,
                spans,
            },
            events,
        ))
    }
}

/// A node stopped in order, its home left as it was: part 5 of stage 5's
/// measured run copies the homes while the world waits.
pub struct Parked {
    pub name: String,
    media: EndpointId,
    pub home: PathBuf,
    net: SimNet,
    away: bool,
    spans: Vec<(i64, Option<i64>)>,
}

impl Parked {
    /// Starts the node again from its home, on a new connection to the
    /// network: the same identity and endpoints, and nothing it kept only
    /// in memory.
    pub async fn start(self, settings: SimSettings) -> Result<Peer> {
        let Self {
            name,
            media,
            home,
            net,
            away,
            spans,
        } = self;
        let link = net.link(Link::default());
        let settings = SimSettings {
            network: Some(link.clone()),
            ..settings
        };
        let node = Node::spawn_sim(&home, settings).await?;
        let again = node.media_addr().await.context("no media endpoint")?.id;
        if again != media {
            bail!("{name} came back with another media endpoint");
        }
        Ok(Peer {
            name,
            node: Arc::new(node),
            media,
            home,
            net,
            away,
            spans,
            link,
        })
    }
}

/// A set of node indexes, for any number of nodes.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Bits(pub Vec<u64>);

impl Bits {
    pub fn insert(&mut self, n: usize) {
        let w = n / 64;
        if self.0.len() <= w {
            self.0.resize(w + 1, 0);
        }
        self.0[w] |= 1 << (n % 64);
    }

    pub fn contains(&self, n: usize) -> bool {
        self.0.get(n / 64).is_some_and(|w| w & (1 << (n % 64)) != 0)
    }

    pub fn len(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Those in both.
    pub fn and(&self, other: &Self) -> Self {
        Self(self.0.iter().zip(&other.0).map(|(a, b)| a & b).collect())
    }

    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(w, &bits)| {
            (0..64)
                .filter(move |b| bits & (1 << b) != 0)
                .map(move |b| w * 64 + b)
        })
    }
}

impl FromIterator<usize> for Bits {
    fn from_iter<I: IntoIterator<Item = usize>>(iter: I) -> Self {
        let mut b = Self::default();
        for n in iter {
            b.insert(n);
        }
        b
    }
}

/// The process's CPU time so far, user and system, in seconds: every node
/// of a run shares the process.
pub fn cpu_secs() -> f64 {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return 0.0;
    };
    // After the command name in parentheses: utime and stime are the 12th
    // and 13th fields.
    let rest = stat.rsplit_once(')').map_or("", |(_, r)| r);
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    (ticks(11) + ticks(12)) / 100.0
}

/// The process's peak and current resident memory, in bytes.
pub fn memory() -> (u64, u64) {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return (0, 0);
    };
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .map_or(0, |kb| kb * 1024)
    };
    (field("VmHWM:"), field("VmRSS:"))
}

/// Waits until the database of every home under `homes` is closed, and
/// says how long that took.
///
/// SQLite keeps two files beside a database in use (`-wal`, `-shm`) and
/// removes them when the last connection to it closes. A node's shutdown
/// stops its tasks without waiting for each to end, so one of them can
/// hold the database a moment longer. A home copied or read in that
/// moment can list a file that is gone when it's opened, or hold a
/// database without its last pages.
pub async fn homes_closed(homes: &Path) -> Result<std::time::Duration> {
    const WITHIN: std::time::Duration = std::time::Duration::from_secs(30);
    let began = std::time::Instant::now();
    let open = || -> Result<Option<PathBuf>> {
        for home in std::fs::read_dir(homes)
            .with_context(|| format!("listing {}", homes.display()))?
            .flatten()
        {
            for beside in ["osp.db-wal", "osp.db-shm"] {
                let path = home.path().join(beside);
                if path.exists() {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    };
    while let Some(path) = open()? {
        if began.elapsed() > WITHIN {
            bail!(
                "{} is still there {WITHIN:?} after its node stopped: its database isn't closed",
                path.display()
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    Ok(began.elapsed())
}

/// Copies every file under `from` to the same place under `to`, making
/// `to` and the directories between.
pub fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("making {}", to.display()))?;
    for e in std::fs::read_dir(from).with_context(|| format!("listing {}", from.display()))? {
        let e = e.with_context(|| format!("listing {}", from.display()))?;
        let there = to.join(e.file_name());
        let kind = e
            .file_type()
            .with_context(|| format!("looking at {}", e.path().display()))?;
        if kind.is_dir() {
            copy_dir(&e.path(), &there)?;
        } else {
            std::fs::copy(e.path(), &there)
                .with_context(|| format!("copying {}", e.path().display()))?;
        }
    }
    Ok(())
}

/// The bytes of every file under `dir`.
pub fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_bytes(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

pub async fn call(node: &Node, req: ClientRequest) -> Result<ClientResponse> {
    match node.handle(req).await {
        ClientResponse::Error { message } => bail!("{message}"),
        resp => Ok(resp),
    }
}

/// Gives `node` `contact` as a peer of `community`, as the owner's
/// `CommunityContact` does.
pub async fn add_contact(node: &Node, community: CommunityId, contact: EndpointId) -> Result<()> {
    call(
        node,
        ClientRequest::CommunityContact {
            community,
            endpoint: contact,
        },
    )
    .await?;
    Ok(())
}

fn sign(
    by: &SecretKey,
    community: Option<CommunityId>,
    body: CommunityBody,
) -> Result<SignedObject> {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
        community,
        body,
    });
    SignedObject::sign(by, &payload)
}

/// Alice's community: her key, its ID, and her node, which founded it.
pub struct Founded {
    pub key: SecretKey,
    pub id: CommunityId,
}

/// `founder`'s node founds a community called `name` and subscribes to it.
/// The founding key and the node's owner are members, so the node's owner
/// posts as herself, with her signed profile, and other nodes reach her
/// node from it (ADR 0047 items 5, part D, and part E).
pub async fn found(founder: &Node, name: &str) -> Result<Founded> {
    found_with(founder, name, &[]).await
}

/// `found`, with `others` members too, so their nodes' owners can post.
pub async fn found_with(founder: &Node, name: &str, others: &[PublicKey]) -> Result<Founded> {
    found_led(founder, name, others, false).await
}

/// `found_with`; and if `led`, the founding record names the node's
/// owner a founder, who may then place posts for a discussion (ADR
/// 0049): stage 6.5's world D, whose talk needs a thread to answer.
pub async fn found_led(
    founder: &Node,
    name: &str,
    others: &[PublicKey],
    led: bool,
) -> Result<Founded> {
    let key = SecretKey::generate();
    let founded = sign(
        &key,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: [key.public(), founder.identity()]
                .into_iter()
                .chain(others.iter().copied())
                .collect(),
            rules: String::new(),
            founders: led.then(|| founder.identity()).into_iter().collect(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    )?;
    let id = CommunityId::of_founding(founded.id());
    write(founder, &founded)?;
    founder.subscribe_community(&id, None).await?;
    Ok(Founded { key, id })
}

fn write(node: &Node, obj: &SignedObject) -> Result<()> {
    match node.receive_community(obj, None)? {
        Received::Stored { .. } => Ok(()),
        other => bail!("the record wasn't stored: {other:?}"),
    }
}

/// `bytes` bytes for file `index` of the run seeded `seed`, which no other
/// file shares.
pub fn file_bytes(seed: u64, index: usize, bytes: usize) -> Vec<u8> {
    let mut rng = Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(index as u64));
    let mut out = Vec::with_capacity(bytes + 8);
    while out.len() < bytes {
        out.extend_from_slice(&rng.next_u64().to_le_bytes());
    }
    out.truncate(bytes);
    out
}

/// Imports `bytes` as a file of `community` on `node`, held for it as its
/// author's node holds a community post's files.
pub async fn import(
    node: &Node,
    community: &CommunityId,
    dir: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<CommunityMedia> {
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    let media = node.import_community_file(community, &path).await?;
    std::fs::remove_file(&path).ok();
    Ok(media)
}

/// Alice's node posts a note naming `media` in her community, signed by
/// her, the node's owner, whose profile names her node.
pub fn post(founder: &Node, founded: &Founded, text: &str, media: CommunityMedia) -> Result<()> {
    founder.post_community_note(&founded.id, text, vec![media])?;
    Ok(())
}

/// Alice's note naming `media`, signed with her key and written into each
/// of `nodes`: a note she posted through another node, or one several
/// nodes already have.
pub fn post_to(
    nodes: &[&Node],
    founded: &Founded,
    text: &str,
    media: CommunityMedia,
) -> Result<()> {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: vec![media],
    });
    let note = sign(&founded.key, Some(founded.id), body)?;
    for node in nodes {
        write(node, &note)?;
    }
    Ok(())
}

/// A run's headline numbers, for `compare`: one column of its world's
/// table.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Key {
    /// The world ("growth"), and the run, as "A, seed 47".
    pub world: String,
    pub label: String,
    pub rows: Vec<(String, String)>,
}

impl Key {
    pub fn new(world: &str, label: String) -> Self {
        Self {
            world: world.into(),
            label,
            rows: Vec::new(),
        }
    }

    pub fn row(&mut self, name: &str, value: impl std::fmt::Display) {
        self.rows.push((name.into(), value.to_string()));
    }

    /// Writes it to `dir`'s `key.json`.
    pub fn write(&self, dir: &Path) -> Result<()> {
        std::fs::write(dir.join("key.json"), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

/// The label of a run on `seed`, with the variant of ADR 0051 its nodes
/// ran, as the run saved it: "a" since the others were removed, and none
/// (read as A) in runs before them.
pub fn label(variant: &str, seed: u64) -> String {
    let variant = if variant.is_empty() { "a" } else { variant };
    format!("{}, seed {seed}", variant.to_uppercase())
}

/// Every run's `key.json` under `dir`, at most two levels down, side by
/// side: a table for each world, a column for each run, ordered by label.
pub fn compare(dir: &Path) -> Result<String> {
    let mut keys: Vec<Key> = Vec::new();
    let mut look = |d: &Path| -> Result<()> {
        let path = d.join("key.json");
        if path.exists() {
            let text = std::fs::read_to_string(&path)?;
            keys.push(serde_json::from_str(&text).with_context(|| path.display().to_string())?);
        }
        Ok(())
    };
    look(dir)?;
    for e in std::fs::read_dir(dir)? {
        let d = e?.path();
        if d.is_dir() {
            look(&d)?;
            for e in std::fs::read_dir(&d)? {
                let d = e?.path();
                if d.is_dir() {
                    look(&d)?;
                }
            }
        }
    }
    keys.sort_by(|a, b| (&a.world, &a.label).cmp(&(&b.world, &b.label)));
    let mut out = String::new();
    let mut worlds: Vec<&str> = keys.iter().map(|k| k.world.as_str()).collect();
    worlds.dedup();
    for world in worlds {
        let runs: Vec<&Key> = keys.iter().filter(|k| k.world == world).collect();
        let mut names: Vec<&str> = Vec::new();
        for k in &runs {
            for (name, _) in &k.rows {
                if !names.contains(&name.as_str()) {
                    names.push(name);
                }
            }
        }
        out.push_str(&format!("## {world}\n\n| Measure |"));
        for k in &runs {
            out.push_str(&format!(" {} |", k.label));
        }
        out.push_str("\n| --- |");
        out.push_str(&" --- |".repeat(runs.len()));
        out.push('\n');
        for name in names {
            out.push_str(&format!("| {name} |"));
            for k in &runs {
                let v = k
                    .rows
                    .iter()
                    .find(|(n, _)| n == name)
                    .map_or("–", |(_, v)| v);
                out.push_str(&format!(" {v} |"));
            }
            out.push('\n');
        }
        out.push('\n');
    }
    Ok(out)
}

/// The value at `q` (0 to 1) of `sorted`, nearest rank.
pub fn quantile(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let i = ((q * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1;
    Some(sorted[i])
}

/// A number for a table: "–" if there's none.
pub fn show(v: Option<f64>) -> String {
    v.map_or_else(|| "–".into(), |v| format!("{v:.1}"))
}

/// `part` of `all` as a percentage, "–" of nothing.
pub fn pct(part: usize, all: usize) -> String {
    if all == 0 {
        "–".into()
    } else {
        format!("{:.1}%", 100.0 * part as f64 / all as f64)
    }
}
