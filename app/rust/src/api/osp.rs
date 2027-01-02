//! Everything the Flutter app calls. Each function wraps `osp-client` and
//! turns its wire types into plain structs that flutter_rust_bridge can
//! hand to Dart. Byte counts are `i64` because Dart has no unsigned 64-bit
//! integers.

use std::{
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{bail, Result};
use flutter_rust_bridge::frb;
use osp_client::{
    device_key_from_hex,
    osp_proto::{
        community::parse_code,
        connected, emoji,
        lists::{project_key, Listed, SignedList},
        rpc::{
            self, ActivityEntry, ActivityPerson, ActivityWhat, BlockTarget, ClientRequest,
            ClientResponse, FeedItem, GroupAnswer, LikeInfo, ProfileInfo, ProfileItemKind, Reached,
            ReplierChoice, ReplyAnswer, ReplyInfo, ReplyStatus, ResharedBy, SentReplyInfo,
            SentStatus, StoppedBy, TrustInfo,
        },
        social::ReplyPolicy,
        universe, BlobHash, CommunityId, CommunityLink, EndpointId, FollowTicket, MediaKind,
        ObjectId, OspCode, ProfileLink, PublicKey,
    },
    Client, ClientOptions, NoContact, NodeCheck, Pairing, ProfilePicture,
};
use tokio::sync::oneshot;

use crate::{frb_generated::StreamSink, logging};

#[frb(init)]
pub fn init_app() {
    // Not flutter_rust_bridge's default setup: that sends every Rust log
    // line to logcat at trace level and sets RUST_BACKTRACE, so every error
    // would capture a backtrace. Warnings are enough for logcat; the app's
    // own log goes to a file (see `logging.rs`).
    flutter_rust_bridge::setup_log_to_console(log::LevelFilter::Warn);
}

/// The app's connection to its home node.
#[frb(opaque)]
pub struct OspApp {
    client: Arc<Client>,
    dir: PathBuf,
    /// Stops the post being sent, if any (`discard_post`).
    stop_post: Mutex<Option<oneshot::Sender<()>>>,
    /// The project's hide list as this app checked it, if the node applies
    /// one (ADR 0042 §6): set by `hide_list`.
    hide: Mutex<Option<Hider>>,
    /// When `status` last asked the node which relays its phones use.
    relays_checked: Mutex<Option<Instant>>,
}

/// How often `status` asks the node which relays and token its phones use
/// (ADR 0044), so a phone paired before they changed takes the new ones.
const RELAYS_CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

/// What the app hides itself, besides what the node leaves out: posts,
/// files and replies on a list checked against the project's key, unless
/// by the owner or someone they excepted.
struct Hider {
    listed: Listed,
    spared: std::collections::HashSet<PublicKey>,
}

impl Hider {
    fn hides(&self, item: &FeedItem) -> bool {
        if self.spared.contains(&item.actor) {
            return false;
        }
        self.listed.post(&item.id)
            || item.attachments.iter().any(|a| {
                self.listed.file(&a.attachment.blob)
                    || a.attachment
                        .thumbnail
                        .as_ref()
                        .is_some_and(|t| self.listed.file(&t.blob))
            })
    }

    fn hides_reply(&self, reply: &ReplyInfo) -> bool {
        !self.spared.contains(&reply.actor) && self.listed.post(&reply.id)
    }
}

/// The project's hide list on the node (ADR 0042 §6).
pub struct HideListState {
    /// Whether it's on: unless the owner turned it off.
    pub in_use: bool,
    /// Whether the node has a key to check it by.
    pub has_key: bool,
    /// The list applied: its number, when the project signed it (RFC 3339),
    /// its entries in force, and when the node last fetched it.
    pub number: Option<u32>,
    pub signed: Option<String>,
    pub entries: Option<u32>,
    pub fetched: Option<String>,
    /// Whether this app checked the list against the project's key, and
    /// hides what it holds too.
    pub checked: bool,
    /// People whose posts it doesn't hide, first excepted first.
    pub exceptions: Vec<HideExceptionPerson>,
}

pub struct HideExceptionPerson {
    pub identity: String,
    /// Their name, or the short form of their identity.
    pub name: String,
}

/// The home node this phone is paired with.
pub struct NodeInfo {
    /// The node owner's display name.
    pub name: String,
    pub identity: String,
    /// When pairing happened (RFC 3339).
    pub paired: String,
}

/// The node's health, and how this phone reaches it.
pub struct NodeStatus {
    pub name: String,
    pub version: String,
    pub uptime_secs: i64,
    pub follows: u32,
    pub followers: u32,
    pub devices: u32,
    pub disk_free_bytes: Option<i64>,
    pub relay_connected: bool,
    /// Problems the node reports, in plain words. Empty when all is well.
    pub problems: Vec<String>,
    /// `direct`, `relay` or `none`.
    pub path: String,
    pub rtt_ms: Option<u32>,
    /// Requests to be a trusted follower waiting for an answer.
    pub trust_requests: u32,
    /// Replies to the owner's posts waiting for an answer (ADR 0028).
    pub reply_requests: u32,
    /// Activity entries the owner hasn't read (ADR 0038), but for those
    /// about communities.
    pub activity_unread: u32,
    /// Those about communities (ADR 0048 §5.7), which show only with the
    /// Front Page.
    pub community_activity_unread: u32,
    /// Messages between nodes go through Tor, so they take seconds, and a
    /// first contact up to a few minutes.
    pub over_tor: bool,
    /// Over Tor, it hasn't reached another node yet since Tor started: Tor
    /// may say it's ready a few minutes before that works.
    pub tor_starting: bool,
    /// Posts the node reshared with hosting, and keeps available.
    pub hosted_posts: u32,
    /// Media bytes it sent other nodes over the last 30 days (ADR 0036 §3).
    pub served_lately_bytes: i64,
    /// The space OSP uses on the node.
    pub space_bytes: i64,
    /// Carrying other nodes' encrypted video, and the question on the
    /// node's own address (ADR 0043 §8). None from a node before part 5.
    pub carrier: Option<CarrierState>,
    /// A directory has answered the node since it started, so if it found
    /// nobody, nobody is listed yet: it has looked, not only begun to.
    pub looked_for_people: bool,
    /// The longest video the node takes in a post, in seconds. None from
    /// a node that doesn't say: then only the node checks.
    pub max_video_secs: Option<u32>,
}

/// Carrying for other nodes (ADR 0043 §8), as the owner set it and as it
/// goes.
pub struct CarrierState {
    /// Whether it carries now: not paused, not metered, within the month's
    /// budget, and running.
    pub carrying: bool,
    /// Why it doesn't run at all, in plain words, when it doesn't.
    pub off: Option<String>,
    pub paused: bool,
    pub metered: bool,
    /// A seed carrier, a server on the release's list.
    pub seed: bool,
    /// Circuits carrying at once.
    pub jobs: u32,
    /// The share of the upload carrying may use, in percent.
    pub upload_share: u32,
    /// The upload the share is of, in Mbit/s, and where that came from:
    /// `set` (the owner's), `cap`, `measured` or `assumed`.
    pub upload_mbps: f64,
    pub upload_from: String,
    /// Circuits open now; bytes carried since the node started.
    pub circuits: u32,
    pub bytes: i64,
    /// The owner's answer on the hops it picks seeing its address: None if
    /// not asked yet, when its own video goes through relays.
    pub hops: Option<bool>,
    /// Carried this UTC month, both ways, and what it may: None for no
    /// limit.
    pub month_bytes: i64,
    pub month_budget: Option<i64>,
    pub over_budget: bool,
    /// The plan's monthly data cap in GB, 0 for unlimited or not given.
    pub data_cap_gb: u32,
    /// The owner's own monthly budget in GB, if set instead of half the
    /// cap; 0 for no limit.
    pub monthly_gb: Option<u32>,
    /// Seed carriers the node knows: with none, its own video has no hop
    /// to go through, and the question isn't asked.
    pub seeds: u32,
    /// Machines at standing with this node, and on probation.
    pub standing: u32,
    pub probation: u32,
}

/// A request to be a trusted follower, or someone trusted (ADR 0013).
pub struct TrustEntry {
    /// The node asking, or trusted: what `answer_trust` takes.
    pub node: String,
    pub identity: String,
    /// What the person says: their name, and the note with their request
    /// (empty if trusted without one). Neither is checked: show them as
    /// their words, as plain text.
    pub name: String,
    pub note: String,
    /// Seconds since they asked, while waiting; since they were trusted.
    pub secs_ago: i64,
    /// Whether the owner follows this identity, which is the check that
    /// it's who they say: the owner added their follow code.
    pub followed: bool,
    /// Whether this person is trusted on another of their nodes.
    pub trusted_elsewhere: bool,
    /// How long the node has followed the owner's, in seconds; `None` if
    /// it no longer does.
    pub follower_secs: Option<i64>,
    /// `direct` or `relay` if the node reached the owner's in the last few
    /// minutes, `none` otherwise.
    pub reached: String,
    /// How many of the owner's files it holds a copy of.
    pub copies: u32,
}

/// Requests waiting, newest first, and the nodes trusted.
pub struct TrustList {
    pub requests: Vec<TrustEntry>,
    pub trusted: Vec<TrustEntry>,
}

/// Someone the node follows.
pub struct Followed {
    pub identity: String,
    pub name: String,
    /// The node hasn't reached theirs yet.
    pub connecting: bool,
}

/// What a search found on the node, the best match first in each list.
pub struct Found {
    pub people: Vec<FoundPerson>,
    pub posts: Vec<Post>,
}

pub struct FoundPerson {
    pub identity: String,
    pub name: String,
    pub summary: Option<String>,
    /// Whether the node follows them.
    pub followed: bool,
    /// The directory they came from, in words, if they're on the node only
    /// because of one.
    pub found_through: Option<String>,
    /// When their newest post the node holds was published (RFC 3339).
    pub newest: Option<String>,
    /// Search only (ADR 0035 §3): where they are on the map, as a
    /// snapshot names regions, the top (empty) first, then their groups,
    /// the widest first; or one `sky:32/x/y` in the public sky.
    pub regions: Vec<String>,
    /// Their profile picture, for `media_url`, only when the node already
    /// holds it: never fetched for a list.
    pub picture: Option<String>,
}

pub struct Post {
    pub id: String,
    pub author: String,
    /// The author's identity: the owner's own for their posts.
    pub author_identity: String,
    /// The author's profile picture, for `media_url`, only when the node
    /// already holds it: never fetched for a feed.
    pub author_picture: Option<String>,
    /// RFC 3339.
    pub published: String,
    pub text: String,
    pub media: Vec<Media>,
    /// Who reshared it, if this is a reshare.
    pub reshared_by: Option<String>,
    /// Whether the resharer keeps and serves a copy of its media.
    pub resharer_hosts: bool,
    /// The directory it came from, in words, if it's on the node only because
    /// of one.
    pub found_through: Option<String>,
    /// What the owner may delete here (ADR 0019): their reshare, if this is
    /// one, or else their own post. `None` for anyone else's.
    pub deletable: Option<String>,
    /// For one of the owner's own posts, how many people's nodes said they
    /// reshared it (ADR 0029). `None` for anyone else's.
    pub resharers: Option<u32>,
    /// For one of the owner's own posts, how many people like it (ADR
    /// 0038). `None` for anyone else's.
    pub likes: Option<u32>,
    /// Whether the owner likes it.
    pub liked: bool,
    /// The owner's own reshare of it, if they reshared it: what deleting
    /// takes the reshare back.
    pub reshared: Option<String>,
    /// Whether it's an opened post (ADR 0039 §4): opened from an OSP code,
    /// its author not followed, and kept only while the owner looks at it.
    pub opened: bool,
    /// Search only: where its author is on the map, as for a person.
    pub regions: Vec<String>,
    /// For one of the owner's own, the communities it was to go to, and
    /// where it stands in each. None if it was to go to none.
    pub places: Option<Vec<PostInCommunity>>,
}

/// Someone who likes one of the owner's posts (ADR 0038).
pub struct Liker {
    pub identity: String,
    /// From the profile that came with the like. Not checked.
    pub name: String,
    /// When they liked it (RFC 3339).
    pub published: String,
}

/// Someone named in an Activity entry.
pub struct ActivityName {
    pub identity: String,
    /// Their name as they gave it; may be empty.
    pub name: String,
}

/// One entry in the owner's Activity (ADR 0038 §3). The app says it in
/// words; each opens what it's about.
pub struct ActivityItem {
    /// For `activity_read`.
    pub key: String,
    /// Its place: higher for a later change.
    pub seq: i64,
    /// When it last changed, in Unix milliseconds.
    pub at_ms: i64,
    pub read: bool,
    /// `reply`, `liked`, `reshared`, `followed`, `knows_you` or
    /// `reply_published`. About a community: `writer_offer`,
    /// `writer_suggested`, `membership_earned`, `community_no_node`,
    /// `community_no_room`, `community_stopped`, `leaving_undelivered` (no
    /// other node confirmed it), `leaving_few_confirmed` (fewer than 3 did),
    /// `community_replied`, `community_reacted`, `sponsor_asked` (somebody
    /// asks the owner), `post_not_confirmed`, and what came of asking for a
    /// sponsor: `sponsored`, `sponsored_waits` (it's placed once the owner
    /// says so), `sponsor_no`, `sponsor_cant`, `sponsor_busy` (they have
    /// another request of the owner's there), `sponsor_silent` (no answer in
    /// 14 days). `unknown` for one from a later node.
    pub kind: String,
    /// The post it's about, for all but `followed`, `knows_you` and those
    /// about a community as a whole.
    pub post: Option<String>,
    /// The start of the owner's post's text (`reply`, `liked`, `reshared`).
    pub post_text: String,
    /// The reply, for `reply` and `reply_published`. For `community_replied`
    /// and `community_reacted`, the owner's that was answered: none if their
    /// post was.
    pub reply: Option<String>,
    /// Who: the replier, the latest likers or resharers, the follower if
    /// their node is known for sure (else none), the person who says they
    /// know the owner, or the creator whose thread has the owner's reply.
    /// About a community: the moderator who made the offer, whom members
    /// suggested, who answered last, who asks for a sponsor, or who was
    /// asked.
    pub people: Vec<ActivityName>,
    /// How many like or reshared it, or answered it in a community; 1 for
    /// the rest.
    pub count: u32,
    /// The reply's text, or the note sent with "says they know you". For
    /// `community_replied` the start of what was said last, and for
    /// `community_reacted` of what the reactions are to.
    pub text: String,
    /// A reply waiting for the owner to let it in.
    pub waiting: bool,
    /// The node, for `followed` and `knows_you`.
    pub node: Option<String>,
    /// For those about a community.
    pub community: Option<ActivityCommunity>,
}

/// What an entry about a community says of it (ADR 0048 §5.7).
pub struct ActivityCommunity {
    pub id: String,
    pub name: Option<String>,
    /// In Unix milliseconds: for `writer_offer`, the last moment it can be
    /// accepted; for `post_not_confirmed`, until when it's shown.
    pub until_ms: Option<i64>,
    /// Nothing's left to do about it: the owner accepted the offer, or a
    /// moderator has recognized the one members suggested.
    pub done: bool,
}

/// A page of Activity, and how many entries are unread in all.
pub struct ActivityPage {
    pub entries: Vec<ActivityItem>,
    pub unread: u32,
    /// Another page follows: ask before the last entry's `seq`.
    pub more: bool,
}

/// A reply to a post (ADR 0028).
pub struct Reply {
    pub id: String,
    /// The post it answers.
    pub post: String,
    /// The replier's identity.
    pub identity: String,
    /// The name in the profile that came with it. Not checked.
    pub name: String,
    pub text: String,
    /// The date the replier gave it (RFC 3339).
    pub published: String,
    /// `published`, `hidden` or `request`.
    pub state: String,
    /// For a request, why it's there: "you don't follow them", say.
    pub why: Option<String>,
    /// Its place in the thread, to read on after it.
    pub seq: i64,
}

/// A post's replies, a page at a time.
pub struct Thread {
    /// `off`, `circle` or `network`. Only the owner's own posts say.
    pub policy: String,
    pub replies: Vec<Reply>,
    /// Another page follows: ask after the last reply's `seq`.
    pub more: bool,
    /// How many people like the post, as its creator's node says (ADR 0038).
    pub likes: u32,
    /// Whether the owner likes it, as their node has it.
    pub liked: bool,
}

/// One of the owner's replies to someone else's post, and where it stands.
pub struct SentReply {
    pub id: String,
    /// The post it answers.
    pub post: String,
    /// Whose post that is.
    pub creator: String,
    /// Empty once it's being deleted.
    pub text: String,
    pub published: String,
    /// `sending`, `published`, `awaiting_approval`, `not_published`,
    /// `closed`, `deleted`, `refused`, `gave_up` or `deleting`.
    pub status: String,
    /// Why the creator's node refused it, or why it's still being tried.
    pub error: Option<String>,
    /// While it's being sent: seconds until the next try.
    pub next_try_secs: Option<i64>,
}

pub struct Media {
    pub is_video: bool,
    pub blob: String,
    pub media_type: String,
    pub size: i64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: Option<u32>,
    pub thumbnail_blob: Option<String>,
    /// Whether the home node already has it, so playback can start at once.
    pub on_node: bool,
    /// Whether it has the still image, for a community's post. The lists
    /// show it then, and ask for nothing.
    pub still_on_node: Option<bool>,
}

/// A person's profile (ADR 0032), as the node holds it.
pub struct Profile {
    pub identity: String,
    pub name: String,
    pub summary: Option<String>,
    /// Links they give: shown, never checked.
    pub links: Vec<ProfileLinkEntry>,
    /// Their picture, a square WebP image, to show with `media_url`. A
    /// stranger's is fetched only then, without saying who looks.
    pub picture: Option<String>,
    /// Whether it's the owner's own profile.
    pub own: bool,
    pub followed: bool,
    /// Whether they're among the people the owner knows (ADR 0013).
    pub known: bool,
    /// How many of their posts, posts with photos or videos, and reshares
    /// the node holds.
    pub posts: i64,
    pub media: i64,
    pub reshares: i64,
    /// On the owner's own profile only: how many people follow them, and
    /// how many they follow. Nobody else's are known.
    pub followers: Option<i64>,
    pub following: Option<i64>,
    /// The node knows them only from a community, so there's no link to them
    /// to share.
    pub from_community: bool,
}

pub struct ProfileLinkEntry {
    pub name: String,
    /// An `https` URL.
    pub url: String,
}

/// One page of a person's posts, media or reshares.
pub struct ProfilePage {
    pub posts: Vec<Post>,
    /// What to pass as `before` for the next page, if there may be one.
    pub next: Option<String>,
}

/// The feed as last fetched, for when the node can't be reached.
pub struct SavedFeed {
    pub posts: Vec<Post>,
    /// RFC 3339.
    pub saved: String,
}

/// What the Universe may show (ADR 0033): one snapshot from the node, field
/// for field as `osp_proto::universe::Snapshot`.
pub struct UniverseSnapshot {
    /// Ask `since` this; it changes whenever anything else does.
    pub version: String,
    pub level: UniverseLevel,
    /// What it opens, as `universe`'s `region` names it: empty for the top.
    /// A group that's gone is answered by the one most of its people went
    /// to, named here.
    pub region: String,
    /// The regions above it, the top (empty) first: zooming out asks for
    /// the last of them (ADR 0034 §6).
    pub path: Vec<String>,
    /// Groups shown closed, each one light.
    pub groups: Vec<UniverseGroup>,
    /// The owner first, then the one stood at, then the nearest and most
    /// active.
    pub people: Vec<UniversePerson>,
    /// Public acts between people, newest first.
    pub lines: Vec<UniverseLine>,
    /// People the node knows who didn't fit.
    pub more_people: i64,
    pub machines: Vec<UniverseMachine>,
    pub network: Option<NetworkTotals>,
    /// Cells of the public sky, each many people drawn as one light.
    pub sky: Vec<SkyCell>,
}

/// Something the node did or saw (ADR 0036 §1), as
/// `osp_proto::universe::Event`, its kind's fields flattened: those its
/// kind doesn't have are none.
pub struct UniverseEvent {
    /// Rises with each new event and each one summed into: ask `since` the
    /// highest held. One summed into comes again with the same `first`.
    pub seq: u64,
    /// When it first and last happened, in seconds since 1970.
    pub first: u64,
    pub last: u64,
    /// How many times it happened in that while.
    pub count: u32,
    pub kind: EventKind,
    /// `found`: the machine whose list brought them, in words. `machine`:
    /// the machine, in words.
    pub words: Option<String>,
    /// `found`: how many people it brought.
    pub people: u32,
    /// `reshared`: who reshared.
    pub from: Option<String>,
    /// `reshared`, `fetched`, `served`: whose post, when the node can tell.
    pub author: Option<String>,
    pub post: Option<String>,
    /// `fetched`, `served`.
    pub bytes: u64,
    /// `fetched`: the resharer who sent it, only when listed as hosting it.
    pub host: Option<String>,
    /// `fetched`: a copy sent it, as the author's node couldn't be reached.
    pub kept_by_copy: bool,
    /// `fetched`: the author's own node sent most of it.
    pub from_author: bool,
    /// `machine`: it answered (true) or faded.
    pub met: bool,
}

/// The card "Share my Universe" shares (ADR 0039), from the node's own
/// allowlist: rounded totals, and a drawing that names only the people the
/// owner ticked.
pub struct ShareCard {
    pub people: i64,
    pub direct: i64,
    pub paths: i64,
    pub bytes_served: i64,
    /// The owner first, at the centre.
    pub points: Vec<CardPoint>,
    pub lines: Vec<CardLine>,
}

/// One point of a card's drawing, in the Universe's units.
pub struct CardPoint {
    pub x: f32,
    pub y: f32,
    /// 1 for a person, more for a group.
    pub people: u32,
    pub you: bool,
    /// Only for someone the owner ticked.
    pub name: Option<String>,
}

/// A line between two points, by their place in `points`.
pub struct CardLine {
    pub from: u32,
    pub to: u32,
}

/// "How are we connected?" (ADR 0037): the paths the node knows from its
/// owner to `identity`, nearest first. None means the node hasn't found a
/// connection, not that there is none.
pub struct Connection {
    pub identity: String,
    pub paths: Vec<ConnectionPath>,
    /// Everyone a path names, `identity` first.
    pub people: Vec<ConnectedPerson>,
    pub side: SideFrom,
    /// `asked`: how many people their node named who vouched for them.
    pub vouches: u32,
}

/// One path, nearest hop first: the first from the owner.
pub struct ConnectionPath {
    pub hops: Vec<PathHop>,
}

/// One hop, from whoever the hop before reached, to `identity`.
pub struct PathHop {
    pub identity: String,
    pub how: HopKind,
    /// `gap`: how many steps it covers; 1 for the rest.
    pub steps: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HopKind {
    /// Known: the owner follows them.
    Follows,
    /// Known: the owner knows them.
    Knows,
    /// Signed: the one before reshared them.
    Reshared,
    /// Signed: the one before credited them with finding a post early.
    CreditedEarly,
    /// A gap: the node of the one before placed them within `steps` of its
    /// owner. Nobody inside is named.
    Gap,
}

pub struct ConnectedPerson {
    pub identity: String,
    pub name: Option<String>,
    /// Where they are on the map, as search gives it; none if the node
    /// doesn't hold them.
    pub regions: Vec<String>,
}

/// Where the paths through someone's side came from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SideFrom {
    /// From when they replied to the owner.
    Replied,
    /// Their node was asked who vouched for them.
    Asked,
    /// Their node was asked and didn't answer.
    NoAnswer,
    /// Their node wasn't asked.
    NotAsked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Found,
    Reshared,
    Fetched,
    Served,
    Machine,
}

/// The owner's answer to an emerging group (ADR 0046 §3.3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GroupChoice {
    /// Marked only, until communities can be founded from it.
    Interested,
    /// Hidden for 7 days.
    Later,
    /// Hidden until taken back.
    No,
}

/// One page of Discover: groups, or the dismissed ones, and whether
/// there's a next page.
pub struct DiscoverPage {
    pub groups: Vec<DiscoverGroup>,
    pub dismissed: Vec<DismissedGroup>,
    pub more: bool,
}

/// An emerging group under an `@-` tag, as this node sees it. A local
/// observation: it names no community and nobody a member.
pub struct DiscoverGroup {
    /// Local to this node, for `answer_group`.
    pub handle: u64,
    /// The tag as most of its posts spell it, without `@-`.
    pub tag: String,
    /// How many people this node sees in it.
    pub people: u32,
    /// Those who could found it, people the owner follows first.
    pub founders: Vec<FoundPerson>,
    /// A few of its other people.
    pub members: Vec<FoundPerson>,
    /// Its newest posts under the tag.
    pub posts: Vec<Post>,
    /// Different days with activity in it, in the last 30.
    pub days: u32,
    pub answer: Option<GroupChoice>,
}

/// A group answered No, for taking it back.
pub struct DismissedGroup {
    pub record: u64,
    pub tag: String,
    pub people: u32,
    pub members: Vec<FoundPerson>,
    /// When it was answered No (RFC 3339).
    pub at: String,
}

/// What lights up on the map (ADR 0035 §1). People alone is none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UniverseLayer {
    /// Where recent public posts are.
    Posts,
    /// Where recent public video is.
    Video,
    /// Where reshares are spreading.
    Shared,
}

/// How close the camera is (ADR 0034's zoom bands).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UniverseLevel {
    Universe,
    Galaxy,
    Cluster,
    Local,
    Close,
}

/// A group of the tree, drawn as one light; opened with `g:` and its ID.
pub struct UniverseGroup {
    pub id: u64,
    pub parent: Option<u64>,
    /// For a group new since the last grouping, the one it split from.
    pub from: Option<u64>,
    /// Everyone in it, at any depth.
    pub people: u32,
    /// 0 to 100.
    pub bright: u8,
    /// With a layer lit: its people's recent items of that kind.
    pub lit: u32,
    pub x: f32,
    pub y: f32,
}

/// Many people of the public sky as one light; opened with
/// `sky:level/x/y`. Not a group: its people aren't related.
pub struct SkyCell {
    pub level: u8,
    pub x: u32,
    pub y: u32,
    pub people: u32,
    /// Those of them with public posts lately.
    pub creators: u32,
    /// With a layer lit: its people's recent items of that kind.
    pub lit: u32,
    /// Its centre.
    pub at_x: f32,
    pub at_y: f32,
}

pub struct UniversePerson {
    pub identity: String,
    pub name: String,
    /// Their profile picture's blob, for `media_url`.
    pub picture: Option<String>,
    /// Steps from the owner: 0 the owner, 1 their circle, 2 whom their
    /// circle reshared, 3 their gathered side; none for anyone else.
    pub step: Option<u8>,
    pub followed: bool,
    /// Among the people the owner knows.
    pub known: bool,
    /// The directory they came from, in words, if only because of one.
    pub found_through: Option<String>,
    pub posts: i64,
    pub media: i64,
    pub reshares: i64,
    /// The day of their newest post or reshare (`YYYY-MM-DD`, UTC).
    pub last_post: Option<String>,
    /// Where they are: placed by their lines, or in the public sky. The
    /// owner is at the centre.
    pub x: f32,
    pub y: f32,
    /// The group they're directly in; none in the sky.
    pub group: Option<u64>,
    /// 0 to 100.
    pub bright: u8,
    /// With a layer lit: their own recent items of that kind.
    pub lit: u32,
}

/// A public act between two people, each by their place in `people`.
pub struct UniverseLine {
    pub kind: LineKind,
    pub from: u32,
    pub to: u32,
    /// How many within 90 days.
    pub count: u32,
    /// The newest's day (`YYYY-MM-DD`, UTC).
    pub last: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// `from` reshared one of `to`'s posts.
    Reshared,
    /// `from`, a post's author, credited `to` with finding it early.
    CreditedEarly,
}

/// A machine, by its name in words: never beside a person.
pub struct UniverseMachine {
    pub words: String,
    pub state: MachineState,
    pub directory: bool,
    pub activity: ActivityBand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MachineState {
    HeardOf,
    Met,
    AnsweredLately,
    Faded,
}

/// Recent machine-protocol interaction with the node, in bands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityBand {
    None,
    Some,
    ALot,
}

/// The owner's own totals.
pub struct NetworkTotals {
    pub posts_hosted: i64,
    pub bytes_served: i64,
    pub people_found: i64,
}

#[derive(Clone, Copy)]
pub enum PostStage {
    /// Sending files to the node.
    Sending,
    /// Lost contact with the node; trying again.
    Waiting,
    /// The node is transcoding and publishing.
    Processing,
    Done,
    Failed,
}

#[derive(Clone)]
pub struct PostProgress {
    pub stage: PostStage,
    pub sent: i64,
    pub total: i64,
    /// The new post's ID when done, or what went wrong.
    pub message: Option<String>,
    /// When failed: the post is kept on the phone, to try again
    /// (`continue_post`) or discard.
    pub kept: bool,
    /// When failed: it gave up after a long time without contact with the
    /// node.
    pub no_contact: bool,
}

/// Whether the node answers (`check_node`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NodeAnswer {
    /// It does, whatever it says.
    Answered,
    /// It does, but doesn't know this phone any more.
    NotPaired,
    /// It can't be reached, or says nothing.
    NoAnswer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnsentStage {
    /// The node doesn't have it: it never arrived, or was dropped after a
    /// day untouched. Carrying on starts it over.
    Unknown,
    /// Part of it is on the node; carrying on sends the rest.
    Receiving,
    /// The node has all of it and is preparing it; it can't be stopped.
    Preparing,
    /// The node published it. The phone has forgotten it.
    Posted,
    /// The node couldn't publish it.
    Failed,
}

/// How far a post that didn't finish sending got, by the node's account.
#[derive(Clone)]
pub struct UnsentStatus {
    pub stage: UnsentStage,
    /// While receiving: bytes the node has, of `total`.
    pub received: i64,
    pub total: i64,
    /// The post's ID once posted, or why it failed.
    pub message: Option<String>,
}

/// A post that didn't finish sending, kept on the phone until the node
/// publishes it or the owner discards it.
pub struct UnsentPost {
    pub text: String,
    pub files: Vec<UnsentFile>,
    /// When it was started (RFC 3339).
    pub started: String,
    /// The communities it goes to as well.
    pub communities: Option<Vec<String>>,
}

pub struct UnsentFile {
    pub path: String,
    pub size: i64,
}

impl OspApp {
    /// Starts the client. `dir` is the app's private data directory, and
    /// `device_key` the key the app keeps in the phone's secure storage.
    pub async fn open(dir: String, device_key: String) -> Result<OspApp> {
        let dir = PathBuf::from(dir);
        logging::init(&dir);
        tracing::info!("app starting");
        let key = device_key_from_hex(&device_key)?;
        let client = Client::open_with_key(&dir, key, ClientOptions::default()).await?;
        Ok(OspApp {
            client,
            dir,
            stop_post: Mutex::new(None),
            hide: Mutex::new(None),
            relays_checked: Mutex::new(None),
        })
    }

    #[frb(sync)]
    pub fn device_id(&self) -> String {
        self.client.device_id().to_string()
    }

    #[frb(sync)]
    pub fn paired_node(&self) -> Option<NodeInfo> {
        self.client.pairing().map(node_info)
    }

    pub async fn pair(&self, ticket: String, device_name: String) -> Result<NodeInfo> {
        Ok(node_info(self.client.pair(&ticket, &device_name).await?))
    }

    /// Forgets the node on this phone. Unpair it on the node too
    /// (`osp unpair`) to revoke its access.
    pub async fn forget(&self) -> Result<()> {
        self.client.forget().await
    }

    /// Whether the node answers, for the check in the background. Fails on
    /// a fault of the app's own, which says nothing of the node.
    pub async fn check_node(&self) -> Result<NodeAnswer> {
        Ok(match self.client.check_node().await? {
            NodeCheck::Answered => NodeAnswer::Answered,
            NodeCheck::NotPaired => NodeAnswer::NotPaired,
            NodeCheck::NoAnswer(why) => {
                tracing::warn!("the node didn't answer a check in the background: {why}");
                NodeAnswer::NoAnswer
            }
        })
    }

    pub async fn status(&self) -> Result<NodeStatus> {
        let ClientResponse::Status(s) = self.client.request(&ClientRequest::Status).await? else {
            bail!("unexpected reply to Status");
        };
        let relays_due = {
            let mut checked = self.relays_checked.lock().unwrap();
            let due = checked.is_none_or(|at| at.elapsed() >= RELAYS_CHECK_EVERY);
            if due {
                *checked = Some(Instant::now());
            }
            due
        };
        if relays_due {
            if let Err(e) = self.client.update_relays().await {
                tracing::warn!("couldn't ask the node which relays its phones use: {e:#}");
            }
        }
        let conn = self.client.connection_info().await;
        Ok(NodeStatus {
            name: s.name,
            version: s.version,
            uptime_secs: s.uptime_secs as i64,
            follows: s.follows as u32,
            followers: s.followers as u32,
            devices: s.devices as u32,
            disk_free_bytes: s.disk_free_bytes.map(|b| b as i64),
            relay_connected: s.relay.is_some(),
            problems: s.problems,
            path: conn
                .as_ref()
                .map(|c| c.path.clone())
                .unwrap_or_else(|| "none".to_string()),
            rtt_ms: conn.and_then(|c| c.rtt_ms).map(|r| r as u32),
            trust_requests: s.trust_requests as u32,
            reply_requests: s.reply_requests as u32,
            activity_unread: s.activity_unread.min(u32::MAX as u64) as u32,
            community_activity_unread: s.community_activity_unread.min(u32::MAX as u64) as u32,
            over_tor: s.tor.is_some(),
            tor_starting: s.tor.as_ref().is_some_and(|t| !t.dialled),
            hosted_posts: s.shared.posts as u32,
            served_lately_bytes: s.served_lately_bytes as i64,
            space_bytes: s.space_bytes as i64,
            carrier: s.carrier.map(|c| carrier_state(*c)),
            looked_for_people: s.directories_answered_secs_ago.is_some(),
            max_video_secs: s.max_video_secs.map(|s| s.min(u32::MAX as u64) as u32),
        })
    }

    /// `items` as posts, less those the hide list holds.
    fn shown(&self, items: Vec<FeedItem>) -> Vec<Post> {
        let hide = self.hide.lock().unwrap();
        items
            .into_iter()
            .filter(|i| !hide.as_ref().is_some_and(|h| h.hides(i)))
            .map(post)
            .collect()
    }

    /// One post, unless the hide list holds it.
    fn one(&self, item: FeedItem) -> Result<Post> {
        if self
            .hide
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|h| h.hides(&item))
        {
            bail!("the project's hide list holds this post");
        }
        Ok(post(item))
    }

    pub async fn feed(&self, limit: u32) -> Result<Vec<Post>> {
        Ok(self.shown(self.client.feed(limit).await?))
    }

    /// Looks through the posts and profiles the node has received. Nothing
    /// leaves the node.
    pub async fn search(&self, words: String, limit: u32) -> Result<Found> {
        let (people, posts) = self.client.search(&words, limit).await?;
        Ok(Found {
            people: people.into_iter().map(found_person).collect(),
            posts: self.shown(posts),
        })
    }

    /// What a tap on a group or a sky cell opens (ADR 0035 §2): its people,
    /// newest post first, and their posts, newest first. `region` is `g:`
    /// or `sky:`. Nothing leaves the node.
    pub async fn region_items(&self, region: String, limit: u32) -> Result<Found> {
        let (people, posts) = self.client.region_items(&region, limit).await?;
        Ok(Found {
            people: people.into_iter().map(found_person).collect(),
            posts: self.shown(posts),
        })
    }

    /// Everyone the node holds a profile of: those it follows and those
    /// directories brought, newest post first. Nothing leaves the node.
    pub async fn people(&self, limit: u32) -> Result<Vec<FoundPerson>> {
        let people = self.client.people(limit).await?;
        Ok(people.into_iter().map(found_person).collect())
    }

    /// One page of Discover's emerging groups (ADR 0046 §3.5), counted
    /// from 0, or with `dismissed` of the groups answered No. Built on the
    /// node from what it holds: asking sends nothing to any other node.
    pub async fn emerging_groups(&self, dismissed: bool, page: u32) -> Result<DiscoverPage> {
        let (groups, dismissed, more) = self.client.emerging_groups(dismissed, page).await?;
        Ok(DiscoverPage {
            groups: groups
                .into_iter()
                .map(|g| DiscoverGroup {
                    handle: g.handle,
                    tag: g.tag,
                    people: g.people,
                    founders: g.founders.into_iter().map(found_person).collect(),
                    members: g.members.into_iter().map(found_person).collect(),
                    posts: self.shown(g.posts),
                    days: g.days,
                    answer: g.answer.map(|a| match a {
                        GroupAnswer::Interested => GroupChoice::Interested,
                        GroupAnswer::Later => GroupChoice::Later,
                        GroupAnswer::No => GroupChoice::No,
                    }),
                })
                .collect(),
            dismissed: dismissed
                .into_iter()
                .map(|d| DismissedGroup {
                    record: d.record,
                    tag: d.tag,
                    people: d.people,
                    members: d.members.into_iter().map(found_person).collect(),
                    at: d.at,
                })
                .collect(),
            more,
        })
    }

    /// The owner's answer to the emerging group `handle`, or none to take
    /// it back. Kept on the node; it sends nothing.
    pub async fn answer_group(&self, handle: u64, answer: Option<GroupChoice>) -> Result<()> {
        let answer = answer.map(|a| match a {
            GroupChoice::Interested => GroupAnswer::Interested,
            GroupChoice::Later => GroupAnswer::Later,
            GroupChoice::No => GroupAnswer::No,
        });
        self.client.answer_group(handle, answer).await
    }

    /// Takes back a No by its record, for a group that may be gone.
    pub async fn take_back_group(&self, record: u64) -> Result<()> {
        self.client.take_back_group(record).await
    }

    /// What the Universe may show (ADR 0033), built on the node from what
    /// it already knows: asking sends nothing to any other node. `region`
    /// is what it opens (ADR 0034 §6): none or empty for the top, `g:<id>`
    /// a group, `p:<identity>` standing at someone, `sky:<l>/<x>/<y>` a
    /// cell of the sky. `lit` lights up where that kind of item is (ADR
    /// 0035 §1); none shows people alone. With `since` the version the app
    /// holds, none means it's unchanged.
    pub async fn universe(
        &self,
        region: Option<String>,
        lit: Option<UniverseLayer>,
        since: Option<String>,
    ) -> Result<Option<UniverseSnapshot>> {
        let lit = lit.map(|l| match l {
            UniverseLayer::Posts => universe::Layer::Posts,
            UniverseLayer::Video => universe::Layer::Video,
            UniverseLayer::Shared => universe::Layer::Shared,
        });
        Ok(self
            .client
            .universe(region, lit, since)
            .await?
            .map(universe))
    }

    /// What the node did or saw lately (ADR 0036 §1), oldest first: those
    /// after `since`, the highest `seq` held, or the last day's with none.
    /// Answered by the node alone.
    pub async fn universe_events(&self, since: Option<u64>) -> Result<Vec<UniverseEvent>> {
        let events = self.client.universe_events(since).await?;
        Ok(events.into_iter().map(universe_event).collect())
    }

    /// The card "Share my Universe" shares (ADR 0039), naming only the
    /// people in `named`, whom the owner ticked, and only if it draws them.
    pub async fn share_card(&self, named: Vec<String>) -> Result<ShareCard> {
        let named = named
            .iter()
            .map(|n| n.parse())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let c = self.client.share_card(named).await?;
        let count = |n: u64| n.min(i64::MAX as u64) as i64;
        Ok(ShareCard {
            people: count(c.people),
            direct: count(c.direct),
            paths: count(c.paths),
            bytes_served: count(c.bytes_served),
            points: c
                .points
                .into_iter()
                .map(|p| CardPoint {
                    x: p.at[0],
                    y: p.at[1],
                    people: p.people,
                    you: p.you,
                    name: p.name,
                })
                .collect(),
            lines: c
                .lines
                .into_iter()
                .map(|[from, to]| CardLine { from, to })
                .collect(),
        })
    }

    /// "How are we connected?" (ADR 0037), for the owner's own tap only:
    /// the node may ask `identity`'s node once who vouched for them, from a
    /// throwaway key, and can take most of a minute.
    pub async fn how_connected(&self, identity: String) -> Result<Connection> {
        let c = self.client.how_connected(identity.parse()?).await?;
        let (side, vouches) = match c.side {
            connected::SideFrom::Replied => (SideFrom::Replied, 0),
            connected::SideFrom::Asked { vouches } => (SideFrom::Asked, vouches),
            connected::SideFrom::NoAnswer => (SideFrom::NoAnswer, 0),
            connected::SideFrom::NotAsked => (SideFrom::NotAsked, 0),
        };
        Ok(Connection {
            identity: c.actor.to_string(),
            paths: c
                .paths
                .into_iter()
                .map(|p| ConnectionPath {
                    hops: p.hops.into_iter().map(path_hop).collect(),
                })
                .collect(),
            people: c
                .people
                .into_iter()
                .map(|p| ConnectedPerson {
                    identity: p.actor.to_string(),
                    name: p.name,
                    regions: p.regions,
                })
                .collect(),
            side,
            vouches,
        })
    }

    /// The last top snapshot fetched, to show before the node answers.
    #[frb(sync)]
    pub fn saved_universe(&self) -> Option<UniverseSnapshot> {
        self.client.cached_universe().map(universe)
    }

    /// One person's profile, the owner's own too, and what the node holds
    /// of them. Nothing leaves the node.
    pub async fn profile(&self, identity: String) -> Result<Profile> {
        let info = self.client.profile(identity.parse()?).await?;
        Ok(self.profile_of(info))
    }

    /// One page of someone's `posts`, `media` or `reshares` that the node
    /// holds, newest first: those before `before`, or the newest with none.
    pub async fn profile_items(
        &self,
        identity: String,
        kind: String,
        before: Option<String>,
        limit: u32,
    ) -> Result<ProfilePage> {
        let kind = match kind.as_str() {
            "posts" => ProfileItemKind::Posts,
            "media" => ProfileItemKind::Media,
            "reshares" => ProfileItemKind::Reshares,
            _ => bail!("no such list: {kind:?}"),
        };
        let before = before.map(|b| b.parse()).transpose()?;
        let (items, next) = self
            .client
            .profile_items(identity.parse()?, kind, before, limit)
            .await?;
        Ok(ProfilePage {
            posts: self.shown(items),
            next: next.map(|n| n.to_string()),
        })
    }

    /// Publishes the owner's profile. `photo`, a file on this phone shrunk
    /// to about 1,024 px, becomes the new picture; without one,
    /// `remove_picture` takes the picture off, or else it stays. The picture
    /// is public, as the name is.
    pub async fn set_profile(
        &self,
        name: String,
        summary: Option<String>,
        links: Vec<ProfileLinkEntry>,
        photo: Option<String>,
        remove_picture: bool,
    ) -> Result<Profile> {
        let picture = match (photo, remove_picture) {
            (Some(path), _) => ProfilePicture::Photo(PathBuf::from(path)),
            (None, true) => ProfilePicture::Remove,
            (None, false) => ProfilePicture::Keep,
        };
        let links = links
            .into_iter()
            .map(|l| ProfileLink {
                name: l.name,
                value: l.url,
            })
            .collect();
        let summary = summary.filter(|s| !s.trim().is_empty());
        let info = self
            .client
            .set_profile(name.trim(), summary.as_deref(), links, picture)
            .await?;
        Ok(self.profile_of(info))
    }

    #[frb(sync)]
    pub fn saved_feed(&self) -> Option<SavedFeed> {
        self.client.cached_feed().map(|f| SavedFeed {
            posts: self.shown(f.items),
            saved: f.saved,
        })
    }

    /// A URL on this phone that serves a blob from the home node.
    pub async fn media_url(&self, blob: String, media_type: String) -> Result<String> {
        let blob: BlobHash = blob.parse()?;
        self.client.media_url(&blob, &media_type).await
    }

    /// `media_url`, for a file of a post in a community: the node gets one
    /// it lacks from that community's nodes, and nobody else hears of it.
    pub async fn community_media_url(
        &self,
        id: String,
        blob: String,
        media_type: String,
    ) -> Result<String> {
        let (community, blob) = (community_id(&id)?, blob.parse()?);
        self.client
            .media_url_in(Some(&community), &blob, &media_type)
            .await
    }

    /// `wait_for_media`, for a file of a post in a community.
    pub async fn wait_for_community_media(&self, id: String, blob: String) -> Result<()> {
        let (community, blob) = (community_id(&id)?, blob.parse()?);
        self.client.wait_for_media_in(Some(community), &blob).await
    }

    /// Waits until the node has the start of a blob, asking it to fetch
    /// the blob if it hasn't, so a player can start on it. The rest
    /// reaches the player as it arrives.
    pub async fn wait_for_media(&self, blob: String) -> Result<()> {
        let blob: BlobHash = blob.parse()?;
        self.client.wait_for_media(&blob).await
    }

    /// Posts text with photos or videos from this phone, reporting progress.
    /// It carries on after short breaks in the connection; if it fails, the
    /// post is usually kept (`pending_post`) to try again.
    pub async fn post(
        &self,
        text: String,
        files: Vec<String>,
        sink: StreamSink<PostProgress>,
    ) -> Result<()> {
        let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
        let sending = self.client.post_with(text, &files, report_to(sink.clone()));
        self.run_post(sending, sink).await;
        Ok(())
    }

    /// `post`, for a post that goes to `communities` as well (Doc 46, R4).
    /// They go to the node with it, and it says how each goes with the post
    /// (`Post.places`).
    pub async fn post_in_communities(
        &self,
        text: String,
        files: Vec<String>,
        communities: Vec<String>,
        sink: StreamSink<PostProgress>,
    ) -> Result<()> {
        let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
        let communities = communities
            .iter()
            .map(|id| community_id(id))
            .collect::<Result<_>>()?;
        let sending = self
            .client
            .post_in(text, &files, communities, report_to(sink.clone()));
        self.run_post(sending, sink).await;
        Ok(())
    }

    /// Where the owner may post: for a new post, or for their `post` that's
    /// out already. Fails on a node from before this question.
    pub async fn community_destinations(
        &self,
        post: Option<String>,
    ) -> Result<Vec<CommunityDestination>> {
        let request = ClientRequest::CommunityDestinations {
            post: post.as_deref().map(object_id).transpose()?,
        };
        let ClientResponse::CommunityDestinations { communities } =
            self.client.request(&request).await?
        else {
            bail!("unexpected reply to CommunityDestinations");
        };
        Ok(communities
            .into_iter()
            .map(|to| CommunityDestination {
                id: to.community.to_string(),
                name: community_name(to.name, &to.community),
                may: to.may.into(),
                profile: to.profile.into(),
            })
            .collect())
    }

    /// Where the owner's `post` stands now in each community it was to go
    /// to.
    pub async fn post_places(&self, post: String) -> Result<Vec<PostInCommunity>> {
        let request = ClientRequest::Show {
            id: object_id(&post)?,
        };
        let ClientResponse::Item { item } = self.client.request(&request).await? else {
            bail!("unexpected reply to Show");
        };
        Ok(item.places.into_iter().map(Into::into).collect())
    }

    /// Asks for the owner's `post` to be placed in a community, or put back
    /// there.
    pub async fn community_place(&self, id: String, post: String) -> Result<()> {
        let request = ClientRequest::CommunityPlace {
            community: community_id(&id)?,
            post: object_id(&post)?,
        };
        match self.client.request(&request).await? {
            ClientResponse::Placed { .. } | ClientResponse::PlacementWaits { .. } => Ok(()),
            _ => bail!("unexpected reply to CommunityPlace"),
        }
    }

    /// Takes back what was asked and isn't there yet. Fails if the node has
    /// placed it meanwhile.
    pub async fn community_dont_place(&self, id: String, post: String) -> Result<()> {
        self.ok(ClientRequest::CommunityPlaceCancel {
            community: community_id(&id)?,
            post: object_id(&post)?,
        })
        .await
    }

    /// Takes the owner's post out of a community. The thread stays there.
    pub async fn community_take_out(&self, id: String, post: String) -> Result<()> {
        self.ok(ClientRequest::CommunityWithdraw {
            community: community_id(&id)?,
            post: object_id(&post)?,
        })
        .await?;
        self.forget_read(&post);
        Ok(())
    }

    /// The post that didn't finish sending, if any: one that failed, or was
    /// stopped when the app was.
    #[frb(sync)]
    pub fn pending_post(&self) -> Option<UnsentPost> {
        self.client.pending_post().map(|p| UnsentPost {
            text: p.content,
            files: p
                .files
                .into_iter()
                .map(|f| UnsentFile {
                    path: f.path.to_string_lossy().into_owned(),
                    size: f.size as i64,
                })
                .collect(),
            started: p.started,
            communities: match p.communities.is_empty() {
                true => None,
                false => Some(p.communities.iter().map(ToString::to_string).collect()),
            },
        })
    }

    /// Asks the node how far the pending post got, without sending any of
    /// it: `None` if no post is pending. One the node published is
    /// forgotten on the phone. Fails on a node from before this question.
    pub async fn unsent_status(&self) -> Result<Option<UnsentStatus>> {
        use osp_client::osp_proto::rpc::UploadStatus;
        let Some(status) = self.client.pending_post_status().await? else {
            return Ok(None);
        };
        let at = |stage| UnsentStatus {
            stage,
            received: 0,
            total: 0,
            message: None,
        };
        Ok(Some(match status {
            UploadStatus::Unknown => at(UnsentStage::Unknown),
            UploadStatus::Receiving { received, total } => UnsentStatus {
                received: received as i64,
                total: total as i64,
                ..at(UnsentStage::Receiving)
            },
            UploadStatus::Preparing => at(UnsentStage::Preparing),
            UploadStatus::Posted { id } => UnsentStatus {
                message: Some(id.to_string()),
                ..at(UnsentStage::Posted)
            },
            UploadStatus::Failed { reason } => UnsentStatus {
                message: Some(reason),
                ..at(UnsentStage::Failed)
            },
        }))
    }

    /// Carries on sending the pending post where it stopped.
    pub async fn continue_post(&self, sink: StreamSink<PostProgress>) -> Result<()> {
        let sending = self.client.continue_post(report_to(sink.clone()));
        self.run_post(sending, sink).await;
        Ok(())
    }

    /// Stops the post being sent, if any, and discards the pending post on
    /// the phone and the node. Whether the node answered: if it didn't, and
    /// has all of the post, it publishes it. Fails with the node's reason if
    /// it's too late: the node is preparing the post, or published it.
    pub async fn discard_post(&self) -> Result<bool> {
        let stop = self
            .stop_post
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(stop) = stop {
            let _ = stop.send(());
        }
        self.client.discard_post().await
    }

    /// Deletes one of the owner's posts or reshares, by `Post::deletable`
    /// (ADR 0019). It can't be undone: the app waits before calling this.
    pub async fn delete_post(&self, id: String) -> Result<()> {
        let post: ObjectId = id.parse()?;
        self.client
            .request(&ClientRequest::Delete { id: post })
            .await?;
        self.forget_read(&id);
        Ok(())
    }

    /// Reshares a post; with `host`, the node also keeps and serves its media.
    pub async fn reshare(&self, post_id: String, host: bool) -> Result<()> {
        let id: ObjectId = post_id.parse()?;
        self.client
            .request(&ClientRequest::Reshare { id, host })
            .await?;
        Ok(())
    }

    /// Follows someone by their follow ticket (`OSP1...`).
    pub async fn follow(&self, ticket: String) -> Result<()> {
        self.client
            .request(&ClientRequest::Follow { ticket })
            .await?;
        Ok(())
    }

    /// Follows someone a search found, by their identity. The node asks their
    /// own node before anything of theirs reaches the feed.
    pub async fn follow_person(&self, identity: String) -> Result<()> {
        let actor = identity.parse()?;
        self.client
            .request(&ClientRequest::FollowPerson { actor })
            .await?;
        Ok(())
    }

    /// Stops following someone, whether or not the node has reached theirs.
    pub async fn unfollow(&self, identity: String) -> Result<()> {
        let actor = identity.parse()?;
        self.client
            .request(&ClientRequest::Unfollow { actor })
            .await?;
        Ok(())
    }

    /// Blocks a person (`account`, by identity), a post (`post`, by ID) or
    /// a file (`file`, by hash) on the node (ADR 0042 §5): it drops what it
    /// holds of it and won't fetch, serve or show it. Nobody is told.
    pub async fn block(&self, kind: String, id: String) -> Result<()> {
        let target = block_target(&kind, &id)?;
        self.client
            .request(&ClientRequest::Block { target })
            .await?;
        // The node leaves them out of its answers, and these were before.
        if let Err(e) = self.client.read_lately().forget() {
            tracing::warn!("couldn't forget what was read: {e:#}");
        }
        Ok(())
    }

    /// Undoes a block.
    pub async fn unblock(&self, kind: String, id: String) -> Result<()> {
        let target = block_target(&kind, &id)?;
        self.client
            .request(&ClientRequest::Unblock { target })
            .await?;
        Ok(())
    }

    /// What the owner blocked, newest first.
    pub async fn blocks(&self) -> Result<Vec<BlockedThing>> {
        let ClientResponse::Blocks { blocks } = self.client.request(&ClientRequest::Blocks).await?
        else {
            bail!("unexpected reply to Blocks");
        };
        Ok(blocks
            .into_iter()
            .map(|b| {
                let (kind, id) = match b.target {
                    BlockTarget::Account { actor } => ("account", actor.to_string()),
                    BlockTarget::Post { id } => ("post", id.to_string()),
                    BlockTarget::File { hash } => ("file", hash.to_string()),
                };
                BlockedThing {
                    kind: kind.into(),
                    id,
                    // By their ID, as they're shown in a community.
                    name: match b.target {
                        BlockTarget::Account { actor } => b.name.or_else(|| Some(no_name(&actor))),
                        _ => b.name,
                    },
                    since: b.since,
                }
            })
            .collect())
    }

    /// The project's hide list on the node (ADR 0042 §6). Checks the list
    /// the node applies against the project's key, built into the app, and
    /// from then on hides what it holds too.
    pub async fn hide_list(&self) -> Result<HideListState> {
        let ClientResponse::HideList { info } =
            self.client.request(&ClientRequest::HideList).await?
        else {
            bail!("unexpected reply to HideList");
        };
        let listed = match (&info.signed, info.on) {
            (Some(signed), true) => match SignedList::from_json(signed.as_bytes())
                .and_then(|s| s.verify(&project_key()))
            {
                Ok(list) => Some(Listed::new(&list)),
                Err(e) => {
                    tracing::warn!("the node's hide list didn't check out here: {e:#}");
                    None
                }
            },
            _ => None,
        };
        let checked = listed.is_some();
        let mut spared: std::collections::HashSet<PublicKey> =
            info.exceptions.iter().map(|e| e.actor).collect();
        if let Some(pairing) = self.client.pairing() {
            spared.insert(pairing.identity);
        }
        *self.hide.lock().unwrap() = listed.map(|listed| Hider { listed, spared });
        Ok(HideListState {
            in_use: info.on,
            has_key: info.key.is_some(),
            number: info.seq.map(|n| n.min(u32::MAX as u64) as u32),
            signed: info.published,
            entries: info.entries.map(|n| n.min(u32::MAX as u64) as u32),
            fetched: info.fetched,
            checked,
            exceptions: info
                .exceptions
                .into_iter()
                .map(|e| HideExceptionPerson {
                    identity: e.actor.to_string(),
                    name: e.name.unwrap_or_else(|| e.actor.fmt_short().to_string()),
                })
                .collect(),
        })
    }

    /// Answers whether to use the list, or changes the answer. Off, all it
    /// hid comes back; on, the node fetches it soon.
    pub async fn set_hide_list(&self, in_use: bool) -> Result<HideListState> {
        self.client
            .request(&ClientRequest::SetHideList { on: in_use })
            .await?;
        self.hide_list().await
    }

    /// Stops the list hiding `identity`'s posts, or with `except` false
    /// takes that back. Their listed files may then be fetched for the
    /// owner, but the node never passes them on.
    pub async fn hide_exception(&self, identity: String, except: bool) -> Result<HideListState> {
        let actor = identity.parse()?;
        self.client
            .request(&ClientRequest::HideException { actor, except })
            .await?;
        self.hide_list().await
    }

    /// Changes how the node carries for others (ADR 0043 §8). Each one
    /// left out stays as it is. `monthly_gb` and `data_cap_gb` take 0 for
    /// no limit.
    #[allow(clippy::too_many_arguments)]
    pub async fn set_carrying(
        &self,
        paused: Option<bool>,
        metered: Option<bool>,
        jobs: Option<u32>,
        upload_share: Option<u32>,
        upload_mbps: Option<u32>,
        monthly_gb: Option<u32>,
        data_cap_gb: Option<u32>,
    ) -> Result<()> {
        let upload_share = upload_share
            .map(|p| {
                u8::try_from(p).map_err(|_| anyhow::anyhow!("the share goes up to 100 percent"))
            })
            .transpose()?;
        self.client
            .request(&ClientRequest::SetCarrying {
                paused,
                metered,
                jobs: jobs.map(|j| j as usize),
                upload_share,
                upload_mbps: upload_mbps.map(u64::from),
                monthly_gb: monthly_gb.map(u64::from),
                data_cap_gb: data_cap_gb.map(u64::from),
            })
            .await?;
        Ok(())
    }

    /// The owner's answer on whether the hops the node picks may see its
    /// internet address: yes, its own video goes through them; no, through
    /// relays.
    pub async fn set_hops(&self, yes: bool) -> Result<()> {
        self.client.request(&ClientRequest::SetHops { yes }).await?;
        Ok(())
    }

    /// The communities the node subscribes to, as it answers for its owner
    /// (Doc 44, R2), and those she left that aren't done with.
    pub async fn community_subscriptions(&self) -> Result<CommunityList> {
        let ClientResponse::Subscriptions {
            subscriptions,
            leavings,
        } = self
            .client
            .request(&ClientRequest::CommunitySubscriptions)
            .await?
        else {
            bail!("unexpected reply to CommunitySubscriptions");
        };
        Ok(CommunityList {
            subscriptions: subscriptions.into_iter().map(CommunitySub::from).collect(),
            leavings: leavings.into_iter().map(CommunityLeft::from).collect(),
        })
    }

    /// Reads a community's code: its ID, then the media endpoints of up to 8
    /// nodes to reach it through, apart by spaces, one named twice counted
    /// once. Or a link to it, or to something in it (Doc 46, R6). Nothing is
    /// sent. It fails with what's wrong with the code.
    pub async fn community_code(&self, code: String) -> Result<CommunityCode> {
        let link = community_in(&code)?;
        Ok(CommunityCode {
            id: link.community.to_string(),
            nodes: link.from.iter().map(EndpointId::to_string).collect(),
            post: link.post.map(|id| id.to_string()),
            reply: link.reply.map(|id| id.to_string()),
        })
    }

    /// Subscribes from a community's code, as `community_code` reads it. The
    /// node asks the nodes it names for the founding record in that order.
    /// The answer is the subscription as it is once each has been asked, or
    /// after 20 seconds at most: the check goes on by itself for 10 minutes.
    pub async fn community_subscribe(&self, code: String) -> Result<CommunitySub> {
        let link = community_in(&code)?;
        // The first as a node of before reads it, the rest after it.
        let mut nodes = link.from.into_iter();
        let ClientResponse::Subscription(sub) = self
            .client
            .request(&ClientRequest::CommunitySubscribe {
                community: link.community,
                contact: nodes.next(),
                contacts: nodes.collect(),
            })
            .await?
        else {
            bail!("unexpected reply to CommunitySubscribe");
        };
        Ok(sub.into())
    }

    /// How the node's check of a community's founding record goes, or how
    /// its last one ended, which it remembers for 10 minutes. None if it
    /// knows of no check. An older node refuses the question.
    pub async fn community_check(&self, id: String) -> Result<Option<CommunityCheckState>> {
        let community = community_id(&id)?;
        let ClientResponse::CommunityCheck { check } = self
            .client
            .request(&ClientRequest::CommunityCheck { community })
            .await?
        else {
            bail!("unexpected reply to CommunityCheck");
        };
        Ok(check.map(CommunityCheckState::from))
    }

    /// Cancels the check of a new subscription, and only that: once a node
    /// served the founding record she's subscribed, and stays so. The
    /// answer is the check as it is then, whose `ended` says which it was.
    pub async fn community_cancel_check(&self, id: String) -> Result<Option<CommunityCheckState>> {
        let community = community_id(&id)?;
        let ClientResponse::CommunityCheck { check } = self
            .client
            .request(&ClientRequest::CommunityCancelCheck { community })
            .await?
        else {
            bail!("unexpected reply to CommunityCancelCheck");
        };
        Ok(check.map(CommunityCheckState::from))
    }

    pub async fn community_pause(&self, id: String) -> Result<()> {
        let community = community_id(&id)?;
        self.client
            .request(&ClientRequest::CommunityPause { community })
            .await?;
        Ok(())
    }

    pub async fn community_resume(&self, id: String) -> Result<()> {
        let community = community_id(&id)?;
        self.client
            .request(&ClientRequest::CommunityResume { community })
            .await?;
        Ok(())
    }

    /// Ends a subscription at once. As a recognized member, the node signs
    /// a public withdrawal: the app says so before it asks.
    pub async fn community_unsubscribe(&self, id: String) -> Result<()> {
        let community = community_id(&id)?;
        self.client
            .request(&ClientRequest::CommunityUnsubscribe { community })
            .await?;
        self.forget_read(&id);
        Ok(())
    }

    /// A node to reach a subscribed community through, by its media
    /// endpoint. The node tries it soon and keeps it among the community's
    /// contacts. With 8 kept already it tries it and doesn't keep it.
    pub async fn community_add_contact(&self, id: String, endpoint: String) -> Result<()> {
        let community = community_id(&id)?;
        let endpoint = node_code(&endpoint)?;
        self.client
            .request(&ClientRequest::CommunityContact {
                community,
                endpoint,
            })
            .await?;
        Ok(())
    }

    /// Takes a node off a community's contacts. One the community is pulled
    /// from stays in use, and one this node worked with in the last 90 days
    /// may be tried again when it's short of nodes. An older node refuses
    /// it.
    pub async fn community_remove_contact(&self, id: String, endpoint: String) -> Result<()> {
        let community = community_id(&id)?;
        let endpoint = node_code(&endpoint)?;
        self.client
            .request(&ClientRequest::CommunityContactRemove {
                community,
                endpoint,
            })
            .await?;
        Ok(())
    }

    /// The owner's cap on one community, in megabytes; none takes it away.
    pub async fn community_set_limit(&self, id: String, mb: Option<u32>) -> Result<()> {
        let community = community_id(&id)?;
        self.client
            .request(&ClientRequest::CommunityLimit {
                community,
                mb: mb.map(u64::from),
            })
            .await?;
        Ok(())
    }

    /// Whether her node vouches for members of this community whose nodes
    /// help it (ADR 0048 §5.2). An older node refuses it.
    pub async fn community_set_vouching(&self, id: String, vouch: bool) -> Result<()> {
        let community = community_id(&id)?;
        self.client
            .request(&ClientRequest::CommunityVouching {
                community,
                on: vouch,
            })
            .await?;
        Ok(())
    }

    /// Accepts an offer to be a Writer, within 14 days of it (ADR 0048
    /// §5.4). It's public: the app says so before it asks.
    pub async fn community_accept_writer(&self, id: String, recognition: String) -> Result<()> {
        let community = community_id(&id)?;
        let recognition: ObjectId = recognition.parse()?;
        self.client
            .request(&ClientRequest::CommunityAcceptWriter {
                community,
                recognition,
            })
            .await?;
        Ok(())
    }

    /// Gives up being a Writer there. Only another offer she accepts makes
    /// her one again.
    pub async fn community_resign_writer(&self, id: String) -> Result<()> {
        let community = community_id(&id)?;
        self.client
            .request(&ClientRequest::CommunityResignWriter { community })
            .await?;
        Ok(())
    }

    /// For a moderator: the Readers members suggested as Writers, and those
    /// whose nodes served hers. The list is her node's own, and goes to
    /// nobody else.
    pub async fn community_writer_suggestions(
        &self,
        id: String,
    ) -> Result<Vec<CommunityWriterSuggestion>> {
        let community = community_id(&id)?;
        let ClientResponse::WriterSuggestions { suggestions } = self
            .client
            .request(&ClientRequest::CommunityWriterSuggestions { community })
            .await?
        else {
            bail!("unexpected reply to CommunityWriterSuggestions");
        };
        Ok(suggestions
            .into_iter()
            .map(|s| CommunityWriterSuggestion {
                identity: s.subject.to_string(),
                name: s.name,
                nominators: s.nominators,
                served_here: s.served_here,
                offered_until_ms: s.offered_until_ms,
            })
            .collect())
    }

    /// Offers `identity`, a Reader, to be a Writer. It's public and can't be
    /// taken back: the app says so before it asks.
    pub async fn community_recognize_writer(&self, id: String, identity: String) -> Result<()> {
        let community = community_id(&id)?;
        let subject: PublicKey = identity.parse()?;
        self.client
            .request(&ClientRequest::CommunityRecognizeWriter { community, subject })
            .await?;
        Ok(())
    }

    /// The community budget and what's counted against it (Doc 44, R3).
    pub async fn community_budget(&self) -> Result<CommunityBudgetState> {
        let ClientResponse::CommunityBudget(b) =
            self.client.request(&ClientRequest::CommunityBudget).await?
        else {
            bail!("unexpected reply to CommunityBudget");
        };
        Ok(b.into())
    }

    /// Sets the community budget: applied at once on the node, which lets
    /// go of what's over, and kept in its config.
    pub async fn community_set_budget(&self, mb: u32) -> Result<CommunityBudgetState> {
        let ClientResponse::CommunityBudget(b) = self
            .client
            .request(&ClientRequest::SetCommunityBudget { mb: u64::from(mb) })
            .await?
        else {
            bail!("unexpected reply to SetCommunityBudget");
        };
        Ok(b.into())
    }

    /// A page of the posts of a community, or of every community subscribed
    /// to, as the node shows them (Doc 46, R1). `after` is the last page's
    /// `next`.
    pub async fn community_posts(
        &self,
        id: Option<String>,
        newest: bool,
        after: Option<CommunityPostPlace>,
        limit: u32,
    ) -> Result<CommunityPostsPage> {
        let community = id.as_deref().map(community_id).transpose()?;
        let joined = community.is_none() && after.is_none();
        let after = match after {
            Some(a) => Some(rpc::PostPlace {
                ms: a.ms,
                community: community_id(&a.community)?,
                post: object_id(&a.post)?,
            }),
            None => None,
        };
        let answer = self
            .client
            .request(&ClientRequest::CommunityPosts {
                community,
                order: match newest {
                    true => rpc::PostOrder::Newest,
                    false => rpc::PostOrder::Talk,
                },
                after,
                limit,
            })
            .await?;
        if joined {
            self.client.read_lately().keep_joined(&answer);
        }
        self.posts_page(answer)
    }

    /// The first page of Joined as it was last read, for when the node can't
    /// be reached (Doc 46, R9).
    pub async fn saved_community_posts(&self) -> Option<SavedCommunityPosts> {
        let last = self.client.read_lately().joined()?;
        Some(SavedCommunityPosts {
            read_ms: unix_ms(last.read),
            page: self.posts_page(last.answer).ok()?,
        })
    }

    fn posts_page(&self, answer: ClientResponse) -> Result<CommunityPostsPage> {
        let ClientResponse::CommunityPosts { posts, next } = answer else {
            bail!("unexpected reply to CommunityPosts");
        };
        Ok(CommunityPostsPage {
            posts: posts
                .into_iter()
                .map(|p| self.community_post_item(p))
                // One this phone's own copy of the list holds isn't listed.
                .filter(|p| !matches!(p.not_shown, Some(CommunityNotShown::Listed)))
                .collect(),
            next: next.map(|n| CommunityPostPlace {
                ms: n.ms,
                community: n.community.to_string(),
                post: n.post.to_string(),
            }),
        })
    }

    /// A page of the thread a post starts in a community (Doc 46, R3): the
    /// answers to the post, or to the reply `under`. `after` is the last
    /// page's `next`, or the last answer shown there. `keep` it on the phone
    /// if it's what the thread's screen opens with.
    pub async fn community_thread(
        &self,
        id: String,
        post: String,
        under: Option<String>,
        newest: bool,
        after: Option<CommunityReplyPlace>,
        keep: bool,
    ) -> Result<CommunityThreadView> {
        let (community, top) = (community_id(&id)?, object_id(&post)?);
        let keep = keep && under.is_none() && after.is_none();
        let after = match after {
            Some(a) => Some(rpc::ReplyPlace {
                ms: a.ms,
                reply: object_id(&a.reply)?,
            }),
            None => None,
        };
        let answer = self
            .client
            .request(&ClientRequest::CommunityThreadPage {
                community,
                post: top,
                under: under.as_deref().map(object_id).transpose()?,
                order: match newest {
                    true => rpc::ReplyOrder::Newest,
                    false => rpc::ReplyOrder::Oldest,
                },
                after,
            })
            .await?;
        if keep {
            self.client
                .read_lately()
                .keep_thread(&community, &top, &answer);
        }
        self.thread_view(answer)
    }

    /// The first page of a thread as it was last read, for when the node
    /// can't be reached. None if it isn't among those read most lately.
    pub async fn saved_community_thread(
        &self,
        id: String,
        post: String,
    ) -> Result<Option<SavedCommunityThread>> {
        let (community, post) = (community_id(&id)?, object_id(&post)?);
        let Some(last) = self.client.read_lately().thread(&community, &post) else {
            return Ok(None);
        };
        Ok(Some(SavedCommunityThread {
            read_ms: unix_ms(last.read),
            view: self.thread_view(last.answer)?,
        }))
    }

    /// What she deletes, or leaves, isn't to be read on the phone either.
    /// It's done on the node by then, so a failure here is only noted.
    fn forget_read(&self, id: &str) {
        if let Err(e) = self.client.read_lately().forget_naming(id) {
            tracing::warn!("couldn't forget what was read: {e:#}");
        }
    }

    fn thread_view(&self, answer: ClientResponse) -> Result<CommunityThreadView> {
        let ClientResponse::CommunityThreadPage(page) = answer else {
            bail!("unexpected reply to CommunityThreadPage");
        };
        let page = *page;
        let reactions = reactions(page.reactions);
        Ok(CommunityThreadView {
            post: self.community_post_item(page.post),
            reactions: reactions.0,
            other_reactions: reactions.1,
            above: self.community_replies(page.above),
            above_more: page.above_more,
            replies: self.community_replies(page.replies),
            next: page.next.map(|n| CommunityReplyPlace {
                ms: n.ms,
                reply: n.reply.to_string(),
            }),
            reading: page.reading.into(),
            upto: i64::try_from(page.upto).unwrap_or(i64::MAX),
            may: page.may.into(),
        })
    }

    /// The owner looked at the thread as it was when a page said `upto`:
    /// what comes after is new the next time.
    pub async fn community_thread_looked(&self, id: String, post: String, upto: i64) -> Result<()> {
        let request = ClientRequest::CommunityThreadLooked {
            community: community_id(&id)?,
            post: object_id(&post)?,
            upto: u64::try_from(upto).unwrap_or(0),
        };
        match self.client.request(&request).await? {
            ClientResponse::Ok => Ok(()),
            _ => bail!("unexpected reply to CommunityThreadLooked"),
        }
    }

    /// *Look for more*: the node asks others for replies of the thread it
    /// doesn't hold, once (ADR 0049, 6.4). It can take a minute.
    pub async fn community_look_for_more(
        &self,
        id: String,
        post: String,
    ) -> Result<CommunityLookedFor> {
        let ClientResponse::CommunityThreadOpened {
            stored: _,
            not_kept,
            replies,
            recovered,
            reading,
        } = self
            .client
            .request(&ClientRequest::CommunityThreadOpen {
                community: community_id(&id)?,
                post: object_id(&post)?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunityThreadOpen");
        };
        Ok(CommunityLookedFor {
            replies,
            recovered,
            not_kept,
            reading: reading.into(),
        })
    }

    /// Writes a reply, or a reaction, in a community's thread: to the post,
    /// or to the reply `parent`. Refused, the answer says why by name, and
    /// nothing was signed. With a `salt` used before for the same words, as
    /// after an answer that was lost, it's the same reply and isn't signed
    /// twice.
    pub async fn community_reply(
        &self,
        id: String,
        post: String,
        parent: Option<String>,
        text: String,
        salt: String,
    ) -> Result<CommunityReplySent> {
        let request = ClientRequest::CommunityReply {
            community: community_id(&id)?,
            post: object_id(&post)?,
            parent: parent.as_deref().map(object_id).transpose()?,
            text,
            named: true,
            salt: Some(salt),
        };
        Ok(match self.client.request(&request).await? {
            ClientResponse::Replied { reply } => CommunityReplySent {
                id: Some(reply.to_string()),
                why_not: None,
                again_ms: None,
            },
            ClientResponse::NotReplied { why, again_ms } => CommunityReplySent {
                id: None,
                why_not: Some(why.into()),
                again_ms,
            },
            _ => bail!("unexpected reply to CommunityReply"),
        })
    }

    /// A new salt for `community_reply`.
    #[frb(sync)]
    pub fn community_new_salt(&self) -> Result<String> {
        osp_client::new_reply_salt()
    }

    /// Whether `text` may go as a reply before text is open to the owner:
    /// emoji and spacing, by the table every node uses, and not too much of
    /// it. Nobody is asked.
    #[frb(sync)]
    pub fn community_emoji_reply(&self, text: String) -> bool {
        text.len() <= emoji::MAX_EMOJI_BYTES && emoji::emoji_only(&text)
    }

    /// Whether `text` is one emoji, which is drawn as a reaction.
    #[frb(sync)]
    pub fn community_one_emoji(&self, text: String) -> bool {
        emoji::single_emoji(&text)
    }

    /// Takes back a reply or a reaction of the owner's.
    pub async fn community_delete_reply(&self, id: String, reply: String) -> Result<()> {
        self.ok(ClientRequest::CommunityReplyDelete {
            community: community_id(&id)?,
            reply: object_id(&reply)?,
        })
        .await?;
        self.forget_read(&reply);
        Ok(())
    }

    /// The owner's answer to whether their profile goes to this community's
    /// nodes with what they write there, given after they were told what it
    /// holds.
    pub async fn community_show_profile(&self, id: String, shown: bool) -> Result<()> {
        self.ok(ClientRequest::CommunityShowProfile {
            community: community_id(&id)?,
            show: shown,
        })
        .await
    }

    /// Whether Activity tells of replies and reactions to the owner in this
    /// community.
    pub async fn community_tell_replies(&self, id: String, on: bool) -> Result<()> {
        self.ok(ClientRequest::CommunityTellReplies {
            community: community_id(&id)?,
            on,
        })
        .await
    }

    /// Somebody's profile, as they show themselves in this community.
    pub async fn community_profile(&self, id: String, identity: String) -> Result<Profile> {
        let request = ClientRequest::CommunityProfile {
            community: community_id(&id)?,
            actor: identity.parse()?,
        };
        let ClientResponse::Profile { profile } = self.client.request(&request).await? else {
            bail!("unexpected reply to CommunityProfile");
        };
        Ok(self.profile_of(*profile))
    }

    /// Follows somebody by that profile. Their own node is asked before
    /// anything of theirs reaches the feed.
    pub async fn community_follow(&self, id: String, identity: String) -> Result<()> {
        self.ok(ClientRequest::CommunityFollow {
            community: community_id(&id)?,
            actor: identity.parse()?,
        })
        .await
    }

    /// Suggests somebody to this community's moderators as a Writer. It's
    /// signed, and other members' nodes get it: the app says so before it
    /// asks.
    pub async fn community_suggest_writer(&self, id: String, identity: String) -> Result<()> {
        self.ok(ClientRequest::CommunityNominate {
            community: community_id(&id)?,
            subject: identity.parse()?,
        })
        .await
    }

    /// Closes a thread to new replies, as a founder, or opens it again.
    pub async fn community_close_thread(
        &self,
        id: String,
        post: String,
        closed: bool,
    ) -> Result<()> {
        let (community, post) = (community_id(&id)?, object_id(&post)?);
        self.ok(match closed {
            true => ClientRequest::CommunityThreadClose { community, post },
            false => ClientRequest::CommunityThreadReopen { community, post },
        })
        .await
    }

    async fn ok(&self, request: ClientRequest) -> Result<()> {
        match self.client.request(&request).await? {
            ClientResponse::Ok => Ok(()),
            _ => bail!("unexpected reply from the node"),
        }
    }

    /// What a community says of itself (Doc 46, R2).
    pub async fn community_about(&self, id: String) -> Result<CommunityAboutView> {
        let ClientResponse::CommunityAbout(about) = self
            .client
            .request(&ClientRequest::CommunityAbout {
                community: community_id(&id)?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunityAbout");
        };
        let discussion = about.discussion.unwrap_or_default();
        Ok(CommunityAboutView {
            name: about.name,
            founded_ms: about.founded_ms,
            founders: about
                .founders
                .into_iter()
                .map(|p| CommunityPersonView {
                    identity: p.actor.to_string(),
                    name: p.name.unwrap_or_else(|| no_name(&p.actor)),
                })
                .collect(),
            rules: about.rules,
            replies_since_ms: discussion.since_ms,
            no_longer_fits: discussion.no_longer_fits,
            profile: about.profile.into(),
            tells_replies: about.tells_replies,
        })
    }

    /// A community's post, hidden if this phone's own copy of the project's
    /// list holds it (ADR 0042 §6).
    fn community_post_item(&self, p: rpc::CommunityPost) -> CommunityPostItem {
        let listed = {
            let hide = self.hide.lock().unwrap();
            hide.as_ref()
                .is_some_and(|h| p.item.as_ref().is_some_and(|i| h.hides(i)))
        };
        let not_shown = match listed {
            true => Some(CommunityNotShown::Listed),
            false => p.not_shown.map(CommunityNotShown::from),
        };
        let author = p
            .item
            .as_ref()
            .and_then(|i| i.actor_name.clone())
            .unwrap_or_else(|| no_name(&p.author));
        CommunityPostItem {
            community: p.community.to_string(),
            community_name: community_name(p.community_name, &p.community),
            id: p.post.to_string(),
            author_identity: p.author.to_string(),
            author: author.clone(),
            placed_ms: p.placed_ms,
            post: p.item.filter(|_| !listed).map(|item| Post {
                author,
                ..post(item)
            }),
            not_shown,
            confirmed: p.confirmed,
            paused: p.paused,
            closed_ms: p.closed_ms,
            replies: p.replies,
            new_replies: p.new_replies,
            may_lack: p.may_lack,
            has_profile: p.author_can.profile && !listed,
            can_follow: p.author_can.follow && !listed,
            can_suggest: p.author_can.suggest && !listed,
        }
    }

    fn community_replies(&self, replies: Vec<rpc::CommunityReply>) -> Vec<CommunityReplyItem> {
        let hide = self.hide.lock().unwrap();
        replies
            .into_iter()
            .map(|r| {
                let listed = r.text.is_some()
                    && hide
                        .as_ref()
                        .is_some_and(|h| !h.spared.contains(&r.author) && h.listed.post(&r.reply));
                let (kinds, others) = reactions(r.reactions);
                CommunityReplyItem {
                    id: r.reply.to_string(),
                    parent: r.parent.map(|p| p.to_string()),
                    author_identity: r.author.to_string(),
                    author: r.author_name.unwrap_or_else(|| no_name(&r.author)),
                    author_picture: r.author_picture.map(|b| b.to_string()),
                    own: r.own,
                    published_ms: r.published_ms,
                    text: r.text.filter(|_| !listed),
                    not_shown: match listed {
                        true => Some(CommunityNotShown::Listed),
                        false => r.not_shown.map(CommunityNotShown::from),
                    },
                    is_new: r.is_new,
                    waiting: r.waiting,
                    depth: r.depth,
                    answers: r.answers,
                    answers_left: r.answers_left,
                    reactions: kinds,
                    other_reactions: others,
                    has_profile: r.author_can.profile,
                    can_follow: r.author_can.follow,
                    can_suggest: r.author_can.suggest,
                }
            })
            .collect()
    }

    /// Who the node follows, by name.
    pub async fn following(&self) -> Result<Vec<Followed>> {
        let ClientResponse::Following { follows } =
            self.client.request(&ClientRequest::Following).await?
        else {
            bail!("unexpected reply to Following");
        };
        let mut followed: Vec<Followed> = follows
            .into_iter()
            .map(|f| Followed {
                identity: f.actor.to_string(),
                name: f.name.unwrap_or_else(|| f.actor.fmt_short().to_string()),
                connecting: f.last_sync.is_none(),
            })
            .collect();
        followed.sort_by_key(|f| f.name.to_lowercase());
        Ok(followed)
    }

    /// Replies to `post_id` as the owner (ADR 0028). The node keeps it and
    /// sends it to the post's creator, trying again for 30 days. A reshare's
    /// ID answers the post it shares.
    pub async fn reply(&self, post_id: String, text: String) -> Result<SentReply> {
        let post: ObjectId = post_id.parse()?;
        let ClientResponse::ReplySent { reply } = self
            .client
            .request(&ClientRequest::Reply {
                post,
                content: text,
            })
            .await?
        else {
            bail!("unexpected reply to Reply");
        };
        Ok(sent_reply(reply))
    }

    /// One page of a post's replies, after `after` (0 for the first). For the
    /// owner's own posts, all of them, hidden ones too, and the policy.
    /// Anyone else's are read from their node without saying who reads.
    pub async fn thread(&self, post_id: String, after: i64) -> Result<Thread> {
        let post: ObjectId = post_id.parse()?;
        let ClientResponse::Thread {
            policy,
            replies,
            more,
            likes,
            liked,
        } = self
            .client
            .request(&ClientRequest::Thread {
                post,
                after: after.max(0) as u64,
            })
            .await?
        else {
            bail!("unexpected reply to Thread");
        };
        Ok(Thread {
            policy: policy.as_str().to_string(),
            replies: {
                let hide = self.hide.lock().unwrap();
                replies
                    .into_iter()
                    .filter(|r| !hide.as_ref().is_some_and(|h| h.hides_reply(r)))
                    .map(reply_info)
                    .collect()
            },
            more,
            likes: likes.min(u32::MAX as u64) as u32,
            liked,
        })
    }

    /// One post, or the post a reshare shares, as the node has it.
    pub async fn show_post(&self, id: String) -> Result<Post> {
        let id = id.parse()?;
        let ClientResponse::Item { item } =
            self.client.request(&ClientRequest::Show { id }).await?
        else {
            bail!("unexpected reply to Show");
        };
        self.one(item)
    }

    /// Opens a post from an OSP code (ADR 0039 §4): as the node holds it,
    /// or fetched from its author's node and kept as an opened post.
    /// `code` is the whole `osp:post/...` code.
    pub async fn open_post(&self, code: String) -> Result<Post> {
        let OspCode::Post { id, by } = code.trim().parse()? else {
            bail!("that's not a code for a post");
        };
        let req = ClientRequest::OpenPost {
            id,
            ticket: by.to_string(),
        };
        let ClientResponse::Item { item } = self.client.request(&req).await? else {
            bail!("unexpected reply to OpenPost");
        };
        self.one(item)
    }

    /// Drops an opened post and its media now: call when the owner leaves it.
    pub async fn forget_opened(&self, post_id: String) -> Result<()> {
        let id = post_id.parse()?;
        self.client
            .request(&ClientRequest::ForgetOpened { id })
            .await?;
        Ok(())
    }

    /// Likes someone's post, or with `liked` false takes the like back
    /// (ADR 0038). The node keeps trying their node for 7 days; this returns
    /// once it's kept. A reshare's ID likes the post it shares.
    pub async fn like(&self, post_id: String, liked: bool) -> Result<()> {
        let post = post_id.parse()?;
        self.client
            .request(&ClientRequest::Like { post, liked })
            .await?;
        Ok(())
    }

    /// Who likes one of the owner's posts, newest first.
    pub async fn likes(&self, post_id: String) -> Result<Vec<Liker>> {
        let post = post_id.parse()?;
        let ClientResponse::Likes { likes } =
            self.client.request(&ClientRequest::Likes { post }).await?
        else {
            bail!("unexpected reply to Likes");
        };
        Ok(likes.into_iter().map(liker).collect())
    }

    /// A page of the owner's Activity, the latest change first: before the
    /// entry `before` (its `seq`), or from the top. With `communities`, the
    /// entries about them are in it, and in its count of unread.
    pub async fn activity(
        &self,
        before: Option<i64>,
        limit: u32,
        communities: bool,
    ) -> Result<ActivityPage> {
        let ClientResponse::Activity {
            entries,
            unread,
            more,
        } = self
            .client
            .request(&ClientRequest::Activity {
                before: before.map(|b| b.max(0) as u64),
                limit: Some(limit),
                communities,
            })
            .await?
        else {
            bail!("unexpected reply to Activity");
        };
        Ok(ActivityPage {
            entries: entries.into_iter().map(activity_item).collect(),
            unread: unread.min(u32::MAX as u64) as u32,
            more,
        })
    }

    /// Marks Activity entries read on the node, so every device agrees: those
    /// named, and every one up to `through` (a `seq`), those about
    /// communities only with `communities`, as for a page that had them.
    pub async fn activity_read(
        &self,
        keys: Vec<String>,
        through: Option<i64>,
        communities: bool,
    ) -> Result<()> {
        self.client
            .request(&ClientRequest::ActivityRead {
                keys,
                through: through.map(|t| t.max(0) as u64),
                communities,
            })
            .await?;
        Ok(())
    }

    /// The owner's replies to others' posts, newest first.
    pub async fn sent_replies(&self) -> Result<Vec<SentReply>> {
        let ClientResponse::SentReplies { replies } =
            self.client.request(&ClientRequest::SentReplies).await?
        else {
            bail!("unexpected reply to SentReplies");
        };
        Ok(replies.into_iter().map(sent_reply).collect())
    }

    /// Replies to the owner's posts waiting for an answer, newest first.
    pub async fn reply_requests(&self) -> Result<Vec<Reply>> {
        let ClientResponse::ReplyRequests { requests } =
            self.client.request(&ClientRequest::ReplyRequests).await?
        else {
            bail!("unexpected reply to ReplyRequests");
        };
        Ok(requests.into_iter().map(reply_info).collect())
    }

    /// Answers a waiting reply: `publish`, `publish_and_allow`, `decline` or
    /// `block`. The replier isn't told which.
    pub async fn answer_reply(&self, reply: String, answer: String) -> Result<()> {
        let reply: ObjectId = reply.parse()?;
        let answer = match answer.as_str() {
            "publish" => ReplyAnswer::Publish,
            "publish_and_allow" => ReplyAnswer::PublishAndAllow,
            "decline" => ReplyAnswer::Decline,
            "block" => ReplyAnswer::Block,
            _ => bail!("no such answer: {answer:?}"),
        };
        self.client
            .request(&ClientRequest::AnswerReply { reply, answer })
            .await?;
        Ok(())
    }

    /// Hides a published reply to one of the owner's posts, or shows it again.
    /// Nothing is deleted.
    pub async fn hide_reply(&self, reply: String, hidden: bool) -> Result<()> {
        let reply: ObjectId = reply.parse()?;
        self.client
            .request(&ClientRequest::HideReply { reply, hidden })
            .await?;
        Ok(())
    }

    /// Sets who may reply to one of the owner's posts: `off`, `circle` or
    /// `network`.
    pub async fn set_reply_policy(&self, post_id: String, policy: String) -> Result<()> {
        let post: ObjectId = post_id.parse()?;
        let policy: ReplyPolicy = policy.parse()?;
        self.client
            .request(&ClientRequest::SetReplyPolicy { post, policy })
            .await?;
        Ok(())
    }

    /// Lets someone reply to the owner's posts from now on (`allow`), blocks
    /// them (`block`), or with `None` forgets either.
    pub async fn set_replier(&self, identity: String, choice: Option<String>) -> Result<()> {
        let actor = identity.parse()?;
        let choice = match choice.as_deref() {
            None => None,
            Some("allow") => Some(ReplierChoice::Allow),
            Some("block") => Some(ReplierChoice::Block),
            Some(other) => bail!("no such choice: {other:?}"),
        };
        self.client
            .request(&ClientRequest::SetReplier { actor, choice })
            .await?;
        Ok(())
    }

    /// Requests to be a trusted follower waiting, newest first, and who is
    /// trusted.
    pub async fn trust_list(&self) -> Result<TrustList> {
        let ClientResponse::Trust { requests, trusted } =
            self.client.request(&ClientRequest::TrustRequests).await?
        else {
            bail!("unexpected reply to TrustRequests");
        };
        Ok(TrustList {
            requests: requests.into_iter().map(trust_entry).collect(),
            trusted: trusted.into_iter().map(trust_entry).collect(),
        })
    }

    /// Allows or declines the request from `node`. The node isn't told.
    pub async fn answer_trust(&self, node: String, allow: bool) -> Result<()> {
        let node = node.parse()?;
        self.client
            .request(&ClientRequest::AnswerTrust { node, allow })
            .await?;
        Ok(())
    }

    /// Trusts someone the node follows, without a request.
    pub async fn trust(&self, identity: String) -> Result<()> {
        let actor = identity.parse()?;
        self.client
            .request(&ClientRequest::TrustFollowed { actor })
            .await?;
        Ok(())
    }

    /// Stops trusting someone, on every node they were trusted on.
    pub async fn untrust(&self, identity: String) -> Result<()> {
        let actor = identity.parse()?;
        self.client
            .request(&ClientRequest::Untrust { actor })
            .await?;
        Ok(())
    }

    /// Asks someone the node follows to trust the owner, with a note saying
    /// who they are. Their node never says whether it did.
    pub async fn ask_trust(&self, identity: String, note: String) -> Result<()> {
        let actor = identity.parse()?;
        self.client
            .request(&ClientRequest::AskTrust { actor, note })
            .await?;
        Ok(())
    }

    /// The node owner's follow ticket, to show as a QR code.
    pub async fn invite(&self) -> Result<String> {
        match self.client.request(&ClientRequest::Invite).await? {
            ClientResponse::Ticket { ticket } => Ok(ticket),
            _ => bail!("unexpected reply to Invite"),
        }
    }

    /// An OSP code for someone (ADR 0039 §4): the owner, or anyone whose
    /// profile the node holds.
    pub async fn code_for_person(&self, identity: String) -> Result<String> {
        Ok(OspCode::Person(self.invite_for(&identity).await?).to_string())
    }

    /// An OSP code for a post, with its author's invite code in it.
    pub async fn code_for_post(&self, post_id: String, author: String) -> Result<String> {
        let id: ObjectId = post_id.parse()?;
        let by = self.invite_for(&author).await?;
        Ok(OspCode::Post { id, by }.to_string())
    }

    /// Whom she can ask to sponsor a post in a community, those she follows
    /// first (Doc 46, R5).
    pub async fn community_sponsors(&self, id: String) -> Result<Vec<PossibleSponsor>> {
        let ClientResponse::SponsorsToAsk { people } = self
            .client
            .request(&ClientRequest::CommunitySponsors {
                community: community_id(&id)?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunitySponsors");
        };
        Ok(people
            .into_iter()
            .map(|p| PossibleSponsor {
                identity: p.person.identity.to_string(),
                name: named(&p.person),
                picture: p.picture.map(|blob| blob.to_string()),
                followed: p.followed,
            })
            .collect())
    }

    /// Asks somebody to sponsor her post there: their node gets the post, her
    /// profile and the note, and nobody else's does. While that's open, a
    /// sponsorship of the post posts it there by itself.
    pub async fn community_ask_sponsor(
        &self,
        id: String,
        post: String,
        sponsor: String,
        note: String,
    ) -> Result<SponsorAsk> {
        let ClientResponse::SponsorAsk { ask } = self
            .client
            .request(&ClientRequest::CommunityAskSponsor {
                community: community_id(&id)?,
                post: object_id(&post)?,
                sponsor: sponsor.parse()?,
                note,
            })
            .await?
        else {
            bail!("unexpected reply to CommunityAskSponsor");
        };
        Ok(ask.into())
    }

    /// She takes that back: nothing comes of it by itself any more.
    pub async fn community_ask_sponsor_back(&self, id: String, post: String) -> Result<()> {
        self.ok(ClientRequest::CommunityAskSponsorBack {
            community: community_id(&id)?,
            post: object_id(&post)?,
        })
        .await
    }

    /// What others ask her to sponsor: people she knows first, and the newest
    /// first.
    pub async fn sponsor_requests(&self) -> Result<Vec<SponsorRequest>> {
        let ClientResponse::SponsorRequests { requests } =
            self.client.request(&ClientRequest::SponsorRequests).await?
        else {
            bail!("unexpected reply to SponsorRequests");
        };
        Ok(requests
            .into_iter()
            .map(|r| SponsorRequest {
                community_name: community_name(r.community_name, &r.community),
                community: r.community.to_string(),
                author_identity: r.author.identity.to_string(),
                author: named(&r.author),
                followed: r.followed,
                member: r.member,
                post: r.post.to_string(),
                text: r.content,
                files: r.files,
                code: r.code,
                note: r.note,
                asked_ms: r.asked_ms,
                again_ms: r.again_ms,
            })
            .collect())
    }

    /// She sponsors the post of a request. Her name is on that for everybody
    /// in the community.
    pub async fn sponsor_post(&self, id: String, post: String) -> Result<SponsorOutcome> {
        let answer = self
            .client
            .request(&ClientRequest::SponsorAnswer {
                community: community_id(&id)?,
                post: object_id(&post)?,
                yes: true,
            })
            .await?;
        Ok(match answer {
            ClientResponse::Sponsored { .. } => SponsorOutcome {
                came: SponsorCame::Sponsored,
                again_ms: None,
            },
            ClientResponse::NotGiven { why, again_ms } => SponsorOutcome {
                came: match why {
                    rpc::NotGiven::Limit => SponsorCame::Limit,
                    rpc::NotGiven::Cant => SponsorCame::Cant,
                    rpc::NotGiven::Gone => SponsorCame::Gone,
                    rpc::NotGiven::Unknown => SponsorCame::Unknown,
                },
                again_ms,
            },
            _ => bail!("unexpected reply to SponsorAnswer"),
        })
    }

    /// She says no to one. Whoever asked is told so, and not why.
    pub async fn decline_sponsoring(&self, id: String, post: String) -> Result<()> {
        self.ok(ClientRequest::SponsorAnswer {
            community: community_id(&id)?,
            post: object_id(&post)?,
            yes: false,
        })
        .await
    }

    /// The sponsorships she gave there, the newest first.
    pub async fn community_sponsorships(&self, id: String) -> Result<SponsorshipsGiven> {
        let ClientResponse::SponsorshipsGiven { given, again_ms } = self
            .client
            .request(&ClientRequest::CommunitySponsorships {
                community: community_id(&id)?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunitySponsorships");
        };
        Ok(SponsorshipsGiven {
            given: given
                .into_iter()
                .map(|g| SponsorshipGiven {
                    id: g.sponsorship.to_string(),
                    post: g.post.to_string(),
                    author: g.name.unwrap_or_else(|| no_name(&g.author)),
                    author_identity: g.author.to_string(),
                    given_ms: g.given_ms,
                    state: match g.state {
                        rpc::GivenState::Open => SponsorshipState::Open,
                        rpc::GivenState::Placed => SponsorshipState::Placed,
                        rpc::GivenState::Withdrawn => SponsorshipState::Withdrawn,
                        rpc::GivenState::Over => SponsorshipState::Over,
                        rpc::GivenState::Unknown => SponsorshipState::Unknown,
                    },
                })
                .collect(),
            again_ms,
        })
    }

    /// She withdraws one: a post that's still to come there doesn't any more.
    pub async fn withdraw_sponsorship(&self, id: String, sponsorship: String) -> Result<()> {
        self.ok(ClientRequest::CommunityWithdrawSponsorship {
            community: community_id(&id)?,
            sponsorship: object_id(&sponsorship)?,
        })
        .await
    }

    /// A link to a community, to a thread in it, or to a reply in that (Doc
    /// 46, R6), with this node as where to read it: whoever gets it learns
    /// that this node carries the community.
    pub async fn code_for_community(
        &self,
        id: String,
        post: Option<String>,
        reply: Option<String>,
    ) -> Result<String> {
        let ClientResponse::Status(status) = self.client.request(&ClientRequest::Status).await?
        else {
            bail!("unexpected reply to Status");
        };
        let Some(media) = status.endpoints.and_then(|own| own.media) else {
            bail!("others have no way to reach your node just now, so a link would open nothing");
        };
        Ok(OspCode::Community(CommunityLink {
            community: id.parse()?,
            post: post.map(|id| id.parse()).transpose()?,
            reply: reply.map(|id| id.parse()).transpose()?,
            from: vec![media],
        })
        .to_string())
    }

    /// She opened a link into a community her node carries: what of it is on
    /// the node. A reply the node lacks is asked for first, with what it
    /// answers, of its peers and then of the link's `nodes`, which takes a
    /// minute at most.
    pub async fn community_linked(
        &self,
        id: String,
        post: String,
        reply: Option<String>,
        nodes: Vec<String>,
    ) -> Result<LinkedIn> {
        let ClientResponse::CommunityLinked { post, reply } = self
            .client
            .request(&ClientRequest::CommunityLinked {
                community: id.parse()?,
                post: post.parse()?,
                reply: reply.map(|id| id.parse()).transpose()?,
                from: nodes
                    .iter()
                    .map(|node| node.parse())
                    .collect::<Result<_, _>>()?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunityLinked");
        };
        Ok(match (post, reply) {
            (false, _) => LinkedIn::NoPost,
            (true, None | Some(rpc::LinkedReply::Here)) => LinkedIn::Here,
            (true, Some(rpc::LinkedReply::Nowhere)) => LinkedIn::NoReply,
            (true, Some(rpc::LinkedReply::Checking)) => LinkedIn::Checking,
            (true, Some(rpc::LinkedReply::NotKept)) => LinkedIn::NotKept,
            (true, Some(rpc::LinkedReply::NotAsked | rpc::LinkedReply::Unknown)) => {
                LinkedIn::NotAsked
            }
        })
    }

    /// Looks at a community without subscribing, as the node `from` shows it
    /// (Doc 46, R7), or reads on in it: what her node holds of it then.
    pub async fn community_look(&self, id: String, from: String) -> Result<LookedAt> {
        let ClientResponse::CommunityVisited {
            name,
            threads,
            more,
            full,
        } = self
            .client
            .request(&ClientRequest::CommunityVisit {
                community: id.parse()?,
                from: from.parse()?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunityVisit");
        };
        Ok(LookedAt {
            name,
            posts: threads
                .into_iter()
                .map(|t| LookedAtPost {
                    id: t.post.to_string(),
                    author_identity: t.author.to_string(),
                    placed_ms: t.published_ms,
                    text: t.content,
                    files: t.files,
                    not_shown: t.not_shown.map(CommunityNotShown::from),
                })
                .collect(),
            more,
            full,
        })
    }

    /// Opens a thread of a community she looks at, or reads on in it: its
    /// next 100 replies, from the same node. All of it that her node holds
    /// then, the oldest first.
    pub async fn community_look_in(
        &self,
        id: String,
        post: String,
        from: String,
    ) -> Result<LookedInThread> {
        let ClientResponse::CommunityVisitedThread {
            replies,
            more,
            full,
        } = self
            .client
            .request(&ClientRequest::CommunityVisitThread {
                community: id.parse()?,
                post: post.parse()?,
                from: from.parse()?,
            })
            .await?
        else {
            bail!("unexpected reply to CommunityVisitThread");
        };
        Ok(LookedInThread {
            replies: replies
                .into_iter()
                .map(|r| LookedAtReply {
                    id: r.reply.to_string(),
                    parent: r.parent.map(|id| id.to_string()),
                    author_identity: r.author.to_string(),
                    published_ms: r.published_ms,
                    text: r.text,
                    not_shown: r.not_shown.map(CommunityNotShown::from),
                    checked: match r.basis {
                        rpc::VisitedBasis::None => LookedAtStanding::NoneNamed,
                        rpc::VisitedBasis::Founding => LookedAtStanding::Founding,
                        rpc::VisitedBasis::Unchecked => LookedAtStanding::Unchecked,
                    },
                })
                .collect(),
            more,
            full,
        })
    }

    /// The communities she looked at that her node still holds something of,
    /// the one she read most lately first.
    pub async fn community_looks(&self) -> Result<Vec<CommunityLook>> {
        let ClientResponse::CommunityVisits { visits } =
            self.client.request(&ClientRequest::CommunityVisits).await?
        else {
            bail!("unexpected reply to CommunityVisits");
        };
        Ok(visits
            .into_iter()
            .map(|v| CommunityLook {
                id: v.community.to_string(),
                name: v.name,
                from: v.from.to_string(),
                bytes: v.bytes as i64,
                until_ms: v.until_ms,
            })
            .collect())
    }

    /// Her node forgets what it read of a community she looked at.
    pub async fn community_look_forget(&self, id: String) -> Result<()> {
        self.ok(ClientRequest::CommunityVisitForget {
            community: id.parse()?,
        })
        .await
    }

    async fn invite_for(&self, identity: &str) -> Result<FollowTicket> {
        let actor = identity.parse()?;
        match self
            .client
            .request(&ClientRequest::InviteFor { actor })
            .await?
        {
            ClientResponse::Ticket { ticket } => ticket.parse(),
            _ => bail!("unexpected reply to InviteFor"),
        }
    }

    /// Asks the node to sync everyone it follows now. Returns how many new
    /// objects arrived.
    pub async fn sync(&self) -> Result<u32> {
        match self.client.request(&ClientRequest::Sync).await? {
            ClientResponse::Synced { new_objects } => Ok(new_objects as u32),
            _ => bail!("unexpected reply to Sync"),
        }
    }

    /// Call when the phone's network changes (Wi-Fi to mobile data, say).
    pub async fn network_changed(&self) {
        self.client.network_change().await;
    }

    /// Call when the app comes back to the foreground. The network may have
    /// changed meanwhile, and iOS may have taken back the app's sockets.
    pub async fn resumed(&self) {
        self.client.resumed();
        self.client.network_change().await;
    }

    /// Closes the connection while the app is in the background.
    pub async fn disconnect(&self) {
        self.client.disconnect().await;
    }

    /// The end of the app's log, for the status screen.
    #[frb(sync)]
    pub fn recent_log(&self, lines: u32) -> String {
        logging::tail(&self.dir, lines as usize)
    }

    /// The app's log file, to share.
    #[frb(sync)]
    pub fn log_file(&self) -> String {
        logging::path(&self.dir).to_string_lossy().into_owned()
    }

    fn profile_of(&self, p: ProfileInfo) -> Profile {
        let own = self
            .client
            .pairing()
            .is_some_and(|paired| paired.identity == p.person.actor);
        Profile {
            identity: p.person.actor.to_string(),
            name: p.person.name,
            summary: p.person.summary,
            links: p
                .person
                .attachment
                .into_iter()
                .map(|l| ProfileLinkEntry {
                    name: l.name,
                    url: l.value,
                })
                .collect(),
            // Of somebody known only from a community it shows where the node
            // has it already: none is fetched through a community (Doc 46).
            picture: p
                .person
                .icon
                .filter(|_| p.icon_local || !p.from_community)
                .map(|i| i.blob.to_string()),
            own,
            followed: p.followed,
            known: p.known,
            posts: p.posts as i64,
            media: p.media as i64,
            reshares: p.reshares as i64,
            followers: p.followers.map(|n| n as i64),
            following: p.following.map(|n| n as i64),
            from_community: p.from_community,
        }
    }

    /// Runs a post until it ends, and reports how, unless `discard_post`
    /// stops it first.
    async fn run_post(
        &self,
        sending: impl Future<Output = Result<ObjectId>>,
        sink: StreamSink<PostProgress>,
    ) {
        let (stop, stopped) = oneshot::channel();
        *self.stop_post.lock().unwrap_or_else(|e| e.into_inner()) = Some(stop);
        let result = tokio::select! {
            result = sending => result,
            // Discarded; `discard_post` says how that went.
            Ok(()) = stopped => return,
        };
        let last = match result {
            Ok(id) => PostProgress {
                message: Some(id.to_string()),
                ..progress(PostStage::Done, 0, 0)
            },
            Err(e) => {
                tracing::warn!("post failed: {e:#}");
                PostProgress {
                    message: Some(format!("{e:#}")),
                    kept: self.client.pending_post().is_some(),
                    no_contact: e.downcast_ref::<NoContact>().is_some(),
                    ..progress(PostStage::Failed, 0, 0)
                }
            }
        };
        let _ = sink.add(last);
    }
}

/// Passes a post's progress on to Dart.
fn report_to(sink: StreamSink<PostProgress>) -> impl Fn(osp_client::PostProgress) {
    move |p| {
        let report = match p {
            osp_client::PostProgress::Sending { sent, total } => {
                progress(PostStage::Sending, sent, total)
            }
            osp_client::PostProgress::Received => progress(PostStage::Processing, 0, 0),
            osp_client::PostProgress::Waiting => progress(PostStage::Waiting, 0, 0),
        };
        let _ = sink.add(report);
    }
}

fn progress(stage: PostStage, sent: u64, total: u64) -> PostProgress {
    PostProgress {
        stage,
        sent: sent as i64,
        total: total as i64,
        message: None,
        kept: false,
        no_contact: false,
    }
}

fn trust_entry(t: TrustInfo) -> TrustEntry {
    TrustEntry {
        node: t.node.to_string(),
        identity: t.actor.to_string(),
        name: t.name,
        note: t.note,
        secs_ago: t.secs_ago as i64,
        followed: t.followed,
        trusted_elsewhere: t.trusted_elsewhere,
        follower_secs: t.follower_secs.map(|s| s as i64),
        reached: match t.reached {
            Some(Reached::Direct) => "direct",
            Some(Reached::Relay) => "relay",
            Some(Reached::Tor) => "tor",
            None => "none",
        }
        .to_string(),
        copies: t.copies as u32,
    }
}

fn reply_info(r: ReplyInfo) -> Reply {
    Reply {
        id: r.id.to_string(),
        post: r.post.to_string(),
        identity: r.actor.to_string(),
        name: r.name,
        text: r.content,
        published: r.published,
        state: match r.state {
            ReplyStatus::Published => "published",
            ReplyStatus::Hidden => "hidden",
            ReplyStatus::Request => "request",
        }
        .to_string(),
        why: r.why,
        seq: r.seq as i64,
    }
}

fn sent_reply(r: SentReplyInfo) -> SentReply {
    SentReply {
        id: r.id.to_string(),
        post: r.post.to_string(),
        creator: r.creator.to_string(),
        text: r.content,
        published: r.published,
        status: match r.status {
            SentStatus::Sending => "sending",
            SentStatus::Published => "published",
            SentStatus::AwaitingApproval => "awaiting_approval",
            SentStatus::NotPublished => "not_published",
            SentStatus::Closed => "closed",
            SentStatus::Deleted => "deleted",
            SentStatus::Refused => "refused",
            SentStatus::GaveUp => "gave_up",
            SentStatus::Deleting => "deleting",
        }
        .to_string(),
        error: r.error,
        next_try_secs: r.next_try_secs.map(|s| s as i64),
    }
}

fn liker(l: LikeInfo) -> Liker {
    Liker {
        identity: l.actor.to_string(),
        name: l.name,
        published: l.published,
    }
}

fn activity_item(e: ActivityEntry) -> ActivityItem {
    let named = |p: ActivityPerson| ActivityName {
        identity: p.actor.to_string(),
        name: p.name,
    };
    let count = |n: u64| n.min(u32::MAX as u64) as u32;
    let mut item = ActivityItem {
        key: e.key,
        seq: e.seq.min(i64::MAX as u64) as i64,
        at_ms: e.at_ms,
        read: e.read,
        kind: String::new(),
        post: None,
        post_text: String::new(),
        reply: None,
        people: Vec::new(),
        count: 1,
        text: String::new(),
        waiting: false,
        node: None,
        community: None,
    };
    let about = |id: CommunityId, name: Option<String>| {
        Some(ActivityCommunity {
            id: id.to_string(),
            name,
            until_ms: None,
            done: false,
        })
    };
    match e.what {
        ActivityWhat::Reply {
            post,
            post_text,
            reply,
            actor,
            name,
            content,
            waiting,
        } => {
            item.kind = "reply".into();
            item.post = Some(post.to_string());
            item.post_text = post_text;
            item.reply = Some(reply.to_string());
            item.people = vec![named(ActivityPerson { actor, name })];
            item.text = content;
            item.waiting = waiting;
        }
        ActivityWhat::Liked {
            post,
            post_text,
            people,
            count: n,
        } => {
            item.kind = "liked".into();
            item.post = Some(post.to_string());
            item.post_text = post_text;
            item.people = people.into_iter().map(named).collect();
            item.count = count(n);
        }
        ActivityWhat::Reshared {
            post,
            post_text,
            people,
            count: n,
        } => {
            item.kind = "reshared".into();
            item.post = Some(post.to_string());
            item.post_text = post_text;
            item.people = people.into_iter().map(named).collect();
            item.count = count(n);
        }
        ActivityWhat::Followed { node, person } => {
            item.kind = "followed".into();
            item.node = Some(node.to_string());
            item.people = person.into_iter().map(named).collect();
        }
        ActivityWhat::KnowsYou { node, person, note } => {
            item.kind = "knows_you".into();
            item.node = Some(node.to_string());
            item.people = vec![named(person)];
            item.text = note;
        }
        ActivityWhat::ReplyPublished {
            post,
            reply,
            creator,
            creator_name,
            content,
        } => {
            item.kind = "reply_published".into();
            item.post = Some(post.to_string());
            item.reply = Some(reply.to_string());
            item.people = vec![ActivityName {
                identity: creator.to_string(),
                name: creator_name.unwrap_or_default(),
            }];
            item.text = content;
        }
        ActivityWhat::WriterOffered {
            community,
            community_name,
            moderator,
            open_until_ms,
            accepted,
            ..
        } => {
            item.kind = "writer_offer".into();
            item.people = vec![named(moderator)];
            item.community = Some(ActivityCommunity {
                id: community.to_string(),
                name: community_name,
                until_ms: Some(open_until_ms),
                done: accepted,
            });
        }
        ActivityWhat::WriterSuggested {
            community,
            community_name,
            subject,
            recognized,
        } => {
            item.kind = "writer_suggested".into();
            item.people = vec![named(subject)];
            item.community = Some(ActivityCommunity {
                id: community.to_string(),
                name: community_name,
                until_ms: None,
                done: recognized,
            });
        }
        ActivityWhat::MembershipEarned {
            community,
            community_name,
        } => {
            item.kind = "membership_earned".into();
            item.community = about(community, community_name);
        }
        ActivityWhat::SubscriptionStopped {
            community,
            community_name,
            why,
        } => {
            item.kind = match why {
                StoppedBy::NoNode => "community_no_node",
                StoppedBy::NoRoom => "community_no_room",
                StoppedBy::Unknown => "community_stopped",
            }
            .into();
            item.community = about(community, community_name);
        }
        ActivityWhat::LeavingGivenUp {
            community,
            community_name,
            confirmed,
        } => {
            item.kind = match confirmed {
                0 => "leaving_undelivered",
                _ => "leaving_few_confirmed",
            }
            .into();
            item.community = about(community, community_name);
        }
        ActivityWhat::CommunityReplied(a) => {
            item.kind = "community_replied".into();
            answered(&mut item, a);
        }
        ActivityWhat::CommunityReacted(a) => {
            item.kind = "community_reacted".into();
            answered(&mut item, a);
        }
        ActivityWhat::SponsorAsked {
            community,
            community_name,
            post,
            author,
        } => {
            item.kind = "sponsor_asked".into();
            item.post = Some(post.to_string());
            item.people = vec![named(author)];
            item.community = about(community, community_name);
        }
        ActivityWhat::SponsorAnswered {
            community,
            community_name,
            post,
            sponsor,
            answer,
            waits,
        } => {
            item.kind = match answer {
                rpc::AskStanding::Sponsored if waits => "sponsored_waits",
                rpc::AskStanding::Sponsored => "sponsored",
                rpc::AskStanding::No => "sponsor_no",
                rpc::AskStanding::Cant => "sponsor_cant",
                rpc::AskStanding::OneOpen => "sponsor_busy",
                rpc::AskStanding::OutOfTime => "sponsor_silent",
                rpc::AskStanding::OnItsWay
                | rpc::AskStanding::Asked
                | rpc::AskStanding::Unknown => "unknown",
            }
            .into();
            item.post = Some(post.to_string());
            item.people = vec![named(sponsor)];
            item.community = about(community, community_name);
        }
        ActivityWhat::PostNotConfirmed {
            community,
            community_name,
            post,
            until_ms,
        } => {
            item.kind = "post_not_confirmed".into();
            item.post = Some(post.to_string());
            item.community = about(community, community_name).map(|about| ActivityCommunity {
                until_ms: Some(until_ms),
                ..about
            });
        }
        ActivityWhat::Unknown => item.kind = "unknown".into(),
    }
    item
}

/// Who answered something of the owner's in a community, in `item`.
fn answered(item: &mut ActivityItem, a: rpc::CommunityAnswered) {
    item.post = Some(a.post.to_string());
    item.reply = a.reply.map(|r| r.to_string());
    item.people = a
        .people
        .into_iter()
        .map(|p| ActivityName {
            identity: p.actor.to_string(),
            name: p.name,
        })
        .collect();
    item.count = a.count.min(u32::MAX as u64) as u32;
    item.text = a.text;
    item.community = Some(ActivityCommunity {
        id: a.community.to_string(),
        name: a.community_name,
        until_ms: None,
        done: false,
    });
}

fn node_info(p: Pairing) -> NodeInfo {
    NodeInfo {
        name: p.name,
        identity: p.identity.to_string(),
        paired: p.paired,
    }
}

fn carrier_state(c: osp_client::osp_proto::rpc::CarrierStatus) -> CarrierState {
    let n = |v: usize| v.min(u32::MAX as usize) as u32;
    let gb = |v: u64| v.min(u32::MAX as u64) as u32;
    let b = |v: u64| v.min(i64::MAX as u64) as i64;
    CarrierState {
        carrying: c.carrying,
        off: c.off,
        paused: c.paused,
        metered: c.metered,
        seed: c.seed,
        jobs: n(c.jobs),
        upload_share: c.upload_share.into(),
        upload_mbps: c.upload_mbps,
        upload_from: c.upload_from,
        circuits: n(c.circuits),
        bytes: b(c.bytes),
        hops: c.hops,
        month_bytes: b(c.month_bytes),
        month_budget: c.month_budget.map(b),
        over_budget: c.over_budget,
        data_cap_gb: gb(c.data_cap_gb),
        monthly_gb: c.monthly_gb.map(gb),
        seeds: n(c.seeds),
        standing: n(c.standing),
        probation: n(c.probation),
    }
}

fn post(item: FeedItem) -> Post {
    let author = item
        .actor_name
        .unwrap_or_else(|| item.actor.fmt_short().to_string());
    let (reshared_by, resharer_hosts) = match item.reshared_by {
        Some(by) => (
            Some(by.name.unwrap_or_else(|| by.actor.fmt_short().to_string())),
            by.hosting,
        ),
        None => found_resharers(&item.found_reshares),
    };
    Post {
        id: item.id.to_string(),
        author_identity: item.actor.to_string(),
        author_picture: item.actor_picture.map(|blob| blob.to_string()),
        author,
        published: item.published,
        text: item.content,
        media: item
            .attachments
            .into_iter()
            .map(|a| Media {
                is_video: a.attachment.kind == MediaKind::Video,
                blob: a.attachment.blob.to_string(),
                media_type: a.attachment.media_type,
                size: a.attachment.size as i64,
                width: a.attachment.width,
                height: a.attachment.height,
                duration_ms: a.attachment.duration_ms.map(|d| d as u32),
                thumbnail_blob: a.attachment.thumbnail.map(|t| t.blob.to_string()),
                on_node: a.local,
                still_on_node: a.still.then_some(true),
            })
            .collect(),
        reshared_by,
        resharer_hosts,
        found_through: item.found_through,
        deletable: item.deletable.map(|id| id.to_string()),
        resharers: item.resharers,
        likes: item.likes.map(|n| n.min(u32::MAX as u64) as u32),
        liked: item.liked,
        reshared: item.reshared.map(|id| id.to_string()),
        opened: item.opened,
        regions: item.regions,
        places: match item.places.is_empty() {
            true => None,
            false => Some(item.places.into_iter().map(Into::into).collect()),
        },
    }
}

/// Who reshared a post found through a directory (ADR 0025), for the card's
/// "Reshared by" line: the newest one with a name, and how many others, so
/// a newcomer sees who passed it on. A post nobody reshared gets nothing.
fn found_resharers(found: &[ResharedBy]) -> (Option<String>, bool) {
    if found.is_empty() {
        return (None, false);
    }
    let others = found.len() - 1;
    // "who hosts a copy" reads right only for one.
    let hosts = others == 0 && found[0].hosting;
    let text = match found.iter().find_map(|r| r.name.as_deref()) {
        Some(name) if others == 0 => name.to_string(),
        Some(name) if others == 1 => format!("{name} and 1 other"),
        Some(name) => format!("{name} and {others} others"),
        None if others == 0 => "1 person".to_string(),
        None => format!("{} people", found.len()),
    };
    (Some(text), hosts)
}

/// A new device key, as 64 hex digits, for the app to keep in the phone's
/// secure storage.
#[frb(sync)]
pub fn new_device_key() -> String {
    osp_client::new_device_key()
}

/// Makes sure a ticket looks like a pairing ticket before trying to pair:
/// `OSPPAIR1`, or `OSPPAIR2` from a node with its own relays (ADR 0044).
#[frb(sync)]
pub fn is_pairing_ticket(text: String) -> bool {
    osp_client::osp_proto::is_pairing_ticket(&text)
}

/// Whether text looks like a follow ticket.
#[frb(sync)]
pub fn is_follow_ticket(text: String) -> bool {
    text.trim().to_ascii_uppercase().starts_with("OSP1")
}

/// What an OSP code shares (ADR 0039 §4): a person, a post and its author,
/// or something in a community (Doc 46, R6).
pub struct SharedCode {
    /// The code, written out in full.
    pub code: String,
    /// The invite code inside it: the person's, or the post author's. Empty
    /// for a community, which is nobody's.
    pub invite: String,
    /// The person, or the post's author. Empty for a community.
    pub actor: String,
    /// The post's ID, for a post code.
    pub post: Option<String>,
    /// Instead of all those, for a community code.
    pub community: Option<SharedCommunity>,
}

/// A community, or a thread or reply in it, and where to read it.
pub struct SharedCommunity {
    pub id: String,
    pub post: Option<String>,
    pub reply: Option<String>,
    /// Nodes that carry it, by their media endpoints; at least one.
    pub nodes: Vec<String>,
}

/// What of a link into a community her node carries is on it.
pub enum LinkedIn {
    /// All the link names.
    Here,
    /// The thread, and the reply came and is still being checked.
    Checking,
    /// The thread, and the reply was found and not kept: there's no room for
    /// it, or it didn't pass her node's checks.
    NotKept,
    /// The thread, and not the reply: the nodes that answered don't give it.
    NoReply,
    /// The thread, and not the reply, and no node could be asked just now.
    NotAsked,
    /// Not even the post.
    NoPost,
}

/// A community she looks at without subscribing, as one node shows it (Doc
/// 46, R7).
pub struct LookedAt {
    /// From its founding record, which her node checked.
    pub name: Option<String>,
    /// The newest first.
    pub posts: Vec<LookedAtPost>,
    /// That node has more of them.
    pub more: bool,
    /// Her node has no more room for looking around, and read no further.
    pub full: bool,
}

/// A post there. Nobody's name: a profile goes to a community's nodes only.
pub struct LookedAtPost {
    pub id: String,
    pub author_identity: String,
    pub placed_ms: i64,
    /// Empty if it isn't shown, and `not_shown` says why.
    pub text: String,
    /// Photos and videos it has. Looking fetches none.
    pub files: u32,
    pub not_shown: Option<CommunityNotShown>,
}

/// A thread there, as far as it was read.
pub struct LookedInThread {
    pub replies: Vec<LookedAtReply>,
    pub more: bool,
    pub full: bool,
}

pub struct LookedAtReply {
    pub id: String,
    pub parent: Option<String>,
    pub author_identity: String,
    pub published_ms: i64,
    pub text: Option<String>,
    pub not_shown: Option<CommunityNotShown>,
    pub checked: LookedAtStanding,
}

/// What a reply says its author is there, and whether her node could check
/// it.
pub enum LookedAtStanding {
    /// Nothing: an emoji, which anyone may send.
    NoneNamed,
    /// A founding member, by the founding record.
    Founding,
    /// Somebody a member's node vouched for. Not checked.
    Unchecked,
}

/// A community she looked at, and what her node still holds of it.
pub struct CommunityLook {
    pub id: String,
    pub name: Option<String>,
    /// The node it's read from.
    pub from: String,
    pub bytes: i64,
    /// When it goes.
    pub until_ms: i64,
}

/// A community and the nodes to reach it through, from a link or from its
/// code (4.7's), which names nothing in it and may name no node.
fn community_in(text: &str) -> Result<CommunityLink> {
    if let Some(OspCode::Community(link)) = OspCode::find_in(text) {
        return Ok(link);
    }
    let (community, from) = parse_code(text).map_err(|e| anyhow::anyhow!(e))?;
    Ok(CommunityLink {
        community,
        post: None,
        reply: None,
        from,
    })
}

/// Reads an OSP code, such as one pasted where an invite code goes. A
/// malformed one fails with a message to show as it is.
#[frb(sync)]
pub fn read_osp_code(text: String) -> Result<SharedCode> {
    Ok(shared_code(text.parse::<OspCode>()?))
}

/// The first OSP code in `text`, as on the clipboard, if any.
#[frb(sync)]
pub fn find_osp_code(text: String) -> Option<SharedCode> {
    OspCode::find_in(&text).map(shared_code)
}

fn shared_code(code: OspCode) -> SharedCode {
    let ticket = code.ticket();
    SharedCode {
        code: code.to_string(),
        invite: ticket.map(ToString::to_string).unwrap_or_default(),
        actor: ticket.map(|t| t.actor.to_string()).unwrap_or_default(),
        post: match &code {
            OspCode::Post { id, .. } => Some(id.to_string()),
            OspCode::Person(_) | OspCode::Community(_) => None,
        },
        community: match &code {
            OspCode::Community(c) => Some(SharedCommunity {
                id: c.community.to_string(),
                post: c.post.map(|id| id.to_string()),
                reply: c.reply.map(|id| id.to_string()),
                nodes: c.from.iter().map(ToString::to_string).collect(),
            }),
            OspCode::Person(_) | OspCode::Post { .. } => None,
        },
    }
}

fn universe(s: universe::Snapshot) -> UniverseSnapshot {
    let count = |n: u64| n.min(i64::MAX as u64) as i64;
    UniverseSnapshot {
        version: s.version,
        level: match s.level {
            universe::Level::Universe => UniverseLevel::Universe,
            universe::Level::Galaxy => UniverseLevel::Galaxy,
            universe::Level::Cluster => UniverseLevel::Cluster,
            universe::Level::Local => UniverseLevel::Local,
            universe::Level::Close => UniverseLevel::Close,
        },
        region: s.region,
        path: s.path,
        groups: s
            .groups
            .into_iter()
            .map(|g| UniverseGroup {
                id: g.id,
                parent: g.parent,
                from: g.from,
                people: g.people,
                bright: g.bright,
                lit: g.lit,
                x: g.at[0],
                y: g.at[1],
            })
            .collect(),
        people: s
            .people
            .into_iter()
            .map(|p| UniversePerson {
                identity: p.actor.to_string(),
                name: p.name,
                picture: p.picture.map(|h| h.to_string()),
                step: p.step,
                followed: p.followed,
                known: p.known,
                found_through: p.found_through,
                posts: count(p.posts),
                media: count(p.media),
                reshares: count(p.reshares),
                last_post: p.last_post,
                x: p.at[0],
                y: p.at[1],
                group: p.group,
                bright: p.bright,
                lit: p.lit,
            })
            .collect(),
        lines: s
            .lines
            .into_iter()
            .map(|l| UniverseLine {
                kind: match l.kind {
                    universe::LineKind::Reshared => LineKind::Reshared,
                    universe::LineKind::CreditedEarly => LineKind::CreditedEarly,
                },
                from: l.from,
                to: l.to,
                count: l.count,
                last: l.last,
            })
            .collect(),
        more_people: count(s.more_people),
        machines: s
            .machines
            .into_iter()
            .map(|m| UniverseMachine {
                words: m.words,
                state: match m.state {
                    universe::MachineState::HeardOf => MachineState::HeardOf,
                    universe::MachineState::Met => MachineState::Met,
                    universe::MachineState::AnsweredLately => MachineState::AnsweredLately,
                    universe::MachineState::Faded => MachineState::Faded,
                },
                directory: m.directory,
                activity: match m.activity {
                    universe::ActivityBand::None => ActivityBand::None,
                    universe::ActivityBand::Some => ActivityBand::Some,
                    universe::ActivityBand::ALot => ActivityBand::ALot,
                },
            })
            .collect(),
        network: s.network.map(|n| NetworkTotals {
            posts_hosted: count(n.posts_hosted),
            bytes_served: count(n.bytes_served),
            people_found: count(n.people_found),
        }),
        sky: s
            .sky
            .into_iter()
            .map(|c| SkyCell {
                level: c.level,
                x: c.x,
                y: c.y,
                people: c.people,
                creators: c.creators,
                lit: c.lit,
                at_x: c.at[0],
                at_y: c.at[1],
            })
            .collect(),
    }
}

fn path_hop(h: connected::Hop) -> PathHop {
    use connected::How;
    let (how, steps) = match h.how {
        How::Follows => (HopKind::Follows, 1),
        How::Knows => (HopKind::Knows, 1),
        How::Reshared => (HopKind::Reshared, 1),
        How::CreditedEarly => (HopKind::CreditedEarly, 1),
        How::Gap { steps } => (HopKind::Gap, steps),
    };
    PathHop {
        identity: h.to.to_string(),
        how,
        steps,
    }
}

fn universe_event(e: universe::Event) -> UniverseEvent {
    use universe::EventWhat;
    let mut out = UniverseEvent {
        seq: e.seq,
        first: e.first,
        last: e.last,
        count: e.count,
        kind: EventKind::Found,
        words: None,
        people: 0,
        from: None,
        author: None,
        post: None,
        bytes: 0,
        host: None,
        kept_by_copy: false,
        from_author: false,
        met: false,
    };
    match e.what {
        EventWhat::Found { directory, people } => {
            out.words = Some(directory);
            out.people = people;
        }
        EventWhat::Reshared { from, author, post } => {
            out.kind = EventKind::Reshared;
            out.from = Some(from.to_string());
            out.author = Some(author.to_string());
            out.post = Some(post.to_string());
        }
        EventWhat::Fetched {
            author,
            post,
            bytes,
            host,
            kept_by_copy,
            from_author,
        } => {
            out.kind = EventKind::Fetched;
            out.from_author = from_author;
            out.author = author.map(|a| a.to_string());
            out.post = post.map(|p| p.to_string());
            out.bytes = bytes;
            out.host = host.map(|h| h.to_string());
            out.kept_by_copy = kept_by_copy;
        }
        EventWhat::Served {
            author,
            post,
            bytes,
        } => {
            out.kind = EventKind::Served;
            out.author = author.map(|a| a.to_string());
            out.post = post.map(|p| p.to_string());
            out.bytes = bytes;
        }
        EventWhat::Machine { words, met } => {
            out.kind = EventKind::Machine;
            out.words = Some(words);
            out.met = met;
        }
    }
    out
}

fn found_person(p: osp_client::osp_proto::rpc::PersonInfo) -> FoundPerson {
    FoundPerson {
        identity: p.actor.to_string(),
        name: p.name,
        summary: p.summary,
        followed: p.followed,
        found_through: p.found_through,
        newest: p.newest,
        regions: p.regions,
        picture: p.picture.map(|blob| blob.to_string()),
    }
}

/// Something the owner blocked: `kind` is `account`, `post` or `file`.
pub struct BlockedThing {
    pub kind: String,
    pub id: String,
    /// A person's name, if known when they were blocked, or the start of
    /// their ID.
    pub name: Option<String>,
    /// When, as RFC 3339.
    pub since: String,
}

fn block_target(kind: &str, id: &str) -> Result<BlockTarget> {
    Ok(match kind {
        "account" => BlockTarget::Account { actor: id.parse()? },
        "post" => BlockTarget::Post { id: id.parse()? },
        "file" => BlockTarget::File { hash: id.parse()? },
        other => bail!("can't block a {other}"),
    })
}

/// What a subscription's node does for its community (ADR 0047 §4.1).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityState {
    Checking,
    Active,
    Paused,
}

/// Why a subscription shows nothing yet (ADR 0047 §4.5).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityCatchUp {
    Synchronizing,
    Unavailable,
    OutOfDate,
}

/// Something the owner should know about a subscription, as the node names
/// it; the app writes the words (Doc 44, R2).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityConditionKind {
    RecordsNeedRoom,
    OutOfDate,
    WantsRoom,
    RecentHistoryOnly,
    OwnPostNoRoom,
    DiskNearlyFull,
    EarlierLeavingUnsettled,
    MembershipRecordsNotBack,
    NoNodeToAsk,
    /// Active, with no node to pull it from. `short_of_nodes` has what the
    /// node saw, for this one and the next (ADR 0047, amended 2026-12-22,
    /// part 5).
    NoNodeToPullFrom,
    /// Active and arriving, from 1 node: for her to know, and nothing she
    /// has to act on.
    OneNodeToPullFrom,
}

/// A community's code, read: whose it is, and the nodes it names.
pub struct CommunityCode {
    pub id: String,
    pub nodes: Vec<String>,
    /// What a link names in it, if it's one.
    pub post: Option<String>,
    pub reply: Option<String>,
}

/// What a node asked for a community's founding record did so far (ADR
/// 0047, amended 2026-12-22, part 3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityContactAnswer {
    NotAsked,
    NoAnswer,
    Busy,
    /// It answered, and isn't serving this community.
    NotServing,
    /// It sent a founding record that failed its checks.
    BadRecord,
    Served,
}

/// How a check ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityCheckEnd {
    Subscribed,
    /// Its 10 minutes passed.
    TimedOut,
    Cancelled,
    /// The founding record passed, and found no room in the budget.
    NoRoom,
}

/// One node a new subscription's check asks.
pub struct CommunityContact {
    /// Its code: its media endpoint.
    pub code: String,
    pub answer: CommunityContactAnswer,
    /// How often it was asked.
    pub asks: u32,
}

/// The node's check of a community's founding record.
pub struct CommunityCheckState {
    /// The community's ID.
    pub id: String,
    /// The time left as the node answered, in milliseconds. None once it
    /// ended, and for one after a pause for room, which has no end.
    pub left_ms: Option<i64>,
    /// It's of a subscription she had, whose records went with a pause for
    /// room: the node asks the nodes it kept, and names none of them.
    pub after_pause: bool,
    /// In the order they're asked.
    pub contacts: Vec<CommunityContact>,
    /// How many nodes it has asked.
    pub asked: u32,
    /// None while it goes on.
    pub ended: Option<CommunityCheckEnd>,
}

/// Her communities, as one answer gives them.
pub struct CommunityList {
    pub subscriptions: Vec<CommunitySub>,
    /// Those she left whose other members may not all know yet. None from an
    /// older node.
    pub leavings: Vec<CommunityLeft>,
}

/// A community she left, and where her leaving stands (ADR 0048, "Delivering
/// the withdrawal").
pub struct CommunityLeft {
    pub id: String,
    /// While the node still holds its founding record.
    pub name: Option<String>,
    pub state: CommunityLeavingState,
    /// How many other nodes have confirmed it. With one, it has reached the
    /// community.
    pub confirmed: u32,
}

/// Where a leaving stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityLeavingState {
    /// Still going out to other members' nodes, until 3 have confirmed it.
    Delivering,
    /// 30 days passed without 3 nodes confirming it. It goes out again if
    /// she subscribes again.
    GaveUp,
    /// A membership record signed on another of her devices hasn't reached
    /// this node, so whether leaving was public isn't known.
    Unsettled,
    /// Something a later node says.
    Unknown,
}

/// Her membership of a community (ADR 0048 §5.7), which the app says in
/// plain words. It has no score, no count and nothing of how far along she
/// is.
pub struct CommunityMembershipState {
    pub standing: CommunityStanding,
    /// When it lapsed, or when she left, in Unix milliseconds. None for a
    /// lapse whose date her node no longer has.
    pub since_ms: Option<i64>,
    /// When she's a member again after leaving, in Unix milliseconds. None
    /// if she won't be one then, by what her node holds now.
    pub again_ms: Option<i64>,
    /// What she may do as a member: now, or once her membership is back.
    pub role: Option<CommunityRole>,
    /// Her node vouches for members whose nodes help it.
    pub vouching: bool,
    /// The offers to be a Writer she can accept now.
    pub offers: Vec<CommunityWriterOffer>,
}

/// Whether she's a recognized member now, and if not, why not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityStanding {
    Member,
    /// It ran out. It comes back by itself once her node has helped other
    /// members again.
    Lapsed,
    /// She left, publicly, and has subscribed again.
    Withdrawn,
    /// Under the community's discipline.
    Restricted,
    /// Not known yet.
    Pending,
    /// Never a member, by the records her node holds.
    Never,
    /// Something a later node says.
    Unknown,
}

/// What a member may do, each including those before it (ADR 0048 §5.3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommunityRole {
    Reader,
    Writer,
    Moderator,
    Founder,
}

/// A moderator's offer to her to be a Writer (ADR 0048 §5.4).
pub struct CommunityWriterOffer {
    /// For `community_accept_writer`.
    pub recognition: String,
    /// The moderator's identity.
    pub moderator: String,
    /// The name they give themselves, where her node has it. Not checked.
    pub moderator_name: Option<String>,
    /// The last moment it can be accepted, in Unix milliseconds.
    pub open_until_ms: i64,
}

/// A Reader a moderator might make a Writer (ADR 0048 §5.4).
pub struct CommunityWriterSuggestion {
    pub identity: String,
    /// The name they give themselves, where her node has it. Not checked.
    pub name: Option<String>,
    /// Members who suggested them. The app says whether there's one or more,
    /// and never how many: it's no tally of votes.
    pub nominators: u32,
    /// Their node has served hers in the last 30 days.
    pub served_here: bool,
    /// Until when an offer made to them is open, in Unix milliseconds.
    pub offered_until_ms: Option<i64>,
}

/// One community subscribed to. Every figure is the node's.
pub struct CommunitySub {
    pub id: String,
    pub name: Option<String>,
    pub state: CommunityState,
    pub catch_up: Option<CommunityCatchUp>,
    /// When she subscribed, in Unix milliseconds.
    pub since_ms: i64,
    /// Bytes of its files held for it, and how many files.
    pub held_bytes: i64,
    pub files: i64,
    /// Bytes of its records kept.
    pub records_bytes: i64,
    /// Its share of the community budget now.
    pub share_bytes: i64,
    pub limit_mb: Option<u32>,
    pub conditions: Vec<CommunityConditionKind>,
    /// Unsubscribing would sign a public withdrawal.
    pub recognized_member: bool,
    /// While it's Checking. An older node leaves it out.
    pub check: Option<CommunityCheckState>,
    /// The codes of the contacts she gave for it, in the order given: 8 at
    /// most. An older node leaves them out.
    pub contacts: Vec<String>,
    /// Set with `NoNodeToPullFrom` or `OneNodeToPullFrom`.
    pub short_of_nodes: Option<CommunityShortOfNodes>,
    /// Where she stands there. An older node leaves it out.
    pub membership: Option<CommunityMembershipState>,
}

/// What a node with no node to pull a community from, or one, saw. How many
/// nodes, never which.
pub struct CommunityShortOfNodes {
    /// Nodes it can pull the community from now: 0 or 1.
    pub nodes: u32,
    /// For how long it has had 1 or none, in milliseconds, as the node
    /// counts it.
    pub for_ms: i64,
    /// Nodes it tried and can't pull from.
    pub tried: u32,
}

/// The community budget (Doc 44, R3): counted figures, not disk use.
pub struct CommunityBudgetState {
    pub budget_mb: u32,
    pub counted_bytes: i64,
    /// Free disk is under the node's floor.
    pub under_floor: bool,
}

impl From<osp_client::osp_proto::rpc::CommunitySubscription> for CommunitySub {
    fn from(s: osp_client::osp_proto::rpc::CommunitySubscription) -> Self {
        use osp_client::osp_proto::rpc::{CatchUp, SubscriptionCondition as C, SubscriptionState};
        Self {
            id: s.community.to_string(),
            name: s.name,
            state: match s.state {
                SubscriptionState::Checking => CommunityState::Checking,
                SubscriptionState::Active => CommunityState::Active,
                SubscriptionState::Paused => CommunityState::Paused,
            },
            catch_up: s.catch_up.map(|c| match c {
                CatchUp::Synchronizing => CommunityCatchUp::Synchronizing,
                CatchUp::Unavailable => CommunityCatchUp::Unavailable,
                CatchUp::OutOfDate => CommunityCatchUp::OutOfDate,
            }),
            since_ms: s.since_ms,
            held_bytes: s.held_bytes as i64,
            files: s.files as i64,
            records_bytes: s.records_bytes as i64,
            share_bytes: s.share_bytes as i64,
            limit_mb: s.limit_mb.map(|mb| u32::try_from(mb).unwrap_or(u32::MAX)),
            conditions: s
                .conditions
                .into_iter()
                .map(|c| match c {
                    C::RecordsNeedRoom => CommunityConditionKind::RecordsNeedRoom,
                    C::OutOfDate => CommunityConditionKind::OutOfDate,
                    C::WantsRoom => CommunityConditionKind::WantsRoom,
                    C::RecentHistoryOnly => CommunityConditionKind::RecentHistoryOnly,
                    C::OwnPostNoRoom => CommunityConditionKind::OwnPostNoRoom,
                    C::DiskNearlyFull => CommunityConditionKind::DiskNearlyFull,
                    C::EarlierLeavingUnsettled => CommunityConditionKind::EarlierLeavingUnsettled,
                    C::MembershipRecordsNotBack => CommunityConditionKind::MembershipRecordsNotBack,
                    C::NoNodeToAsk => CommunityConditionKind::NoNodeToAsk,
                })
                // The node tells of these two in a field of their own.
                .chain(s.short_of_nodes.map(|seen| match seen.nodes {
                    0 => CommunityConditionKind::NoNodeToPullFrom,
                    _ => CommunityConditionKind::OneNodeToPullFrom,
                }))
                .collect(),
            recognized_member: s.recognized_member,
            check: s.check.map(CommunityCheckState::from),
            contacts: s.contacts.iter().map(EndpointId::to_string).collect(),
            short_of_nodes: s.short_of_nodes.map(|seen| CommunityShortOfNodes {
                nodes: seen.nodes,
                for_ms: seen.for_ms,
                tried: seen.tried,
            }),
            membership: s.membership.map(CommunityMembershipState::from),
        }
    }
}

impl From<osp_client::osp_proto::rpc::CommunityMembership> for CommunityMembershipState {
    fn from(m: osp_client::osp_proto::rpc::CommunityMembership) -> Self {
        use osp_client::osp_proto::rpc::{MemberRole, MembershipStatus as S};
        let (standing, since_ms, again_ms) = match m.status {
            S::Member => (CommunityStanding::Member, None, None),
            S::Lapsed { at_ms } => (CommunityStanding::Lapsed, at_ms, None),
            S::Withdrawn { since_ms, again_ms } => {
                (CommunityStanding::Withdrawn, Some(since_ms), again_ms)
            }
            S::Restricted => (CommunityStanding::Restricted, None, None),
            S::Pending => (CommunityStanding::Pending, None, None),
            S::Never => (CommunityStanding::Never, None, None),
            S::Unknown => (CommunityStanding::Unknown, None, None),
        };
        Self {
            standing,
            since_ms,
            again_ms,
            role: m.role.and_then(|role| match role {
                MemberRole::Reader => Some(CommunityRole::Reader),
                MemberRole::Writer => Some(CommunityRole::Writer),
                MemberRole::Moderator => Some(CommunityRole::Moderator),
                MemberRole::Founder => Some(CommunityRole::Founder),
                // The app says Reader where none is given, which is true of
                // every member.
                MemberRole::Unknown => None,
            }),
            vouching: m.vouching,
            offers: m
                .offers
                .into_iter()
                .map(|o| CommunityWriterOffer {
                    recognition: o.recognition.to_string(),
                    moderator: o.moderator.to_string(),
                    moderator_name: o.moderator_name,
                    open_until_ms: o.open_until_ms,
                })
                .collect(),
        }
    }
}

impl From<osp_client::osp_proto::rpc::CommunityLeaving> for CommunityLeft {
    fn from(left: osp_client::osp_proto::rpc::CommunityLeaving) -> Self {
        use osp_client::osp_proto::rpc::LeavingState as L;
        Self {
            id: left.community.to_string(),
            name: left.name,
            confirmed: left.confirmed,
            state: match left.state {
                L::Delivering => CommunityLeavingState::Delivering,
                L::GaveUp => CommunityLeavingState::GaveUp,
                L::Unsettled => CommunityLeavingState::Unsettled,
                L::Unknown => CommunityLeavingState::Unknown,
            },
        }
    }
}

impl From<osp_client::osp_proto::rpc::CommunityCheck> for CommunityCheckState {
    fn from(c: osp_client::osp_proto::rpc::CommunityCheck) -> Self {
        use osp_client::osp_proto::rpc::{CheckEnd, ContactAnswer as A};
        Self {
            id: c.community.to_string(),
            left_ms: c.left_ms,
            after_pause: c.ends_ms.is_none(),
            contacts: c
                .contacts
                .into_iter()
                .map(|contact| CommunityContact {
                    code: contact.endpoint.to_string(),
                    answer: match contact.answer {
                        A::NotAsked => CommunityContactAnswer::NotAsked,
                        A::NoAnswer => CommunityContactAnswer::NoAnswer,
                        A::Busy => CommunityContactAnswer::Busy,
                        A::NotServing => CommunityContactAnswer::NotServing,
                        A::BadRecord => CommunityContactAnswer::BadRecord,
                        A::Served => CommunityContactAnswer::Served,
                    },
                    asks: u32::from(contact.asks),
                })
                .collect(),
            asked: c.asked,
            ended: c.ended.map(|end| match end {
                CheckEnd::Subscribed => CommunityCheckEnd::Subscribed,
                CheckEnd::TimedOut => CommunityCheckEnd::TimedOut,
                CheckEnd::Cancelled => CommunityCheckEnd::Cancelled,
                CheckEnd::NoRoom => CommunityCheckEnd::NoRoom,
            }),
        }
    }
}

impl From<osp_client::osp_proto::rpc::CommunityBudgetInfo> for CommunityBudgetState {
    fn from(b: osp_client::osp_proto::rpc::CommunityBudgetInfo) -> Self {
        Self {
            budget_mb: u32::try_from(b.budget_mb).unwrap_or(u32::MAX),
            counted_bytes: b.counted_bytes as i64,
            under_floor: b.under_floor,
        }
    }
}

/// A node's code: its media endpoint.
fn node_code(code: &str) -> Result<EndpointId> {
    code.trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("that isn't a node's code"))
}

/// A community's ID, as the app holds it.
/// Where a page of a community's posts ended, for the next one.
pub struct CommunityPostPlace {
    pub ms: i64,
    pub community: String,
    pub post: String,
}

/// Where a page of answers ended, for the next one.
pub struct CommunityReplyPlace {
    pub ms: i64,
    pub reply: String,
}

pub struct CommunityPostsPage {
    pub posts: Vec<CommunityPostItem>,
    /// None after the last.
    pub next: Option<CommunityPostPlace>,
}

/// Why something isn't shown where it stands.
pub enum CommunityNotShown {
    Deleted,
    Withdrawn,
    Unconfirmed,
    Blocked,
    Listed,
    /// Something a newer node tells of.
    Unknown,
}

impl From<rpc::NotShown> for CommunityNotShown {
    fn from(why: rpc::NotShown) -> Self {
        match why {
            rpc::NotShown::Deleted => Self::Deleted,
            rpc::NotShown::Withdrawn => Self::Withdrawn,
            rpc::NotShown::Unconfirmed => Self::Unconfirmed,
            rpc::NotShown::Blocked => Self::Blocked,
            rpc::NotShown::Listed => Self::Listed,
            rpc::NotShown::Unknown => Self::Unknown,
        }
    }
}

/// A post placed in a community, as the node shows it (Doc 46).
pub struct CommunityPostItem {
    pub community: String,
    /// The community's name, or the start of its code.
    pub community_name: String,
    pub id: String,
    pub author_identity: String,
    /// The author's name, or the start of their ID.
    pub author: String,
    pub placed_ms: i64,
    /// The post. None if it isn't shown, and `not_shown` says why.
    pub post: Option<Post>,
    pub not_shown: Option<CommunityNotShown>,
    pub confirmed: bool,
    /// The owner paused the community, so nothing new comes.
    pub paused: bool,
    /// Since when its thread takes no new replies. None while it's open.
    pub closed_ms: Option<i64>,
    /// Replies on the node, without reactions.
    pub replies: u32,
    /// Of those, the ones since the owner last looked. None if never.
    pub new_replies: Option<u32>,
    /// There may be more than the node holds: "24+ replies".
    pub may_lack: bool,
    /// The owner can look at its author's profile, follow them, and suggest
    /// them as a Writer.
    pub has_profile: bool,
    pub can_follow: bool,
    pub can_suggest: bool,
}

pub struct CommunityReaction {
    pub emoji: String,
    pub count: u32,
    /// The owner's own, to take back.
    pub own: Option<String>,
}

pub struct CommunityReplyItem {
    pub id: String,
    pub parent: Option<String>,
    pub author_identity: String,
    /// Their name, or the start of their ID.
    pub author: String,
    pub author_picture: Option<String>,
    pub own: bool,
    pub published_ms: i64,
    /// None if it isn't shown, and `not_shown` says why.
    pub text: Option<String>,
    pub not_shown: Option<CommunityNotShown>,
    pub is_new: bool,
    /// The owner's own, which no other node has read yet.
    pub waiting: bool,
    /// How deep it is in the page: 0 answers what the page is about.
    pub depth: u32,
    /// Answers under it, and of those the ones not in this page.
    pub answers: u32,
    pub answers_left: u32,
    pub reactions: Vec<CommunityReaction>,
    /// Reactions of more kinds than are listed.
    pub other_reactions: u32,
    /// The owner can look at its author's profile, follow them, and suggest
    /// them as a Writer.
    pub has_profile: bool,
    pub can_follow: bool,
    pub can_suggest: bool,
}

/// What the node has of a thread (ADR 0049, 6.0h). None of it is a fault.
pub struct CommunityThreadReading {
    pub since_ms: Option<i64>,
    pub missing: u32,
    pub earlier: bool,
    pub found: u32,
    pub members_uncertain: bool,
    pub newcomers_uncertain: bool,
    /// Whether *Look for more* is offered.
    pub look_for_more: bool,
}

impl From<rpc::ThreadReading> for CommunityThreadReading {
    fn from(r: rpc::ThreadReading) -> Self {
        Self {
            look_for_more: r.look_for_more(),
            since_ms: r.since_ms,
            missing: r.missing,
            earlier: r.earlier,
            found: r.found,
            members_uncertain: r.members_uncertain,
            newcomers_uncertain: r.newcomers_uncertain,
        }
    }
}

/// A page of posts kept on the phone, and when it was read.
pub struct SavedCommunityPosts {
    pub page: CommunityPostsPage,
    pub read_ms: i64,
}

/// A thread's first page kept on the phone, and when it was read.
pub struct SavedCommunityThread {
    pub view: CommunityThreadView,
    pub read_ms: i64,
}

fn unix_ms(at: std::time::SystemTime) -> i64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub struct CommunityThreadView {
    pub post: CommunityPostItem,
    pub reactions: Vec<CommunityReaction>,
    pub other_reactions: u32,
    /// For a page under a reply: that reply, last, and what it answers,
    /// from the top down.
    pub above: Vec<CommunityReplyItem>,
    pub above_more: bool,
    /// Each after what it answers.
    pub replies: Vec<CommunityReplyItem>,
    pub next: Option<CommunityReplyPlace>,
    pub reading: CommunityThreadReading,
    /// For `community_thread_looked`.
    pub upto: i64,
    pub may: CommunityMayReply,
}

/// A community's name, or the start of its code.
fn community_name(name: Option<String>, id: &osp_client::osp_proto::CommunityId) -> String {
    name.unwrap_or_else(|| id.to_string().chars().take(10).collect())
}

/// A community the owner subscribes to, and whether they may post there.
pub struct CommunityDestination {
    pub id: String,
    pub name: String,
    pub may: CommunityMayPost,
    /// Whether their profile goes there already. A post takes it along.
    pub profile: CommunityShowsProfile,
}

pub enum CommunityMayPost {
    Yes,
    NeedsSponsor,
    /// Not known there yet.
    Settling,
    Paused,
    /// The post is there, or on its way.
    There,
    Unknown,
}

impl From<rpc::MayPost> for CommunityMayPost {
    fn from(may: rpc::MayPost) -> Self {
        match may {
            rpc::MayPost::Yes => Self::Yes,
            rpc::MayPost::NeedsSponsor => Self::NeedsSponsor,
            rpc::MayPost::Settling => Self::Settling,
            rpc::MayPost::Paused => Self::Paused,
            rpc::MayPost::There => Self::There,
            rpc::MayPost::Unknown => Self::Unknown,
        }
    }
}

/// Where a post of the owner's stands in one community.
pub struct PostInCommunity {
    pub id: String,
    pub name: String,
    pub state: PostInState,
    /// Why it isn't there yet, while it waits; of one that was there before,
    /// `Sponsor` if it takes somebody to put it there again.
    pub why: Option<PostWaitsFor>,
    /// Until when one too few members' nodes saw in time is shown.
    pub until_ms: Option<i64>,
    /// The community is paused: what she does about it goes there later.
    pub paused: bool,
    /// Whom she asked last to sponsor it there.
    pub ask: Option<SponsorAsk>,
    /// Who sponsored it there, by name, if it never was there and it's for
    /// her to say whether it's posted.
    pub sponsored_by: Option<String>,
}

/// A request of hers for a sponsor (Doc 46, R5).
pub struct SponsorAsk {
    pub sponsor_identity: String,
    /// Their name, or the start of their ID.
    pub sponsor: String,
    pub asked_ms: i64,
    pub state: SponsorAskState,
}

pub enum SponsorAskState {
    /// Their node hasn't said yet that it has it.
    OnItsWay,
    Asked,
    Sponsored,
    No,
    /// They can't sponsor there.
    Cant,
    /// Another request of hers there is open with them.
    OneOpen,
    OutOfTime,
    Unknown,
}

impl From<rpc::AskInfo> for SponsorAsk {
    fn from(ask: rpc::AskInfo) -> Self {
        use rpc::AskStanding as Standing;
        Self {
            sponsor_identity: ask.sponsor.identity.to_string(),
            sponsor: named(&ask.sponsor),
            asked_ms: ask.asked_ms,
            state: match ask.state {
                Standing::OnItsWay => SponsorAskState::OnItsWay,
                Standing::Asked => SponsorAskState::Asked,
                Standing::Sponsored => SponsorAskState::Sponsored,
                Standing::No => SponsorAskState::No,
                Standing::Cant => SponsorAskState::Cant,
                Standing::OneOpen => SponsorAskState::OneOpen,
                Standing::OutOfTime => SponsorAskState::OutOfTime,
                Standing::Unknown => SponsorAskState::Unknown,
            },
        }
    }
}

/// Somebody's name, or the start of their ID, as everywhere in a community.
fn named(person: &rpc::NamedPerson) -> String {
    person
        .name
        .clone()
        .unwrap_or_else(|| no_name(&person.identity))
}

/// Somebody she can ask to sponsor a post.
pub struct PossibleSponsor {
    pub identity: String,
    pub name: String,
    pub picture: Option<String>,
    pub followed: bool,
}

/// Somebody asks her to sponsor a post of theirs.
pub struct SponsorRequest {
    pub community: String,
    pub community_name: String,
    pub author_identity: String,
    /// What they call themselves.
    pub author: String,
    /// She follows them.
    pub followed: bool,
    /// They're a member there.
    pub member: bool,
    pub post: String,
    pub text: String,
    /// Photos and videos it has.
    pub files: u32,
    /// What the post opens with, from its author's node.
    pub code: String,
    pub note: String,
    pub asked_ms: i64,
    /// When she can sponsor there again, if she can't now.
    pub again_ms: Option<i64>,
}

/// What came of her yes to one.
pub struct SponsorOutcome {
    pub came: SponsorCame,
    /// When she can sponsor there again, if that's why it wasn't signed.
    pub again_ms: Option<i64>,
}

pub enum SponsorCame {
    Sponsored,
    /// 10 are open there, or were given in the last 14 days.
    Limit,
    /// She can't sponsor there now.
    Cant,
    /// It was answered or taken back already, or ran out.
    Gone,
    Unknown,
}

/// The sponsorships she gave in a community.
pub struct SponsorshipsGiven {
    pub given: Vec<SponsorshipGiven>,
    /// When she can give one again, if she can't now.
    pub again_ms: Option<i64>,
}

pub struct SponsorshipGiven {
    pub id: String,
    pub post: String,
    pub author_identity: String,
    pub author: String,
    pub given_ms: i64,
    pub state: SponsorshipState,
}

pub enum SponsorshipState {
    Open,
    Placed,
    Withdrawn,
    Over,
    Unknown,
}

pub enum PostInState {
    /// Nothing was asked for: `ask` or `sponsored_by` has what there is.
    NotThere,
    Waiting,
    Unconfirmed,
    Confirmed,
    TooFew,
    TakenOut,
    Unknown,
}

pub enum PostWaitsFor {
    /// Another node of the community.
    AnotherNode,
    /// The node's next round.
    NextRound,
    Paused,
    Settling,
    Sponsor,
    /// Room on the node for the owner's own post there.
    Room,
    Unknown,
}

impl From<rpc::PlacedIn> for PostInCommunity {
    fn from(p: rpc::PlacedIn) -> Self {
        use rpc::{NotPlacedYet as Why, PlacedState as State};
        Self {
            id: p.community.to_string(),
            name: community_name(p.name, &p.community),
            state: match p.state {
                State::NotThere => PostInState::NotThere,
                State::Waiting => PostInState::Waiting,
                State::Unconfirmed => PostInState::Unconfirmed,
                State::Confirmed => PostInState::Confirmed,
                State::TooFew => PostInState::TooFew,
                State::TakenOut => PostInState::TakenOut,
                State::Unknown => PostInState::Unknown,
            },
            why: p.why.map(|why| match why {
                Why::NobodyRead => PostWaitsFor::AnotherNode,
                Why::NextRound => PostWaitsFor::NextRound,
                Why::Paused => PostWaitsFor::Paused,
                Why::Settling => PostWaitsFor::Settling,
                Why::NeedsSponsor => PostWaitsFor::Sponsor,
                Why::NoRoom => PostWaitsFor::Room,
                Why::TooSoon | Why::There | Why::Unknown => PostWaitsFor::Unknown,
            }),
            until_ms: p.until_ms,
            paused: p.paused,
            ask: p.ask.map(SponsorAsk::from),
            sponsored_by: p.sponsored_by.as_ref().map(named),
        }
    }
}

/// What the owner may write in a thread now, as the node has it. The node
/// checks again when they do.
pub struct CommunityMayReply {
    /// The subscription is active: a paused one sends nothing.
    pub active: bool,
    /// Text, or only emoji until a member's node has vouched for theirs.
    pub text: bool,
    /// Replies and reactions left today, and how many a day has.
    pub left: u32,
    pub a_day: u32,
    pub day_ends_ms: i64,
    /// They may close and reopen the thread.
    pub close: bool,
    pub profile: CommunityShowsProfile,
}

impl From<rpc::MayReply> for CommunityMayReply {
    fn from(m: rpc::MayReply) -> Self {
        Self {
            active: m.active,
            text: m.text,
            left: m.left,
            a_day: m.a_day,
            day_ends_ms: m.day_ends_ms,
            close: m.close,
            profile: m.profile.into(),
        }
    }
}

/// Whether the owner's profile goes with what they write in a community.
pub enum CommunityShowsProfile {
    /// They weren't asked yet: it doesn't.
    NotAsked,
    Yes,
    No,
    /// They have a post there, which takes it along.
    Posted,
}

impl From<rpc::ShowsProfile> for CommunityShowsProfile {
    fn from(shows: rpc::ShowsProfile) -> Self {
        match shows {
            // What a newer node says isn't a yes: she's asked.
            rpc::ShowsProfile::NotAsked | rpc::ShowsProfile::Unknown => Self::NotAsked,
            rpc::ShowsProfile::Yes => Self::Yes,
            rpc::ShowsProfile::No => Self::No,
            rpc::ShowsProfile::Posted => Self::Posted,
        }
    }
}

/// What became of a reply.
pub struct CommunityReplySent {
    /// The reply, signed and on the node.
    pub id: Option<String>,
    /// Or why it wasn't.
    pub why_not: Option<CommunityNoReply>,
    /// For a day that's used up, when the next begins.
    pub again_ms: Option<i64>,
}

pub enum CommunityNoReply {
    NotActive,
    NoPost,
    NoParent,
    Closed,
    DayFull,
    EmojiOnly,
    Length,
    NoRoom,
    /// Something a newer node tells of.
    Unknown,
}

impl From<rpc::NoReply> for CommunityNoReply {
    fn from(why: rpc::NoReply) -> Self {
        match why {
            rpc::NoReply::NotActive => Self::NotActive,
            rpc::NoReply::NoPost => Self::NoPost,
            rpc::NoReply::NoParent => Self::NoParent,
            rpc::NoReply::Closed => Self::Closed,
            rpc::NoReply::DayFull => Self::DayFull,
            rpc::NoReply::EmojiOnly => Self::EmojiOnly,
            rpc::NoReply::Length => Self::Length,
            rpc::NoReply::NoRoom => Self::NoRoom,
            rpc::NoReply::Unknown => Self::Unknown,
        }
    }
}

/// What a look for more brought.
pub struct CommunityLookedFor {
    pub replies: u32,
    /// Of those, the ones the node knew were missing.
    pub recovered: u32,
    pub not_kept: u32,
    pub reading: CommunityThreadReading,
}

pub struct CommunityPersonView {
    pub identity: String,
    /// Their name, or the start of their ID.
    pub name: String,
}

pub struct CommunityAboutView {
    pub name: Option<String>,
    pub founded_ms: Option<i64>,
    pub founders: Vec<CommunityPersonView>,
    pub rules: String,
    /// The node keeps replies since then. None if it keeps them all, or
    /// hasn't listed them yet.
    pub replies_since_ms: Option<i64>,
    /// A founder's node that keeps the whole discussion for others, and
    /// can't any more.
    pub no_longer_fits: bool,
    pub profile: CommunityShowsProfile,
    /// Activity tells of replies to the owner here. None from a node that
    /// doesn't tell of any.
    pub tells_replies: Option<bool>,
}

fn reactions(r: rpc::Reactions) -> (Vec<CommunityReaction>, u32) {
    let kinds = r
        .kinds
        .into_iter()
        .map(|k| CommunityReaction {
            emoji: k.emoji,
            count: k.count,
            own: k.own.map(|id| id.to_string()),
        })
        .collect();
    (kinds, r.others)
}

/// How somebody without a name here is shown.
fn no_name(actor: &PublicKey) -> String {
    format!("No name ({})", actor.fmt_short())
}

fn object_id(id: &str) -> Result<ObjectId> {
    id.trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("that isn't the ID of a post or a reply"))
}

fn community_id(id: &str) -> Result<CommunityId> {
    id.trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("that isn't a community's code"))
}

#[cfg(test)]
mod tests {
    use osp_client::SecretKey;

    use super::*;

    fn by(name: Option<&str>, hosting: bool) -> ResharedBy {
        let actor = SecretKey::from_bytes(&[name.map_or(0, |n| n.len() as u8); 32]).public();
        ResharedBy {
            actor,
            name: name.map(String::from),
            announce: ObjectId::of(b"reshare"),
            published: String::new(),
            hosting,
        }
    }

    #[test]
    fn a_found_post_says_who_reshared_it() {
        assert_eq!(found_resharers(&[]), (None, false));
        assert_eq!(
            found_resharers(&[by(Some("Jimmy"), true)]),
            (Some("Jimmy".into()), true)
        );
        // The newest with a name, and how many others; hosting only for one.
        let two = [by(None, true), by(Some("Jimmy"), false)];
        assert_eq!(
            found_resharers(&two),
            (Some("Jimmy and 1 other".into()), false)
        );
        let three = [by(None, false), by(None, false), by(None, true)];
        assert_eq!(found_resharers(&three), (Some("3 people".into()), false));
    }

    fn item(id: ObjectId, actor: PublicKey, photo: Option<BlobHash>) -> FeedItem {
        FeedItem {
            id,
            actor,
            actor_name: None,
            published: String::new(),
            content: String::new(),
            attachments: photo
                .into_iter()
                .map(|blob| osp_client::osp_proto::rpc::AttachmentInfo {
                    attachment: osp_client::osp_proto::Attachment {
                        kind: MediaKind::Image,
                        media_type: "image/jpeg".into(),
                        blob,
                        size: 1,
                        width: 1,
                        height: 1,
                        duration_ms: None,
                        name: None,
                        thumbnail: None,
                        profile: String::new(),
                    },
                    local: false,
                    still: false,
                })
                .collect(),
            reshared_by: None,
            found_through: None,
            deletable: None,
            found_reshares: vec![],
            resharers: None,
            likes: None,
            liked: false,
            reshared: None,
            opened: false,
            regions: vec![],
            actor_picture: None,
            places: Vec::new(),
        }
    }

    #[test]
    fn the_app_hides_listed_posts_files_and_replies_but_not_the_spared() {
        use osp_client::osp_proto::lists::{file_entry, post_entry, HideKind, HideList};

        let key = SecretKey::from_bytes(&[3; 32]);
        let (kim, me, excepted) = (
            SecretKey::from_bytes(&[4; 32]).public(),
            SecretKey::from_bytes(&[5; 32]).public(),
            SecretKey::from_bytes(&[6; 32]).public(),
        );
        let (words, photo) = (ObjectId::of(b"words"), BlobHash::from_bytes([9; 32]));
        let mut list = HideList::new(key.public());
        list.add(HideKind::Post, post_entry(&words), "2026-11-17T00:00:00Z");
        list.add(HideKind::File, file_entry(&photo), "2026-11-17T00:00:00Z");
        let hider = Hider {
            listed: Listed::new(&list),
            spared: [me, excepted].into_iter().collect(),
        };

        assert!(hider.hides(&item(words, kim, None)));
        assert!(hider.hides(&item(ObjectId::of(b"other"), kim, Some(photo))));
        assert!(!hider.hides(&item(ObjectId::of(b"other"), kim, None)));
        // The owner's own, and someone excepted, aren't hidden.
        assert!(!hider.hides(&item(words, me, Some(photo))));
        assert!(!hider.hides(&item(words, excepted, None)));

        let reply = |actor| ReplyInfo {
            id: words,
            post: ObjectId::of(b"post"),
            actor,
            name: String::new(),
            content: String::new(),
            published: String::new(),
            state: ReplyStatus::Published,
            why: None,
            seq: 1,
        };
        assert!(hider.hides_reply(&reply(kim)));
        assert!(!hider.hides_reply(&reply(excepted)));
    }

    #[test]
    fn a_check_is_passed_on_as_the_node_told_it() {
        use osp_client::osp_proto::{
            community::CommunityId,
            rpc::{
                CheckEnd as E, CommunityCheck, CommunitySubscription, ContactAnswer as A,
                ContactStatus, SubscriptionCondition, SubscriptionState,
            },
        };
        use {CommunityCheckEnd as End, CommunityContactAnswer as Did};

        let node = |n: u8| SecretKey::from_bytes(&[n; 32]).public();
        let community = CommunityId::from_bytes([30; 32]);
        let answers = [
            (A::NotAsked, Did::NotAsked),
            (A::NoAnswer, Did::NoAnswer),
            (A::Busy, Did::Busy),
            (A::NotServing, Did::NotServing),
            (A::BadRecord, Did::BadRecord),
            (A::Served, Did::Served),
        ];
        let check = CommunityCheck {
            community,
            began_ms: 1_000,
            ends_ms: Some(601_000),
            left_ms: Some(420_000),
            contacts: (1..)
                .zip(answers)
                .map(|(n, (answer, _))| ContactStatus {
                    endpoint: node(n),
                    answer,
                    asks: n,
                })
                .collect(),
            asked: 5,
            ended: None,
        };
        let told = CommunityCheckState::from(check.clone());
        assert_eq!(told.id, community.to_string());
        assert_eq!((told.left_ms, told.asked), (Some(420_000), 5));
        assert!(!told.after_pause && told.ended.is_none());
        assert_eq!(told.contacts.len(), answers.len());
        for ((n, contact), (answer, did)) in (1..).zip(&told.contacts).zip(answers) {
            assert_eq!(contact.code, node(n).to_string());
            assert!(contact.answer == did, "{answer:?}");
            assert_eq!(contact.asks, u32::from(n));
        }

        for (end, how) in [
            (E::Subscribed, End::Subscribed),
            (E::TimedOut, End::TimedOut),
            (E::Cancelled, End::Cancelled),
            (E::NoRoom, End::NoRoom),
        ] {
            let ended = CommunityCheckState::from(CommunityCheck {
                left_ms: None,
                ended: Some(end),
                ..check.clone()
            });
            assert!(ended.ended == Some(how), "{end:?}");
            // It was a new subscription's, over or not.
            assert!(!ended.after_pause && ended.left_ms.is_none());
        }

        // One after a pause for room, with nobody left to ask, comes with
        // its subscription.
        let sub = CommunitySub::from(CommunitySubscription {
            community,
            state: SubscriptionState::Checking,
            since_ms: 1_000,
            catch_up: None,
            held_bytes: 0,
            records_bytes: 0,
            share_bytes: 0,
            limit_mb: None,
            files: 0,
            problems: vec![],
            conditions: vec![SubscriptionCondition::NoNodeToAsk],
            name: None,
            recognized_member: false,
            check: Some(CommunityCheck {
                ends_ms: None,
                left_ms: None,
                contacts: vec![],
                asked: 3,
                ..check
            }),
            contacts: vec![],
            short_of_nodes: None,
            discussion: None,
            membership: None,
        });
        assert!(sub.conditions == [CommunityConditionKind::NoNodeToAsk]);
        assert!(sub.contacts.is_empty() && sub.short_of_nodes.is_none());
        let again = sub.check.expect("the check");
        assert!(again.after_pause && again.left_ms.is_none());
        assert_eq!(again.asked, 3);
    }

    /// The notice of part 5 comes as a condition like the others, after
    /// those the node named, with what the node saw. A subscription without
    /// it has neither. Her contacts come by their codes, in her order.
    #[test]
    fn contacts_and_the_notice_for_too_few_nodes_are_passed_on() {
        use osp_client::osp_proto::{
            community::CommunityId,
            rpc::{CommunitySubscription, ShortOfNodes, SubscriptionCondition, SubscriptionState},
        };
        use CommunityConditionKind as Kind;

        let node = |n: u8| SecretKey::from_bytes(&[n; 32]).public();
        let contacts = vec![node(3), node(1), node(2)];
        let sub = |conditions, short_of_nodes| {
            CommunitySub::from(CommunitySubscription {
                community: CommunityId::from_bytes([30; 32]),
                state: SubscriptionState::Active,
                since_ms: 1_000,
                catch_up: None,
                held_bytes: 0,
                records_bytes: 0,
                share_bytes: 0,
                limit_mb: None,
                files: 0,
                problems: vec![],
                conditions,
                name: None,
                recognized_member: false,
                check: None,
                contacts: contacts.clone(),
                short_of_nodes,
                discussion: None,
                membership: None,
            })
        };
        let short = |nodes, tried| {
            Some(ShortOfNodes {
                nodes,
                for_ms: 7_500_000,
                tried,
            })
        };

        let none = sub(vec![SubscriptionCondition::WantsRoom], short(0, 5));
        assert!(none.conditions == [Kind::WantsRoom, Kind::NoNodeToPullFrom]);
        let seen = none.short_of_nodes.expect("what the node saw");
        assert_eq!((seen.nodes, seen.for_ms, seen.tried), (0, 7_500_000, 5));
        let codes: Vec<String> = contacts.iter().map(|c| c.to_string()).collect();
        assert_eq!(none.contacts, codes);

        let one = sub(vec![], short(1, 0));
        assert!(one.conditions == [Kind::OneNodeToPullFrom]);
        let seen = one.short_of_nodes.expect("what the node saw");
        assert_eq!((seen.nodes, seen.tried), (1, 0));

        let enough = sub(vec![], None);
        assert!(enough.conditions.is_empty() && enough.short_of_nodes.is_none());
        assert!(enough.membership.is_none(), "an older node doesn't say");
    }

    /// Where she stands comes as the node says it: since when, until when,
    /// what she is there, and an offer with who made it.
    #[test]
    fn membership_is_passed_on_as_the_node_says_it() {
        use osp_client::osp_proto::rpc::{
            CommunityMembership, MemberRole, MembershipStatus, WriterOffer,
        };
        let bob = SecretKey::from_bytes(&[2; 32]).public();
        let recognition = ObjectId::from_bytes([48; 32]);
        let said = |status, role, offers| {
            CommunityMembershipState::from(CommunityMembership {
                status,
                role,
                vouching: false,
                offers,
            })
        };

        let member = said(
            MembershipStatus::Member,
            Some(MemberRole::Reader),
            vec![WriterOffer {
                recognition,
                moderator: bob,
                moderator_name: Some("Bob".into()),
                published_ms: 5,
                open_until_ms: 9,
            }],
        );
        assert!(member.standing == CommunityStanding::Member && !member.vouching);
        assert!(member.role == Some(CommunityRole::Reader));
        let [offer] = &member.offers[..] else {
            panic!("one offer");
        };
        assert_eq!(offer.recognition, recognition.to_string());
        assert_eq!(offer.moderator, bob.to_string());
        assert_eq!(offer.moderator_name.as_deref(), Some("Bob"));
        assert_eq!(offer.open_until_ms, 9);

        // With its date, or none once her node no longer has it.
        for at_ms in [Some(7), None] {
            let lapsed = said(
                MembershipStatus::Lapsed { at_ms },
                Some(MemberRole::Writer),
                vec![],
            );
            assert!(lapsed.standing == CommunityStanding::Lapsed);
            assert!(lapsed.role == Some(CommunityRole::Writer));
            assert_eq!((lapsed.since_ms, lapsed.again_ms), (at_ms, None));
        }
        let left = said(
            MembershipStatus::Withdrawn {
                since_ms: 7,
                again_ms: Some(8),
            },
            Some(MemberRole::Founder),
            vec![],
        );
        assert!(left.standing == CommunityStanding::Withdrawn);
        assert_eq!((left.since_ms, left.again_ms), (Some(7), Some(8)));
        for (status, standing) in [
            (MembershipStatus::Restricted, CommunityStanding::Restricted),
            (MembershipStatus::Pending, CommunityStanding::Pending),
            (MembershipStatus::Never, CommunityStanding::Never),
            (MembershipStatus::Unknown, CommunityStanding::Unknown),
        ] {
            let m = said(status, None, vec![]);
            assert!(m.standing == standing && m.role.is_none() && m.since_ms.is_none());
        }
        let newer = said(MembershipStatus::Member, Some(MemberRole::Unknown), vec![]);
        assert!(newer.standing == CommunityStanding::Member && newer.role.is_none());
    }

    /// An entry about a community names it, whoever it's about, and whether
    /// anything's left to do. One a later node adds is passed on as unknown.
    #[test]
    fn activity_about_a_community_is_passed_on() {
        let community = CommunityId::from_bytes([30; 32]);
        let community_name = Some("Gardeners".to_string());
        let bob = SecretKey::from_bytes(&[2; 32]).public();
        let person = ActivityPerson {
            actor: bob,
            name: "Bob".into(),
        };
        let item = |what| {
            activity_item(ActivityEntry {
                key: "community:1".into(),
                seq: 1,
                at_ms: 2,
                read: false,
                what,
            })
        };

        let offer = item(ActivityWhat::WriterOffered {
            community,
            community_name: community_name.clone(),
            recognition: ObjectId::from_bytes([48; 32]),
            moderator: person.clone(),
            open_until_ms: 9,
            accepted: true,
        });
        assert_eq!(offer.kind, "writer_offer");
        assert_eq!(offer.people[0].name, "Bob");
        let about = offer.community.expect("the community");
        assert_eq!(about.id, community.to_string());
        assert_eq!(about.name, community_name);
        assert!(about.until_ms == Some(9) && about.done);

        let suggested = item(ActivityWhat::WriterSuggested {
            community,
            community_name: None,
            subject: person.clone(),
            recognized: false,
        });
        assert_eq!(suggested.kind, "writer_suggested");
        assert_eq!(suggested.people[0].identity, bob.to_string());
        assert!(!suggested.community.expect("the community").done);

        let stopped = |why| ActivityWhat::SubscriptionStopped {
            community,
            community_name: None,
            why,
        };
        let given_up = |confirmed| ActivityWhat::LeavingGivenUp {
            community,
            community_name: None,
            confirmed,
        };
        for (what, kind) in [
            (
                ActivityWhat::MembershipEarned {
                    community,
                    community_name: None,
                },
                "membership_earned",
            ),
            (stopped(StoppedBy::NoNode), "community_no_node"),
            (stopped(StoppedBy::NoRoom), "community_no_room"),
            (stopped(StoppedBy::Unknown), "community_stopped"),
            (given_up(0), "leaving_undelivered"),
            (given_up(1), "leaving_few_confirmed"),
        ] {
            let said = item(what);
            assert_eq!(said.kind, kind);
            assert_eq!(
                said.community.expect("the community").id,
                community.to_string()
            );
        }
        let later = item(ActivityWhat::Unknown);
        assert!(later.kind == "unknown" && later.community.is_none());

        // Who answered the owner, what of theirs, and who sponsors whom.
        let [post, reply] = [49, 50].map(|n| ObjectId::from_bytes([n; 32]));
        let answered = |reply| rpc::CommunityAnswered {
            community,
            community_name: community_name.clone(),
            post,
            reply,
            count: 4,
            people: vec![person.clone()],
            text: "In the evening".into(),
        };
        let replied = item(ActivityWhat::CommunityReplied(answered(None)));
        assert_eq!(
            (replied.kind.as_str(), replied.count, replied.text.as_str()),
            ("community_replied", 4, "In the evening")
        );
        assert_eq!(
            (replied.post, replied.reply),
            (Some(post.to_string()), None)
        );
        assert_eq!(replied.people[0].name, "Bob");
        assert_eq!(
            replied.community.expect("the community").name,
            community_name
        );
        let reacted = item(ActivityWhat::CommunityReacted(answered(Some(reply))));
        assert_eq!(reacted.kind, "community_reacted");
        assert_eq!(reacted.reply, Some(reply.to_string()));

        let asks = item(ActivityWhat::SponsorAsked {
            community,
            community_name: None,
            post,
            author: person.clone(),
        });
        assert_eq!(
            (asks.kind.as_str(), asks.people[0].name.as_str()),
            ("sponsor_asked", "Bob")
        );
        for (answer, waits, kind) in [
            (rpc::AskStanding::Sponsored, false, "sponsored"),
            (rpc::AskStanding::Sponsored, true, "sponsored_waits"),
            (rpc::AskStanding::No, false, "sponsor_no"),
            (rpc::AskStanding::Cant, false, "sponsor_cant"),
            (rpc::AskStanding::OneOpen, false, "sponsor_busy"),
            (rpc::AskStanding::OutOfTime, false, "sponsor_silent"),
            (rpc::AskStanding::Unknown, false, "unknown"),
        ] {
            let said = item(ActivityWhat::SponsorAnswered {
                community,
                community_name: None,
                post,
                sponsor: person.clone(),
                answer,
                waits,
            });
            assert_eq!(
                (said.kind.as_str(), said.post),
                (kind, Some(post.to_string()))
            );
        }
        let unconfirmed = item(ActivityWhat::PostNotConfirmed {
            community,
            community_name: None,
            post,
            until_ms: 77,
        });
        assert_eq!(unconfirmed.kind, "post_not_confirmed");
        assert_eq!(
            unconfirmed.community.expect("the community").until_ms,
            Some(77)
        );
    }
}
