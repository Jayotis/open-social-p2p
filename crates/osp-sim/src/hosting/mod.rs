//! The exploratory run of community hosting (ADR 0047 §4.6), as
//! `docs/testing/p12-hosting.md` sets it out: real subscriber nodes on the
//! simulated network keep a community's files within their budgets, while
//! the test clock moves 3 minutes a round, as the node's own loop does.
//! The harness knows who holds what, so it can set each node's estimate of
//! the copies against the copies there are. `osp-hosting` runs it.
//!
//! - `grid`: part 1a, the target and the delay, with partial-file hosts,
//!   stale confirmations and one operator behind four endpoints.
//! - `scale`: part 1b, one node's estimates with 3,000 files and the
//!   node's daily check budget.

pub mod grid;
pub mod scale;

use std::{path::Path, time::Duration};

use anyhow::{Context, Result, bail};
use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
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
/// kept.
pub struct Peer {
    pub name: String,
    pub node: Node,
    /// Its media endpoint, which others reach it by and count copies by.
    pub media: EndpointId,
    net: SimNet,
    away: bool,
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
        let home = root.join(name.to_lowercase());
        let mut config = Config::local_test(name);
        config.endpoints.enabled = true;
        config.storage.community_quota_mb = quota_mb;
        Node::init(&home, &config)?;
        let settings = SimSettings {
            network: Some(net.link(Link::default())),
            ..settings
        };
        let node = Node::spawn_sim(&home, settings).await?;
        let media = node.media_addr().await.context("no media endpoint")?.id;
        Ok(Self {
            name: name.into(),
            node,
            media,
            net: net.clone(),
            away: false,
        })
    }

    pub fn online(&self) -> bool {
        !self.away
    }

    /// Cuts the node off, or connects it again.
    pub fn set_online(&mut self, online: bool) {
        self.net.set_online(self.media, online);
        self.away = !online;
    }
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
pub async fn found(founder: &Node, name: &str) -> Result<Founded> {
    let key = SecretKey::generate();
    let founded = sign(
        &key,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: vec![key.public()],
            rules: String::new(),
            founders: Vec::new(),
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

/// Alice's node posts a note naming `media` in her community.
pub fn post(founder: &Node, founded: &Founded, text: &str, media: CommunityMedia) -> Result<()> {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: vec![media],
    });
    write(founder, &sign(&founded.key, Some(founded.id), body)?)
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
