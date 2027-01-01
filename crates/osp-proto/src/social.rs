//! Messages of the node-to-node protocol `osp/social/2` (ADR 0003).
//!
//! One QUIC bidirectional stream per request: the requester sends one
//! [`SocialRequest`] frame, the responder answers with one [`SocialResponse`].

use iroh_base::{EndpointAddr, PublicKey};
use serde::{Deserialize, Serialize};

use crate::{
    binding::BoundEndpoint,
    community::CommunityId,
    object::{ObjectId, SignedObject},
    types::BlobHash,
};

/// Largest outbox page a node will return.
pub const MAX_OUTBOX_PAGE: u32 = 100;

/// Most objects one `GetObjects` may ask for. The largest object is about
/// 172 KiB once encoded, so this many always fit in one reply frame.
pub const MAX_GET_OBJECTS: usize = 50;

/// Largest request frame a node reads, in bytes. Every request is small;
/// replies (outbox pages) may use the full frame size.
pub const MAX_REQUEST_LEN: u32 = 64 * 1024;

/// Longest note sent with a request to be a trusted follower, in
/// characters (ADR 0013).
pub const MAX_TRUST_NOTE_CHARS: usize = 200;

/// Longest note sent with a request for a sponsor, in characters (ADR 0048,
/// 5.5).
pub const MAX_SPONSOR_NOTE_CHARS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SocialRequest {
    /// The signed profile of the identity this node speaks for.
    GetProfile,
    /// Outbox entries with a sequence number greater than `since`.
    GetOutbox { since: u64, limit: u32 },
    /// "I follow you; notify me of new posts." `addr` is how to reach the
    /// subscriber; it must belong to the connecting node. `shares_prefetched`
    /// says whether it serves what it fetches ahead of time to anyone, so
    /// may be named as a host of your media (the follower swarm, doc 13).
    /// `media` is its media endpoint (ADR 0014). `direct` is its direct
    /// endpoint, only if its rule allows anyone: unlike one offered with
    /// `Endpoints`, it may be named to other nodes.
    Subscribe {
        addr: EndpointAddr,
        #[serde(default)]
        shares_prefetched: bool,
        #[serde(default)]
        media: Option<Box<BoundEndpoint>>,
        #[serde(default)]
        direct: Option<Box<BoundEndpoint>>,
    },
    /// Push hint from a followed node: `actor` has published up to `seq`.
    Notify { actor: PublicKey, seq: u64 },
    /// Which nodes this node knows to be serving `blob`. To its followers,
    /// the node of the post's author, or of a resharer that hosts it, also
    /// names a few followers that hold a copy (doc 13).
    WhoHosts { blob: BlobHash },
    /// "I hold a verified copy of `blob`, media of one of your posts or of
    /// a post you reshared and host, and serve it to anyone." From a
    /// follower that subscribed with `shares_prefetched`, so your node can
    /// name it in `WhoHosts`, once it has fetched a piece of the blob from
    /// the follower to check. The reply waits for the check.
    ///
    /// Or from a resharer, follower or not (ADR 0025): `reshare` is its
    /// signed `Announce` with `hosting` of the post `blob` belongs to, and its
    /// owner's signed profile, which must list the sending node and gives its
    /// media endpoint. The author's node checks a piece from there, and names
    /// it as a host to anyone who asks if the profile says it may be listed.
    Hosting {
        blob: BlobHash,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reshare: Option<Box<HostingReshare>>,
    },
    /// "The identity you follow now lives on this node" (ADR 0009). Sent to
    /// followers when a node takes over an identity. `profile` is its signed
    /// profile listing the sending node; `addr` is how to reach that node and
    /// must belong to it.
    Moved {
        profile: SignedObject,
        addr: EndpointAddr,
    },
    /// Objects from this node's own outbox, by ID, at most
    /// [`MAX_GET_OBJECTS`]. A follower asks for them after the identity
    /// revoked a signing key, for copies signed by the new key in place of
    /// the ones it dropped (ADR 0010). IDs the node doesn't have are skipped.
    GetObjects { ids: Vec<ObjectId> },
    /// "My owner asks to be one of your trusted followers" (ADR 0013), from
    /// a follower. `profile` is its owner's signed profile, which must list
    /// the sending node; `note` says who they are, in at most
    /// [`MAX_TRUST_NOTE_CHARS`] characters. A valid request gets `Ok`
    /// whatever becomes of it, so the asking node never learns the answer.
    AskTrust { profile: SignedObject, note: String },
    /// "My owner asks yours to sponsor a post of theirs in a community" (ADR
    /// 0048, 5.5): between the two nodes, and in no record of the community.
    /// `post` is the signed post, which is public already; `profile` its
    /// author's signed profile, which must list the sending node; `note` at
    /// most [`MAX_SPONSOR_NOTE_CHARS`] characters. `open_ms`: how much longer
    /// the request is open, in milliseconds, so that both sides end it
    /// together, whatever their clocks say. Answered with
    /// [`SocialResponse::SponsorAsked`], for the same post again as the
    /// first time.
    AskSponsor {
        community: CommunityId,
        post: SignedObject,
        profile: SignedObject,
        note: String,
        open_ms: u64,
    },
    /// "My owner takes that back": what this node asked with `AskSponsor`.
    /// `Ok`, whether or not it was still open.
    AskSponsorBack {
        community: CommunityId,
        post: ObjectId,
    },
    /// "My owner won't sponsor that post": the plain no to an `AskSponsor`,
    /// from the node that was asked. `Ok`, whether or not it was still open.
    /// A yes is the sponsorship itself, in the community.
    NotSponsored {
        community: CommunityId,
        post: ObjectId,
    },
    /// "How can I reach your other endpoints?" (ADR 0014). `direct` is the
    /// sender's direct endpoint, if its rule allows a direct connection with
    /// this node; without it, this node's endpoint refuses the sender's.
    Endpoints {
        #[serde(default)]
        direct: Option<BoundEndpoint>,
    },
    /// "List me", to a directory's public endpoint and never from a machine name
    /// (ADR 0015). `profile` is the sender's owner's signed profile, which must
    /// list the sending node. If it says they may not be listed, this asks to
    /// be dropped.
    AskListing { profile: SignedObject },
    /// "Here's my owner's reply to one of your posts" (ADR 0028). `reply` is a
    /// signed `Note` whose `in_reply_to` names a post in this node's outbox;
    /// `profile` is its replier's signed profile, which must list the sending
    /// node. Answered with [`SocialResponse::Reply`]; sending the same reply
    /// again gives its current state.
    SubmitReply {
        reply: SignedObject,
        profile: SignedObject,
    },
    /// "My owner deleted their reply" (ADR 0028): their signed `Delete` of it,
    /// and their profile as with `SubmitReply`. The creator's node drops the
    /// reply and keeps the `Delete`, so an old copy can't come back.
    DeleteReply {
        delete: SignedObject,
        profile: SignedObject,
    },
    /// "My owner reshared one of your posts" (ADR 0029), from the resharer's
    /// node, for every reshare, hosting or not. `announce` is the signed
    /// `Announce`; `profile` is the resharer's signed profile, which must
    /// list the sending node. The author's node keeps it as a record of who
    /// reshared: it isn't a vouch (section 7).
    Reshared {
        announce: SignedObject,
        profile: SignedObject,
    },
    /// "My owner vouches for yours" (ADR 0029 section 7): a signed `Vouch`
    /// for this node's owner, new or renewed, and the voucher's signed
    /// profile, which must list the sending node. The node keeps the one
    /// valid longest of each voucher and kind.
    Vouch {
        vouch: SignedObject,
        profile: SignedObject,
    },
    /// "My owner likes one of your posts" (ADR 0038). `like` is a signed
    /// `Like` of a post in this node's outbox; `profile` is the liker's
    /// signed profile, which must list the sending node. Answered with
    /// [`SocialResponse::Ok`], or past a limit an `Error` saying the node is
    /// busy, to be sent again later. Sending it again changes nothing.
    Like {
        like: SignedObject,
        profile: SignedObject,
    },
    /// "My owner takes back their like" (ADR 0038): their signed `Undo`
    /// naming the `Like`, and their profile as with `Like`. Answered with
    /// [`SocialResponse::Ok`], whether the like was held or not.
    Unlike {
        undo: SignedObject,
        profile: SignedObject,
    },
    /// "Who vouched for your owner?" (ADR 0029). Asked by anyone, about
    /// public acts. Answered with [`SocialResponse::Vouches`].
    WhoVouched,
    /// "Here's who vouched for my owner" (ADR 0029): the replier's side, sent
    /// only once the creator's node answered `reply` with `show_vouches`. At
    /// most [`MAX_SIDE_VOUCHES`] signed vouches, each for the replier or for
    /// a voucher of theirs. The one request that may be up to
    /// [`MAX_SIDE_REQUEST_LEN`] long. Answered with [`SocialResponse::Reply`].
    ShowVouches {
        reply: ObjectId,
        side: Vec<SignedObject>,
    },
    /// "Which of these can you place within 2 steps of your owner?" (ADR
    /// 0029), from the node of someone its owner follows or who follows its
    /// owner. At most [`MAX_SIDE_VOUCHES`] identities. Answered with
    /// [`SocialResponse::Placed`]; never passed on.
    PlaceWithin { identities: Vec<PublicKey> },
}

/// Most vouches one answer to `WhoVouched` holds (ADR 0029).
pub const MAX_VOUCHES_ANSWERED: usize = 32;

/// Most vouches a node keeps of its owner's side, 3 steps back (ADR 0029).
pub const MAX_SIDE_VOUCHES: usize = 256;

/// Largest frame of a `ShowVouches` request, in bytes: a full side is about
/// 150 KB. Every other request stays within [`MAX_REQUEST_LEN`].
pub const MAX_SIDE_REQUEST_LEN: u32 = 256 * 1024;

/// One identity a node placed near its owner, in answer to `PlaceWithin`:
/// 0 steps is its owner, 1 someone its owner follows or trusts, 2 someone
/// they reshared lately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedAt {
    pub actor: PublicKey,
    pub steps: u8,
}

/// A vouch for someone, with its voucher's signed profile, so their node
/// can be reached (ADR 0029).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarriedVouch {
    /// A signed `Vouch` for the person, valid when sent.
    pub vouch: SignedObject,
    pub profile: SignedObject,
}

/// Who a post lets reply (ADR 0028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyPolicy {
    /// Nobody.
    Off,
    /// Those the creator follows, their trusted followers, and those the
    /// creator allowed.
    Circle,
    /// The circle directly; anyone else goes to the creator's requests.
    #[default]
    Network,
}

impl ReplyPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            ReplyPolicy::Off => "off",
            ReplyPolicy::Circle => "circle",
            ReplyPolicy::Network => "network",
        }
    }
}

impl std::str::FromStr for ReplyPolicy {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> anyhow::Result<Self> {
        Ok(match s {
            "off" => ReplyPolicy::Off,
            "circle" => ReplyPolicy::Circle,
            "network" => ReplyPolicy::Network,
            _ => anyhow::bail!("a reply policy is off, circle or network, not {s:?}"),
        })
    }
}

/// What became of a reply on its creator's node (ADR 0028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyState {
    /// In the post's thread, for anyone to read.
    Published,
    /// Waiting among the creator's requests.
    AwaitingApproval,
    /// Refused, declined, hidden or past a limit: one answer for all, so a
    /// replier can't tell they're blocked.
    NotPublished,
    /// The post takes no replies.
    Closed,
    /// The reply, or the post it answers, was deleted.
    Deleted,
}

/// What a node says to being asked for a sponsorship. It goes by the
/// community's records alone: whether its owner can sponsor there. That they
/// paused the community, or blocked whoever asks, changes no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SponsorAnswer {
    /// Its owner has it to look at.
    Asked,
    /// Its owner can't sponsor in that community.
    Cant,
    /// A request of the same person for another post there is open.
    OneOpen,
    /// Its owner said no to that post already.
    No,
    /// Something a newer node says.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum SocialResponse {
    Profile {
        profile: SignedObject,
    },
    Outbox {
        entries: Vec<OutboxEntry>,
        /// Objects referenced by entries in this page (for example the post an
        /// Announce reshares), when this node has them.
        referenced: Vec<SignedObject>,
        /// The newest sequence number in the outbox.
        latest: u64,
    },
    Ok,
    Hosts {
        nodes: Vec<EndpointAddr>,
    },
    /// The answer to `WhoHosts` from a node with other endpoints (ADR 0014):
    /// each host by the endpoint that serves its media, tied to its public ID
    /// by its binding. `circuit` is how to reach the answering node's own
    /// media through its hop instead, when it names itself and has one (ADR
    /// 0043).
    BoundHosts {
        hosts: Vec<BoundEndpoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        circuit: Option<Box<CircuitOffer>>,
    },
    Objects {
        objects: Vec<SignedObject>,
    },
    /// The answer to `SubmitReply`, `DeleteReply` and `ShowVouches` (ADR
    /// 0028). With `show_vouches`, the reply waits among the creator's
    /// requests, and showing who vouched for the replier may let it in (ADR
    /// 0029): send `ShowVouches`.
    Reply {
        state: ReplyState,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        show_vouches: bool,
    },
    /// The answer to `PlaceWithin`: those of the identities asked about
    /// that this node places within 2 steps of its owner.
    Placed {
        placed: Vec<PlacedAt>,
    },
    /// The answer to `WhoVouched`: at most [`MAX_VOUCHES_ANSWERED`] vouches
    /// for this node's owner, one per voucher, newest first.
    Vouches {
        vouches: Vec<CarriedVouch>,
    },
    /// The answer to `AskSponsor`.
    SponsorAsked {
        answer: SponsorAnswer,
    },
    /// This node's media endpoint, and its direct one if its rule allows.
    /// `circuit` is how to reach its media through its hop instead, once it
    /// has one (ADR 0043).
    Endpoints {
        media: Option<Box<BoundEndpoint>>,
        direct: Option<Box<BoundEndpoint>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        circuit: Option<Box<CircuitOffer>>,
    },
    Error {
        message: String,
    },
}

/// A hosting reshare, as its resharer tells the post's author of it (ADR 0025).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingReshare {
    pub announce: SignedObject,
    pub profile: SignedObject,
}

/// How a viewer reaches a host's media through the host's hop Q (ADR 0043's
/// design note, "The host's side"), never the host's address.
///
/// Say Jimmy asks Alice's node how to reach her media. It names Q by its
/// signed descriptor, the slot Q gave her node's link, and the endpoint her
/// node answers circuits on. Jimmy's node builds a circuit ending at Q and
/// hands Q the slot; Q joins it to her link. Q is all Jimmy's node learns of
/// where Alice's node is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CircuitOffer {
    /// Q's carrier descriptor, as unpadded base64url of its bytes, as a
    /// machine record carries it.
    pub carrier: String,
    /// The host slot, valid for a few minutes.
    pub slot: [u8; 16],
    /// The host's circuit endpoint.
    pub endpoint: PublicKey,
}

/// ALPN of a request a carrier endpoint answers besides carrier links
/// (ADR 0043 stage B part 4d-2): "know a machine that could work for me?".
/// Say Mo's machine finished its first middle job for Jimmy's node. Alice's
/// node holds Jimmy's machine at standing, has room for a newcomer, and asks
/// it from a key made for the ask, so Jimmy's node never learns who asked.
pub const WORK_OFFERS_ALPN: &[u8] = b"osp/work-offers/0";

/// "Know a machine that could work for me?", on a carrier endpoint. Nothing
/// else is said: the asker isn't named.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkOffersRequest {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkOffersResponse {
    /// At most one, for now: a machine that lately finished its first
    /// middle job for the answering node.
    pub offers: Vec<WorkOffer>,
}

/// A machine offered for work. An offer is a chance at one middle job,
/// never standing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkOffer {
    pub machine: PublicKey,
    /// Its carrier descriptor as the offering node last had it, as unpadded
    /// base64url of its bytes, as a machine record carries it. It may have
    /// run out: the asker asks the machine itself then.
    pub carrier: String,
}

/// ALPN of "your descriptor now?", on a carrier endpoint (ADR 0043's design
/// note). Say Alice's node links to her hop Q. After Q restarts, other
/// machines' Tor holds Q's old onion descriptor for minutes, but Q's carrier
/// endpoint keeps its key, and is back on its relay in seconds. So Alice's
/// node asks there, with the descriptor it last held, for the current one,
/// which Q's machine record carries too. Only a node about to link or build
/// a circuit through Q asks: either shows Q its address anyway.
pub const CARRIER_DESCRIPTOR_ALPN: &[u8] = b"osp/carrier-descriptor/0";

/// "Your descriptor now?", on a carrier endpoint. The asker isn't named.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CarrierDescriptorRequest {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarrierDescriptorResponse {
    /// The carrier's descriptor, signed by its machine key, as unpadded
    /// base64url of its bytes, as a machine record carries it.
    pub carrier: String,
}

/// ALPN of the one request an author's media endpoint answers besides media
/// (ADR 0025): who hosts one of its posts' files. It's how a viewing endpoint
/// asks, through the relay, without showing who it is (ADR 0024).
pub const MEDIA_HOSTS_ALPN: &[u8] = b"osp/media-hosts/0";

/// "Who hosts `blob`, of your post `post`?", on an author's media endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaHostsRequest {
    pub post: ObjectId,
    pub blob: BlobHash,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum MediaHostsResponse {
    /// The hosting resharers that may be named to anyone, by their media
    /// endpoints, and the author's own. Never a follower's copy. `circuit`
    /// is how to reach the author's media through its hop instead, once it
    /// has one (ADR 0043).
    Hosts {
        hosts: Vec<BoundEndpoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        circuit: Option<Box<CircuitOffer>>,
    },
    /// The post was deleted: the author's signed `Delete` (ADR 0019).
    Deleted {
        delete: SignedObject,
    },
    Error {
        message: String,
    },
}

/// ALPN on which a creator's media endpoint serves the published replies to
/// its posts (ADR 0028). Readers ask from a viewing endpoint, through the
/// relay, so the creator's node doesn't learn who reads (ADR 0024).
pub const REPLIES_ALPN: &[u8] = b"osp/replies/0";

/// Most replies in one page of a thread.
pub const MAX_THREAD_PAGE: usize = 50;

/// Most bytes of replies and profiles in one page of a thread, once encoded.
pub const MAX_THREAD_PAGE_BYTES: usize = 256 * 1024;

/// "The replies to your post `post` after place `after`", on a creator's
/// media endpoint. `after` is 0 for the start of the thread, or the `seq` of
/// the last reply read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepliesRequest {
    pub post: ObjectId,
    #[serde(default)]
    pub after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum RepliesResponse {
    /// Published replies, oldest first, at most [`MAX_THREAD_PAGE`] and
    /// [`MAX_THREAD_PAGE_BYTES`]. `more` if the thread goes on past them.
    Replies {
        policy: ReplyPolicy,
        replies: Vec<ThreadReply>,
        more: bool,
        /// How many people like the post (ADR 0038), not who.
        #[serde(default)]
        likes: u64,
    },
    /// The post was deleted: the creator's signed `Delete` (ADR 0019).
    Deleted {
        delete: SignedObject,
    },
    Error {
        message: String,
    },
}

/// One published reply in a thread, with the profile its replier sent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadReply {
    /// Its place in the thread: ask `after` it for the ones that follow.
    pub seq: u64,
    pub reply: SignedObject,
    pub profile: SignedObject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxEntry {
    pub seq: u64,
    pub object: SignedObject,
}
