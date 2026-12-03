//! Node configuration, stored as `config.toml` in the home directory.

use std::{fmt, net::SocketAddr, path::Path};

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_proto::{BlobRef, ProfileLink, social::ReplyPolicy};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Display name in this identity's profile.
    pub name: String,
    /// A few words about you in this identity's profile, for people looking
    /// for you to find.
    pub summary: Option<String>,
    /// Links shown on the profile (ADR 0032), each a name and an `https`
    /// URL. The app sets them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<ProfileLink>,
    /// The profile picture, one of this node's own files. The app sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<BlobRef>,
    pub network: NetworkConfig,
    pub sync: SyncConfig,
    pub media: MediaConfig,
    pub storage: StorageConfig,
    pub serving: ServingConfig,
    pub swarm: SwarmConfig,
    pub tor: TorConfig,
    pub endpoints: EndpointsConfig,
    pub machine: MachineConfig,
    pub directory: DirectoryConfig,
    pub carrier: CarrierConfig,
    pub replies: RepliesConfig,
    pub lists: ListsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    /// Which relays to use when a direct connection isn't possible.
    pub relay: RelayChoice,
    /// Publish this node's relay URL to n0's DNS service and look up other
    /// nodes there, so peers can be reached by ID alone.
    pub address_lookup: bool,
    /// Bind to this address only (for example `127.0.0.1:0` in tests).
    /// By default the node binds every interface on a random port.
    pub bind: Option<SocketAddr>,
    /// Connect only through this node's own relays, never directly, so
    /// other nodes and phones never learn its IP address. The relay
    /// operator still sees it. Slower, and every byte passes through the
    /// relay (ADR 0007).
    pub relay_only: bool,
    /// The token the project's relays ask for (ADR 0044), sent to every
    /// relay in `relay`. Only with your own relays, so it never goes to
    /// n0's.
    pub relay_token: Option<String>,
    /// Relays used only while none of `relay` lets the node in, never
    /// alongside them (ADR 0044): "default" for n0's, or a list. Off
    /// ("disabled") unless set. They aren't sent the token.
    pub relay_fallback: RelayChoice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelayChoice {
    /// n0's public relays. Fine for development; see ADR 0002 on privacy.
    Default,
    /// No relays: only direct connections. Tickets then include IP addresses.
    Disabled,
    /// Your own relay servers.
    Custom(Vec<String>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncConfig {
    /// How often to poll followed nodes, in addition to their push notifications.
    pub interval_secs: u64,
    /// Download media of new posts from followed people ahead of time, so the
    /// phone can load it from home quickly.
    pub prefetch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaConfig {
    pub ffmpeg: String,
    pub ffprobe: String,
    /// Decodes HEIC photos, as iPhones take them, which ffmpeg can't read
    /// whole. It comes with libheif-examples; newer versions also call it
    /// `heif-dec`.
    pub heif_convert: String,
    /// Longest video accepted for publishing.
    pub max_video_secs: u64,
    /// Stop transcoding a video that takes longer than this. On a slow
    /// machine, raise it if long videos fail to post.
    pub max_transcode_secs: u64,
    /// x264 speed/size trade-off. Slower presets give smaller files.
    pub x264_preset: String,
}

/// Disk space for media other people posted. Media of your own posts has
/// no quota; it only has to fit on the disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    /// Media you host for others by resharing with hosting. When it's
    /// full, new hosting is refused; nothing is deleted to make room.
    pub replica_quota_mb: u64,
    /// Media fetched for your own devices, and fetched ahead of time from
    /// people you follow. When it's full, what was used longest ago is
    /// deleted to make room, media opened on your devices before media
    /// fetched ahead of time.
    pub cache_quota_mb: u64,
    /// Media held for the communities this node subscribes to (ADR 0047
    /// §4.4). A limit, not a target: shared out among the communities by
    /// what each needs, and lowering it lets copies go at once, the
    /// scarcest last.
    pub community_quota_mb: u64,
}

/// The follower swarm (doc 13): sharing what this node fetched ahead of
/// time, so a popular post doesn't swamp its author's home connection.
/// `osp init` asks; without a yes, it's off (ADR 0012).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SwarmConfig {
    /// Serve the media of posts by people you follow, which this node
    /// fetched ahead of time, to any node that asks. That shows them you
    /// follow the author, or someone who reshared the post; it says nothing
    /// about what you watched. Media you open from elsewhere is never
    /// shared. It counts against `serving.max_upload_mbps`.
    pub share_prefetched: bool,
    /// When this node names who hosts its media, keep one place of the six
    /// for a host whose copy it checked recently and has named least, so new
    /// hosts get a first chance (ADR 0025). Off by default: in ADR 0025's
    /// step 4 it didn't bring newcomers' first uploads sooner.
    pub recent_host_place: bool,
}

/// Messages between nodes over Tor (ADR 0014), being built. With it on, the
/// node starts its own Tor, and messages to and from other nodes go through
/// it and nowhere else, so only nodes with it on can reach each other. It
/// takes `[endpoints]` as well, as media and phones can't go over Tor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TorConfig {
    pub enabled: bool,
    /// The Tor program, from the tor package. The node runs its own, with
    /// its settings and data in the `tor` folder of its home.
    pub binary: String,
}

impl Default for TorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            binary: "tor".to_string(),
        }
    }
}

/// The node's machine name (ADR 0015), being built: a second identity on Tor,
/// tied to no person, under which the node gets to know other nodes in the
/// background. It needs `[tor]`. It isn't anonymous: it shows that a machine
/// runs this software and when it's on, and someone reaching both it and the
/// node's public ID could match them over time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineConfig {
    pub enabled: bool,
    /// Introductions between machines (ADR 0016), each part on its own.
    pub introductions: IntroductionsConfig,
}

impl Default for MachineConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            introductions: IntroductionsConfig::default(),
        }
    }
}

/// Introductions between machines, under machine names only (ADR 0016). Off
/// by default: in stage A3's run they helped one operator's names more than
/// newcomers (docs/testing/meeting.md, "Introductions results").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IntroductionsConfig {
    /// While few machines have met this one, ask machines it meets to
    /// introduce it to machines they passed on.
    pub ask: bool,
    /// Pass on other machines' requests to be introduced, within limits.
    pub pass_on: bool,
    /// Dial a machine introduced by one known for a few days sooner.
    pub accept: bool,
}

impl IntroductionsConfig {
    /// Every part on, as in stage A3's tests and runs.
    pub const ON: Self = Self {
        ask: true,
        pass_on: true,
        accept: true,
    };
}

/// Signed lists this node follows (ADR 0042 §6).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ListsConfig {
    /// Apply the project's hide list: what it holds isn't fetched, served or
    /// shown. On while unset: setup (`osp init`, or the app's first start)
    /// says so and how to turn it off. `osp hide-list on|off`, or the app's
    /// Advanced switch, sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide: Option<bool>,
    /// Where the list is fetched, through Tor, once a day.
    pub hide_url: String,
    /// The key the list must be signed by. Unset, the project's, built in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_key: Option<iroh::PublicKey>,
}

impl Default for ListsConfig {
    fn default() -> Self {
        Self {
            hide: None,
            hide_url: "https://osp2p.com/lists/hide.json".into(),
            hide_key: None,
        }
    }
}

/// Directories (ADR 0015), being built.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DirectoryConfig {
    /// Say in your profile that a directory may list it and your latest posts,
    /// and that others may pass them on. Turned off, a later profile takes
    /// that back. It's also what asks the directories below to list you.
    pub list_me: bool,
    /// Be a directory: keep those who ask to be listed and the machines that
    /// greet this one, and give both to any machine that asks. It needs a
    /// machine name.
    pub serve: bool,
    /// The directories this node knows.
    pub known: Vec<KnownDirectory>,
}

/// A directory's two names. Its public role means it can say openly that they
/// go together, as nobody else's are ever shown side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDirectory {
    /// Its machine name, which gives out its lists.
    pub machine: EndpointId,
    /// Its public ID, which people ask to be listed by.
    pub node: EndpointId,
}

/// Carrying other nodes' encrypted media (ADR 0043): every node carries, from
/// the middle of a path, under its machine name. It needs a machine name and
/// a relay.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CarrierConfig {
    /// Off, the node runs no carrier at all (tests, and nodes with relays
    /// off). The owner's switch is `paused`.
    pub enabled: bool,
    /// Carry with a seed carrier's limits, for a server on the release's
    /// `carriers.txt`, not a home node's.
    pub seed: bool,
    /// The seed carriers this node knows, from the release's `carriers.txt`
    /// (ADR 0043 §6), by machine ID. Never built into the program.
    pub known: Vec<SeedCarrier>,
    /// Paused under Advanced, for troubleshooting: it ends what it carries
    /// and takes nothing new. The node still gets every post and video.
    pub paused: bool,
    /// The connection is metered: carrying stops while this is on.
    pub metered: bool,
    /// Circuits carrying at once. Unset: 2 for a home node, 40 for a seed
    /// carrier, from the sizing stage.
    pub jobs: Option<usize>,
    /// The share of the upload carrying may use, in percent. Unset: 50 for
    /// a home node, all of it for a seed carrier. It's always behind the
    /// node's own serving.
    pub upload_share: Option<u8>,
    /// What carrying may use in a UTC month, in GB, both ways counted.
    /// Unset: half the plan's `data_cap_gb` under [serving], or no limit
    /// without one. 0 means no limit.
    pub monthly_gb: Option<u64>,
    /// Whether the hops this node picks may see its internet address, so its
    /// own fetches and its media go through them (ADR 0043 §8, asked at
    /// setup). Unset means not asked yet, and its own leg stays on relays,
    /// as with no.
    pub hops: Option<bool>,
}

impl Default for CarrierConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            seed: false,
            known: Vec::new(),
            paused: false,
            metered: false,
            jobs: None,
            upload_share: None,
            monthly_gb: None,
            hops: None,
        }
    }
}

/// A seed carrier, by its machine name. Its descriptor comes from its machine
/// record, as its circuit key changes every day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedCarrier {
    pub machine: EndpointId,
}

/// The node's media and direct endpoints (ADR 0014), being built. With it on,
/// media and phones move onto them, and the node's main endpoint carries only
/// messages between nodes. Phones paired before must pair again. Its address
/// is hidden only with `[tor]` on too: until then, that endpoint connects
/// directly.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EndpointsConfig {
    pub enabled: bool,
    /// Who may connect directly, and so learn this node's IP address: anyone,
    /// follows (people you follow), approved (`osp direct allow`), or nobody.
    /// A connection is direct only when both sides' rules allow it; your own
    /// phones always may.
    pub direct: DirectRule,
}

/// Who may connect to a node directly (ADR 0014).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DirectRule {
    Anyone,
    Follows,
    Approved,
    #[default]
    Nobody,
}

impl fmt::Display for DirectRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Anyone => "anyone",
            Self::Follows => "people you follow",
            Self::Approved => "contacts you approved",
            Self::Nobody => "nobody",
        })
    }
}

/// Replies to your posts (ADR 0028).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RepliesConfig {
    /// Who may reply to a post you haven't set a policy for: `off`, nobody;
    /// `circle`, those you follow, your trusted followers and those you
    /// allowed; `network`, your circle at once and anyone else to your
    /// requests.
    pub default_policy: ReplyPolicy,
    /// Whether a stranger's reply to a post open to the `network` is let in
    /// when enough people in your circle's world vouched for them (ADR
    /// 0029). Below the mark it goes to your requests with what was found. On
    /// by default. Recording reshares, crediting early finders and answering
    /// others' questions about vouches run either way.
    pub vouchers: bool,
}

impl Default for RepliesConfig {
    fn default() -> Self {
        Self {
            default_policy: ReplyPolicy::default(),
            vouchers: true,
        }
    }
}

/// Sending media to other nodes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServingConfig {
    /// Most megabits per second for sending media to other nodes, all
    /// together. 0 means no cap. About half your upload speed leaves room
    /// for everything else, your phone included.
    pub max_upload_mbps: u64,
    /// The connection's upload speed in megabits per second, asked at setup:
    /// carrying uses its share of it. 0 means not known, and carrying then
    /// goes by `max_upload_mbps` or the fastest measured.
    pub upload_mbps: u64,
    /// The internet plan's monthly data cap in GB, asked at setup: carrying
    /// keeps to half of it. 0 means unlimited.
    pub data_cap_gb: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: "Anonymous".to_string(),
            summary: None,
            links: Vec::new(),
            icon: None,
            network: NetworkConfig::default(),
            sync: SyncConfig::default(),
            media: MediaConfig::default(),
            storage: StorageConfig::default(),
            serving: ServingConfig::default(),
            swarm: SwarmConfig::default(),
            tor: TorConfig::default(),
            endpoints: EndpointsConfig::default(),
            machine: MachineConfig::default(),
            directory: DirectoryConfig::default(),
            carrier: CarrierConfig::default(),
            replies: RepliesConfig::default(),
            lists: ListsConfig::default(),
        }
    }
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            relay: RelayChoice::Default,
            address_lookup: true,
            bind: None,
            relay_only: false,
            relay_token: None,
            relay_fallback: RelayChoice::Disabled,
        }
    }
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            interval_secs: 60,
            prefetch: true,
        }
    }
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            ffmpeg: "ffmpeg".to_string(),
            ffprobe: "ffprobe".to_string(),
            heif_convert: "heif-convert".to_string(),
            max_video_secs: 600,
            // As long as a phone waits for its post to be published.
            max_transcode_secs: 1800,
            x264_preset: "medium".to_string(),
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            replica_quota_mb: 10 * 1024,
            cache_quota_mb: 5 * 1024,
            community_quota_mb: 10 * 1024,
        }
    }
}

impl Config {
    /// A node that only talks to other nodes on this machine: no relays, no
    /// DNS lookup, loopback only, fast transcoding, no background polling.
    pub fn local_test(name: &str) -> Self {
        Self {
            name: name.to_string(),
            summary: None,
            links: Vec::new(),
            icon: None,
            network: NetworkConfig {
                relay: RelayChoice::Disabled,
                address_lookup: false,
                bind: Some("127.0.0.1:0".parse().expect("valid address")),
                relay_only: false,
                relay_token: None,
                relay_fallback: RelayChoice::Disabled,
            },
            sync: SyncConfig {
                interval_secs: 3600,
                prefetch: true,
            },
            media: MediaConfig {
                x264_preset: "veryfast".to_string(),
                ..MediaConfig::default()
            },
            storage: StorageConfig::default(),
            serving: ServingConfig::default(),
            swarm: SwarmConfig::default(),
            tor: TorConfig::default(),
            endpoints: EndpointsConfig::default(),
            machine: MachineConfig::default(),
            directory: DirectoryConfig::default(),
            carrier: CarrierConfig::default(),
            replies: RepliesConfig::default(),
            lists: ListsConfig::default(),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, toml::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))
    }
}
