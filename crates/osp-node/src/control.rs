//! Commands from the node's own clients: the local `osp` tool (Unix socket)
//! and paired phones (`osp/client/0`, see `client.rs`).

use std::{
    collections::{HashMap, HashSet},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use iroh::{EndpointAddr, EndpointId, PublicKey};
use n0_future::{BufferedStreamExt, StreamExt, stream};
use osp_proto::{
    Announce, Attachment, BlobRef, CommunityId, Delete, FollowTicket, Note, ObjectId, Payload,
    Person, SignedObject,
    framing::{UPDATE_YOUR_NODE, is_unknown_message, read_frame, write_frame},
    rpc::{
        AttachmentInfo, BlockTarget, ClientRequest, ClientResponse, DirectoryStatus,
        DismissedGroup, EmergingGroup, FeedItem, FetchedFile, FollowerInfo, GROUPS_PER_TAG,
        IconChange, MAX_EMERGING_GROUPS, MAX_GROUP_PEOPLE, MAX_GROUP_POSTS, PeerRecord, PersonInfo,
        ReplierChoice, ResharedBy, SharedStatus, SideInfo, StatusInfo, VoucherInfo,
    },
    social::SocialRequest,
    types::{BlobHash, MAX_ATTACHMENTS, MAX_CONTENT_BYTES},
};
use tokio::{
    net::{UnixListener, UnixStream},
    sync::SemaphorePermit,
    task::JoinHandle,
};
use tracing::{debug, info, warn};

use crate::{
    community_asking::Given,
    community_replies::Unsigned,
    config::RelayChoice,
    db::{BlobClass, BlobHold, Choice, day_of, now_ms},
    directory, health, machine, media, network,
    node::{Core, check_addr, remember},
    social::FOLLOWER_SILENCE,
    uploads::UploadKey,
};

/// Followers notified at once after a post.
const NOTIFY_AT_ONCE: usize = 16;
/// Give up on notifying one follower after this long.
const NOTIFY_TIMEOUT: Duration = Duration::from_secs(15);
/// The same over Tor, where a first connection takes up to a minute (ADR
/// 0014). One missed still gets the post at its next sync.
const NOTIFY_TIMEOUT_OVER_TOR: Duration = Duration::from_secs(60);
/// How often followers who haven't heard that we moved are told again.
const TELL_MOVED_EVERY: Duration = Duration::from_secs(60 * 60);
/// Most posts with media in progress at once: arriving from a phone,
/// waiting for their turn at ffmpeg, or transcoding. More are refused
/// until one is done.
pub(crate) const MAX_MEDIA_POSTS: usize = 4;

/// Where a command came from. Commands that touch the home node's own
/// filesystem, or manage devices, are only allowed locally.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Origin {
    Local,
    /// A paired device over `osp/client/0`.
    Device,
}

impl Core {
    pub(crate) async fn handle_client(
        self: &Arc<Self>,
        req: ClientRequest,
        origin: Origin,
    ) -> ClientResponse {
        // Boxed: with every request's arm its state is large, and kept on
        // the stack it overflowed a test thread's 2 MB in debug builds.
        match Box::pin(self.client_request(req, origin)).await {
            Ok(resp) => resp,
            Err(e) => ClientResponse::Error {
                message: error_text(&e),
            },
        }
    }

    async fn client_request(
        self: &Arc<Self>,
        req: ClientRequest,
        origin: Origin,
    ) -> Result<ClientResponse> {
        let local = matches!(origin, Origin::Local);
        Ok(match req {
            ClientRequest::Status => ClientResponse::Status(self.status().await?),
            #[cfg(feature = "community-fixtures")]
            ClientRequest::CommunityFixture { name, members } => {
                ensure!(local, "only the node's own `osp` makes a test community");
                ClientResponse::Community {
                    id: self.found_fixture(name, members, Vec::new())?,
                }
            }
            #[cfg(feature = "community-fixtures")]
            ClientRequest::CommunityFixtureFounded {
                name,
                members,
                founders,
            } => {
                ensure!(local, "only the node's own `osp` makes a test community");
                ClientResponse::Community {
                    id: self.found_fixture(name, members, founders)?,
                }
            }
            #[cfg(feature = "community-fixtures")]
            ClientRequest::CommunityFixtureNote {
                community,
                text,
                attach,
            } => {
                ensure!(local, "only the node's own `osp` posts a test note");
                let mut media = Vec::new();
                if let Some(path) = attach {
                    media.push(self.import_community_file(&community, &path).await?);
                }
                ClientResponse::Posted {
                    id: self.post_community_note(&community, &text, media)?,
                }
            }
            ClientRequest::CommunitySubscribe {
                community,
                contact,
                contacts,
            } => {
                // The one node a request of before names, then the rest.
                let contacts: Vec<_> = contact.into_iter().chain(contacts).collect();
                let sub = self.subscribe_community(&community, &contacts).await?;
                ClientResponse::Subscription(self.for_owner(sub)?)
            }
            ClientRequest::CommunityCheck { community } => ClientResponse::CommunityCheck {
                check: self.community_check(&community)?,
            },
            ClientRequest::CommunityCancelCheck { community } => {
                self.cancel_check(&community)?;
                ClientResponse::CommunityCheck {
                    check: self.community_check(&community)?,
                }
            }
            ClientRequest::CommunityPause { community } => {
                self.pause_subscription(&community)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityResume { community } => {
                self.resume_subscription(&community, &self.subscribing())?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityUnsubscribe { community } => {
                self.unsubscribe(&community).await?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityContact {
                community,
                endpoint,
            } => {
                self.add_community_contact(&community, endpoint)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityContactRemove {
                community,
                endpoint,
            } => {
                self.remove_community_contact(&community, endpoint)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityLimit { community, mb } => {
                self.set_community_limit(&community, mb).await?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityBudget => {
                ClientResponse::CommunityBudget(self.community_budget_info()?)
            }
            ClientRequest::SetCommunityBudget { mb } => {
                ClientResponse::CommunityBudget(self.set_community_budget(mb).await?)
            }
            ClientRequest::CommunityVouching { community, on } => {
                self.set_community_vouching(&community, on)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityNominate { community, subject } => {
                self.nominate(&community, subject)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityRecognizeWriter { community, subject } => {
                self.recognize_writer(&community, subject)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityAcceptWriter {
                community,
                recognition,
            } => {
                self.accept_writer(&community, recognition)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityResignWriter { community } => {
                self.resign_writer(&community)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunitySponsor {
                community,
                post,
                author,
            } => ClientResponse::Sponsored {
                sponsorship: self.sponsor(&community, post, author)?,
            },
            ClientRequest::CommunitySponsors { community } => ClientResponse::SponsorsToAsk {
                people: self.sponsors_to_ask(&community).await?,
            },
            ClientRequest::CommunityAskSponsor {
                community,
                post,
                sponsor,
                note,
            } => ClientResponse::SponsorAsk {
                ask: self
                    .ask_sponsor(
                        &community,
                        &post,
                        sponsor,
                        &note,
                        crate::replying::reply_wait(local),
                    )
                    .await?,
            },
            ClientRequest::CommunityAskSponsorBack { community, post } => {
                self.ask_sponsor_back(&community, &post)?;
                ClientResponse::Ok
            }
            ClientRequest::SponsorRequests => ClientResponse::SponsorRequests {
                requests: self.sponsor_requests()?,
            },
            ClientRequest::SponsorAnswer {
                community,
                post,
                yes,
            } => match self.answer_sponsor_request(&community, &post, yes)? {
                None => ClientResponse::Ok,
                Some(Given::Sponsorship(sponsorship)) => ClientResponse::Sponsored { sponsorship },
                Some(Given::Not(why, again_ms)) => ClientResponse::NotGiven { why, again_ms },
            },
            ClientRequest::CommunitySponsorships { community } => {
                let (given, again_ms) = self.sponsorships_given(&community)?;
                ClientResponse::SponsorshipsGiven { given, again_ms }
            }
            ClientRequest::CommunityPlace { community, post } => {
                match self.place(&community, post)? {
                    Some(placement) => ClientResponse::Placed { placement },
                    None => ClientResponse::PlacementWaits {
                        waiting: self
                            .placement_waiting(&community, &post)?
                            .context("the placement neither waits nor was signed")?,
                    },
                }
            }
            ClientRequest::CommunityPlaceCancel { community, post } => {
                self.cancel_placing(&community, &post)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityReply {
                community,
                post,
                parent,
                text,
                named,
                salt,
            } => match self.community_reply(&community, post, parent, text, salt.as_deref()) {
                Ok(reply) => ClientResponse::Replied { reply },
                Err(e) => match e.downcast_ref::<Unsigned>() {
                    Some(no) if named => ClientResponse::NotReplied {
                        why: no.why,
                        again_ms: no.again_ms,
                    },
                    _ => return Err(e),
                },
            },
            ClientRequest::CommunityShowProfile { community, show } => {
                self.db.set_shows_profile(&community, show)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityReplyDelete { community, reply } => {
                self.community_reply_delete(&community, reply)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityThread { community, post } => {
                let (replies, reading) = self.community_thread(&community, &post)?;
                ClientResponse::CommunityThread { replies, reading }
            }
            ClientRequest::CommunityPosts {
                community,
                order,
                after,
                limit,
            } => {
                let (posts, next) = self
                    .community_posts(community.as_ref(), order, after, limit)
                    .await?;
                ClientResponse::CommunityPosts { posts, next }
            }
            ClientRequest::CommunityThreadPage {
                community,
                post,
                under,
                order,
                after,
            } => ClientResponse::CommunityThreadPage(Box::new(
                self.community_thread_page(&community, &post, under, order, after)
                    .await?,
            )),
            ClientRequest::CommunityThreadLooked {
                community,
                post,
                upto,
            } => {
                self.community_thread_looked(&community, &post, upto)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityTellReplies { community, on } => {
                self.tell_replies(&community, on)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityProfile { community, actor } => ClientResponse::Profile {
                profile: Box::new(self.community_profile(&community, &actor).await?),
            },
            ClientRequest::CommunityFollow { community, actor } => {
                let person = self.person_in(&community, &actor)?;
                self.follow(&first_node_of(&person)?).await?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityAbout { community } => {
                ClientResponse::CommunityAbout(Box::new(self.community_about(&community)?))
            }
            ClientRequest::CommunityVisit { community, from } => {
                let visited = self.visit_community(&community, from).await?;
                ClientResponse::CommunityVisited {
                    name: visited.name,
                    threads: visited.threads,
                    more: visited.more,
                    full: visited.full,
                }
            }
            ClientRequest::CommunityVisitThread {
                community,
                post,
                from,
            } => {
                let (replies, more, full) = self.visit_thread(&community, &post, from).await?;
                ClientResponse::CommunityVisitedThread {
                    replies,
                    more,
                    full,
                }
            }
            ClientRequest::CommunityVisitForget { community } => {
                self.forget_visit(&community)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityVisits => ClientResponse::CommunityVisits {
                visits: self.visits()?,
            },
            ClientRequest::CommunityLinked {
                community,
                post,
                reply,
                from,
            } => {
                let (post, reply) = self
                    .open_linked(&community, &post, reply.as_ref(), &from)
                    .await?;
                ClientResponse::CommunityLinked { post, reply }
            }
            ClientRequest::CommunityThreadOpen { community, post } => {
                let page = self.open_thread(&community, &post).await?;
                ClientResponse::CommunityThreadOpened {
                    stored: page.stored as u32,
                    not_kept: page.not_kept as u32,
                    replies: page.replies as u32,
                    recovered: page.recovered as u32,
                    reading: page.reading,
                }
            }
            ClientRequest::CommunityPlacements { community, post } => {
                let (placements, waiting) = self.placements(&community, &post)?;
                let (state, closed) = self.post_state(&community, &post)?;
                ClientResponse::Placements {
                    placements,
                    waiting,
                    post: state,
                    closed,
                }
            }
            ClientRequest::CommunityWithdraw { community, post } => {
                self.withdraw_placement(&community, &post)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityThreadClose { community, post } => {
                self.close_thread(&community, &post)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityThreadReopen { community, post } => {
                self.reopen_thread(&community, &post)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityWithdrawSponsorship {
                community,
                sponsorship,
            } => {
                self.withdraw_sponsorship(&community, sponsorship)?;
                ClientResponse::Ok
            }
            ClientRequest::CommunityWriterSuggestions { community } => {
                ClientResponse::WriterSuggestions {
                    suggestions: self.writer_suggestions(&community)?,
                }
            }
            ClientRequest::CommunitySubscriptions => ClientResponse::Subscriptions {
                subscriptions: self
                    .community_subscriptions()?
                    .into_iter()
                    .map(|sub| self.for_owner(sub))
                    .collect::<Result<_>>()?,
                leavings: self.community_leavings()?,
            },
            ClientRequest::PhoneRelays => ClientResponse::PhoneRelays {
                relays: self.phone_relays(),
            },
            ClientRequest::Invite => ClientResponse::Ticket {
                ticket: self.own_ticket().await.to_string(),
            },
            ClientRequest::InviteFor { actor } => ClientResponse::Ticket {
                ticket: self.invite_for(&actor).await?.to_string(),
            },
            ClientRequest::Follow { ticket } => {
                self.follow(&ticket.parse()?).await?;
                ClientResponse::Ok
            }
            ClientRequest::FollowPerson { actor } => {
                self.follow_person(&actor).await?;
                ClientResponse::Ok
            }
            ClientRequest::Unfollow { actor } => {
                ensure!(self.db.remove_follow(&actor)?, "not following {actor}");
                ClientResponse::Ok
            }
            ClientRequest::Following => ClientResponse::Following {
                follows: self.db.follow_infos()?,
            },
            ClientRequest::Post {
                content,
                attachments,
                uploads,
                upload: _,
            } => {
                ensure!(
                    local || attachments.is_empty(),
                    "file paths are only accepted from the local socket"
                );
                ensure!(
                    uploads.is_empty(),
                    "uploads are only accepted over osp/client/0, without file paths"
                );
                ClientResponse::Posted {
                    id: self.post(content, &attachments, &[]).await?,
                }
            }
            ClientRequest::PostIn {
                communities,
                content,
                attachments,
                uploads,
                upload: _,
            } => {
                ensure!(
                    local || attachments.is_empty(),
                    "file paths are only accepted from the local socket"
                );
                ensure!(
                    uploads.is_empty(),
                    "uploads are only accepted over osp/client/0, without file paths"
                );
                ClientResponse::Posted {
                    id: self.post(content, &attachments, &communities).await?,
                }
            }
            ClientRequest::CommunityDestinations { post } => {
                ClientResponse::CommunityDestinations {
                    communities: self.destinations(post.as_ref())?,
                }
            }
            ClientRequest::Feed { limit } => {
                // What a read brings shows at the next look.
                self.read_directories_for_use();
                ClientResponse::Feed {
                    items: self.feed(limit.min(500)).await?,
                }
            }
            ClientRequest::Show { id } => ClientResponse::Item {
                item: self.show(&id).await?,
            },
            ClientRequest::OpenPost { id, ticket } => ClientResponse::Item {
                item: self
                    .open_post(&id, &ticket.parse::<FollowTicket>()?)
                    .await?,
            },
            ClientRequest::ForgetOpened { id } => {
                self.forget_opened(&id).await?;
                ClientResponse::Ok
            }
            ClientRequest::Search { words, limit } => {
                // The read asks directories what's new in their lists, never
                // for the words: the search itself stays on this node.
                if let Some(read) = self.read_directories_for_use() {
                    let _ = tokio::time::timeout(directory::SEARCH_READ_WAIT, read).await;
                }
                self.search(&words, limit.min(100)).await?
            }
            ClientRequest::People { limit } => {
                // As for a search: what's new in the directories' lists first.
                if let Some(read) = self.read_directories_for_use() {
                    let _ = tokio::time::timeout(directory::SEARCH_READ_WAIT, read).await;
                }
                self.people(limit.min(500)).await?
            }
            ClientRequest::RegionItems { region, limit } => {
                self.region_items(&region, limit.min(200)).await?
            }
            ClientRequest::EmergingGroups { dismissed, page } => {
                self.emerging_groups(dismissed, page as usize).await?
            }
            ClientRequest::AnswerGroup { handle, answer } => {
                let handle = i64::try_from(handle).context("no such group")?;
                ensure!(
                    self.db.answer_tag_group(handle, answer)?,
                    "no such group: it may have faded since the list was shown"
                );
                ClientResponse::Ok
            }
            ClientRequest::TakeBackGroup { record } => {
                let record = i64::try_from(record).context("no such record")?;
                ensure!(self.db.take_back_dismissed(record)?, "no such record");
                ClientResponse::Ok
            }
            ClientRequest::Reshare { id, host } => ClientResponse::Posted {
                id: self.reshare(&id, host).await?,
            },
            ClientRequest::Delete { id } => {
                if !self.delete_reply(&id).await? {
                    self.delete(&id).await?;
                }
                ClientResponse::Ok
            }
            ClientRequest::Fetch { id, out_dir } => {
                ensure!(
                    local || out_dir.is_none(),
                    "exporting files is only allowed from the local socket"
                );
                ClientResponse::Fetched {
                    files: self.fetch(&id, out_dir.as_deref()).await?,
                }
            }
            // Over Tor, syncing takes up to minutes, and a phone doesn't wait
            // for it (ADR 0014): what arrives is in the feed when it looks again.
            ClientRequest::Sync if !local && self.messages_over_tor() => {
                self.sync_now.notify_one();
                let core = self.clone();
                tokio::spawn(async move {
                    let _ = core.send_waiting_replies(true).await;
                    let _ = core.send_waiting_likes(true).await;
                });
                self.tell_asks_soon(true);
                ClientResponse::Synced { new_objects: 0 }
            }
            // A phone doesn't wait for prefetching: it can read media as soon as it's needed.
            ClientRequest::Sync => {
                // Replies still waiting are tried at once (ADR 0028).
                if let Err(e) = self.send_waiting_replies(true).await {
                    warn!("sending waiting replies failed: {e:#}");
                }
                // And likes (ADR 0038).
                if let Err(e) = self.send_waiting_likes(true).await {
                    warn!("sending waiting likes failed: {e:#}");
                }
                // And what's asked of people who can sponsor a post (ADR
                // 0048). Nobody waits for it: a stranger's node may be slow.
                self.tell_asks_soon(true);
                ClientResponse::Synced {
                    new_objects: self.sync_all(local).await?,
                }
            }
            ClientRequest::NewPairing => {
                ensure!(local, "devices can only be paired from the node itself");
                self.new_pairing().await?
            }
            ClientRequest::NewReviewPairing { days, devices } => {
                ensure!(local, "devices can only be paired from the node itself");
                self.new_review_pairing(days, devices).await?
            }
            ClientRequest::EndReview => {
                ensure!(local, "devices can only be unpaired from the node itself");
                self.end_review()?
            }
            ClientRequest::Devices => {
                ensure!(local, "devices can only be listed from the node itself");
                ClientResponse::Devices {
                    devices: self.devices()?,
                }
            }
            ClientRequest::Block { target } => self.block(&target).await?,
            ClientRequest::Unblock { target } => {
                ensure!(self.db.unblock(&target)?, "that isn't blocked");
                ClientResponse::Ok
            }
            ClientRequest::Blocks => ClientResponse::Blocks {
                blocks: self.db.blocks()?,
            },
            ClientRequest::HideList => ClientResponse::HideList {
                info: self.hide_list_info()?,
            },
            ClientRequest::SetCarrying {
                paused,
                metered,
                jobs,
                upload_share,
                upload_mbps,
                monthly_gb,
                data_cap_gb,
            } => {
                self.set_carrying(
                    paused,
                    metered,
                    jobs,
                    upload_share,
                    upload_mbps,
                    (monthly_gb, data_cap_gb),
                )?;
                ClientResponse::Ok
            }
            ClientRequest::SetHops { yes } => {
                self.set_hops(yes)?;
                ClientResponse::Ok
            }
            ClientRequest::SetHideList { on } => {
                self.set_hide_list(on)?;
                ClientResponse::Ok
            }
            ClientRequest::HideException { actor, except } => {
                self.set_hide_exception(&actor, except).await?;
                ClientResponse::HideList {
                    info: self.hide_list_info()?,
                }
            }
            ClientRequest::ApplyHideList { list } => {
                ensure!(
                    local,
                    "a hide list is only given by hand on the node itself"
                );
                self.apply_hide_list(list.as_bytes()).await?;
                ClientResponse::HideList {
                    info: self.hide_list_info()?,
                }
            }
            ClientRequest::Unpair { device } => {
                ensure!(local, "devices can only be unpaired from the node itself");
                self.unpair(&device)?;
                ClientResponse::Ok
            }
            ClientRequest::ExportBackup { path, media } => {
                ensure!(local, "backups are only made from the node itself");
                ClientResponse::BackedUp {
                    info: self.export_backup(&path, media).await?,
                    path,
                }
            }
            ClientRequest::Peers => ClientResponse::Peers {
                peers: self.peer_records()?,
            },
            ClientRequest::TrustRequests => self.trust_list()?,
            ClientRequest::TorPing { node } => {
                ensure!(local, "Tor pings are only made from the node itself");
                let tor = self.tor.as_ref().context(
                    "Tor is off: set enabled = true under [tor] in config.toml, and start the node again",
                )?;
                let (connected, round_trip) = tor.ping(node).await?;
                ClientResponse::TorPinged {
                    connect_ms: connected.map(|d| d.as_millis() as u64),
                    round_trip_ms: round_trip.as_millis() as u64,
                }
            }
            ClientRequest::MachineName => {
                ensure!(local, "the machine name is only shown on the node itself");
                self.machine_name()?
            }
            ClientRequest::MachineHello { machine } => {
                ensure!(local, "machines are only greeted from the node itself");
                self.machine_hello(machine).await?
            }
            ClientRequest::ReadDirectories => {
                ensure!(
                    local,
                    "directories are only read by hand on the node itself"
                );
                ensure!(
                    !self.config.directory.known.is_empty(),
                    "this node knows no directories: add them under [directory] in config.toml"
                );
                let read = self.read_directories().await?;
                ClientResponse::DirectoriesRead {
                    found: self.db.found_count()?,
                    failed: read.failed,
                }
            }
            ClientRequest::DropListed { actor } => {
                ensure!(
                    local,
                    "a directory's list is only changed on the node itself"
                );
                ensure!(self.config.directory.serve, "this node isn't a directory");
                ensure!(
                    self.db.drop_listed(&actor)?,
                    "this directory doesn't list {}",
                    actor.fmt_short()
                );
                info!(actor = %actor.fmt_short(), "dropped someone from the directory by hand");
                ClientResponse::Ok
            }
            ClientRequest::Followers => self.follower_list()?,
            ClientRequest::RemoveFollower { node } => ClientResponse::FollowerRemoved {
                was_following: self.db.remove_follower(&node)?,
            },
            ClientRequest::AllowFollower { node } => ClientResponse::FollowerAllowed {
                was_removed: self.db.allow_follower(&node)?,
            },
            ClientRequest::Vouches { gather } => self.vouch_list(gather)?,
            ClientRequest::DirectContacts => ClientResponse::DirectContacts {
                nodes: self.db.direct_contacts()?,
            },
            ClientRequest::AllowDirect { node } => {
                self.db.add_direct_contact(&node)?;
                ClientResponse::Ok
            }
            ClientRequest::RemoveDirect { node } => {
                ensure!(
                    self.db.remove_direct_contact(&node)?,
                    "{} isn't one of your contacts for direct connections",
                    node.fmt_short()
                );
                if let Some(endpoint) = self.db.direct_endpoint_of(&node)? {
                    self.tracker.close_all(endpoint, b"no longer allowed");
                }
                ClientResponse::Ok
            }
            ClientRequest::AnswerTrust { node, allow } => {
                self.answer_trust(&node, allow)?;
                ClientResponse::Ok
            }
            ClientRequest::TrustFollowed { actor } => {
                self.trust_followed(&actor)?;
                ClientResponse::Ok
            }
            ClientRequest::Untrust { actor } => {
                self.untrust(&actor)?;
                ClientResponse::Ok
            }
            ClientRequest::AskTrust { actor, note } => {
                self.ask_trust(&actor, &note).await?;
                ClientResponse::Ok
            }
            ClientRequest::Reply { post, content } => {
                ensure!(
                    self.db.opened_until(&post)?.is_none(),
                    "follow its author to reply to a post opened from a shared code"
                );
                ClientResponse::ReplySent {
                    reply: self
                        .reply(&post, content, crate::replying::reply_wait(local))
                        .await?,
                }
            }
            ClientRequest::Thread { post, after } => self.read_thread(&post, after).await?,
            ClientRequest::Like { post, liked } => {
                ensure!(
                    self.db.opened_until(&post)?.is_none(),
                    "follow its author to like a post opened from a shared code"
                );
                self.like(&post, liked)?;
                ClientResponse::Ok
            }
            ClientRequest::Likes { post } => ClientResponse::Likes {
                likes: self.who_likes(&post)?,
            },
            ClientRequest::Activity {
                before,
                limit,
                communities,
            } => self.activity(before, limit, communities)?,
            ClientRequest::ActivityRead {
                keys,
                through,
                communities,
            } => {
                self.db.mark_activity_read(&keys, through, communities)?;
                ClientResponse::Ok
            }
            ClientRequest::SentReplies => ClientResponse::SentReplies {
                replies: self.sent_reply_list()?,
            },
            ClientRequest::ReplyRequests => ClientResponse::ReplyRequests {
                requests: self.reply_request_list()?,
            },
            ClientRequest::AnswerReply { reply, answer } => {
                self.answer_reply_request(&reply, answer)?;
                ClientResponse::Ok
            }
            ClientRequest::HideReply { reply, hidden } => {
                self.hide_reply(&reply, hidden)?;
                ClientResponse::Ok
            }
            ClientRequest::SetReplyPolicy { post, policy } => {
                self.set_reply_policy(&post, policy)?;
                ClientResponse::Ok
            }
            ClientRequest::SetReplier { actor, choice } => {
                let choice = choice.map(|c| match c {
                    ReplierChoice::Allow => Choice::Allowed,
                    ReplierChoice::Block => Choice::Blocked,
                });
                self.set_replier(&actor, choice)?;
                ClientResponse::Ok
            }
            ClientRequest::SetProfile {
                name,
                summary,
                links,
                icon,
            } => {
                if matches!(icon, IconChange::Upload { .. }) {
                    bail!("a photo can only be sent from a paired device");
                }
                if !local && matches!(icon, IconChange::File { .. }) {
                    bail!("a file on the home node can only be named from the local socket");
                }
                ClientResponse::Profile {
                    profile: Box::new(
                        self.set_profile(&name, summary.as_deref(), &links, icon, None)
                            .await?,
                    ),
                }
            }
            ClientRequest::Profile { actor } => ClientResponse::Profile {
                profile: Box::new(self.profile_info(&actor).await?),
            },
            ClientRequest::ProfileItems {
                actor,
                kind,
                before,
                limit,
            } => {
                self.profile_items(&actor, kind, before.as_ref(), limit)
                    .await?
            }
            // Unlike `People`, it reads no directory first: opening the
            // Universe asks nobody anything (ADR 0033).
            ClientRequest::Universe {
                level: _,
                region,
                layers,
                since,
            } => self.universe(region.as_deref(), &layers, since.as_deref())?,
            ClientRequest::UniverseEvents { since } => ClientResponse::UniverseEvents {
                events: self.db.events(since)?,
            },
            ClientRequest::HowConnected { actor } => ClientResponse::Connected {
                connection: self.how_connected(actor).await?,
            },
            ClientRequest::ShareCard { named } => ClientResponse::ShareCard {
                card: self.share_card(&named)?,
            },
            ClientRequest::Pair { .. }
            | ClientRequest::ReadBlob { .. }
            | ClientRequest::ResumeUpload { .. }
            | ClientRequest::ResumePostIn { .. }
            | ClientRequest::CancelUpload { .. }
            | ClientRequest::UploadStatus { .. } => {
                bail!("this request is only accepted over osp/client/0")
            }
        })
    }

    /// What this node measured about its peers (ADR 0011), and what it
    /// knows of each: whose node it is, and what it is to this one.
    fn peer_records(&self) -> Result<Vec<PeerRecord>> {
        let now = now_ms();
        let mut owners = HashMap::new();
        for (actor, name, nodes) in self.db.profile_nodes()? {
            for node in nodes {
                owners.insert(node, (actor, name.clone()));
            }
        }
        let followed: HashSet<_> = self.db.follows()?.iter().map(|f| f.addr.id).collect();
        let followers: HashSet<_> = self.db.followers()?.iter().map(|a| a.id).collect();
        let hosts: HashSet<_> = self.db.host_nodes()?.into_iter().collect();
        let trusted: HashSet<_> = self.db.trusted()?.iter().map(|t| t.node).collect();
        let asking: HashSet<_> = self
            .db
            .trust_requests(now)?
            .iter()
            .map(|t| t.node)
            .collect();
        let secs_ago = |ms: i64| ((now - ms) / 1000).max(0) as u64;
        Ok(self
            .db
            .peers(now)?
            .into_iter()
            .map(|peer| {
                let owner = owners.get(&peer.node);
                PeerRecord {
                    node: peer.node,
                    actor: owner.map(|(actor, _)| *actor),
                    name: owner.map(|(_, name)| name.clone()),
                    followed: followed.contains(&peer.node),
                    follower: followers.contains(&peer.node),
                    host: hosts.contains(&peer.node),
                    trusted: trusted.contains(&peer.node),
                    asks_trust: asking.contains(&peer.node),
                    contacted: peer.ours,
                    first_contact_secs_ago: secs_ago(peer.first_ms),
                    last_contact_secs_ago: secs_ago(peer.last_ms),
                    counts: peer.counts,
                }
            })
            .collect())
    }

    async fn status(&self) -> Result<StatusInfo> {
        let endpoint = self.endpoint_on_the_network();
        let addr = endpoint.addr();
        let nat = match self.config.network.relay {
            RelayChoice::Disabled => None,
            _ => network::nat_kind(endpoint),
        };
        let relay = addr.relay_urls().next().map(|u| u.to_string());
        let disk_free_bytes = health::disk_free(self.home.root());
        let mut peers = self.tracker.peers();
        for peer in &mut peers {
            peer.device = self.db.is_device(&peer.node)?;
            // An endpoint we know of is that node's, by its public ID.
            if let Some(public) = self.db.endpoint_owner(&peer.node)? {
                peer.node = public;
            }
        }
        let (transfer_places, upload_measured_mbps) = self.store.serving();
        let storage = self.db.storage_summary()?;
        let space_bytes = storage.iter().map(|s| s.bytes).sum::<u64>() + self.db.size_bytes()?;
        let directories_answered_secs_ago = self
            .directories_answered_at
            .lock()
            .expect("poisoned")
            .map(|at| at.elapsed().as_secs());
        let unread = self.unread_activity()?;
        Ok(StatusInfo {
            name: self.own_name(),
            identity: self.signer.identity(),
            node: self.endpoint.id(),
            problems: self.problems(relay.as_deref(), disk_free_bytes)?,
            relay,
            local_addrs: endpoint
                .bound_sockets()
                .iter()
                .map(|a| a.to_string())
                .collect(),
            follows: self.db.follows()?.len(),
            followers: self.db.follower_count()?,
            storage,
            peers,
            nat,
            version: crate::VERSION.to_string(),
            uptime_secs: self.started.elapsed().as_secs(),
            devices: self.db.devices()?.len(),
            disk_free_bytes,
            transfer_places,
            upload_measured_mbps,
            trust_requests: self.db.trust_request_count(now_ms())?,
            reply_requests: self.db.reply_request_count(now_ms())?,
            activity_unread: unread.others,
            community_activity_unread: unread.communities,
            tor: self.tor.as_ref().map(|tor| tor.status()),
            endpoints: self.endpoints.as_ref().map(|own| Box::new(own.status())),
            machine: self.machine.is_some(),
            directory: match self.config.directory.serve {
                true => {
                    let (people, machines) = self.db.directory_counts()?;
                    Some(DirectoryStatus { people, machines })
                }
                false => None,
            },
            found_people: self.db.found_count()?,
            directories_answered_secs_ago,
            shared: {
                let (posts, served_bytes) = self.db.shared_served()?;
                SharedStatus {
                    posts,
                    served_bytes,
                }
            },
            served_lately_bytes: self.db.served_lately(day_of(now_ms()))?,
            space_bytes,
            carrier: Some(Box::new(self.carrier_status().await?)),
            max_video_secs: Some(self.config.media.max_video_secs),
            community_fixtures: cfg!(feature = "community-fixtures"),
        })
    }

    async fn follow(&self, ticket: &FollowTicket) -> Result<()> {
        ensure!(
            ticket.actor != self.signer.identity(),
            "you can't follow yourself"
        );
        ensure!(
            !self.db.is_blocked(&BlockTarget::Account {
                actor: ticket.actor
            })?,
            "you blocked them; unblock them first"
        );
        check_addr(&ticket.node)?;
        remember(&self.lookup, &ticket.node);
        self.db.upsert_follow(&ticket.actor, &ticket.node)?;
        self.db.found_person_is_followed(&ticket.actor)?;
        // The sync this wakes also subscribes, so we're told about new posts.
        self.lock_subscribed().remove(&ticket.actor);
        self.sync_soon(&ticket.actor);
        Ok(())
    }

    /// Follows someone by the profile this node holds of them. What it holds
    /// may have come from a directory and be out of date, so it's only taken as
    /// where to ask: the sync this wakes first asks that node for their profile,
    /// and goes no further unless the node speaks for them (ADR 0014).
    /// Blocks a person, a post or a file (ADR 0042 §5): what's held of it
    /// goes, and its files are let go. No message leaves the node.
    async fn block(&self, target: &BlockTarget) -> Result<ClientResponse> {
        let me = self.signer.identity();
        if let BlockTarget::Account { actor } = target {
            ensure!(*actor != me, "you can't block yourself");
        }
        let dropped = self.db.block(target, &me)?;
        if let BlockTarget::Account { actor } = target {
            self.ask_back_from(actor)?;
        }
        self.store.let_go(&dropped.files).await;
        info!(
            ?target,
            posts = dropped.posts,
            files = dropped.files.len(),
            "blocked"
        );
        Ok(ClientResponse::Blocked {
            posts: dropped.posts,
            files: dropped.files.len(),
        })
    }

    async fn follow_person(&self, actor: &PublicKey) -> Result<()> {
        self.follow(&self.held_ticket(actor)?).await
    }

    /// A follow ticket for `actor`, for an OSP code (ADR 0039 §4): the
    /// owner's own, or one naming the first node of the profile this node
    /// holds of someone else. Like any ticket in public, it holds no IP
    /// address unless relays are off.
    async fn invite_for(&self, actor: &PublicKey) -> Result<FollowTicket> {
        if *actor == self.signer.identity() {
            return Ok(self.own_ticket().await);
        }
        self.held_ticket(actor)
    }

    async fn own_ticket(&self) -> FollowTicket {
        FollowTicket {
            actor: self.signer.identity(),
            node: self.shareable_addr().await,
        }
    }

    /// A ticket naming the first node of the profile this node holds of
    /// `actor`, by its ID alone.
    fn held_ticket(&self, actor: &PublicKey) -> Result<FollowTicket> {
        let profile = self.db.profile(actor)?.with_context(|| {
            format!(
                "this node holds no profile of {}; search for them first",
                actor.fmt_short()
            )
        })?;
        let Payload::Person(person) = profile.verify()? else {
            bail!(
                "what this node holds of {} is not a profile",
                actor.fmt_short()
            );
        };
        ensure!(
            person.actor == *actor,
            "the stored profile is someone else's"
        );
        first_node_of(&person)
    }

    pub(crate) async fn post(
        self: &Arc<Self>,
        content: String,
        paths: &[PathBuf],
        communities: &[CommunityId],
    ) -> Result<ObjectId> {
        check_post(&content, paths.len())?;
        self.check_communities(communities)?;
        let _slot = if paths.is_empty() {
            None
        } else {
            Some(self.media_post_slot()?)
        };
        self.publish_post(content, paths, communities, None).await
    }

    /// One of the `MAX_MEDIA_POSTS` places for posts with media, kept until
    /// the post is published or fails.
    pub(crate) fn media_post_slot(&self) -> Result<SemaphorePermit<'_>> {
        self.media_posts.try_acquire().map_err(|_| {
            anyhow::anyhow!(
                "the home node is busy preparing other posts; try again in a few minutes"
            )
        })
    }

    /// Transcodes the files and publishes the post. The caller has checked
    /// the post with `check_post` and, if it has files, holds a media slot.
    /// It's to be placed in `communities` as well. The `upload` it came as,
    /// if it did, is finished with it.
    pub(crate) async fn publish_post(
        self: &Arc<Self>,
        content: String,
        paths: &[PathBuf],
        communities: &[CommunityId],
        upload: Option<&UploadKey>,
    ) -> Result<ObjectId> {
        let mut attachment = Vec::new();
        for path in paths {
            attachment.push(self.prepare_media(path).await?);
        }
        let note = Payload::Note(Note {
            actor: self.signer.identity(),
            content,
            published: osp_proto::now_rfc3339(),
            attachment,
            in_reply_to: None,
        });
        let (id, seq) = self.store_post(&note, communities, upload)?;
        self.tell_followers(seq);
        Ok(id)
    }

    /// Transcodes a file, once it's this post's turn, and stores the
    /// rendition and thumbnail as our own blobs.
    async fn prepare_media(&self, path: &Path) -> Result<Attachment> {
        let r = {
            let _turn = self.transcode_lock.lock().await;
            media::transcode(&self.config.media, path, &self.home.work()).await?
        };
        let (blob, size) = self.store.import(&r.file, BlobClass::Own).await?;
        let (thumb, thumb_size) = self.store.import(&r.thumbnail, BlobClass::Own).await?;
        if let Some(job_dir) = r.file.parent() {
            let _ = std::fs::remove_dir_all(job_dir);
        }
        Ok(Attachment {
            kind: r.kind,
            media_type: r.media_type.to_string(),
            blob,
            size,
            width: r.width,
            height: r.height,
            duration_ms: r.duration_ms,
            name: None,
            thumbnail: Some(BlobRef {
                blob: thumb,
                size: thumb_size,
                media_type: "image/webp".to_string(),
            }),
            profile: media::PROFILE.to_string(),
        })
    }

    async fn reshare(self: &Arc<Self>, id: &ObjectId, host: bool) -> Result<ObjectId> {
        let (note_id, note) = self.resolve_note(id)?;
        let me = self.signer.identity();
        // Twice would show twice in followers' feeds, and vouch no more.
        ensure!(
            self.db.own_reshare_of(&me, &note_id)?.is_none(),
            "you've already reshared this post"
        );
        if host {
            // Check the whole post fits before fetching any of it.
            let mut needed = 0;
            for (blob, size) in note.sized_blobs() {
                if !self.db.blob_class(&blob)?.is_some_and(|c| c.is_public()) {
                    needed += size;
                }
            }
            self.store.check_replica_room(needed)?;
            // A found post's media comes as it would to watch it, through a
            // viewing endpoint (ADR 0024), before the post stops being found.
            for (blob, size) in note.sized_blobs() {
                if !self.store.has(&blob).await?
                    && let Some(post) = self.db.found_only_post(&blob)?
                {
                    self.watch_found(&blob, &post, BlobClass::Cache, size)
                        .await?;
                }
            }
        }
        // The reshare needs it for as long as it's in the outbox.
        self.db.found_post_stays(&note_id)?;
        if host {
            for (blob, size) in note.sized_blobs() {
                self.ensure_blob(&blob, BlobHold::replica(note_id), size)
                    .await?;
                self.db.note_shared(&blob, &note_id)?;
            }
        }
        let id = self
            .publish(Payload::Announce(Announce {
                actor: me,
                object: note_id,
                object_actor: note.actor,
                published: osp_proto::now_rfc3339(),
                hosting: host,
            }))
            .await?;
        // The author's node keeps it as a record of who reshared, and this
        // node vouches for the author once it has stood 10 minutes (ADR
        // 0029). And with the whole copy here, each chunk checked, it may
        // name it (ADR 0025). If either can't be told now, it is tomorrow.
        if note.actor != me
            && let Some(announce) = self.db.outbox_object(&id)?
        {
            self.tell_vouches_now.notify_one();
            let core = self.clone();
            tokio::spawn(async move {
                if let Err(e) = core.tell_author_reshared(&announce).await {
                    debug!("couldn't tell the author's node of our reshare: {e:#}");
                }
                if host && let Err(e) = core.tell_author_hosting(&announce).await {
                    debug!("couldn't tell the author's node we host a copy: {e:#}");
                }
            });
        }
        Ok(id)
    }

    /// Deletes one of the owner's posts or reshares (ADR 0019): signs a
    /// `Delete`, acts on it here, and puts it in the outbox, telling followers
    /// at once. A reshare's files are no longer hosted for others.
    async fn delete(self: &Arc<Self>, id: &ObjectId) -> Result<()> {
        let me = self.signer.identity();
        let obj = self
            .db
            .outbox_object(id)?
            .with_context(|| format!("{} isn't one of your posts or reshares", id.fmt_short()))?;
        let reshared = match obj.verify()? {
            Payload::Note(_) => {
                // Its resharers aren't named any more (ADR 0025), nor
                // count as vouching for the owner (ADR 0029).
                self.db.forget_resharer_hosts(id, None)?;
                self.db.forget_vouches_of(id)?;
                None
            }
            Payload::Announce(a) => Some(a.object),
            _ => bail!("{} isn't a post or reshare", id.fmt_short()),
        };
        let d = Delete {
            actor: me,
            object: *id,
            published: osp_proto::now_rfc3339(),
        };
        let payload = Payload::Delete(d.clone());
        let delete = self.signer.sign(&payload)?;
        let deleted = self
            .db
            .apply_delete(&delete, &d, true, &me)?
            .context("it's deleted already")?;
        self.store.let_go(&deleted.files).await;
        if let Some(post) = reshared
            && let Some(note) = self.stored_note(&post)?
        {
            let files: Vec<_> = note.blobs().collect();
            // Still here through a follow, they stay what a sync keeps.
            let ahead: Vec<_> = match self.db.comes_through_a_follow(&post, &note.actor)? {
                true => crate::sync::prefetchable(&note, None)
                    .into_iter()
                    .map(|w| w.blob)
                    .collect(),
                false => Vec::new(),
            };
            self.db.stop_hosting(&post, &files, &ahead)?;
        }
        self.db.insert_object(&delete, &payload)?;
        let seq = self.db.append_outbox(&delete.id())?;
        let core = self.clone();
        tokio::spawn(async move { core.notify_followers(seq).await });
        info!(post = %id.fmt_short(), "deleted");
        Ok(())
    }

    /// Signs, stores and appends to our outbox, then tells followers.
    async fn publish(self: &Arc<Self>, payload: Payload) -> Result<ObjectId> {
        let obj = self.signer.sign(&payload)?;
        self.db.insert_object(&obj, &payload)?;
        let seq = self.db.append_outbox(&obj.id())?;
        self.tell_followers(seq);
        Ok(obj.id())
    }

    fn tell_followers(self: &Arc<Self>, seq: u64) {
        let core = self.clone();
        tokio::spawn(async move { core.notify_followers(seq).await });
    }

    fn forget_silent_followers(&self) {
        let silent_since = now_ms() - FOLLOWER_SILENCE.as_millis() as i64;
        match self.db.drop_silent_followers(silent_since) {
            Ok(0) => {}
            Ok(n) => info!(
                followers = n,
                "forgot followers not heard from in a long time"
            ),
            Err(e) => warn!("dropping silent followers: {e:#}"),
        }
    }

    /// Tells followers who haven't heard yet that this identity moved to
    /// this node (ADR 0009). Returns how many are still to be told.
    async fn tell_moved(&self) -> usize {
        // The startup loop and a new post can both get here; one at a time,
        // so each follower is told once.
        let _guard = self.tell_moved_lock.lock().await;
        self.forget_silent_followers();
        let to_tell = self.db.followers_to_tell_moved().unwrap_or_default();
        if to_tell.is_empty() {
            return 0;
        }
        let req = &SocialRequest::Moved {
            profile: self.profile(),
            addr: self.shareable_addr().await,
        };
        let count = to_tell.len();
        let told: Vec<bool> = stream::iter(to_tell)
            .map(|addr| async move {
                let sent =
                    tokio::time::timeout(self.notify_timeout(), self.social_request(&addr, req))
                        .await;
                match sent {
                    Ok(Ok(_)) => self.db.told_moved(&addr.id).is_ok(),
                    Ok(Err(e)) => {
                        debug!(node = %addr.id.fmt_short(), "follower refused the move: {e:#}");
                        false
                    }
                    Err(_) => false,
                }
            })
            .buffered_unordered(NOTIFY_AT_ONCE)
            .collect()
            .await;
        let left = told.iter().filter(|told| !**told).count();
        info!(
            told = count - left,
            left, "told followers this node took over the identity"
        );
        left
    }

    fn notify_timeout(&self) -> Duration {
        match self.messages_over_tor() {
            true => NOTIFY_TIMEOUT_OVER_TOR,
            false => NOTIFY_TIMEOUT,
        }
    }

    pub(crate) async fn notify_followers(&self, seq: u64) {
        // Followers who don't know we moved would refuse the notice.
        self.tell_moved().await;
        let req = &SocialRequest::Notify {
            actor: self.signer.identity(),
            seq,
        };
        // Several at once, so followers that don't answer don't hold up the rest.
        stream::iter(self.db.followers().unwrap_or_default())
            .map(|addr| async move {
                let sent =
                    tokio::time::timeout(self.notify_timeout(), self.social_request(&addr, req))
                        .await;
                if matches!(sent, Ok(Ok(_))) {
                    self.db.follower_seen(&addr.id).ok();
                } else {
                    debug!(node = %addr.id.fmt_short(), "follower not reachable");
                }
            })
            .buffered_unordered(NOTIFY_AT_ONCE)
            .for_each(|_| {})
            .await;
    }

    async fn fetch(&self, id: &ObjectId, out_dir: Option<&Path>) -> Result<Vec<FetchedFile>> {
        let (_, note) = self.resolve_note(id)?;
        let mut files = Vec::new();
        for a in &note.attachment {
            let size = self.ensure_blob(&a.blob, BlobClass::Cache, a.size).await?;
            let path = match out_dir {
                Some(dir) => {
                    std::fs::create_dir_all(dir)
                        .with_context(|| format!("creating {}", dir.display()))?;
                    let path = dir.join(format!("{}.{}", a.blob, extension(&a.media_type)));
                    self.store.export(&a.blob, &path).await?;
                    Some(path)
                }
                None => None,
            };
            files.push(FetchedFile {
                blob: a.blob,
                media_type: a.media_type.clone(),
                size,
                path,
            });
        }
        Ok(files)
    }

    async fn feed(&self, limit: u32) -> Result<Vec<FeedItem>> {
        let mut actors = vec![self.signer.identity()];
        actors.extend(self.db.follows()?.into_iter().map(|f| f.actor));
        let mut items = Vec::new();
        // A post and its reshares are one item, so ask for more rows than
        // items.
        for obj in self.db.feed(&actors, limit.saturating_mul(2))? {
            if let Some(item) = self.feed_item(&obj).await? {
                items.push(item);
            }
        }
        let mut items = one_per_post(items);
        items.truncate(limit as usize);
        Ok(items)
    }

    pub(crate) async fn show(&self, id: &ObjectId) -> Result<FeedItem> {
        let obj = self
            .db
            .get_object(id)?
            .with_context(|| format!("unknown object {id}"))?;
        let item = self
            .feed_item(&obj)
            .await?
            .context("object is not a post or its original isn't available")?;
        self.with_found(item)
    }

    /// Adds where a post came from, if a directory brought it, and the
    /// reshares of it that came with it.
    pub(crate) fn with_found(&self, mut item: FeedItem) -> Result<FeedItem> {
        item.found_through = self
            .db
            .post_found_through(&item.id)?
            .map(|directory| machine::words(&directory));
        if item.reshared_by.is_none() {
            item.found_reshares = self.found_reshares(&item.id)?;
        }
        Ok(item)
    }

    /// Looks through what this node has received. A reshare has no words of
    /// its own: the post it reshares is stored too, and found as itself.
    async fn search(&self, words: &str, limit: u32) -> Result<ClientResponse> {
        let followed: HashSet<_> = self.db.follows()?.iter().map(|f| f.actor).collect();
        let mut people = Vec::new();
        for obj in self.db.search_profiles(words, limit)? {
            if let Ok(Payload::Person(person)) = obj.verify() {
                let newest = self.db.newest_ms(&person.actor)?;
                people.push(self.person_info(person, &followed, newest).await?);
            }
        }
        let mut posts = Vec::new();
        for obj in self.db.search_posts(words, limit)? {
            if let Some(item) = self.feed_item(&obj).await? {
                posts.push(self.with_found(item)?);
            }
        }
        // Each result says where it is on the map (ADR 0035 §3).
        let actors = people
            .iter()
            .map(|p| p.actor)
            .chain(posts.iter().map(|p| p.actor));
        let regions = self.regions_of(actors)?;
        for p in &mut people {
            p.regions = regions[&p.actor].clone();
        }
        for p in &mut posts {
            p.regions = regions[&p.actor].clone();
        }
        Ok(ClientResponse::Found { people, posts })
    }

    /// A group's or sky cell's people and posts, newest first (ADR 0035 §2).
    async fn region_items(&self, region: &str, limit: u32) -> Result<ClientResponse> {
        let members = self.region_people(region)?;
        let followed: HashSet<_> = self.db.follows()?.iter().map(|f| f.actor).collect();
        let me = self.signer.identity();
        let mut people = Vec::new();
        // The owner's own star isn't listed; her posts are.
        for actor in members.iter().filter(|a| **a != me) {
            // Those who vouched for the owner have profiles kept apart.
            let held = match self.db.profile(actor)? {
                Some(obj) => Some(obj),
                None => self.db.voucher_profile(actor)?,
            };
            let Some(obj) = held else {
                continue;
            };
            if let Ok(Payload::Person(person)) = obj.verify() {
                let newest = self.db.newest_ms(actor)?;
                people.push((newest, self.person_info(person, &followed, newest).await?));
            }
        }
        people.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
        let people = people
            .into_iter()
            .take(limit as usize)
            .map(|(_, p)| p)
            .collect();
        let mut posts = Vec::new();
        for obj in self.db.feed(&members, limit)? {
            if let Some(item) = self.feed_item(&obj).await? {
                posts.push(self.with_found(item)?);
            }
        }
        Ok(ClientResponse::Found { people, posts })
    }

    /// One page of Discover's emerging groups, or with `dismissed` of those
    /// answered No (ADR 0046 §3.5), from what the node holds now: anyone blocked since
    /// the last pass is left out, and only posts still held are shown.
    async fn emerging_groups(&self, dismissed: bool, page: usize) -> Result<ClientResponse> {
        let followed: HashSet<_> = self.db.follows()?.iter().map(|f| f.actor).collect();
        if dismissed {
            let all = self.db.dismissed_tag_groups()?;
            let skip = page.saturating_mul(MAX_EMERGING_GROUPS);
            let more = all.len() > skip.saturating_add(MAX_EMERGING_GROUPS);
            let mut out = Vec::new();
            for d in all.into_iter().skip(skip).take(MAX_EMERGING_GROUPS) {
                let people = self.unblocked(&d.members)?;
                out.push(DismissedGroup {
                    record: d.id as u64,
                    tag: d.shown,
                    people: people.len() as u32,
                    members: self
                        .profiles_of(&people, &followed, MAX_GROUP_PEOPLE)
                        .await?,
                    at: osp_proto::rfc3339_from_ms(d.at_ms.max(0) as u64),
                });
            }
            return Ok(ClientResponse::EmergingGroups {
                groups: Vec::new(),
                dismissed: out,
                more,
            });
        }
        let mut shown = self.db.shown_tag_groups()?;
        shown.sort_by(|x, y| {
            y.last_act_ms
                .cmp(&x.last_act_ms)
                .then(y.first_ms.cmp(&x.first_ms))
                .then(x.handle.cmp(&y.handle))
        });
        let mut pages = crate::groups::discover_pages(
            shown,
            |g| g.tag.as_str(),
            MAX_EMERGING_GROUPS,
            GROUPS_PER_TAG,
        );
        let more = pages.len() > page.saturating_add(1);
        let shown = if page < pages.len() {
            pages.swap_remove(page)
        } else {
            Vec::new()
        };
        let mut groups = Vec::new();
        for g in shown {
            let people = self.unblocked(&g.members)?;
            let (founders, others): (Vec<_>, Vec<_>) = people
                .iter()
                .partition(|p| g.founders.contains(&p.to_string()));
            let founders = self
                .profiles_of(&founders, &followed, MAX_GROUP_PEOPLE)
                .await?;
            let members = self
                .profiles_of(&others, &followed, MAX_GROUP_PEOPLE - founders.len())
                .await?;
            let held: Vec<String> = people.iter().map(|p| p.to_string()).collect();
            let mut posts = Vec::new();
            for obj in self.db.tag_group_posts(&g.tag, &held, MAX_GROUP_POSTS)? {
                if let Some(item) = self.feed_item(&obj).await? {
                    posts.push(self.with_found(item)?);
                }
            }
            groups.push(EmergingGroup {
                handle: g.handle as u64,
                tag: g.shown,
                people: people.len() as u32,
                founders,
                members,
                posts,
                days: g.days,
                answer: g.answer,
            });
        }
        Ok(ClientResponse::EmergingGroups {
            groups,
            dismissed: Vec::new(),
            more,
        })
    }

    /// The identities in `members` that the owner hasn't blocked.
    fn unblocked(&self, members: &[String]) -> Result<Vec<PublicKey>> {
        let mut out = Vec::new();
        for m in members {
            let Ok(actor) = m.parse::<PublicKey>() else {
                continue;
            };
            if !self.db.is_blocked(&BlockTarget::Account { actor })? {
                out.push(actor);
            }
        }
        Ok(out)
    }

    /// The profiles this node holds of `actors`, people the owner follows
    /// first, then by name, at most `limit`.
    async fn profiles_of(
        &self,
        actors: &[PublicKey],
        followed: &HashSet<PublicKey>,
        limit: usize,
    ) -> Result<Vec<PersonInfo>> {
        let mut people = Vec::new();
        for actor in actors {
            let Some(obj) = self.db.profile(actor)? else {
                continue;
            };
            if let Ok(Payload::Person(person)) = obj.verify() {
                let newest = self.db.newest_ms(actor)?;
                people.push(self.person_info(person, followed, newest).await?);
            }
        }
        people.sort_by(|a, b| b.followed.cmp(&a.followed).then(a.name.cmp(&b.name)));
        people.truncate(limit);
        Ok(people)
    }

    /// Everyone this node holds a profile of but its owner (`People`).
    async fn people(&self, limit: u32) -> Result<ClientResponse> {
        let followed: HashSet<_> = self.db.follows()?.iter().map(|f| f.actor).collect();
        let mut people = Vec::new();
        for (obj, newest) in self.db.people(&self.signer.identity(), limit)? {
            if let Ok(Payload::Person(person)) = obj.verify() {
                people.push(self.person_info(person, &followed, newest).await?);
            }
        }
        Ok(ClientResponse::People { people })
    }

    /// `blob`, a profile's picture, if this node already holds it. Lists and
    /// feeds show only such pictures: they never make the node fetch one
    /// (ADR 0032 §2).
    async fn held_picture(&self, blob: Option<BlobHash>) -> Result<Option<BlobHash>> {
        Ok(match blob {
            Some(blob) if self.store.has(&blob).await? => Some(blob),
            _ => None,
        })
    }

    async fn person_info(
        &self,
        person: Person,
        followed: &HashSet<PublicKey>,
        newest_ms: Option<u64>,
    ) -> Result<PersonInfo> {
        let newest = newest_ms.map(osp_proto::rfc3339_from_ms);
        let picture = self
            .held_picture(person.icon.as_ref().map(|icon| icon.blob))
            .await?;
        Ok(PersonInfo {
            picture,
            actor: person.actor,
            followed: followed.contains(&person.actor),
            found_through: self
                .db
                .found_through(&person.actor)?
                .map(|directory| machine::words(&directory)),
            name: person.name,
            summary: person.summary,
            newest,
            regions: Vec::new(),
        })
    }

    /// The reshares of a post that came with it through directories.
    fn found_reshares(&self, post: &ObjectId) -> Result<Vec<ResharedBy>> {
        let mut found = Vec::new();
        for obj in self.db.found_reshares_of(post)? {
            if let Ok(Payload::Announce(a)) = obj.verify()
                && a.object == *post
            {
                found.push(ResharedBy {
                    actor: a.actor,
                    name: self.db.profile_name(&a.actor)?,
                    announce: obj.id(),
                    published: a.published,
                    hosting: a.hosting,
                });
            }
        }
        Ok(found)
    }

    /// Turns a stored Note or Announce into a feed item; None if it can't be shown.
    pub(crate) async fn feed_item(&self, obj: &SignedObject) -> Result<Option<FeedItem>> {
        let (id, note, reshared_by) = match obj.verify() {
            Ok(Payload::Note(note)) => (obj.id(), note, None),
            Ok(Payload::Announce(a)) => {
                let Some(note) = self.stored_note(&a.object)? else {
                    return Ok(None);
                };
                let by = ResharedBy {
                    actor: a.actor,
                    name: self.db.profile_name(&a.actor)?,
                    announce: obj.id(),
                    published: a.published,
                    hosting: a.hosting,
                };
                (a.object, note, Some(by))
            }
            _ => return Ok(None),
        };
        let mut attachments = Vec::new();
        for a in note.attachment {
            attachments.push(AttachmentInfo {
                local: self.store.has(&a.blob).await?,
                attachment: a,
                still: false,
            });
        }
        let me = self.signer.identity();
        let deletable = match &reshared_by {
            Some(by) if by.actor == me => Some(by.announce),
            _ => (note.actor == me).then_some(id),
        };
        let resharers = match note.actor == me {
            true => Some(self.db.vouches_for(&id)? as u32),
            false => None,
        };
        let likes = match note.actor == me {
            true => Some(self.db.like_count(&id)?),
            false => None,
        };
        let liked = self.db.sent_like(&id)?.is_some_and(|l| l.liked);
        let places = match note.actor == me {
            true => self.places_of(&id)?,
            false => Vec::new(),
        };
        let icon = self.db.icon_of(&note.actor)?.map(|(blob, _)| blob);
        let actor_picture = self.held_picture(icon).await?;
        Ok(Some(FeedItem {
            actor_picture,
            id,
            actor: note.actor,
            actor_name: self.db.profile_name(&note.actor)?,
            published: note.published,
            content: note.content,
            attachments,
            reshared_by,
            found_through: None,
            deletable,
            found_reshares: Vec::new(),
            resharers,
            likes,
            liked,
            reshared: self.db.own_reshare_of(&me, &id)?,
            opened: self.db.opened_until(&id)?.is_some(),
            regions: Vec::new(),
            places,
        }))
    }

    /// The post an ID refers to: the Note itself, or the Note an Announce reshares.
    pub(crate) fn resolve_note(&self, id: &ObjectId) -> Result<(ObjectId, Note)> {
        let obj = self
            .db
            .get_object(id)?
            .with_context(|| format!("unknown object {id}"))?;
        match obj.verify()? {
            Payload::Note(note) => Ok((*id, note)),
            Payload::Announce(a) => {
                let note = self
                    .stored_note(&a.object)?
                    .context("the reshared post isn't available on this node")?;
                Ok((a.object, note))
            }
            Payload::Person(_) => bail!("{id} is a profile, not a post"),
            Payload::Key(_) => bail!("{id} is a key certificate, not a post"),
            Payload::Delete(_) | Payload::ForwardDelete(_) => {
                bail!("{id} is a delete, not a post")
            }
            Payload::Vouch(_) => bail!("{id} is a vouch, not a post"),
            Payload::Like(_) | Payload::Undo(_) => bail!("{id} is a like, not a post"),
            Payload::Serves(_) => bail!("{id} says whose an endpoint is, and isn't a post"),
            Payload::Community(_) => bail!("{id} is a community record, not a post"),
        }
    }

    /// Who vouched for the owner, and their side as last gathered (ADR
    /// 0029). With `gather`, starts gathering it now unless one is under way.
    fn vouch_list(self: &Arc<Self>, gather: bool) -> Result<ClientResponse> {
        let mut gathering = self.gathering.try_lock().is_err();
        if gather && !gathering {
            gathering = true;
            let core = self.clone();
            tokio::spawn(async move {
                if let Some(tor) = &core.tor {
                    tor.ready().await;
                }
                match core.gather_side().await {
                    Ok(g) => info!(
                        side = g.side,
                        asked = g.asked,
                        "gathered the owner's side, as asked"
                    ),
                    Err(e) => warn!("gathering who vouched for this node's owner failed: {e:#}"),
                }
            });
        }
        let vouchers = self
            .db
            .vouchers(now_ms())?
            .into_iter()
            .map(|v| VoucherInfo {
                actor: v.actor,
                name: v.profile.and_then(|p| match p.verify() {
                    Ok(Payload::Person(person)) => Some(person.name),
                    _ => None,
                }),
                reshares: v.reshares,
                credits: v.credits,
            })
            .collect();
        let side = self
            .db
            .side()?
            .into_iter()
            .map(|v| SideInfo {
                actor: v.voucher,
                step: v.step,
            })
            .collect();
        let gathered_secs_ago = self
            .db
            .side_gathered_ms()?
            .map(|ms| (now_ms().saturating_sub(ms).max(0) / 1000) as u64);
        Ok(ClientResponse::Vouches {
            vouchers,
            side,
            gathered_secs_ago,
            gathering,
        })
    }

    /// The followers' nodes, named where this node knows whose they are, and
    /// the nodes removed as followers.
    fn follower_list(&self) -> Result<ClientResponse> {
        // Whose each node is: people followed back on it, then trust rows
        // (what a node asking to be trusted said, unchecked).
        let mut whose: HashMap<EndpointId, (PublicKey, String)> = HashMap::new();
        let now = now_ms();
        for row in self
            .db
            .trusted()?
            .into_iter()
            .chain(self.db.trust_requests(now)?)
        {
            whose.insert(row.node, (row.actor, row.name));
        }
        for follow in self.db.follows()? {
            let name = self.db.profile_name(&follow.actor)?.unwrap_or_default();
            whose.insert(follow.addr.id, (follow.actor, name));
        }
        let trusted: HashSet<EndpointId> =
            self.db.trusted()?.into_iter().map(|row| row.node).collect();
        let followers = self
            .db
            .follower_rows()?
            .into_iter()
            .map(|row| {
                let (actor, name) = whose.remove(&row.node).unzip();
                FollowerInfo {
                    node: row.node,
                    actor,
                    name,
                    since_ms: row.since_ms,
                    seen_ms: row.seen_ms,
                    shares: row.shares,
                    trusted: trusted.contains(&row.node),
                }
            })
            .collect();
        Ok(ClientResponse::Followers {
            followers,
            removed: self.db.removed_followers()?,
        })
    }
}

/// A ticket naming the first node of `person`'s profile, by its ID alone.
fn first_node_of(person: &Person) -> Result<FollowTicket> {
    let node = *person
        .nodes
        .first()
        .with_context(|| format!("the profile of {} names no node", person.actor.fmt_short()))?;
    Ok(FollowTicket {
        actor: person.actor,
        node: EndpointAddr::new(node),
    })
}

/// Refuses a post that is empty, too long or has too many attachments,
/// before any of its files are received or transcoded.
pub(crate) fn check_post(content: &str, attachments: usize) -> Result<()> {
    ensure!(
        !content.trim().is_empty() || attachments > 0,
        "a post needs text or an attachment"
    );
    ensure!(
        content.len() <= MAX_CONTENT_BYTES,
        "post text is longer than {MAX_CONTENT_BYTES} bytes"
    );
    ensure!(
        attachments <= MAX_ATTACHMENTS,
        "a post can have at most {MAX_ATTACHMENTS} attachments"
    );
    Ok(())
}

fn extension(media_type: &str) -> &str {
    match media_type {
        "video/mp4" => "mp4",
        "image/webp" => "webp",
        _ => "bin",
    }
}

/// Serves the local command-line tool. The socket lives in the node's home
/// directory (mode 0700) and is itself readable only by the owner.
/// After this node takes an identity over, tells its followers at startup
/// and then every hour until each has heard, or been forgotten as silent.
/// New posts tell them too (`notify_followers`).
pub(crate) async fn tell_moved_loop(core: Arc<Core>) {
    // Messages wait for Tor. Trying sooner would fail, and wait out the hour.
    if let Some(tor) = &core.tor {
        tor.ready().await;
    }
    while core.tell_moved().await > 0 {
        tokio::time::sleep(TELL_MOVED_EVERY).await;
    }
}

pub(crate) async fn serve_unix(core: Arc<Core>, path: PathBuf) -> Result<JoinHandle<()>> {
    if path.exists() {
        if UnixStream::connect(&path).await.is_ok() {
            bail!("another node is already running here ({})", path.display());
        }
        std::fs::remove_file(&path)?;
    }
    let listener =
        UnixListener::bind(&path).with_context(|| format!("binding {}", path.display()))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(tokio::spawn(async move {
        loop {
            let stream = match listener.accept().await {
                Ok((stream, _)) => stream,
                Err(e) => {
                    warn!("local socket: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
            let core = core.clone();
            tokio::spawn(async move {
                let (mut reader, mut writer) = stream.into_split();
                let req = match read_frame::<_, ClientRequest>(&mut reader).await {
                    Ok(req) => req,
                    Err(e) if is_unknown_message(&e) => {
                        let resp = ClientResponse::Error {
                            message: UPDATE_YOUR_NODE.to_string(),
                        };
                        let _ = write_frame(&mut writer, &resp).await;
                        return;
                    }
                    Err(_) => return,
                };
                let resp = core.handle_client(req, Origin::Local).await;
                let _ = write_frame(&mut writer, &resp).await;
            });
        }
    }))
}

/// An error and its causes in a line, as `{:#}` writes them, leaving out a
/// cause the line already ends with: iroh's errors often repeat their
/// source's text, so a timeout read `timed out: timed out: timed out`.
fn error_text(e: &anyhow::Error) -> String {
    let mut text = String::new();
    for cause in e.chain() {
        let cause = cause.to_string();
        if text.ends_with(&cause) {
            continue;
        }
        if !text.is_empty() {
            text.push_str(": ");
        }
        text.push_str(&cause);
    }
    text
}

/// Home shows each post once. Kim's post, reshared by Jimmy whom the owner
/// follows too, comes in twice: kept where the newest of them is, saying
/// who reshared it, and what the owner may delete from either.
fn one_per_post(items: Vec<FeedItem>) -> Vec<FeedItem> {
    let mut kept: Vec<FeedItem> = Vec::with_capacity(items.len());
    let mut at: HashMap<ObjectId, usize> = HashMap::new();
    for item in items {
        match at.get(&item.id) {
            Some(&i) => {
                let first = &mut kept[i];
                if first.reshared_by.is_none() {
                    first.reshared_by = item.reshared_by;
                }
                if first.deletable.is_none() {
                    first.deletable = item.deletable;
                }
            }
            None => {
                at.insert(item.id, kept.len());
                kept.push(item);
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::error_text;

    #[test]
    fn an_error_says_each_cause_once() {
        let e = anyhow!("timed out")
            .context("timed out")
            .context("timed out");
        assert_eq!(error_text(&e), "timed out");
        // A cause that ends what came before adds nothing.
        let e = anyhow!("no route").context("connecting: no route");
        assert_eq!(error_text(&e), "connecting: no route");
        let e = anyhow!("no route")
            .context("connecting")
            .context("following Bob");
        assert_eq!(error_text(&e), "following Bob: connecting: no route");
    }
}
