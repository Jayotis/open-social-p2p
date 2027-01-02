//! Messages between a home node and its own clients (ADR 0001): the local
//! command-line tool over a Unix socket, and paired phones over
//! `osp/client/0` (ADR 0008). Same framing as the social protocol.
//!
//! Each request gets one reply frame. Three requests also carry raw bytes on
//! the same stream, and are only accepted over `osp/client/0`: a `Post` with
//! `uploads` (the device sends the files after its request), `ResumeUpload`
//! (the device sends the rest of them after a `Resume` reply, then gets a
//! second reply) and `ReadBlob` (the node sends the bytes after its reply).

use std::path::PathBuf;

use iroh_base::{EndpointId, PublicKey};
use serde::{Deserialize, Serialize};

use crate::{
    connected::Connection,
    object::ObjectId,
    social::ReplyPolicy,
    ticket::PairingRelays,
    types::{Attachment, BlobHash, Person, ProfileLink},
    universe::{Event, Layer, Level, Snapshot},
};

/// Largest request frame a node reads from a paired device, in bytes. The
/// biggest request is a `Post`, whose text is limited to 10,000 bytes.
pub const MAX_REQUEST_LEN: u32 = 256 * 1024;

/// Largest request frame a node reads from a device it doesn't know. Such a
/// device may only send `Pair`, which is tiny.
pub const MAX_PAIR_REQUEST_LEN: u32 = 4 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ClientRequest {
    Status,
    /// The relays and token this node gives a phone now, as its pairing code
    /// would (ADR 0044), so a phone paired before they changed takes them.
    /// Answered with `PhoneRelays`.
    PhoneRelays,
    /// Makes a test-only community (ADR 0045 §2.5): a `fixture_founding`
    /// record signed by the node's identity, stored and carried. Only in a
    /// build with `community-fixtures`. Answered with `Community`.
    #[cfg(feature = "community-fixtures")]
    CommunityFixture {
        name: String,
        members: Vec<PublicKey>,
    },
    /// `CommunityFixture` with founders, each one of its members: they may
    /// recognize Writers (ADR 0048 §5.4), which nobody may in a community
    /// made without them. For checking the app on lab nodes.
    #[cfg(feature = "community-fixtures")]
    CommunityFixtureFounded {
        name: String,
        members: Vec<PublicKey>,
        founders: Vec<PublicKey>,
    },
    /// Signs a test-only note in a community the node carries, as its
    /// owner, with the file at `attach` on the node's machine if given (an
    /// absolute path). Only in a build with `community-fixtures`, for
    /// checking the app on lab nodes (Doc 44, R6). Answered with `Posted`.
    #[cfg(feature = "community-fixtures")]
    CommunityFixtureNote {
        community: crate::community::CommunityId,
        text: String,
        #[serde(default)]
        attach: Option<std::path::PathBuf>,
    },
    /// Subscribes to a community (ADR 0047 §4.1), reached through the media
    /// endpoints of the nodes where it was found: `contact`, then
    /// `contacts`, up to 8 in all, a node named twice counted once (amended
    /// 2026-12-22, part 3). None only when the founding record is already
    /// on the node, as on the founder's. Answered with `Subscription`:
    /// active once a contact has served its founding record and it passed
    /// its checks, or checking, for at most 10 minutes, with what each
    /// contact did so far in `check`. A contact that answers without the
    /// record doesn't end the check: another may be added with
    /// `CommunityContact`, and `CommunityCancelCheck` cancels it.
    /// Subscribing again resumes a paused one and changes nothing else.
    ///
    /// The answer comes once the check has ended or each contact given has
    /// been asked once, and after 20 seconds whatever became of it.
    /// `CommunityCheck` reads how it goes on.
    CommunitySubscribe {
        community: crate::community::CommunityId,
        #[serde(default)]
        contact: Option<EndpointId>,
        /// More nodes to reach it through, asked after `contact` in this
        /// order. A request of before 2026-12-22 has none.
        #[serde(default)]
        contacts: Vec<EndpointId>,
    },
    /// How the check of a community's founding record goes, or how the
    /// last one ended if the node still remembers: it keeps that in memory,
    /// for 10 minutes. Answered with `CommunityCheck`.
    CommunityCheck {
        community: crate::community::CommunityId,
    },
    /// Cancels the check of a new subscription's founding record, and
    /// nothing is left of it. It never ends a subscription: if a contact
    /// has served the record meanwhile the subscription is active and
    /// stays, as does one checked after a pause for room, and
    /// `CommunityUnsubscribe` is how to leave it. Answered with
    /// `CommunityCheck` as it is then: `ended` says whether it was
    /// cancelled, or had ended another way first.
    CommunityCancelCheck {
        community: crate::community::CommunityId,
    },
    /// Stops all of a community's network work, serving included, and keeps
    /// what's held.
    CommunityPause {
        community: crate::community::CommunityId,
    },
    /// Resumes a paused subscription.
    CommunityResume {
        community: crate::community::CommunityId,
    },
    /// Ends a subscription at once and signs its withdrawal. For one still
    /// being checked it cancels the check, and nothing is left. To cancel
    /// a check and never leave a subscription it may just have become:
    /// `CommunityCancelCheck`.
    CommunityUnsubscribe {
        community: crate::community::CommunityId,
    },
    /// Every subscription. Answered with `Subscriptions`.
    CommunitySubscriptions,
    /// Caps what one community may take of the community budget (ADR 0047
    /// §4.5), in megabytes, or takes the cap away. It never raises a share
    /// past the budget. Lowering it lets go at once of what's over.
    CommunityLimit {
        community: crate::community::CommunityId,
        #[serde(default)]
        mb: Option<u64>,
    },
    /// The community budget, `storage.community_quota_mb`, and what's
    /// counted against it (Doc 44, R3). Answered with `CommunityBudget`.
    CommunityBudget,
    /// Sets the community budget, in megabytes: applied at once, letting go
    /// of copies over it, and kept in config.toml, so it holds after a
    /// restart (Doc 44, R3 and R4). Answered with `CommunityBudget`.
    SetCommunityBudget {
        mb: u64,
    },
    /// Adds a node to reach a subscribed community through (ADR 0047
    /// §4.2), by its media endpoint: tried whatever a referral said of it.
    /// For a subscription being checked it's asked next, ahead of any
    /// contact waiting to be asked again; a new subscription's check takes
    /// 8 contacts at most in its life.
    ///
    /// The node keeps it among the community's contacts, 8 at most, until
    /// `CommunityContactRemove` or `CommunityUnsubscribe` (amended
    /// 2026-12-22, part 4): from there it may be tried again when the node
    /// is short of nodes to pull the community from. With 8 kept, another
    /// is tried now all the same and not kept. `CommunitySubscription`
    /// lists those kept.
    CommunityContact {
        community: crate::community::CommunityId,
        endpoint: EndpointId,
    },
    /// Takes a node off a subscribed community's contacts (ADR 0047,
    /// amended 2026-12-22, part 4). If it still waits to be tried as the
    /// owner's contact, that goes too. A node the community is pulled from
    /// stays one: it's on that list by what it served. What this node did
    /// with it and saw of it stays too, and holds as for any other: one
    /// that answered that it doesn't carry the community is left alone for
    /// the rest of its 30 days, and one this node worked with in the last
    /// 90 days may be tried again as that. Not for a new subscription still
    /// being checked, which `CommunityCancelCheck` cancels. An error if it
    /// isn't one of the contacts.
    CommunityContactRemove {
        community: crate::community::CommunityId,
        endpoint: EndpointId,
    },
    /// Whether the owner's node vouches for members of a subscribed
    /// community whose nodes help it (ADR 0048 §5.2). On unless turned off.
    /// Off, it signs no more vouchers there; those it signed stand until
    /// they run out. `CommunityMembership` says which it is.
    CommunityVouching {
        community: crate::community::CommunityId,
        on: bool,
    },
    /// Suggests `subject` to the community's moderators (ADR 0048 §5.4): a
    /// nomination, which grants nothing. The owner must be a member; one
    /// live a subject, and 10 at once.
    CommunityNominate {
        community: crate::community::CommunityId,
        subject: PublicKey,
    },
    /// Recognizes `subject`, a Reader, as a Writer: an offer until they
    /// accept. The owner must be a founder with standing.
    CommunityRecognizeWriter {
        community: crate::community::CommunityId,
        subject: PublicKey,
    },
    /// Accepts a Writer offer, within 14 days of it. The open ones come with
    /// the owner's membership (`CommunityMembership::offers`).
    CommunityAcceptWriter {
        community: crate::community::CommunityId,
        recognition: ObjectId,
    },
    /// Gives up being a Writer: resigns every recognition the owner
    /// accepted and hasn't resigned.
    CommunityResignWriter {
        community: crate::community::CommunityId,
    },
    /// For a moderator: Readers suggested as Writers, and Readers whose
    /// nodes served this one. On this node only. Answered with
    /// `WriterSuggestions`.
    CommunityWriterSuggestions {
        community: crate::community::CommunityId,
    },
    /// Sponsors `post`, by `author`, letting its author place it here as a
    /// thread within 14 days (ADR 0048 §5.5). The owner must be a Writer,
    /// moderator or founder with standing; 10 open at once, and 10 new in
    /// 14 days. Answered with `Sponsored`.
    CommunitySponsor {
        community: crate::community::CommunityId,
        post: ObjectId,
        author: PublicKey,
    },
    /// Withdraws one of the owner's sponsorships: no later placement under
    /// it. Never limited.
    CommunityWithdrawSponsorship {
        community: crate::community::CommunityId,
        sponsorship: ObjectId,
    },
    /// The people who may sponsor in the community whom the owner can ask,
    /// those they follow first (Doc 46, R5). Answered with
    /// `SponsorsToAsk`.
    CommunitySponsors {
        community: crate::community::CommunityId,
    },
    /// Asks `sponsor` to sponsor the owner's `post` there (ADR 0048, 5.5):
    /// their node and nobody else's. While that's open, a sponsorship of
    /// the post places it by itself. `note`: at most
    /// [`MAX_SPONSOR_NOTE_CHARS`](crate::social::MAX_SPONSOR_NOTE_CHARS)
    /// characters. Answered with `SponsorAsk` once their node has answered,
    /// or as it's being sent.
    CommunityAskSponsor {
        community: crate::community::CommunityId,
        post: ObjectId,
        sponsor: PublicKey,
        #[serde(default)]
        note: String,
    },
    /// The owner takes that request back: no sponsorship that still comes
    /// places the post by itself. Answered with `Ok`, or with an error if
    /// the post is placed already.
    CommunityAskSponsorBack {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// What others ask the owner to sponsor. Answered with
    /// `SponsorRequests`.
    SponsorRequests,
    /// The owner sponsors the post of such a request, or says no to it.
    /// Answered with `Sponsored`, `Ok` for a no, or `NotGiven`.
    SponsorAnswer {
        community: crate::community::CommunityId,
        post: ObjectId,
        yes: bool,
    },
    /// The sponsorships the owner gave in the community. Answered with
    /// `SponsorshipsGiven`.
    CommunitySponsorships {
        community: crate::community::CommunityId,
    },
    /// Places the owner's `post` in the community as a thread (ADR 0049,
    /// 6.1). The owner must be a Writer, moderator or founder with
    /// standing, or hold a sponsorship of the post from the last 14 days.
    /// It's confirmed once two other members' nodes have seen it. A post
    /// whose placement wasn't confirmed can be placed again after 24
    /// hours.
    ///
    /// The node signs the placement, with that moment's date, once some
    /// node has read its list of the community's posts to the end in the
    /// last 24 hours: a witness has a day from the placement's date, and
    /// none can see one no node pulls. Until then the request waits, and
    /// the node checks everything again when it signs. Answered with
    /// `Placed`, or `PlacementWaits`.
    CommunityPlace {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// Takes back a placement of `post` the owner asked for that the node
    /// hasn't signed yet. Answered with `Ok` only if the node will never
    /// sign it; if it has signed it, or is signing it as this comes, with
    /// an error that says it's too late.
    CommunityPlaceCancel {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// The placements of `post` this node holds in the community, oldest
    /// first, and the one that waits to be signed. Answered with
    /// `Placements`.
    CommunityPlacements {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// The owner takes their `post` out of the community (ADR 0049,
    /// 6.3): this community only. Every node that hears of it stops
    /// showing and serving the post there, and the thread stays, with
    /// what was said in it. A new `CommunityPlace` puts it back. Answered
    /// with `Ok`.
    CommunityWithdraw {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// The owner, a moderator, closes the thread `post` starts in the
    /// community: replies dated from now on are out, on every node,
    /// until it's reopened. Answered with `Ok`.
    CommunityThreadClose {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// The owner, a moderator, reopens it. Answered with `Ok`.
    CommunityThreadReopen {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// The owner answers in the thread `post` starts in the community
    /// (ADR 0049, 6.2): the post itself, or the reply `parent`. Anyone
    /// subscribed may, in emoji. Text opens once a member's node has
    /// vouched for the owner's, and the node names that by itself.
    /// Answered with `Replied`. A reaction the owner has there already isn't
    /// signed twice: the answer names that one.
    CommunityReply {
        community: crate::community::CommunityId,
        post: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<ObjectId>,
        text: String,
        /// Say why not by name, with `NotReplied`, instead of in words: the
        /// app has its own.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        named: bool,
        /// The reply's salt, which the phone picked at random: `SALT_BYTES`
        /// of them in hexadecimal. The same request again, when its answer
        /// was lost on the way, is the same reply, and the answer names the
        /// one that was signed. Without it the node picks one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        salt: Option<String>,
    },
    /// Whether the owner's profile may go to this community's nodes for
    /// what they reply or react there (ADR 0047, amended 2027-01-01): asked
    /// of them by the app, which says first what a profile holds. It's in
    /// what they sign from then on, and this node gives their profile out
    /// by it. Answered with `Ok`.
    CommunityShowProfile {
        community: crate::community::CommunityId,
        show: bool,
    },
    /// Whether the owner's Activity tells of replies and reactions to what
    /// they wrote in this community (Doc 46, R8). On unless turned off;
    /// `CommunityAbout` says which it is. Kept on the node alone. Answered
    /// with `Ok`.
    CommunityTellReplies {
        community: crate::community::CommunityId,
        on: bool,
    },
    /// Somebody's profile as they show themselves in this community: the
    /// newest held of one it was passed on with, or of somebody the owner
    /// follows or found. Refused of anyone else, though this node may have
    /// their profile from another community (ADR 0047, amended 2027-01-01).
    /// Answered with `Profile`.
    CommunityProfile {
        community: crate::community::CommunityId,
        actor: PublicKey,
    },
    /// Follows somebody by the profile `CommunityProfile` gives of them, as
    /// `FollowPerson` does by one a search found.
    CommunityFollow {
        community: crate::community::CommunityId,
        actor: PublicKey,
    },
    /// The owner takes back a reply of theirs: its text goes on every node
    /// that hears of it, and the reply stays as a deleted one, with what
    /// answered it under it. Answered with `Ok`.
    CommunityReplyDelete {
        community: crate::community::CommunityId,
        reply: ObjectId,
    },
    /// The replies this node holds in the thread `post` starts in the
    /// community, oldest first. Answered with `CommunityThread`.
    CommunityThread {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// A page of the posts this node shows in `community`, or in every
    /// community its owner subscribes to, each with what it holds of its
    /// thread (Doc 46, R1). Read from what's here: nothing is asked of
    /// anyone. Answered with `CommunityPosts`.
    CommunityPosts {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        community: Option<crate::community::CommunityId>,
        #[serde(default)]
        order: PostOrder,
        /// Where the last page ended.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<PostPlace>,
        /// At most [`MAX_POSTS_PAGE`].
        limit: u32,
    },
    /// A page of the thread `post` starts in `community`, as it's shown
    /// (Doc 46, R3): the answers to the post, or to the reply `under`, each
    /// with the first few under it, [`MAX_THREAD_ROWS`] replies at most.
    /// What the owner blocked and what the project's hide list holds is
    /// left out. Read from what's here. Answered with
    /// `CommunityThreadPage`.
    CommunityThreadPage {
        community: crate::community::CommunityId,
        post: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<ObjectId>,
        #[serde(default)]
        order: ReplyOrder,
        /// Where the last page of the same answers ended.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<ReplyPlace>,
    },
    /// The owner looked at the thread `post` starts in `community` as it
    /// was when a `CommunityThreadPage` said `upto`: what came since is new
    /// the next time. Kept on this node only. Answered with `Ok`.
    CommunityThreadLooked {
        community: crate::community::CommunityId,
        post: ObjectId,
        upto: u64,
    },
    /// What a community says of itself, and what this node keeps of it
    /// (Doc 46, R2). Answered with `CommunityAbout`.
    CommunityAbout {
        community: crate::community::CommunityId,
    },
    /// Read a community without subscribing to it (ADR 0049, 6.4): the
    /// node asks the node at `from`, a media endpoint that carries it, for
    /// its founding record and its placements with their posts, through
    /// a viewing endpoint, and keeps them in a private cache that is
    /// never served on. Each call reads on in that node's list. Naming
    /// another node than the last call's begins again: what the cache
    /// held of the first node's goes, but for what the node saw deleted
    /// or withdrawn, which stays out. Answered with `CommunityVisited`:
    /// what the cache holds of it.
    CommunityVisit {
        community: crate::community::CommunityId,
        from: EndpointId,
    },
    /// A visitor opens the thread `post` starts in a community read with
    /// `CommunityVisit`, or reads on in it: one page of at most 100
    /// replies, from the node the community was read from; an error if
    /// `from` is another. Answered with `CommunityVisitedThread`.
    CommunityVisitThread {
        community: crate::community::CommunityId,
        post: ObjectId,
        from: EndpointId,
    },
    /// Forget what a visit read of the community. Answered with `Ok`.
    CommunityVisitForget {
        community: crate::community::CommunityId,
    },
    /// The owner opens the thread `post` starts in the community to read
    /// replies older than this node keeps, or reads on in it (ADR 0049,
    /// 6.4): the node asks a peer for the thread's next page of at most
    /// 100 records, through a viewing endpoint, and takes what it has room
    /// for. Answered with `CommunityThreadOpened` once the page has come,
    /// or with an error if no node answered.
    CommunityThreadOpen {
        community: crate::community::CommunityId,
        post: ObjectId,
    },
    /// The owner opened a link to the thread `post` starts in the community,
    /// or to `reply` in it (Doc 46, R6). If this node lacks the reply, it
    /// asks a few peers for it and for what it answers, and then the nodes
    /// the link names, `from`, all through viewing endpoints, and takes them
    /// where there's room. Answered with `CommunityLinked`: what of the two
    /// is here.
    CommunityLinked {
        community: crate::community::CommunityId,
        post: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply: Option<ObjectId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        from: Vec<EndpointId>,
    },
    /// The communities looked at without subscribing that the node still
    /// holds something of. Answered with `CommunityVisits`.
    CommunityVisits,
    /// A follow ticket for this node's identity.
    Invite,
    /// A follow ticket for someone, for an OSP code (ADR 0039 §4): the
    /// owner's as `Invite` gives it, or another's naming the first node of
    /// the profile this node holds of them. Answered with `Ticket`.
    InviteFor {
        actor: PublicKey,
    },
    Follow {
        ticket: String,
    },
    /// Follows someone by their identity, with no follow code, if this node
    /// holds their profile, as after a search found them (ADR 0015). It names
    /// their node, and their own node is asked next.
    FollowPerson {
        actor: PublicKey,
    },
    Unfollow {
        actor: PublicKey,
    },
    Following,
    /// Publish a post.
    ///
    /// `attachments` are files on the home node's machine, so they are
    /// accepted only from the local socket. `uploads` come from a device:
    /// their bytes follow this request on the same stream, back to back, in
    /// order. Either way the node transcodes them before publishing.
    ///
    /// `upload` names a device's upload, so that after a broken connection
    /// it can carry on with `ResumeUpload` instead of starting over. A node
    /// publishes each upload at most once.
    Post {
        content: String,
        #[serde(default)]
        attachments: Vec<PathBuf>,
        #[serde(default)]
        uploads: Vec<Upload>,
        #[serde(default)]
        upload: Option<UploadId>,
    },
    /// `Post`, for a post that's to be placed in `communities` as well (Doc
    /// 46, R4): at most [`MAX_POST_COMMUNITIES`], and on its author's
    /// profile either way. The node keeps what's left to do, also while a
    /// video is prepared and across a restart, and `FeedItem::places` says
    /// how each goes. A request of its own, so that a node from before it
    /// says so, and doesn't post without them.
    PostIn {
        communities: Vec<crate::community::CommunityId>,
        content: String,
        #[serde(default)]
        attachments: Vec<PathBuf>,
        #[serde(default)]
        uploads: Vec<Upload>,
        #[serde(default)]
        upload: Option<UploadId>,
    },
    /// Where the owner may post: every community they subscribe to, for a
    /// new post, or for their `post` that's out already. Answered with
    /// `CommunityDestinations`.
    CommunityDestinations {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post: Option<ObjectId>,
    },
    Feed {
        #[serde(default = "default_feed_limit")]
        limit: u32,
    },
    Show {
        id: ObjectId,
    },
    /// Opens a post from an OSP code (ADR 0039 §4): as this node holds it,
    /// or, if it doesn't, fetched from the node `ticket` names, from a
    /// throwaway key, and kept as an opened post while the owner looks at
    /// it: the device sends `ForgetOpened` when they leave it, and the node
    /// drops it within an hour anyway. Answered with `Item`.
    OpenPost {
        id: ObjectId,
        ticket: String,
    },
    /// Drops an opened post and its media now. Answered with `Ok`.
    ForgetOpened {
        id: ObjectId,
    },
    /// Looks through the posts and profiles this node has received, on the
    /// node alone (ADR 0014). `limit` is for each of the two.
    Search {
        words: String,
        #[serde(default = "default_feed_limit")]
        limit: u32,
    },
    /// Everyone this node holds a profile of, other than its owner: the
    /// people it follows and those directories brought, newest post first,
    /// then those with none (ADR 0035's "People your node found", brought
    /// forward into P1). Like a search, it never leaves the node.
    People {
        #[serde(default = "default_feed_limit")]
        limit: u32,
    },
    /// Reshare a post; with `host`, keep a copy of its media and serve it.
    Reshare {
        id: ObjectId,
        #[serde(default)]
        host: bool,
    },
    /// Delete one of your posts or reshares (ADR 0019). Nodes running the
    /// standard software drop it as they hear; copies people saved stay.
    /// It can't be undone.
    Delete {
        id: ObjectId,
    },
    /// Make sure a post's media is stored locally; optionally export it to a
    /// directory on the home node (local socket only).
    Fetch {
        id: ObjectId,
        #[serde(default)]
        out_dir: Option<PathBuf>,
    },
    /// Sync all follows now. From the local socket this also waits for
    /// prefetching to finish; a device gets its reply once outboxes are synced.
    Sync,
    /// Start pairing a new device (local socket only). The ticket works once,
    /// within a few minutes.
    NewPairing,
    /// Make a pairing code for an app reviewer (local socket only): it lasts
    /// `days` and pairs up to `devices` devices, which are marked as the
    /// reviewer's. It replaces any review code made before.
    NewReviewPairing {
        days: u32,
        devices: u32,
    },
    /// End a review (local socket only): forget the review code and unpair
    /// the devices it paired.
    EndReview,
    /// List paired devices (local socket only).
    Devices,
    /// Forget a paired device and close its connections (local socket only).
    Unpair {
        device: EndpointId,
    },
    /// Stop fetching, serving and showing a person's posts, a post, or a
    /// file, and drop what's held of it (ADR 0042 §5). Nothing is sent to
    /// anyone. Answered with `Blocked`.
    Block {
        target: BlockTarget,
    },
    /// Undo a block. What it dropped comes back only as it's fetched again.
    Unblock {
        target: BlockTarget,
    },
    /// What the owner blocked, newest first. Answered with `Blocks`.
    Blocks,
    /// The project's hide list as this node applies it (ADR 0042 §6).
    /// Answered with `HideList`.
    HideList,
    /// Change how the node carries for other nodes (ADR 0043 §8). Each field
    /// left out stays as it is. Applied at once, and kept in config.toml.
    SetCarrying {
        #[serde(default)]
        paused: Option<bool>,
        #[serde(default)]
        metered: Option<bool>,
        #[serde(default)]
        jobs: Option<usize>,
        /// The share of the upload carrying may use, in percent.
        #[serde(default)]
        upload_share: Option<u8>,
        /// The connection's upload speed in Mbit/s, which the share is of.
        #[serde(default)]
        upload_mbps: Option<u64>,
        /// What carrying may use in a month, in GB; 0 for no limit.
        #[serde(default)]
        monthly_gb: Option<u64>,
        /// The internet plan's monthly data cap in GB; 0 for unlimited.
        #[serde(default)]
        data_cap_gb: Option<u64>,
    },
    /// The owner's answer on whether the hops this node picks may see its
    /// internet address (ADR 0043 §8). With yes, its own fetches and its
    /// media go through them; with no, through relays.
    SetHops {
        yes: bool,
    },
    /// Turn the hide list on or off. Off, everything it hid comes back; on,
    /// it's fetched again soon.
    SetHideList {
        on: bool,
    },
    /// Apply a signed hide list given by hand, as if fetched: it's checked
    /// against the same key (from the node itself only). Answered with
    /// `HideList`.
    ApplyHideList {
        list: String,
    },
    /// Except `actor` from the hide list, or with `except` false take that
    /// back: their posts aren't hidden here, and their listed files may be
    /// fetched for the owner, though never served on. Answered with
    /// `HideList`.
    HideException {
        actor: PublicKey,
        except: bool,
    },
    /// A new device's first request: the secret from a pairing ticket, and a
    /// name to show for the device (`osp/client/0` only).
    Pair {
        secret: String,
        name: String,
    },
    /// Read a blob (`osp/client/0` only). The `Blob` reply is followed by
    /// the raw bytes from `offset`: `len` of them, or up to the end. A blob
    /// the node doesn't have yet is fetched: the reply comes once the byte
    /// at `offset` is there, and the rest follow as they arrive.
    ReadBlob {
        blob: BlobHash,
        #[serde(default)]
        offset: u64,
        #[serde(default)]
        len: Option<u64>,
        /// The community whose post it's opened in: one the node lacks comes
        /// from that community's nodes, and nobody else hears of it (Doc
        /// 46, R10). Without it, it's fetched as ordinary posts' files are.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        community: Option<crate::community::CommunityId>,
    },
    /// Carry on with an upload after a broken connection, or start it if the
    /// node doesn't know it (`osp/client/0` only). Repeats the post's text
    /// and files, so the device never needs to know whether its `Post`
    /// arrived. A `Resume` reply says how many bytes the node has; the
    /// device sends the rest, counting the files back to back, and then gets
    /// the reply a `Post` gets. If the upload was published already, the
    /// first reply is `Posted`. One the node is preparing gets `Resume` with
    /// every byte at once, and the final reply once the post is ready.
    ResumeUpload {
        upload: UploadId,
        content: String,
        uploads: Vec<Upload>,
        /// The owner has read why it failed, and tries again: one that did
        /// starts over.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
    },
    /// `ResumeUpload`, for an upload that began with `PostIn`. A request of
    /// its own for the same reason: a node from before it says so, and
    /// doesn't post without the communities.
    ResumePostIn {
        communities: Vec<crate::community::CommunityId>,
        upload: UploadId,
        content: String,
        uploads: Vec<Upload>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
    },
    /// Drop an unfinished upload and the bytes the node holds of it
    /// (`osp/client/0` only). What comes of it after this is refused, also
    /// if this node hadn't heard of it: what was sent before may come after.
    CancelUpload {
        upload: UploadId,
    },
    /// How far an upload got, without sending any of it (`osp/client/0`
    /// only). The answer is `UploadStatus`.
    UploadStatus {
        upload: UploadId,
    },
    /// Write an encrypted backup of this identity to a file on the home
    /// node (local socket only, ADR 0009). With `media`, it includes the
    /// media of its own posts.
    ExportBackup {
        path: PathBuf,
        media: bool,
    },
    /// What this node measured about the peer nodes it deals with (ADR 0011).
    Peers,
    /// Who vouched for this node's owner, and their side as last gathered
    /// (ADR 0029). With `gather`, also starts gathering the side now, in the
    /// background, unless a gathering is under way.
    Vouches {
        #[serde(default)]
        gather: bool,
    },
    /// Requests to be a trusted follower still waiting for an answer, newest
    /// first, and the nodes trusted (ADR 0013).
    TrustRequests,
    /// Allows or declines the request from `node` to be a trusted follower.
    AnswerTrust {
        node: EndpointId,
        allow: bool,
    },
    /// Trusts someone this node follows, without a request: the nodes their
    /// profile lists that follow this one.
    TrustFollowed {
        actor: PublicKey,
    },
    /// Takes trust back from a person, on every node it was allowed for.
    Untrust {
        actor: PublicKey,
    },
    /// Asks someone this node follows to trust its owner, with a note
    /// saying who they are. Their node never says whether it did.
    AskTrust {
        actor: PublicKey,
        note: String,
    },
    /// Replies to `post` (or `content` text) as this node's owner (ADR 0028).
    /// The reply is kept here and sent to the post's creator's node, again
    /// and again for 30 days until it answers. A reshare's ID answers the
    /// post it shares.
    Reply {
        post: ObjectId,
        content: String,
    },
    /// The replies to a post, in thread order (ADR 0028). For one of this
    /// node's own posts, all those kept, published and hidden, and its
    /// policy. For anyone else's, one page of the published ones after
    /// `after`, read from its creator's media endpoint without showing who
    /// reads.
    Thread {
        post: ObjectId,
        #[serde(default)]
        after: u64,
    },
    /// Likes `post` as this node's owner (ADR 0038), or with `liked` false
    /// takes the like back. Sent to the post's creator's node, again and
    /// again for 7 days until it answers. A reshare's ID likes the post it
    /// shares. Answered with `Ok` once kept, before it's sent.
    Like {
        post: ObjectId,
        liked: bool,
    },
    /// Who likes one of the owner's own posts (ADR 0038), newest first.
    Likes {
        post: ObjectId,
    },
    /// The owner's Activity (ADR 0038 §3), the latest change first: replies
    /// to their posts and replies waiting, likes and reshares, new followers,
    /// people who say they know them, and their own replies published.
    /// `before` an entry's `seq` reads on past it; `limit` is at most
    /// `MAX_ACTIVITY_PAGE`. Answered from the node alone.
    ///
    /// With `communities`, entries about communities too (ADR 0048 §5.7).
    /// Without, they're left out of the page and of its count: an app from
    /// before them can't read a page with one, and an app whose owner has
    /// the Front Page switched off shows none.
    Activity {
        #[serde(default)]
        before: Option<u64>,
        #[serde(default)]
        limit: Option<u32>,
        #[serde(default)]
        communities: bool,
    },
    /// Marks Activity entries read, on the node, so the owner's devices
    /// agree: the entries named by `keys`, and with `through` every entry
    /// whose `seq` is no later. An entry that changes after takes a new `seq`
    /// and is unread again. Without `communities`, `through` leaves entries
    /// about communities as they are: the page didn't show them.
    ActivityRead {
        #[serde(default)]
        keys: Vec<String>,
        #[serde(default)]
        through: Option<u64>,
        #[serde(default)]
        communities: bool,
    },
    /// The owner's replies to others' posts, newest first, and where each
    /// stands.
    SentReplies,
    /// Replies waiting for the owner, newest first (ADR 0028).
    ReplyRequests,
    /// Answers a reply waiting among the requests.
    AnswerReply {
        reply: ObjectId,
        answer: ReplyAnswer,
    },
    /// Hides a published reply from its thread, or shows a hidden one again.
    HideReply {
        reply: ObjectId,
        hidden: bool,
    },
    /// Sets who may reply to one of this node's own posts.
    SetReplyPolicy {
        post: ObjectId,
        policy: ReplyPolicy,
    },
    /// Allows someone to reply to this node's posts from now on, blocks them,
    /// or with no `choice` forgets either.
    SetReplier {
        actor: PublicKey,
        #[serde(default)]
        choice: Option<ReplierChoice>,
    },
    /// Reaches a node over Tor and asks for its profile, timing both (local
    /// socket only, ADR 0014). Reuses the connection the last one opened.
    TorPing {
        node: EndpointId,
    },
    /// The nodes allowed a direct connection by the rule `approved` (ADR 0014).
    DirectContacts,
    /// Allows `node`, by its public ID, a direct connection under the rule
    /// `approved`. Its side's rule has to allow it too.
    AllowDirect {
        node: EndpointId,
    },
    /// Takes that back, and closes any connection with its direct endpoint.
    /// What it learned of this node's address can't be taken back.
    RemoveDirect {
        node: EndpointId,
    },
    /// This node's followers, by node, and the nodes removed as followers.
    Followers,
    /// Stops `node` being a follower: it's no longer told of new posts,
    /// named to others as holding copies, or trusted, and its subscriptions
    /// are refused until `AllowFollower`. Posts stay public, so it can still
    /// read them, as anyone can.
    RemoveFollower {
        node: EndpointId,
    },
    /// Lets a removed follower's node subscribe again.
    AllowFollower {
        node: EndpointId,
    },
    /// This node's machine name (local socket only, ADR 0015). It isn't in
    /// `Status`, which phones get and people paste, as that holds the public
    /// ID too.
    MachineName,
    /// Greets another machine by its ID (local socket only).
    MachineHello {
        machine: EndpointId,
    },
    /// Reads the directories this node knows now, as it does in the background
    /// (local socket only).
    ReadDirectories,
    /// For a directory: stops listing someone now, rather than after their
    /// node has been silent for 30 days. Readers forget them at their next
    /// read. Their node lists them again if it asks (local socket only).
    DropListed {
        actor: PublicKey,
    },
    /// Signs and publishes a new profile for this node's owner (ADR 0032).
    /// Followers get it on their next sync, directories on their next read.
    /// `icon` says what becomes of the picture.
    SetProfile {
        name: String,
        #[serde(default)]
        summary: Option<String>,
        #[serde(default)]
        links: Vec<ProfileLink>,
        #[serde(default)]
        icon: IconChange,
    },
    /// One person's profile and what this node holds of them, the same size
    /// however much that is (ADR 0032). For the owner's own, also how many
    /// people follow them and they follow.
    Profile {
        actor: PublicKey,
    },
    /// One page of a person's posts, media or reshares that this node holds,
    /// newest first: those published before `before`, a post or reshare of
    /// theirs from an earlier page, or the newest with none.
    ProfileItems {
        actor: PublicKey,
        kind: ProfileItemKind,
        #[serde(default)]
        before: Option<ObjectId>,
        #[serde(default = "default_feed_limit")]
        limit: u32,
    },
    /// What a tap on a group or a sky cell opens (ADR 0035 §2): the people
    /// in it, newest post first, and their posts and reshares, newest
    /// first, `limit` of each. `region` is `g:` or `sky:`, as in
    /// `Universe`. Answered with `Found`, from the node alone.
    RegionItems {
        region: String,
        #[serde(default = "default_feed_limit")]
        limit: u32,
    },
    /// What the Universe may show (ADR 0033): one snapshot, built on the
    /// node alone from what it already knows. Asking for it sends nothing to
    /// any other node. `region` is what to open (ADR 0034 §2, §6), as
    /// `universe::Region` writes it: none for the top, `g:` a group, `p:`
    /// standing at a person, `sky:` a cell of the public sky. `level` is
    /// ignored: the snapshot says which band it shows. No `layers` means all
    /// of them. With `since` the `version` of the snapshot the device holds,
    /// the reply is `UniverseUnchanged` if nothing changed.
    Universe {
        #[serde(default)]
        level: Level,
        #[serde(default)]
        region: Option<String>,
        #[serde(default)]
        layers: Vec<Layer>,
        #[serde(default)]
        since: Option<String>,
    },
    /// What the node did or saw lately (ADR 0036 §1): its events after
    /// `since`, a `seq` the device holds, oldest first. With none, or one
    /// past the newest the node has given (a node restored afresh), all it
    /// keeps. Answered from the node alone.
    UniverseEvents {
        #[serde(default)]
        since: Option<u64>,
    },
    /// "How are we connected?" (ADR 0037), asked by the owner's tap and
    /// nothing else: the paths the node knows from its owner to `actor`.
    /// The ones kept from their reply if they replied; otherwise the node
    /// may ask `actor`'s node `WhoVouched` once, from a throwaway key.
    HowConnected {
        actor: PublicKey,
    },
    /// "Share my Universe" (ADR 0039): the card to share outside OSP, from
    /// its own allowlist. Only the people in `named`, whom the owner
    /// ticked, are named on it, and only if it draws them.
    ShareCard {
        #[serde(default)]
        named: Vec<PublicKey>,
    },
    /// Discover's emerging groups (ADR 0046 §3.5): the groups under `@-`
    /// tags this node suggests, not hidden by an answer, one `page` of at
    /// most [`MAX_EMERGING_GROUPS`], counted from 0. Newest activity first,
    /// with at most [`GROUPS_PER_TAG`] of one tag on a page while other
    /// tags have groups left. With `dismissed`, the groups answered No
    /// instead, so a No can be found and taken back. Built from what the node
    /// holds when asked: a post deleted or hidden and a person blocked since
    /// the last pass are already gone. It sends nothing to any other node.
    EmergingGroups {
        #[serde(default)]
        dismissed: bool,
        #[serde(default)]
        page: u32,
    },
    /// The owner's answer to the emerging group `handle`, or none to take
    /// an answer back. Kept on the node only, and it sends nothing.
    AnswerGroup {
        handle: u64,
        #[serde(default)]
        answer: Option<GroupAnswer>,
    },
    /// Takes back a No by its record, from `EmergingGroups` with
    /// `dismissed`, for a group that may be gone.
    TakeBackGroup {
        record: u64,
    },
}

/// Most groups in one page of `EmergingGroups`.
pub const MAX_EMERGING_GROUPS: usize = 50;

/// Most groups of one tag on a page of `EmergingGroups` while other tags
/// have groups left, so one busy tag can't fill Discover.
pub const GROUPS_PER_TAG: usize = 3;

/// Most people shown for one emerging group, its potential founders and
/// members together.
pub const MAX_GROUP_PEOPLE: usize = 20;

/// Most posts shown for one emerging group.
pub const MAX_GROUP_POSTS: usize = 10;

/// The owner's answer to an emerging group (ADR 0046 §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupAnswer {
    /// Marked only, until stage 9 starts coordination from it.
    Interested,
    /// Hidden for 7 days.
    Later,
    /// Hidden until taken back.
    No,
}

/// One emerging group, as this node sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmergingGroup {
    /// Local to this node: it's never sent anywhere and names no community.
    pub handle: u64,
    /// The tag as most of its posts spell it, without `@-`.
    pub tag: String,
    /// How many people this node sees in it.
    pub people: u32,
    /// Its potential founders this node holds a profile of, people the
    /// owner follows first.
    pub founders: Vec<PersonInfo>,
    /// A few of its other members, the same way.
    pub members: Vec<PersonInfo>,
    /// Its newest posts under the tag.
    pub posts: Vec<FeedItem>,
    /// Different days with an act inside it, in the last 30.
    pub days: u32,
    pub answer: Option<GroupAnswer>,
}

/// A group answered No, as its record keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DismissedGroup {
    /// For `TakeBackGroup`.
    pub record: u64,
    pub tag: String,
    pub people: u32,
    /// A few of its people this node holds a profile of.
    pub members: Vec<PersonInfo>,
    /// When it was answered No (RFC 3339).
    pub at: String,
}

/// Most items in one page of `ProfileItems`.
pub const MAX_PROFILE_PAGE: u32 = 50;

/// What `SetProfile` does with the profile picture.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum IconChange {
    /// Keeps the one there is, if any.
    #[default]
    Keep,
    /// Takes the picture off the profile.
    Remove,
    /// A photo from the device, whose bytes follow the request on the same
    /// stream (`osp/client/0` only). The device shrinks it first, so it's
    /// small, and sends it again if the connection breaks.
    Upload { file: Upload },
    /// A photo on the home node's machine (local socket only).
    File { path: PathBuf },
}

/// Which of a person's things `ProfileItems` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileItemKind {
    /// Their posts, with media or without.
    Posts,
    /// Their posts with photos or videos.
    Media,
    /// Their reshares of others' posts.
    Reshares,
}

fn default_feed_limit() -> u32 {
    50
}

crate::types::hex_id! {
    /// Names one upload from a device: 32 random bytes the device picks.
    UploadId
}

/// A file a device sends with a `Post`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    /// The file's name on the device; only its extension is used.
    pub name: String,
    pub size: u64,
}

/// How far an upload got (`UploadStatus`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UploadStatus {
    /// The node has no such upload: it never arrived, was dropped after a
    /// day untouched, or its outcome was forgotten after 30 days.
    Unknown,
    /// Still arriving: the node has `received` of `total` bytes.
    Receiving {
        received: u64,
        total: u64,
    },
    /// Every byte is here and the node is preparing the post. It can't be
    /// stopped now.
    Preparing,
    Posted {
        id: ObjectId,
    },
    /// The node couldn't publish it, and why.
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ClientResponse {
    Status(StatusInfo),
    /// The answer to `PhoneRelays`: none from a node without a relay token,
    /// whose phones use n0's relays.
    PhoneRelays {
        relays: Option<PairingRelays>,
    },
    Ticket {
        ticket: String,
    },
    /// The community `CommunityFixture` made. Not behind the feature, so
    /// `osp` reads it whichever way its own crates were built; only a node
    /// built with the feature ever sends it.
    Community {
        id: crate::community::CommunityId,
    },
    /// One subscription, as `CommunitySubscribe` left it.
    Subscription(CommunitySubscription),
    /// The check of a community's founding record, open or lately ended.
    /// None if the node knows of none.
    CommunityCheck {
        check: Option<CommunityCheck>,
    },
    Subscriptions {
        subscriptions: Vec<CommunitySubscription>,
        /// Communities the owner left as a recognized member and isn't
        /// subscribed to, whose other members may not all know yet (ADR
        /// 0048, "Delivering the withdrawal").
        #[serde(default)]
        leavings: Vec<CommunityLeaving>,
    },
    CommunityBudget(CommunityBudgetInfo),
    WriterSuggestions {
        suggestions: Vec<WriterSuggestion>,
    },
    /// A sponsorship just signed.
    Sponsored {
        sponsorship: ObjectId,
    },
    /// Whom the owner can ask to sponsor a post there.
    SponsorsToAsk {
        people: Vec<SponsorToAsk>,
    },
    /// The request the owner made, and how it stands.
    SponsorAsk {
        ask: AskInfo,
    },
    SponsorRequests {
        requests: Vec<SponsorRequest>,
    },
    /// The owner said yes, and the node didn't sign it.
    NotGiven {
        why: NotGiven,
        /// When it may be given by itself, in Unix milliseconds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        again_ms: Option<i64>,
    },
    SponsorshipsGiven {
        given: Vec<GivenSponsorship>,
        /// When the owner can sponsor there again, if they can't now.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        again_ms: Option<i64>,
    },
    /// A placement just signed: not confirmed yet.
    Placed {
        placement: ObjectId,
    },
    /// The placement the owner asked for isn't signed yet: the node signs
    /// it by itself once it can.
    PlacementWaits {
        waiting: PlacementWaiting,
    },
    /// A reply just signed.
    Replied {
        reply: ObjectId,
    },
    /// Where the owner may post.
    CommunityDestinations {
        communities: Vec<Destination>,
    },
    /// The reply wasn't signed, and why, by name.
    NotReplied {
        why: NoReply,
        /// For a day that's used up, when the next begins, in Unix
        /// milliseconds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        again_ms: Option<i64>,
    },
    /// The replies this node holds in a community's thread, oldest
    /// first, and what it keeps of the thread (ADR 0049, 6.0h).
    CommunityThread {
        replies: Vec<ThreadReply>,
        #[serde(default)]
        reading: ThreadReading,
    },
    /// A page of communities' posts.
    CommunityPosts {
        posts: Vec<CommunityPost>,
        /// Where the next page begins. None after the last.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<PostPlace>,
    },
    CommunityThreadPage(Box<CommunityThreadPage>),
    CommunityAbout(Box<CommunityAboutInfo>),
    /// A community as a visit read it (ADR 0049, 6.4): what the node's
    /// private cache holds of it, as the node named in the request
    /// listed it. The node checked each record's signature and what it
    /// carries, and not its author's standing. Nothing another node gave
    /// on an earlier visit is among them.
    CommunityVisited {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        threads: Vec<VisitedThread>,
        /// The list its placements are read from goes on.
        more: bool,
        /// The node's room for visits is used up, and it read no
        /// further: forgetting a visit makes room, and so does the day
        /// each lasts.
        #[serde(default)]
        full: bool,
    },
    /// A thread as a visit read it, oldest first, from the node the
    /// community was read from.
    CommunityVisitedThread {
        replies: Vec<VisitedReply>,
        /// The list its replies are read from goes on.
        more: bool,
        /// As `CommunityVisited`'s.
        #[serde(default)]
        full: bool,
    },
    /// What a link names, and whether it's on the node.
    CommunityLinked {
        /// The post was placed in that community, as far as the node knows.
        post: bool,
        /// The reply in its thread, if the link names one and the post is
        /// here.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply: Option<LinkedReply>,
    },
    /// What the node holds of communities looked at without subscribing,
    /// the one read most lately first.
    CommunityVisits {
        visits: Vec<VisitInfo>,
    },
    /// A page of an opened thread came (ADR 0049, 6.4).
    CommunityThreadOpened {
        /// Records the page brought that this node now holds.
        stored: u32,
        /// Records the page named that this node doesn't hold: no room
        /// for them, or they didn't pass its checks.
        not_kept: u32,
        /// Replies of the thread the look brought.
        #[serde(default)]
        replies: u32,
        /// Of those, the ones this node knew were missing: "Found 9 of
        /// the 12."
        #[serde(default)]
        recovered: u32,
        reading: ThreadReading,
    },
    Placements {
        placements: Vec<PlacementInfo>,
        /// The one the owner asked for that isn't signed yet.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        waiting: Option<PlacementWaiting>,
        /// Where the post stands there, if a placement of it is held
        /// (ADR 0049, 6.3).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post: Option<PostState>,
        /// Whether its thread is closed to replies dated now.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        closed: bool,
    },
    Ok,
    Posted {
        id: ObjectId,
    },
    Following {
        follows: Vec<FollowInfo>,
    },
    Feed {
        items: Vec<FeedItem>,
    },
    Item {
        item: FeedItem,
    },
    /// What a search found, the best match first in each list.
    Found {
        people: Vec<PersonInfo>,
        posts: Vec<FeedItem>,
    },
    /// The answer to `People`.
    People {
        people: Vec<PersonInfo>,
    },
    /// The answer to `Block`: how many posts and files it dropped here.
    Blocked {
        posts: usize,
        files: usize,
    },
    /// The answer to `Blocks`.
    Blocks {
        blocks: Vec<BlockInfo>,
    },
    /// The answer to `HideList`.
    HideList {
        info: HideListInfo,
    },
    Fetched {
        files: Vec<FetchedFile>,
    },
    Synced {
        new_objects: usize,
    },
    /// A pairing ticket for a new device.
    Pairing {
        ticket: String,
        expires_in_secs: u64,
    },
    Devices {
        devices: Vec<DeviceInfo>,
    },
    /// A review ended: whether a review code was still usable, and how many
    /// of the reviewer's devices were unpaired.
    ReviewEnded {
        code: bool,
        unpaired: usize,
    },
    /// Pairing worked: whose node this is.
    Paired {
        identity: PublicKey,
        name: String,
    },
    /// The blob's total size; the requested bytes follow.
    Blob {
        size: u64,
    },
    /// The node has the first `received` bytes of an upload; the device
    /// sends the rest (`ResumeUpload`).
    Resume {
        received: u64,
    },
    UploadStatus {
        status: UploadStatus,
    },
    BackedUp {
        path: PathBuf,
        info: BackupInfo,
    },
    /// Most recent contact first.
    Peers {
        peers: Vec<PeerRecord>,
    },
    /// Vouchers most recently heard of first; the side nearest first.
    Vouches {
        vouchers: Vec<VoucherInfo>,
        side: Vec<SideInfo>,
        /// How long ago the side was last gathered, if ever.
        gathered_secs_ago: Option<u64>,
        /// Whether a gathering is under way, or was just started.
        gathering: bool,
    },
    /// Requests waiting, newest first, and the nodes trusted.
    Trust {
        requests: Vec<TrustInfo>,
        trusted: Vec<TrustInfo>,
    },
    /// The replies to a post, in thread order. `more` if another page
    /// follows: ask `after` the last one's `seq`.
    Thread {
        policy: ReplyPolicy,
        replies: Vec<ReplyInfo>,
        #[serde(default)]
        more: bool,
        /// How many people like the post (ADR 0038), as its creator's node
        /// says, and whether the owner is one of them, as theirs has it.
        #[serde(default)]
        likes: u64,
        #[serde(default)]
        liked: bool,
    },
    /// Who likes one of the owner's posts, newest first.
    Likes {
        likes: Vec<LikeInfo>,
    },
    /// The answer to `Activity`: a page of entries, and how many of all
    /// the entries are unread.
    Activity {
        entries: Vec<ActivityEntry>,
        unread: u64,
        more: bool,
    },
    /// A reply was signed and kept, and where it stands.
    ReplySent {
        reply: SentReplyInfo,
    },
    /// The owner's replies to others' posts, newest first.
    SentReplies {
        replies: Vec<SentReplyInfo>,
    },
    /// Replies waiting, newest first.
    ReplyRequests {
        requests: Vec<ReplyInfo>,
    },
    /// How long connecting took, if this ping connected, and the request.
    TorPinged {
        connect_ms: Option<u64>,
        round_trip_ms: u64,
    },
    /// Oldest first.
    DirectContacts {
        nodes: Vec<EndpointId>,
    },
    /// Both oldest first.
    Followers {
        followers: Vec<FollowerInfo>,
        removed: Vec<EndpointId>,
    },
    /// Whether the node was a follower when removed.
    FollowerRemoved {
        was_following: bool,
    },
    /// Whether the node had been removed.
    FollowerAllowed {
        was_removed: bool,
    },
    MachineName {
        machine: EndpointId,
        /// Made from its ID, to tell machines apart by eye.
        words: String,
        /// How many machines it knows at each stage (ADR 0015).
        #[serde(default)]
        heard_of: u64,
        #[serde(default)]
        met: u64,
        #[serde(default)]
        known: u64,
    },
    /// The directories this node knows were read: how many people it now holds
    /// that it found through them.
    DirectoriesRead {
        found: u64,
        /// The directories that didn't answer, by their machine name's
        /// words, and why. The others were read.
        #[serde(default)]
        failed: Vec<String>,
    },
    /// The answer to `Profile`.
    Profile {
        profile: Box<ProfileInfo>,
    },
    /// The answer to `ProfileItems`. `next` is the `before` for the next
    /// page, when there may be one.
    ProfileItems {
        items: Vec<FeedItem>,
        next: Option<ObjectId>,
    },
    /// What a machine said when greeted, and how long connecting and asking
    /// took.
    MachineGreeted {
        words: String,
        offers: Vec<String>,
        connect_ms: u64,
        round_trip_ms: u64,
    },
    /// The answer to `Universe`.
    Universe {
        snapshot: Box<Snapshot>,
    },
    /// The snapshot named by `since` is still the node's.
    UniverseUnchanged,
    /// The answer to `UniverseEvents`.
    UniverseEvents {
        events: Vec<Event>,
    },
    /// The answer to `HowConnected`.
    Connected {
        connection: Connection,
    },
    /// The answer to `ShareCard`.
    ShareCard {
        card: crate::share::ShareCard,
    },
    /// The answer to `EmergingGroups`: `groups`, or with `dismissed`,
    /// `dismissed`, and whether there's a next page.
    EmergingGroups {
        #[serde(default)]
        groups: Vec<EmergingGroup>,
        #[serde(default)]
        dismissed: Vec<DismissedGroup>,
        #[serde(default)]
        more: bool,
    },
    Error {
        message: String,
    },
}

/// What a backup file holds (ADR 0009).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupInfo {
    /// Own posts and reshares.
    pub posts: usize,
    pub follows: usize,
    pub followers: usize,
    pub media_files: usize,
    /// Media of own posts the node no longer has, so the backup lacks it.
    pub media_missing: usize,
    /// The size of the file.
    pub bytes: u64,
    /// Followers' nodes trusted (ADR 0013).
    #[serde(default)]
    pub trusted: usize,
    /// Nodes allowed a direct connection by the rule `approved` (ADR 0014).
    #[serde(default)]
    pub direct_contacts: usize,
    /// Vouches for this identity (ADR 0029): reshares of its posts, and
    /// found-early credits.
    #[serde(default)]
    pub vouches: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusInfo {
    pub name: String,
    pub identity: PublicKey,
    pub node: EndpointId,
    pub relay: Option<String>,
    pub local_addrs: Vec<String>,
    pub follows: usize,
    pub followers: usize,
    pub storage: Vec<StorageInfo>,
    pub peers: Vec<PeerInfo>,
    /// `None` until the first network check finishes, or without relays.
    pub nat: Option<NatKind>,
    /// Version of the node software.
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub uptime_secs: u64,
    #[serde(default)]
    pub devices: usize,
    /// Free space on the disk that holds the node's home, if known.
    #[serde(default)]
    pub disk_free_bytes: Option<u64>,
    /// Media transfers the node serves to other nodes at once.
    #[serde(default)]
    pub transfer_places: usize,
    /// With no upload cap, the fastest the node has been measured sending
    /// media to other nodes, in Mbit/s, once it has been. Its transfer
    /// places follow from it.
    #[serde(default)]
    pub upload_measured_mbps: Option<f64>,
    /// Things the owner should look at, in plain words. Empty when all is well.
    #[serde(default)]
    pub problems: Vec<String>,
    /// Requests to be a trusted follower waiting for an answer (ADR 0013).
    #[serde(default)]
    pub trust_requests: usize,
    /// Replies waiting among the requests (ADR 0028).
    #[serde(default)]
    pub reply_requests: usize,
    /// Activity entries the owner hasn't read (ADR 0038 §3), but for those
    /// about communities, which `community_activity_unread` counts.
    #[serde(default)]
    pub activity_unread: u64,
    /// Entries about communities the owner hasn't read (ADR 0048 §5.7),
    /// apart because an app shows them only if it asks for them.
    #[serde(default)]
    pub community_activity_unread: u64,
    /// The node's Tor, when it's on (ADR 0014).
    #[serde(default)]
    pub tor: Option<TorStatus>,
    /// The node's media and direct endpoints, when they're on (ADR 0014).
    #[serde(default)]
    pub endpoints: Option<Box<EndpointsStatus>>,
    /// Whether the node has a machine name (ADR 0015). Never which.
    #[serde(default)]
    pub machine: bool,
    /// What this node holds as a directory, when it's one (ADR 0015).
    #[serde(default)]
    pub directory: Option<DirectoryStatus>,
    /// How many people this node holds that it found through directories.
    #[serde(default)]
    pub found_people: u64,
    /// How long ago a directory last answered this node's read, since the
    /// node started; none before one has. With `found_people` at 0, the
    /// directories were read and listed nobody, rather than not read yet.
    #[serde(default)]
    pub directories_answered_secs_ago: Option<u64>,
    /// Posts this node reshared with hosting, and what it served of them.
    #[serde(default)]
    pub shared: SharedStatus,
    /// Media bytes this node sent other nodes over the last 30 days
    /// (ADR 0036 §3): its own posts', copies it keeps for others, all of it.
    #[serde(default)]
    pub served_lately_bytes: u64,
    /// The space OSP uses on the node: the media it holds and its database.
    #[serde(default)]
    pub space_bytes: u64,
    /// Carrying for other nodes, and the hops question (ADR 0043 §8).
    #[serde(default)]
    pub carrier: Option<Box<CarrierStatus>>,
    /// The longest video the node takes in a post, in seconds
    /// (`media.max_video_secs`), so a phone can say so before uploading
    /// one. None from a node before 2026-11-28.
    #[serde(default)]
    pub max_video_secs: Option<u64>,
    /// Built with `community-fixtures`, test-only communities (ADR 0045
    /// §2.5), so a development node is never mistaken for a real one.
    #[serde(default)]
    pub community_fixtures: bool,
}

/// Carrying other nodes' encrypted video (ADR 0043 §8), as the owner set it
/// and as it goes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarrierStatus {
    /// Whether it carries now: not paused, not metered, and running.
    pub carrying: bool,
    /// Why it doesn't run at all, in plain words, when it doesn't.
    #[serde(default)]
    pub off: Option<String>,
    pub paused: bool,
    pub metered: bool,
    /// Carrying as a seed carrier, a server on the release's list.
    #[serde(default)]
    pub seed: bool,
    /// Circuits carrying at once.
    pub jobs: usize,
    /// The share of the upload carrying may use, in percent.
    pub upload_share: u8,
    /// The upload the share is of, in Mbit/s.
    pub upload_mbps: f64,
    /// Where that figure came from: `set` (asked at setup), `cap` (the cap
    /// on serving media), `measured` or `assumed`.
    pub upload_from: String,
    /// The bytes a second carrying may use, all circuits together, if capped.
    #[serde(default)]
    pub bytes_per_sec: Option<u64>,
    /// Circuits open now, and since the node started: bytes carried and
    /// circuits answered busy.
    pub circuits: usize,
    pub bytes: u64,
    pub busy: u64,
    /// Since the node started: packets that waited for the upload share,
    /// and for how long in all (ms); packets dropped with the share's queue
    /// full; packets sent to a link that was backed up; and all packets
    /// dropped, those with the full queue among them.
    #[serde(default)]
    pub held: u64,
    #[serde(default)]
    pub held_ms: u64,
    #[serde(default)]
    pub share_full: u64,
    #[serde(default)]
    pub link_full: u64,
    #[serde(default)]
    pub dropped: u64,
    /// Since the node started, where packets can go missing without a
    /// drop of the carrier's own: its sends that found a link's datagram
    /// queue full (QUIC then discards the oldest waiting, uncounted); and
    /// at this node's circuit ends, packets dropped with the viewer's or
    /// the host's inbox full, and the ends' sends that found the queue full.
    #[serde(default)]
    pub send_queue_full: u64,
    #[serde(default)]
    pub viewer_inbox_full: u64,
    #[serde(default)]
    pub host_inbox_full: u64,
    #[serde(default)]
    pub viewer_send_queue_full: u64,
    #[serde(default)]
    pub host_send_queue_full: u64,
    /// The owner's answer on the hops this node picks seeing its address:
    /// unset if not asked yet, when its own leg stays on relays.
    #[serde(default)]
    pub hops: Option<bool>,
    /// What it carried this UTC month, both ways, and what it may: none
    /// for no limit. Over it, carrying waits for the next month.
    #[serde(default)]
    pub month_bytes: u64,
    #[serde(default)]
    pub month_budget: Option<u64>,
    #[serde(default)]
    pub over_budget: bool,
    /// The plan's monthly data cap in GB (0 for unlimited or not asked),
    /// and the owner's own budget for carrying in GB, if they set one
    /// instead of half the cap.
    #[serde(default)]
    pub data_cap_gb: u64,
    #[serde(default)]
    pub monthly_gb: Option<u64>,
    /// Seed carriers this node knows.
    pub seeds: usize,
    /// Machines at standing with this node, and on probation.
    pub standing: usize,
    pub probation: usize,
}

/// What a node has served of the posts it reshared with hosting (ADR 0025's
/// step 5). It's counted on the node and leaves it only if its owner sends
/// it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedStatus {
    pub posts: u64,
    pub served_bytes: u64,
}

/// What a directory holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryStatus {
    pub people: u64,
    pub machines: u64,
}

/// The node's media and direct endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointsStatus {
    /// None without relays, which are all it could use.
    pub media: Option<EndpointId>,
    pub direct: EndpointId,
    /// Who the rule allows a direct connection, in words.
    pub rule: String,
}

/// How the node's Tor is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TorStatus {
    /// In plain words: "ready", "connecting to the Tor network (45%)", or
    /// "down: " and why.
    pub state: String,
    pub ready: bool,
    /// How many times Tor has stopped since the node started.
    pub restarts: u32,
    /// Whether Tor has published all the node's onion services since it last
    /// started. Until then, other nodes may not reach this one through it.
    pub published: bool,
    /// Why Tor refused the onion service, if it did.
    pub onion_error: Option<String>,
    /// Streams open to other nodes, and being dialled.
    pub streams: usize,
    pub dialling: usize,
    /// Whether a dial has reached another node through Tor since it last
    /// started. Until then, Tor may say it's ready and still reach nobody.
    #[serde(default)]
    pub dialled: bool,
}

/// How this node's network maps its outgoing UDP, which decides whether
/// other nodes can usually connect directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatKind {
    /// The same public address towards every destination.
    Consistent,
    /// A different public address per destination, as behind many VPNs and
    /// carrier-grade NATs.
    VariesByDestination,
    /// No UDP gets out.
    NoUdp,
}

impl NatKind {
    pub fn describe(self) -> &'static str {
        match self {
            NatKind::Consistent => {
                "same public address for every peer; direct connections usually work"
            }
            NatKind::VariesByDestination => {
                "public address varies by destination (common behind VPNs); peers will mostly connect through the relay"
            }
            NatKind::NoUdp => "no UDP; every connection goes through the relay",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageInfo {
    /// `own`, `replica` or `cache` (ADR 0003).
    pub class: String,
    pub blobs: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    pub node: EndpointId,
    /// `direct`, `relay`, or `none` if the connection has no open path.
    pub path: String,
    pub rtt_ms: Option<u64>,
    pub direction: Direction,
    /// Whether the peer is one of this node's paired devices.
    #[serde(default)]
    pub device: bool,
}

/// Which side opened the live connections to a peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Outgoing,
    Incoming,
    Both,
}

/// Someone who vouched for this node's owner (ADR 0029).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoucherInfo {
    pub actor: PublicKey,
    /// From their profile, when it's kept.
    pub name: Option<String>,
    /// How many of the owner's posts they reshared.
    pub reshares: u32,
    /// How many posts' authors credited the owner, if they're such an author.
    pub credits: u32,
}

/// Someone on the owner's side: `step` steps back from them (ADR 0029).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SideInfo {
    pub actor: PublicKey,
    pub step: u8,
}

/// What a node measured about one peer node (ADR 0011), and what it knows of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerRecord {
    pub node: EndpointId,
    /// The identity the node belongs to, when a profile this node keeps lists it.
    pub actor: Option<PublicKey>,
    pub name: Option<String>,
    /// A node of someone this node follows.
    pub followed: bool,
    /// A node that follows this one.
    pub follower: bool,
    /// Named as a host of some media this node knows of.
    pub host: bool,
    /// A node trusted, or asking to be (ADR 0013).
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub asks_trust: bool,
    /// Whether this node ever contacted it, rather than only the other way round.
    pub contacted: bool,
    pub first_contact_secs_ago: u64,
    pub last_contact_secs_ago: u64,
    pub counts: PeerCounts,
}

/// What a node measured about one peer node (ADR 0011). Every count fades
/// by half every 14 days, so these are recent weights rather than totals.
/// Times are in milliseconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeerCounts {
    /// Times this node needed the peer: requests sent to it, and attempts
    /// to download from it.
    pub tries: f64,
    /// Of those, times it couldn't connect.
    pub unreached: f64,
    /// Requests sent to it.
    pub requests: f64,
    /// Of those, answered in time, and their reply times added up.
    pub answered: f64,
    pub answer_ms: f64,
    /// Attempts to download from it, by how they ended.
    pub completed: f64,
    pub busy: f64,
    pub not_hosting: f64,
    pub bad_data: f64,
    pub failed: f64,
    /// Attempts that hadn't sent anything when the rest of their part went
    /// to a faster node: most often waiting for a place at a busy node.
    /// Neither a failure nor a refusal.
    pub handed_on: f64,
    /// Media bytes received from it, and the time taken by the attempts
    /// that brought them.
    pub received_bytes: f64,
    pub receive_ms: f64,
    /// Times to the first byte added up, and how many attempts they cover.
    pub first_byte_ms: f64,
    pub first_bytes: f64,
    /// Media bytes sent to it, and in how many transfers.
    pub sent_bytes: f64,
    pub transfers: f64,
    /// Its requests for media refused as busy.
    pub refused_busy: f64,
}

impl PeerCounts {
    /// Every count multiplied by `factor`.
    pub fn scaled(self, factor: f64) -> Self {
        Self {
            tries: self.tries * factor,
            unreached: self.unreached * factor,
            requests: self.requests * factor,
            answered: self.answered * factor,
            answer_ms: self.answer_ms * factor,
            completed: self.completed * factor,
            busy: self.busy * factor,
            not_hosting: self.not_hosting * factor,
            bad_data: self.bad_data * factor,
            failed: self.failed * factor,
            handed_on: self.handed_on * factor,
            received_bytes: self.received_bytes * factor,
            receive_ms: self.receive_ms * factor,
            first_byte_ms: self.first_byte_ms * factor,
            first_bytes: self.first_bytes * factor,
            sent_bytes: self.sent_bytes * factor,
            transfers: self.transfers * factor,
            refused_busy: self.refused_busy * factor,
        }
    }
}

/// A follower's node, with what this node knows of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FollowerInfo {
    pub node: EndpointId,
    /// Whose node it is and their profile's name, where this node knows: it
    /// follows them back on that node, or the node asked to be trusted. A
    /// subscription itself doesn't say.
    pub actor: Option<PublicKey>,
    pub name: Option<String>,
    pub since_ms: i64,
    pub seen_ms: i64,
    /// Whether it shares what it fetches ahead of time (ADR 0012).
    pub shares: bool,
    /// Whether it's a trusted follower (ADR 0013).
    pub trusted: bool,
}

/// A request to be a trusted follower, or a node trusted (ADR 0013), with
/// what this node knows of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustInfo {
    pub node: EndpointId,
    /// Whose node it is: the identity whose profile listed it.
    pub actor: PublicKey,
    /// What the person says: their profile's name, and the note sent with
    /// the request (empty if trusted without one). Neither is checked.
    pub name: String,
    pub note: String,
    /// Since it asked, while waiting; since it was trusted otherwise.
    pub secs_ago: u64,
    /// Whether this node follows that identity. That's the check: the
    /// owner added its follow code themselves.
    pub followed: bool,
    /// Whether that person is trusted on another node.
    pub trusted_elsewhere: bool,
    /// How long the node has followed this one; `None` if it no longer does.
    pub follower_secs: Option<u64>,
    /// How it reached this node in the last few minutes, if it did.
    pub reached: Option<Reached>,
    /// How many of this node's files it holds a copy of, as checked when it
    /// said so (`Hosting`).
    pub copies: usize,
}

/// A reply to one of this node's posts (ADR 0028).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplyInfo {
    pub id: ObjectId,
    /// The post it answers.
    pub post: ObjectId,
    pub actor: PublicKey,
    /// The name in the profile that came with it. Not checked.
    pub name: String,
    pub content: String,
    /// The date the replier gave it.
    pub published: String,
    pub state: ReplyStatus,
    /// For a request, why it's there, from what this node knows: "you don't
    /// follow them", say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Its place in the thread, for reading on `after` it. 0 for a request.
    #[serde(default)]
    pub seq: u64,
}

/// Someone who likes one of the owner's posts (ADR 0038).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LikeInfo {
    pub actor: PublicKey,
    /// Their name, from the profile that came with the like.
    pub name: String,
    /// When they liked it, as their like says.
    pub published: String,
}

/// Most entries in one page of `Activity`.
pub const MAX_ACTIVITY_PAGE: u32 = 100;

/// Most people named in one grouped Activity entry: "Jimmy, Alice and 3
/// others liked your post".
pub const MAX_ACTIVITY_NAMES: usize = 2;

/// One entry in the owner's Activity (ADR 0038 §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEntry {
    /// What it's about, the same however often it changes, for
    /// `ActivityRead`.
    pub key: String,
    /// Its place: higher for a later change.
    pub seq: u64,
    /// When it last changed, on the node's clock.
    pub at_ms: i64,
    pub read: bool,
    pub what: ActivityWhat,
}

/// What an Activity entry says. Each one opens what it's about: a post, a
/// reply, or a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActivityWhat {
    /// Someone replied to one of the owner's posts. `waiting` while it's
    /// among the requests, for the owner to let in.
    Reply {
        post: ObjectId,
        /// The start of the post's text.
        post_text: String,
        reply: ObjectId,
        actor: PublicKey,
        /// The name in the profile that came with it. Not checked.
        name: String,
        content: String,
        waiting: bool,
    },
    /// People like one of the owner's posts: the latest few, and how many
    /// in all.
    Liked {
        post: ObjectId,
        post_text: String,
        people: Vec<ActivityPerson>,
        count: u64,
    },
    /// People reshared one of the owner's posts (ADR 0029).
    Reshared {
        post: ObjectId,
        post_text: String,
        people: Vec<ActivityPerson>,
        count: u64,
    },
    /// A node began following the owner. Whose it is only where the node
    /// knows for sure: the same node asked to be trusted. Never a guess.
    Followed {
        node: EndpointId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        person: Option<ActivityPerson>,
    },
    /// Someone says they know the owner: their node asked to be trusted
    /// (ADR 0013). The name is theirs, not checked.
    KnowsYou {
        node: EndpointId,
        person: ActivityPerson,
        /// The note they sent.
        note: String,
    },
    /// The owner's reply to someone's post is in its thread.
    ReplyPublished {
        post: ObjectId,
        reply: ObjectId,
        creator: PublicKey,
        /// The creator's name, where the node has their profile.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        creator_name: Option<String>,
        content: String,
    },
    /// A moderator recognized the owner as a Writer: an offer, open until
    /// `open_until_ms` unless they accept it (ADR 0048 §5.4). These, on
    /// communities, only for an app that asks for them.
    WriterOffered {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        recognition: ObjectId,
        moderator: ActivityPerson,
        open_until_ms: i64,
        accepted: bool,
    },
    /// For a moderator: members suggested someone as a Writer (ADR 0048
    /// §5.4).
    WriterSuggested {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        subject: ActivityPerson,
        /// A moderator has recognized them since: nothing's left to do.
        recognized: bool,
    },
    /// The owner became a recognized member. Said once, and only while they
    /// are one; renewing is silent.
    MembershipEarned {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
    },
    /// A community the owner subscribes to stopped arriving, and they didn't
    /// pause it. With no node to pull it from, once that has lasted 2 hours.
    /// Gone once it arrives again.
    SubscriptionStopped {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        why: StoppedBy,
    },
    /// The owner's node stopped sending their leaving of a community: 30
    /// days passed and fewer than 3 other nodes confirmed it.
    LeavingGivenUp {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        /// How many did (`CommunityLeaving::confirmed`).
        confirmed: u32,
    },
    /// People answered the owner's post in a community, or a reply of theirs
    /// there (Doc 46, R8): one entry for each thing answered.
    CommunityReplied(CommunityAnswered),
    /// The same of reactions.
    CommunityReacted(CommunityAnswered),
    /// Somebody asks the owner to sponsor a post of theirs (ADR 0048 §5.5).
    /// There for as long as it waits for an answer.
    SponsorAsked {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        post: ObjectId,
        author: ActivityPerson,
    },
    /// What came of the owner's request for a sponsor, or that somebody they
    /// have no request open with sponsored their post.
    SponsorAnswered {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        post: ObjectId,
        sponsor: ActivityPerson,
        answer: AskStanding,
        /// It's sponsored, and the node places it only once the owner says
        /// so: no request was open when it came.
        #[serde(default)]
        waits: bool,
    },
    /// The owner's post has been in a community for a day, and fewer than
    /// two members' nodes have said that they saw it.
    PostNotConfirmed {
        community: crate::community::CommunityId,
        #[serde(default)]
        community_name: Option<String>,
        post: ObjectId,
        /// Until when it's shown there without them.
        until_ms: i64,
    },
    /// An entry from a later version, which a reader passes over. A node
    /// never sends it.
    #[serde(other)]
    Unknown,
}

/// Who answered something the owner wrote in a community. Nobody they
/// blocked is counted or named, and nothing the project's hide list holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityAnswered {
    pub community: crate::community::CommunityId,
    #[serde(default)]
    pub community_name: Option<String>,
    /// The post whose thread it's in.
    pub post: ObjectId,
    /// The owner's reply that was answered. None: their post was.
    #[serde(default)]
    pub reply: Option<ObjectId>,
    /// How many people did, each counted once.
    pub count: u64,
    /// Those whose answers came last, the latest first: at most
    /// `MAX_ACTIVITY_NAMES`.
    pub people: Vec<ActivityPerson>,
    /// The start of what was said last. Of reactions, of what they're to.
    #[serde(default)]
    pub text: String,
}

/// What stopped a community from arriving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoppedBy {
    /// The node has no node to pull it from.
    NoNode,
    /// It needs more room than its share of the community budget.
    NoRoom,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// Someone named in an Activity entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityPerson {
    pub actor: PublicKey,
    /// Not checked; empty where the node has no profile of theirs.
    pub name: String,
}

/// One of the owner's replies to someone else's post, as their node has it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentReplyInfo {
    pub id: ObjectId,
    /// The post it answers.
    pub post: ObjectId,
    /// Whose post that is.
    pub creator: PublicKey,
    /// Empty once it's being deleted.
    pub content: String,
    pub published: String,
    pub status: SentStatus,
    /// Why the creator's node refused it, or why it's still being tried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// While it's being sent: seconds until the next try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_try_secs: Option<u64>,
}

/// Where one of the owner's replies stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentStatus {
    /// Not answered yet; tried again later.
    Sending,
    /// In the post's thread.
    Published,
    /// Waiting for the creator to look.
    AwaitingApproval,
    /// The creator's node didn't publish it, for whatever reason it keeps
    /// to itself.
    NotPublished,
    /// The post takes no replies.
    Closed,
    /// The post was deleted.
    Deleted,
    /// The creator's node said what was wrong with it (`error`).
    Refused,
    /// Its creator's node didn't answer in 30 days.
    GaveUp,
    /// The owner deleted it, and their `Delete` is still being sent.
    Deleting,
}

/// Where a reply to one of this node's posts stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyStatus {
    Published,
    Hidden,
    Request,
}

/// The owner's answer to a reply waiting among the requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyAnswer {
    /// Publish this one.
    Publish,
    /// Publish it, and let its replier in from now on.
    PublishAndAllow,
    Decline,
    /// Decline it, hide the replier's published replies, and refuse new ones.
    Block,
}

/// What the owner chose for a replier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplierChoice {
    Allow,
    Block,
}

/// How a node reached this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reached {
    Direct,
    Relay,
    Tor,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: EndpointId,
    pub name: Option<String>,
    /// When it was paired (RFC 3339).
    pub paired: String,
    /// Whether it has a live connection to the node right now.
    pub connected: bool,
    /// Whether the review code paired it (`osp pair --for-review`).
    #[serde(default)]
    pub review: bool,
}

/// What the owner can block (ADR 0042 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockTarget {
    /// A person: their posts, reshares, replies and profile.
    Account { actor: PublicKey },
    /// One post, and reshares of it.
    Post { id: ObjectId },
    /// A file, and any post naming it.
    File { hash: BlobHash },
}

/// The project's hide list on this node (ADR 0042 §6).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HideListInfo {
    /// Whether the owner has it on.
    pub on: bool,
    /// Whether this build has a key to check it by. Without one it's never
    /// applied.
    pub key: Option<PublicKey>,
    /// The list applied, if one is: its number, when the project signed it,
    /// its entries in force, and when it was last fetched (RFC 3339).
    pub seq: Option<u64>,
    pub published: Option<String>,
    pub entries: Option<u64>,
    pub fetched: Option<String>,
    /// People whose posts it doesn't hide here, first excepted first.
    #[serde(default)]
    pub exceptions: Vec<HideException>,
    /// The list as signed, for the app to check against its own key and
    /// hide what it holds too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed: Option<String>,
}

/// Someone the owner excepted from the hide list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HideException {
    pub actor: PublicKey,
    /// Their name, if their profile is held.
    pub name: Option<String>,
}

/// One block, as `Blocks` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockInfo {
    pub target: BlockTarget,
    /// A person's name, if their profile was held when they were blocked.
    pub name: Option<String>,
    /// When, as RFC 3339.
    pub since: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FollowInfo {
    pub actor: PublicKey,
    pub name: Option<String>,
    pub cursor: u64,
    pub last_sync: Option<String>,
    pub last_error: Option<String>,
}

/// A profile a search found.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonInfo {
    pub actor: PublicKey,
    pub name: String,
    pub summary: Option<String>,
    /// Whether this node follows them.
    pub followed: bool,
    /// The directory they came from, in words made from its machine name, if
    /// they're here only because of one (ADR 0015).
    #[serde(default)]
    pub found_through: Option<String>,
    /// When their newest post or reshare this node holds was published
    /// (RFC 3339, like `published`).
    #[serde(default)]
    pub newest: Option<String>,
    /// Search only (ADR 0035 §3): where they are on the Universe's map, as
    /// `universe::Region` names regions, the top (empty) first. See
    /// [`FeedItem::regions`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<String>,
    /// Their profile picture, only when this node already holds it (ADR
    /// 0032): the owner's own, those of people it follows, and any it
    /// fetched for an opened profile. A list never makes the node fetch one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<BlobHash>,
}

/// A person's profile as `Profile` gives it (ADR 0032).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileInfo {
    /// Their newest profile this node holds.
    pub person: Person,
    /// Whether this node holds their picture, so a device can read it now.
    pub icon_local: bool,
    pub followed: bool,
    /// Whether they're among the people this node's owner knows: trusted
    /// (ADR 0013).
    pub known: bool,
    /// How many of their posts, posts with media, and reshares this node holds.
    pub posts: u64,
    pub media: u64,
    pub reshares: u64,
    /// For the owner's own profile only: how many nodes follow them, and how
    /// many people they follow. Nobody else's are known (ADR 0032).
    #[serde(default)]
    pub followers: Option<u64>,
    #[serde(default)]
    pub following: Option<u64>,
    /// This node knows them only from a community, where their profile was
    /// passed on: it gives no link to them (`InviteFor`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_community: bool,
}

/// A post as shown in a feed, with reshare context.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedItem {
    pub id: ObjectId,
    pub actor: PublicKey,
    pub actor_name: Option<String>,
    pub published: String,
    pub content: String,
    pub attachments: Vec<AttachmentInfo>,
    pub reshared_by: Option<ResharedBy>,
    /// The directory it came from, in words made from its machine name, if
    /// it's here only because of one (ADR 0015).
    #[serde(default)]
    pub found_through: Option<String>,
    /// What the node's owner may delete here (ADR 0019): their reshare, if
    /// this is one, or else their own post.
    #[serde(default)]
    pub deletable: Option<ObjectId>,
    /// For a post found through a directory, the reshares of it that came
    /// with it, newest first: who reshared it, and who hosts a copy (ADR 0025).
    #[serde(default)]
    pub found_reshares: Vec<ResharedBy>,
    /// For one of the owner's own posts, how many people's nodes said they
    /// reshared it (ADR 0029).
    #[serde(default)]
    pub resharers: Option<u32>,
    /// For one of the owner's own posts, how many people like it (ADR 0038).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub likes: Option<u64>,
    /// Whether the owner likes it, as their node has it (ADR 0038).
    #[serde(default)]
    pub liked: bool,
    /// The owner's own reshare of it, if their outbox holds one: on the post
    /// itself and on anyone's reshare of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reshared: Option<ObjectId>,
    /// Whether it's an opened post (ADR 0039 §4): opened from an OSP code,
    /// its author not followed, and kept only while the owner looks at it.
    #[serde(default)]
    pub opened: bool,
    /// Search only (ADR 0035 §3): where its author is on the Universe's map,
    /// as `universe::Region` names regions, the top (empty) first, so a
    /// device can light the regions that hold it and fly there. A placed
    /// author's groups follow, the widest first. An author in the public
    /// sky has one cell, `sky:32/x/y`, their place at full precision: a
    /// shown cell `sky:l/cx/cy` holds them when `cx`, `cy` are `x`, `y`
    /// shifted right by `32 - l`. The owner has only the top.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<String>,
    /// The author's profile picture, only when this node already holds it,
    /// as [`PersonInfo::picture`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_picture: Option<BlobHash>,
    /// For one of the owner's own posts, the communities they asked for it
    /// to be placed in, and where it stands in each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<PlacedIn>,
}

/// Communities one post can be sent to at once.
pub const MAX_POST_COMMUNITIES: usize = 20;

/// Where a post of the owner's stands in one community (Doc 46, R4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedIn {
    pub community: crate::community::CommunityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub state: PlacedState,
    /// Why it isn't there yet, while it waits. Of one taken out, or that too
    /// few saw in time: `NeedsSponsor` if it takes a sponsor to put it there
    /// again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<NotPlacedYet>,
    /// Until when one too few members' nodes saw in time is shown, in Unix
    /// milliseconds. In the past, it isn't any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_ms: Option<i64>,
    /// The community is paused here: what the owner does about the post goes
    /// there once it's resumed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Whom the owner asked last to sponsor it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<AskInfo>,
    /// Who sponsored it there, if it's for the owner to say whether it's
    /// posted: it never was, and no request of theirs for it is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sponsored_by: Option<NamedPerson>,
}

/// Somebody, with their name as this node has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedPerson {
    pub identity: PublicKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A request of the owner's for a sponsor (ADR 0048, 5.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskInfo {
    pub sponsor: NamedPerson,
    pub asked_ms: i64,
    pub state: AskStanding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskStanding {
    /// Their node hasn't said yet that it has it.
    OnItsWay,
    /// They have it to look at.
    Asked,
    /// They sponsored it, and it's there.
    Sponsored,
    /// They didn't take it on.
    No,
    /// They can't sponsor there.
    Cant,
    /// A request of the owner's for another post there is open with them.
    OneOpen,
    /// No answer in 14 days.
    OutOfTime,
    /// Something a newer node tells of.
    #[serde(other)]
    Unknown,
}

/// Somebody who may sponsor in a community.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SponsorToAsk {
    pub person: NamedPerson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<BlobHash>,
    /// The owner follows them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub followed: bool,
}

/// Somebody asks the owner to sponsor a post of theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SponsorRequest {
    pub community: crate::community::CommunityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community_name: Option<String>,
    /// Who asks, by the name in the profile that came along: what they call
    /// themselves, and no more.
    pub author: NamedPerson,
    /// The owner follows them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub followed: bool,
    /// They're a member there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub member: bool,
    pub post: ObjectId,
    /// The post's words, and how many photos and videos it has.
    pub content: String,
    pub files: u32,
    /// The code the post opens with, from its author's node.
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub asked_ms: i64,
    /// When the owner can sponsor there again, if they can't now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again_ms: Option<i64>,
}

/// Why the owner's node didn't sign a sponsorship.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotGiven {
    /// 10 are open there, or were given in the last 14 days.
    Limit,
    /// The owner can't sponsor there now, or the community is paused.
    Cant,
    /// The request isn't open any more: it was answered or taken back, or
    /// ran out.
    Gone,
    /// Something a newer node tells of.
    #[serde(other)]
    Unknown,
}

/// A sponsorship the owner gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenSponsorship {
    pub sponsorship: ObjectId,
    pub post: ObjectId,
    pub author: PublicKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub given_ms: i64,
    pub state: GivenState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GivenState {
    /// Its author can post with it.
    Open,
    /// It was posted with it.
    Placed,
    /// The owner withdrew it.
    Withdrawn,
    /// Its 14 days went by.
    Over,
    /// Something a newer node tells of.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacedState {
    /// Nothing was asked for: `ask` or `sponsored_by` has what there is.
    NotThere,
    /// Asked for, and not signed yet: nobody has it there.
    Waiting,
    /// There, and two members' nodes have yet to see it, within its first
    /// day.
    Unconfirmed,
    /// There, and it stays.
    Confirmed,
    /// Its first day went by without two members' nodes.
    TooFew,
    /// Its author took it out.
    TakenOut,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// Why the owner's node hasn't placed a post they asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotPlacedYet {
    /// No node has read this one's list of posts there in the last day.
    NobodyRead,
    /// Nothing is in its way: the next round places it.
    NextRound,
    /// The community is paused here.
    Paused,
    /// What the owner may do there isn't known yet.
    Settling,
    /// They need a sponsor for it, and have none.
    NeedsSponsor,
    /// This node has no room there for its owner's own post.
    NoRoom,
    /// It was placed there less than a day ago.
    TooSoon,
    /// It's there already.
    There,
    #[serde(other)]
    Unknown,
}

/// A community the owner subscribes to, and whether they may post there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub community: crate::community::CommunityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub may: MayPost,
    /// Whether their profile goes to that community's nodes already. A post
    /// takes it along.
    #[serde(default)]
    pub profile: ShowsProfile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MayPost {
    Yes,
    /// Somebody who may has to sponsor each post of theirs.
    NeedsSponsor,
    /// What they may do there isn't known here yet.
    Settling,
    /// Paused here.
    Paused,
    /// The post is there already, or on its way.
    There,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentInfo {
    pub attachment: Attachment,
    /// Whether this node already has the media.
    pub local: bool,
    /// Whether it has its still image. Said of communities' posts only,
    /// whose lists fetch nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResharedBy {
    pub actor: PublicKey,
    pub name: Option<String>,
    pub announce: ObjectId,
    pub published: String,
    pub hosting: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchedFile {
    pub blob: BlobHash,
    pub media_type: String,
    pub size: u64,
    pub path: Option<PathBuf>,
}

/// What a subscription's node does for its community (ADR 0047 §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionState {
    /// Pulling and checking the founding record, and nothing else.
    Checking,
    /// Pulling, fetching and serving.
    Active,
    /// No network work for it; what's held is kept.
    Paused,
}

/// A community subscribed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunitySubscription {
    pub community: crate::community::CommunityId,
    pub state: SubscriptionState,
    /// When the owner subscribed, in Unix milliseconds.
    pub since_ms: i64,
    /// Set while the community shows nothing, after its records were
    /// removed or on subscribing again, until it has caught up (ADR 0047
    /// §4.5).
    #[serde(default)]
    pub catch_up: Option<CatchUp>,
    /// Bytes of its files this node holds for it.
    #[serde(default)]
    pub held_bytes: u64,
    /// Bytes of its records this node keeps.
    #[serde(default)]
    pub records_bytes: u64,
    /// Its share of the community budget now, in bytes.
    #[serde(default)]
    pub share_bytes: u64,
    /// The owner's cap on it, `CommunityLimit`, in megabytes.
    #[serde(default)]
    pub limit_mb: Option<u64>,
    /// Files its live records use that this node holds.
    #[serde(default)]
    pub files: u64,
    /// What the owner should know about it, in plain words, for the
    /// command line and the log.
    #[serde(default)]
    pub problems: Vec<String>,
    /// The same, as named conditions, which the app words (Doc 44, R2).
    #[serde(default)]
    pub conditions: Vec<SubscriptionCondition>,
    /// The community's name, from its founding record once this node holds
    /// it.
    #[serde(default)]
    pub name: Option<String>,
    /// Unsubscribing would sign a public withdrawal (ADR 0048, "Leaving and
    /// rejoining"): by what this node knows the owner is a recognized
    /// member, or has been one since they last left. Which of the two,
    /// `membership` says. False while it's undecided, which a condition
    /// says. Read for the owner's requests only.
    #[serde(default)]
    pub recognized_member: bool,
    /// While it's being checked: whom the node asked for its founding
    /// record and what each did (ADR 0047, amended 2026-12-22, part 3).
    #[serde(default)]
    pub check: Option<CommunityCheck>,
    /// The contacts the owner gave for it, by media endpoint, in the order
    /// given: 8 at most, kept until she removes one or unsubscribes (ADR
    /// 0047, amended 2026-12-22, part 4). Read for the owner's requests
    /// only, and sent to no other node.
    #[serde(default)]
    pub contacts: Vec<EndpointId>,
    /// Set when the owner is told that her node has no node to pull it
    /// from, or 1: what it saw, for the notice's words (part 5). It isn't
    /// one of `conditions`: an app from before it was added can't read a
    /// list with a condition it doesn't know, and passes over a field.
    #[serde(default)]
    pub short_of_nodes: Option<ShortOfNodes>,
    /// What the node keeps of its discussion (ADR 0049, 6.0h). Absent
    /// until the node has listed it once.
    #[serde(default)]
    pub discussion: Option<DiscussionKept>,
    /// The owner's membership here (ADR 0048 §5.7). Read for the owner's
    /// requests only. None from a node of before it, whose owner is told
    /// nothing of it rather than something untrue.
    #[serde(default)]
    pub membership: Option<CommunityMembership>,
}

/// The owner's membership of a community they subscribe to, for plain words
/// (ADR 0048 §5.7): where they stand and why, and what they're offered.
/// Never how far along they are, nor who vouched for them: there's no score,
/// count or progress here for an app to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityMembership {
    pub status: MembershipStatus,
    /// What they may do as a member: now if they're one, and once their
    /// membership is back if it lapsed or they left. None if they've never
    /// been one, are restricted, or it isn't known yet.
    #[serde(default)]
    pub role: Option<MemberRole>,
    /// Their node vouches for members whose nodes help it
    /// (`CommunityVouching`).
    pub vouching: bool,
    /// The offers to be a Writer they can accept now. None if they're a Writer
    /// or above already, or until their own membership is settled here, as
    /// accepting one waits for that.
    #[serde(default)]
    pub offers: Vec<WriterOffer>,
}

/// Whether the owner is a recognized member now, and if not, why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum MembershipStatus {
    /// A member. It renews by itself while their node goes on helping.
    Member,
    /// It ran out at `at_ms`, and comes back by itself once their node has
    /// helped other members again. None when the node no longer knows the
    /// day: it lets go of the vouchers that gave it 60 days after their
    /// dates.
    Lapsed {
        #[serde(default)]
        at_ms: Option<i64>,
    },
    /// They left, publicly, at `since_ms`, and have subscribed again.
    /// `again_ms` is when their node takes it back, 24 hours after, set only
    /// if they'll be a member then by what it holds now.
    Withdrawn {
        since_ms: i64,
        #[serde(default)]
        again_ms: Option<i64>,
    },
    /// Under the community's discipline (stage 10; a test community's
    /// founding record until then).
    Restricted,
    /// Not known yet: the node is still reading or checking the records that
    /// would say.
    Pending,
    /// Never a member, by the records the node holds.
    Never,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// What a member may do, each including those before it (ADR 0048 §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    Reader,
    Writer,
    Moderator,
    Founder,
    /// Something a later version tells of: whoever has it is at least a
    /// Reader.
    #[serde(other)]
    Unknown,
}

/// A community the owner left, and whether its other members know (ADR 0048,
/// "Delivering the withdrawal").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityLeaving {
    pub community: crate::community::CommunityId,
    /// Its name, while the node still holds its founding record.
    #[serde(default)]
    pub name: Option<String>,
    pub state: LeavingState,
    /// How many other nodes have confirmed that they hold it. The rest get
    /// it from those: with one, it has reached the community.
    pub confirmed: u32,
}

/// Where an owner's leaving stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeavingState {
    /// Still going out to other members' nodes, until 3 have confirmed it.
    Delivering,
    /// 30 days passed without 3 nodes confirming it. It goes out again if
    /// the owner subscribes again.
    GaveUp,
    /// A membership record signed on another of the owner's devices hasn't
    /// reached this node, so whether leaving was public isn't known. It's
    /// settled once they subscribe again and it's here.
    Unsettled,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// What a node with no node to pull a community from, or one, saw (ADR
/// 0047, amended 2026-12-22, part 5). With none it isn't receiving the
/// community, and the owner can add a contact. With 1 it is, has found no
/// other for 2 hours or more, and goes on looking. It says how many nodes,
/// never which, and nothing of why no other was named to it: that it can't
/// know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortOfNodes {
    /// Nodes it can pull the community from now: 0 or 1. A node with 2 or
    /// 3 goes on looking for more and tells its owner nothing.
    pub nodes: u32,
    /// For how long it has had that few, in milliseconds, as the node
    /// counts it: for a phone, whose clock may not be the node's.
    pub for_ms: i64,
    /// Nodes it tried and can't pull from: those on its list that didn't
    /// answer or aren't serving the community, the contacts and former
    /// partners it tried since it ran short, and those that answered in the
    /// last 30 days that they don't carry the community.
    pub tried: u32,
}

/// The check of a community's founding record (ADR 0047, amended
/// 2026-12-22, part 3): a new subscription's, through the contacts its owner
/// gave, or that of a subscription whose founding record went with a pause
/// for room, through the peers it kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityCheck {
    pub community: crate::community::CommunityId,
    /// When it began, in Unix milliseconds.
    pub began_ms: i64,
    /// When it ends if no contact has served the record by then: 10
    /// minutes after the request. None for a check after a pause for room,
    /// which ends only when a peer serves the record or the owner
    /// unsubscribes.
    #[serde(default)]
    pub ends_ms: Option<i64>,
    /// How much of that is left as the node answers, in milliseconds: for
    /// a phone, whose clock may not be the node's. None once it has ended,
    /// and for a check after a pause for room.
    #[serde(default)]
    pub left_ms: Option<i64>,
    /// The owner's contacts in the order they're asked, with what each did
    /// as this node saw it. Empty for a check after a pause for room: its
    /// peers aren't the owner's to name, and `asked` counts them.
    #[serde(default)]
    pub contacts: Vec<ContactStatus>,
    /// How many nodes it has asked.
    #[serde(default)]
    pub asked: u32,
    /// How it ended, once it has. The node remembers an ended check for 10
    /// minutes, in memory.
    #[serde(default)]
    pub ended: Option<CheckEnd>,
}

/// One contact of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactStatus {
    pub endpoint: EndpointId,
    pub answer: ContactAnswer,
    /// How many times it was asked.
    pub asks: u8,
}

/// What a contact did when asked for a community's founding record, as the
/// asking node saw it. It says nothing of why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactAnswer {
    /// Not asked yet.
    NotAsked,
    /// No answer in the asks made: it couldn't be reached, or didn't
    /// answer in the 10 seconds an ask gets. Asked again, 4 times at most.
    NoAnswer,
    /// It answered that it's busy. Asked again like one that didn't answer.
    Busy,
    /// It answered, and isn't serving this community. Not asked again.
    NotServing,
    /// It sent a founding record that failed its checks. Not asked again.
    BadRecord,
    /// It served the founding record, and the subscription is active.
    Served,
}

/// How a check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckEnd {
    /// A contact served the founding record: subscribed.
    Subscribed,
    /// 10 minutes passed with no founding record. Nothing is left on the
    /// node.
    TimedOut,
    /// The owner cancelled. Nothing is left on the node.
    Cancelled,
    /// A founding record came and passed, and found no room in the
    /// community budget. Nothing is left on the node.
    NoRoom,
}

/// Something the owner should know about a subscription (Doc 44, R2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionCondition {
    /// Its records alone need more room than its share: the node paused
    /// it, and resumes it when there's room.
    RecordsNeedRoom,
    /// An essential record found no room.
    OutOfDate,
    /// A wanted file doesn't fit its share.
    WantsRoom,
    /// The oldest membership vouchers went for room.
    RecentHistoryOnly,
    /// A record of the owner's own found no room since the budget or this
    /// community's limit last changed.
    OwnPostNoRoom,
    /// The disk's free space is under the node's floor: community copies are
    /// let go and nothing is fetched.
    DiskNearlyFull,
    /// A membership record signed on another of the owner's devices hasn't
    /// reached this node.
    EarlierLeavingUnsettled,
    /// The owner's own membership records aren't all back on this node.
    MembershipRecordsNotBack,
    /// Its founding record went with a pause for room, and no node this
    /// one knows is left to ask for it: the owner can add a contact (ADR
    /// 0047, amended 2026-12-22, part 3, item 9).
    NoNodeToAsk,
}

/// The community budget and what's counted against it (Doc 44, R3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityBudgetInfo {
    /// The budget, in megabytes.
    pub budget_mb: u64,
    /// Bytes the node's accounting charges all communities together: their
    /// records and the files held for them, a file held for two charged to
    /// both, the owner's own posts' files to none. Not disk use.
    pub counted_bytes: u64,
    /// Free disk is under the node's floor.
    pub under_floor: bool,
}

/// A moderator's offer to the owner to be a Writer (ADR 0048 §5.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterOffer {
    pub recognition: ObjectId,
    pub moderator: PublicKey,
    /// Their name, where the node has their profile. Not checked.
    #[serde(default)]
    pub moderator_name: Option<String>,
    /// When it was made, in Unix milliseconds.
    pub published_ms: i64,
    /// The last moment it can be accepted.
    pub open_until_ms: i64,
}

/// A reply in a community's thread, as this node holds it (ADR 0049,
/// 6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadReply {
    pub reply: ObjectId,
    /// The reply it answers. Absent when it answers the post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ObjectId>,
    pub author: PublicKey,
    /// Its signed date, in Unix milliseconds.
    pub published_ms: i64,
    /// What its basis showed at that date: `newcomer`, `vouched` or
    /// `member`.
    pub standing: String,
    /// Absent once its author took it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Most posts in one page of `CommunityPosts`.
pub const MAX_POSTS_PAGE: u32 = 50;

/// Most replies in one `CommunityThreadPage`, whatever it's asked for.
pub const MAX_THREAD_ROWS: usize = 100;

/// Most kinds of reaction listed on one post or reply, those that came
/// first. The rest are only counted.
pub const MAX_REACTIONS: usize = 20;

/// In what order `CommunityPosts` lists (Doc 46, R1). Reactions move
/// nothing in either.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostOrder {
    /// The one with the newest reply first. A post nobody answered counts
    /// by when it was placed.
    #[default]
    Talk,
    /// The one placed last first.
    Newest,
}

/// In what order the answers to one thing are read: by signed date, then
/// by ID.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyOrder {
    #[default]
    Oldest,
    Newest,
}

/// Where a page of `CommunityPosts` ended: the last post on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostPlace {
    /// What the order goes by, in Unix milliseconds.
    pub ms: i64,
    pub community: crate::community::CommunityId,
    pub post: ObjectId,
}

/// Where a page of answers ended: the last of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyPlace {
    /// Its signed date, in Unix milliseconds.
    pub ms: i64,
    pub reply: ObjectId,
}

/// Why a post or a reply isn't shown where it stands. What others answered
/// stays under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotShown {
    /// Its author deleted it.
    Deleted,
    /// Its author took the post out of this community.
    Withdrawn,
    /// The post waits for two members' nodes to have seen it, and its
    /// first 72 hours are over.
    Unconfirmed,
    /// The owner blocked it, or whoever wrote it.
    Blocked,
    /// The project's hide list holds it (ADR 0042 §6).
    Listed,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// A post placed in a community, as this node shows it (Doc 46).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityPost {
    pub community: crate::community::CommunityId,
    /// The community's name, where the node has its founding record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community_name: Option<String>,
    pub post: ObjectId,
    pub author: PublicKey,
    /// When its author first placed it there, in Unix milliseconds.
    pub placed_ms: i64,
    /// The post itself. Absent if it isn't shown, and `not_shown` says why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<FeedItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_shown: Option<NotShown>,
    /// Two members' nodes have seen it: it stays.
    #[serde(default)]
    pub confirmed: bool,
    /// The owner paused the community: nothing new comes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Since when its thread takes no new replies, in Unix milliseconds.
    /// None while it's open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_ms: Option<i64>,
    /// Replies held here, without reactions and those taken back.
    pub replies: u32,
    /// Of those, the ones that came since the owner last looked. None if
    /// they never did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_replies: Option<u32>,
    /// The node knows of replies it doesn't hold, or can't rule them out
    /// (`ThreadReading`): "24+ replies".
    #[serde(default)]
    pub may_lack: bool,
    /// The newest reply's date, or the post's if it has none.
    pub talk_ms: i64,
    /// What the owner can do about its author.
    #[serde(default)]
    pub author_can: PersonCan,
}

/// What the owner of this node can do about somebody they read in a
/// community.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonCan {
    /// Look at their profile (`CommunityProfile`): the node has one of theirs
    /// to show here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub profile: bool,
    /// Follow them (`CommunityFollow`): they don't yet, and the node has
    /// their profile, which names theirs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub follow: bool,
    /// Suggest them as a Writer (`CommunityNominate`): the owner is a member
    /// and they're a Reader, whom the owner hasn't suggested already.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suggest: bool,
}

/// A page of a thread as it's shown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityThreadPage {
    pub post: CommunityPost,
    /// Reactions to the post.
    #[serde(default)]
    pub reactions: Reactions,
    /// For a page `under` a reply: that reply, last, and before it what
    /// it answers, from the top down. They count among the page's
    /// [`MAX_THREAD_ROWS`], and take half of them at most.
    #[serde(default)]
    pub above: Vec<CommunityReply>,
    /// There is more above the first of those.
    #[serde(default)]
    pub above_more: bool,
    /// Each after what it answers, in the order asked for.
    pub replies: Vec<CommunityReply>,
    /// Where the next page of the same answers begins. None after the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<ReplyPlace>,
    pub reading: ThreadReading,
    /// What `CommunityThreadLooked` says once the owner has looked.
    pub upto: u64,
    /// What the owner may write here now.
    #[serde(default)]
    pub may: MayReply,
}

/// What the owner may write in a community's thread now, by what their node
/// holds. The node checks again when they do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MayReply {
    /// The subscription is active here: a paused one sends nothing.
    pub active: bool,
    /// Text. Without it, emoji: until a member's node has vouched for the
    /// owner's (ADR 0049, 6.2).
    pub text: bool,
    /// Replies and reactions left today.
    pub left: u32,
    /// How many a day has, for the owner now.
    pub a_day: u32,
    /// When the day ends, in Unix milliseconds: days are UTC's.
    pub day_ends_ms: i64,
    /// The owner may close and reopen threads.
    pub close: bool,
    /// Whether their profile goes with what they write.
    pub profile: ShowsProfile,
}

/// Whether the owner's profile may go to a community's nodes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowsProfile {
    /// They were never asked: it doesn't.
    #[default]
    NotAsked,
    Yes,
    No,
    /// They have a post there, which takes it along.
    Posted,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// Why a reply wasn't signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoReply {
    /// The owner isn't subscribed there, or the subscription is paused.
    NotActive,
    /// This node doesn't show the post it's under.
    NoPost,
    /// The reply it answers isn't on this node any more.
    NoParent,
    /// A moderator closed the thread.
    Closed,
    /// The day's replies are used up.
    DayFull,
    /// Text isn't open to the owner yet.
    EmojiOnly,
    /// It's empty, or longer than a reply can be.
    Length,
    /// The community's room here doesn't hold it.
    NoRoom,
    /// Something a later version tells of.
    #[serde(other)]
    Unknown,
}

/// A reply as it's shown in a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityReply {
    pub reply: ObjectId,
    /// The reply it answers. Absent when it answers the post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ObjectId>,
    pub author: PublicKey,
    /// Their name, where the node has a profile of theirs to show here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    /// Their profile picture, only when this node already holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_picture: Option<BlobHash>,
    /// The owner wrote it.
    #[serde(default)]
    pub own: bool,
    /// Its signed date, in Unix milliseconds.
    pub published_ms: i64,
    /// Absent if it isn't shown, and `not_shown` says why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_shown: Option<NotShown>,
    /// It came since the owner last looked.
    #[serde(default)]
    pub is_new: bool,
    /// The owner's own, and no other node has read this one's replies since
    /// they wrote it.
    #[serde(default)]
    pub waiting: bool,
    /// How deep it is in this page: 0 answers what the page is about.
    pub depth: u32,
    /// Answers to it that are shown, reactions left out.
    pub answers: u32,
    /// Of those, the ones not in this page: a page `under` it has them,
    /// `after` the last that is here.
    #[serde(default)]
    pub answers_left: u32,
    #[serde(default)]
    pub reactions: Reactions,
    /// What the owner can do about its author.
    #[serde(default)]
    pub author_can: PersonCan,
}

/// Reactions to a post or a reply: single emoji that nobody answered, those
/// that are the same together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reactions {
    /// The one that came first, first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<Reaction>,
    /// Reactions of kinds past [`MAX_REACTIONS`].
    #[serde(default)]
    pub others: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
    /// The owner's own, to take back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<ObjectId>,
}

/// What a community says of itself, and what this node keeps of it (Doc
/// 46, R2). No count of members or subscribers: no node knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityAboutInfo {
    pub community: crate::community::CommunityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When it was founded, in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub founded_ms: Option<i64>,
    pub founders: Vec<CommunityPerson>,
    /// The rules in its founding record, as text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    /// Since when this node keeps replies, once it has listed them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discussion: Option<DiscussionKept>,
    /// Whether the owner's profile goes with what they write here.
    #[serde(default)]
    pub profile: ShowsProfile,
    /// Whether Activity tells of replies to the owner here
    /// (`CommunityTellReplies`). None from a node that doesn't tell of any.
    #[serde(default)]
    pub tells_replies: Option<bool>,
}

/// Someone in a community, with their name where the node has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityPerson {
    pub actor: PublicKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A post placed in a community, as a visitor's node read it (ADR 0049,
/// 6.4): the post is the one its placement names, by the placement's
/// author. Whether that author had the authority to place it isn't
/// checked by a visitor's node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitedThread {
    pub post: ObjectId,
    pub placement: ObjectId,
    pub author: PublicKey,
    /// The placement's signed date, in Unix milliseconds.
    pub published_ms: i64,
    /// The post's text.
    pub content: String,
    /// How many files the post has. A visit fetches none.
    pub files: u32,
    /// Blocked by the owner, or on the project's hide list: the text isn't
    /// given then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_shown: Option<NotShown>,
}

/// How a reply that a link names was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkedReply {
    /// It's on the node.
    Here,
    /// It came, and is still being checked: it shows once it is.
    Checking,
    /// It was found and not kept: the node has no room for it, or it didn't
    /// pass the node's checks.
    NotKept,
    /// It isn't, and the nodes that answered don't give it in this thread.
    Nowhere,
    /// It isn't, and no node could be asked for it just now.
    NotAsked,
    /// Something a newer node tells of.
    #[serde(other)]
    Unknown,
}

/// A community looked at without subscribing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitInfo {
    pub community: crate::community::CommunityId,
    /// From its founding record, which the node checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The node it's read from, by its media endpoint.
    pub from: EndpointId,
    pub bytes: u64,
    /// When what's held of it goes, in Unix milliseconds.
    pub until_ms: i64,
}

/// A reply as a visitor's node read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitedReply {
    pub reply: ObjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ObjectId>,
    pub author: PublicKey,
    pub published_ms: i64,
    pub basis: VisitedBasis,
    /// Absent once its author took it back, or if it's `not_shown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Deleted by its author, blocked by the owner, or on the project's
    /// hide list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_shown: Option<NotShown>,
}

/// What a reply a visitor's node read stands on, as far as that node
/// could check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisitedBasis {
    /// It names none: an emoji reply, which anyone may send.
    None,
    /// Its author is a founding member, by the founding record.
    Founding,
    /// It names vouchers, which a visitor's node doesn't read: the node
    /// it was read from took it, and that's all that's known here.
    Unchecked,
}

/// What a node keeps of one thread's discussion (ADR 0049, 6.0h, amended
/// 2026-12-29). It can't know of replies no peer listed to it, so nothing
/// here says a thread is complete, and nothing being said doesn't mean it
/// is: only what the node holds, since when, and what it knows or can't
/// know of the rest. None of it is a fault. It carries counts of replies
/// and nothing of the nodes they were asked of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadReading {
    /// The node keeps replies dated after this, in Unix milliseconds:
    /// "Keeps replies since 16 November". Absent on a node that lists
    /// discussion from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since_ms: Option<i64>,
    /// Known missing: replies this node held, let go to make room and
    /// doesn't hold again, that their authors haven't taken back. "12
    /// replies that were kept here went to make room." One dated where
    /// the thread is closed isn't counted while it's closed there.
    #[serde(default)]
    pub missing: u32,
    /// Uncertain earlier history: the thread began at or before
    /// `since_ms`. "This thread began before 16 November. Earlier replies
    /// may not be here." It stays while the node keeps replies since
    /// that date, whatever was found.
    #[serde(default)]
    pub earlier: bool,
    /// The earlier replies here because the owner looked for them:
    /// "120 earlier replies found so far. There may be more."
    #[serde(default)]
    pub found: u32,
    /// Uncertain: members' replies of this thread went to make room, and
    /// the node no longer knows which. "Some replies that were kept here
    /// went to make room, and may still be missing." It stays.
    #[serde(default)]
    pub members_uncertain: bool,
    /// The same of newcomers' reactions and replies.
    #[serde(default)]
    pub newcomers_uncertain: bool,
    /// When the owner last opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_ms: Option<i64>,
    /// The list its pages are read from goes on: reading on brings the
    /// next page.
    #[serde(default)]
    pub more: bool,
}

impl ThreadReading {
    /// Whether looking for more is offered: the node knows of replies
    /// that are missing, or can't know whether some are. It stays offered
    /// after a look that found everything the node knew of.
    pub fn look_for_more(&self) -> bool {
        self.missing > 0
            || self.earlier
            || self.members_uncertain
            || self.newcomers_uncertain
            || self.more
    }
}

/// What a node keeps of a community's discussion (ADR 0049, 6.0h).
/// Neither is a fault, and neither means the community is out of date.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscussionKept {
    /// It keeps replies dated after this, in Unix milliseconds. Absent on
    /// a node that keeps the whole discussion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since_ms: Option<i64>,
    /// "This node keeps the community's discussion for others, and it no
    /// longer fits": a founder's or moderator's node that listed from the
    /// start, and let replies go for room. Its owner may want to give the
    /// community more.
    #[serde(default)]
    pub no_longer_fits: bool,
}

/// A placement of a post in a community, as this node holds it (ADR 0049,
/// 6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementInfo {
    pub placement: ObjectId,
    /// Its signed date, in Unix milliseconds.
    pub published_ms: i64,
    /// Two members' receipts for it count here: it stays.
    pub confirmed: bool,
    /// Not confirmed, and shown meanwhile: this node took it in its first
    /// day and found its authority good, less than 72 hours ago.
    pub shown: bool,
    /// Receipts held for it here.
    pub receipts: u32,
}

/// Where a post stands in a community, by its author's placements and
/// withdrawals this node holds (ADR 0049, 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostState {
    /// Placed, and confirmed or shown meanwhile.
    Shown,
    /// Placed, and waiting for two members' nodes to see it.
    NotShown,
    /// Its author took it out of this community. The thread stays.
    Withdrawn,
    /// Its author deleted it. Nothing puts it back; the thread stays.
    Deleted,
}

/// A placement the owner asked for that their node hasn't signed yet (ADR
/// 0049, 6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementWaiting {
    /// When the owner asked, in Unix milliseconds.
    pub requested_ms: i64,
    /// Why it isn't signed yet, in plain words.
    pub why: String,
}

/// Someone a moderator might recognize as a Writer (ADR 0048 §5.4): a
/// Reader now. Listed for the owner on their own node; no score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterSuggestion {
    pub subject: PublicKey,
    /// Distinct members with a live nomination of them, each a member when
    /// they nominated. The list is ordered by it.
    pub nominators: u32,
    /// Their node has served this one in the last 30 days.
    pub served_here: bool,
    /// Their name, where the node has their profile. Not checked.
    #[serde(default)]
    pub name: Option<String>,
    /// Until when an offer a moderator made them is open, if one is: there's
    /// nothing more to do for them till then.
    #[serde(default)]
    pub offered_until_ms: Option<i64>,
}

/// Why a subscription shows nothing yet (ADR 0047 §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatchUp {
    /// Reading its records from its peers.
    Synchronizing,
    /// None of its peers answered in the last round; still trying.
    Unavailable,
    /// An essential record found no room: it needs more room than its share
    /// to be up to date again.
    OutOfDate,
}

#[cfg(test)]
mod tests {
    use super::*;

    const GARDENERS: &str = "1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e";
    const ALICE: &str = "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c";

    /// What an app of before stage 5.7 asks still means what it did: a page
    /// of Activity without entries about communities, which it couldn't
    /// read, and none of them marked read behind its owner's back.
    #[test]
    fn an_app_from_before_membership_gets_activity_without_communities() {
        let asked = r#"{"op":"activity","before":40,"limit":20}"#;
        assert!(matches!(
            serde_json::from_str(asked).unwrap(),
            ClientRequest::Activity {
                before: Some(40),
                limit: Some(20),
                communities: false
            }
        ));
        let read = r#"{"op":"activity_read","keys":[],"through":40}"#;
        assert!(matches!(
            serde_json::from_str(read).unwrap(),
            ClientRequest::ActivityRead {
                through: Some(40),
                communities: false,
                ..
            }
        ));
    }

    /// A node of before stage 5.7 answers without membership, leavings or
    /// names, and an app of now reads that as not told, never as "not a
    /// member".
    #[test]
    fn a_node_from_before_membership_says_nothing_of_it() {
        let answer = format!(
            r#"{{"result":"subscriptions","subscriptions":[{{"community":"{GARDENERS}","state":"active","since_ms":5}}]}}"#
        );
        let ClientResponse::Subscriptions {
            subscriptions,
            leavings,
        } = serde_json::from_str(&answer).unwrap()
        else {
            panic!("not a list of subscriptions");
        };
        assert_eq!(subscriptions[0].membership, None);
        assert!(leavings.is_empty());

        let offer = format!(
            r#"{{"recognition":"{GARDENERS}","moderator":"{ALICE}","published_ms":5,"open_until_ms":9}}"#
        );
        let offer: WriterOffer = serde_json::from_str(&offer).unwrap();
        assert_eq!(offer.moderator_name, None);
        let suggestion = format!(r#"{{"subject":"{ALICE}","nominators":2,"served_here":true}}"#);
        let suggestion: WriterSuggestion = serde_json::from_str(&suggestion).unwrap();
        assert_eq!((suggestion.name, suggestion.offered_until_ms), (None, None));
    }

    /// Later stages add entries and statuses. An app of now passes over one
    /// it doesn't know and still reads the rest of the answer.
    #[test]
    fn what_a_later_node_adds_is_passed_over() {
        let page = format!(
            r#"{{"result":"activity","unread":2,"more":false,"entries":[
                {{"key":"community:later:1","seq":9,"at_ms":2,"read":false,
                  "what":{{"kind":"thread_opened","community":"{GARDENERS}","posts":[1,2]}}}},
                {{"key":"community:stopped:1","seq":8,"at_ms":1,"read":false,
                  "what":{{"kind":"subscription_stopped","community":"{GARDENERS}",
                           "why":"frozen_by_a_later_rule"}}}}]}}"#
        );
        let ClientResponse::Activity { entries, .. } = serde_json::from_str(&page).unwrap() else {
            panic!("not a page of Activity");
        };
        assert_eq!(entries[0].what, ActivityWhat::Unknown);
        assert!(matches!(
            entries[1].what,
            ActivityWhat::SubscriptionStopped {
                why: StoppedBy::Unknown,
                ..
            }
        ));

        let membership =
            r#"{"status":{"is":"suspended","until_ms":9},"role":"elder","vouching":true}"#;
        let membership: CommunityMembership = serde_json::from_str(membership).unwrap();
        assert_eq!(membership.status, MembershipStatus::Unknown);
        assert_eq!(membership.role, Some(MemberRole::Unknown));
        assert!(membership.offers.is_empty());
        let leaving = format!(r#"{{"community":"{GARDENERS}","state":"forwarded","confirmed":1}}"#);
        let leaving: CommunityLeaving = serde_json::from_str(&leaving).unwrap();
        assert_eq!(leaving.state, LeavingState::Unknown);
    }
}
