//! Every request a person's app sends its node, and every answer: the
//! app and its node can run different versions, so this format is kept too.

use super::*;
use crate::{
    connected::{self, Connection, Hop, How, Named, SideFrom},
    rpc::{
        ActivityEntry, ActivityPerson, ActivityWhat, AttachmentInfo, BackupInfo, BlockInfo,
        BlockTarget, CarrierStatus, CatchUp, CheckEnd, ClientRequest, ClientResponse,
        CommunityAnswered, CommunityBudgetInfo, CommunityCheck, CommunityLeaving,
        CommunityMembership, CommunitySubscription, ContactAnswer, ContactStatus, DeviceInfo,
        Direction, DirectoryStatus, DismissedGroup, EmergingGroup, EndpointsStatus, FeedItem,
        FetchedFile, FollowInfo, FollowerInfo, GroupAnswer, HideException, HideListInfo,
        IconChange, LeavingState, LikeInfo, MemberRole, MembershipStatus, NatKind, PeerCounts,
        PeerInfo, PeerRecord, PersonInfo, PlacementInfo, PlacementWaiting, PostState, ProfileInfo,
        ProfileItemKind, Reached, ReplierChoice, ReplyAnswer, ReplyInfo, ReplyStatus, ResharedBy,
        SentReplyInfo, SentStatus, SharedStatus, ShortOfNodes, SideInfo, StatusInfo, StoppedBy,
        StorageInfo, SubscriptionCondition, SubscriptionState, TorStatus, TrustInfo, Upload,
        UploadId, UploadStatus, VoucherInfo, WriterOffer, WriterSuggestion,
    },
    share::{CardPoint, ShareCard},
    social::ReplyPolicy,
    ticket::PairingRelays,
    universe::{
        ActivityBand, Event, EventWhat, GroupPoint, Layer, Level, Line, LineKind, MachinePoint,
        MachineState, NetworkTotals, PersonPoint, SkyCell, Snapshot,
    },
};

/// One sample of each value of an enum written as a word, labelled with it.
fn values<T: Serialize + DeserializeOwned>(
    kind: &str,
    values: impl IntoIterator<Item = T>,
) -> Vec<Sample> {
    values
        .into_iter()
        .map(|v| {
            let word = serde_json::to_string(&v).unwrap();
            sent(&format!("{kind} {}", word.trim_matches('"')), &v)
        })
        .collect()
}

fn upload_id() -> UploadId {
    UploadId::from_bytes([60; 32])
}

fn person_info() -> PersonInfo {
    PersonInfo {
        actor: key(ALICE).public(),
        name: "Alice".into(),
        summary: Some("Gardener".into()),
        followed: true,
        found_through: Some("Directory 1".into()),
        newest: Some(at(3)),
        regions: vec!["eu".into()],
        picture: Some(blob(1)),
    }
}

fn person_info_bare() -> PersonInfo {
    PersonInfo {
        actor: key(KIM).public(),
        name: "Kim".into(),
        summary: None,
        followed: false,
        found_through: None,
        newest: None,
        regions: Vec::new(),
        picture: None,
    }
}

fn resharer() -> ResharedBy {
    ResharedBy {
        actor: key(KIM).public(),
        name: Some("Kim".into()),
        announce: id(4),
        published: at(4),
        hosting: true,
    }
}

/// A post as the app shows it, with every field filled.
fn feed_item() -> FeedItem {
    FeedItem {
        id: id(9),
        actor: key(ALICE).public(),
        actor_name: Some("Alice".into()),
        published: at(2),
        content: "Tomatoes are in".into(),
        attachments: vec![AttachmentInfo {
            attachment: Attachment {
                kind: MediaKind::Image,
                media_type: "image/webp".into(),
                blob: blob(2),
                size: 40_000,
                width: 800,
                height: 600,
                duration_ms: None,
                name: Some("A tomato".into()),
                thumbnail: None,
                profile: "v1-image".into(),
            },
            local: true,
            still: false,
        }],
        reshared_by: Some(resharer()),
        found_through: Some("Kim".into()),
        deletable: Some(id(4)),
        found_reshares: vec![resharer()],
        resharers: Some(2),
        likes: Some(5),
        liked: true,
        reshared: Some(id(4)),
        opened: true,
        regions: vec!["eu".into()],
        actor_picture: Some(blob(1)),
        places: Vec::new(),
    }
}

/// A post as the app shows it, with only what it must have.
fn feed_item_bare() -> FeedItem {
    FeedItem {
        id: id(10),
        actor: key(KIM).public(),
        actor_name: None,
        published: at(3),
        content: "Hello".into(),
        attachments: Vec::new(),
        reshared_by: None,
        found_through: None,
        deletable: None,
        found_reshares: Vec::new(),
        resharers: None,
        likes: None,
        liked: false,
        reshared: None,
        opened: false,
        regions: Vec::new(),
        actor_picture: None,
        places: Vec::new(),
    }
}

fn reply_info(state: ReplyStatus) -> ReplyInfo {
    ReplyInfo {
        id: kim_reply().id(),
        post: id(9),
        actor: key(KIM).public(),
        name: "Kim".into(),
        content: "Mine too".into(),
        published: at(3),
        state,
        why: (state == ReplyStatus::Request).then(|| "not in your circle".into()),
        seq: 3,
    }
}

fn sent_reply(status: SentStatus) -> SentReplyInfo {
    SentReplyInfo {
        id: kim_reply().id(),
        post: id(9),
        creator: key(ALICE).public(),
        content: "Mine too".into(),
        published: at(3),
        status,
        error: (status == SentStatus::GaveUp).then(|| "unreachable".into()),
        next_try_secs: (status == SentStatus::Sending).then_some(60),
    }
}

fn status_full() -> StatusInfo {
    StatusInfo {
        name: "Kim".into(),
        identity: key(KIM).public(),
        node: endpoint(12),
        relay: Some("https://relay.example.org./".into()),
        local_addrs: vec!["192.0.2.7:4433".into()],
        follows: 3,
        followers: 4,
        storage: vec![StorageInfo {
            class: "own".into(),
            blobs: 2,
            bytes: 1_000_000,
        }],
        peers: vec![PeerInfo {
            node: endpoint(14),
            path: "direct".into(),
            rtt_ms: Some(20),
            direction: Direction::Both,
            device: true,
        }],
        nat: Some(NatKind::Consistent),
        version: "0.9.0".into(),
        uptime_secs: 3600,
        devices: 1,
        disk_free_bytes: Some(10_000_000_000),
        transfer_places: 2,
        upload_measured_mbps: Some(12.5),
        problems: vec!["the clock is off".into()],
        trust_requests: 1,
        reply_requests: 2,
        activity_unread: 3,
        community_activity_unread: 1,
        tor: Some(TorStatus {
            state: "ready".into(),
            ready: true,
            restarts: 1,
            published: true,
            onion_error: Some("timed out".into()),
            streams: 2,
            dialling: 1,
            dialled: true,
        }),
        endpoints: Some(Box::new(EndpointsStatus {
            media: Some(endpoint(11)),
            direct: endpoint(13),
            rule: "separate".into(),
        })),
        machine: true,
        directory: Some(DirectoryStatus {
            people: 40,
            machines: 9,
        }),
        found_people: 40,
        directories_answered_secs_ago: Some(120),
        shared: SharedStatus {
            posts: 6,
            served_bytes: 5_000_000,
        },
        served_lately_bytes: 2_000_000,
        space_bytes: 1_000_000_000,
        carrier: Some(Box::new(CarrierStatus {
            carrying: true,
            off: Some("metered".into()),
            paused: false,
            metered: true,
            seed: true,
            jobs: 2,
            upload_share: 50,
            upload_mbps: 10.5,
            upload_from: "measured".into(),
            bytes_per_sec: Some(1_000_000),
            circuits: 3,
            bytes: 9_000_000,
            busy: 1,
            held: 2,
            held_ms: 300,
            share_full: 1,
            link_full: 2,
            dropped: 3,
            send_queue_full: 4,
            viewer_inbox_full: 5,
            host_inbox_full: 6,
            viewer_send_queue_full: 7,
            host_send_queue_full: 8,
            hops: Some(true),
            month_bytes: 1_000_000_000,
            month_budget: Some(2_000_000_000),
            over_budget: false,
            data_cap_gb: 500,
            monthly_gb: Some(100),
            seeds: 2,
            standing: 5,
            probation: 1,
        })),
        max_video_secs: Some(60),
        community_fixtures: false,
    }
}

fn status_bare() -> StatusInfo {
    StatusInfo {
        name: "Kim".into(),
        identity: key(KIM).public(),
        node: endpoint(12),
        relay: None,
        local_addrs: Vec::new(),
        follows: 0,
        followers: 0,
        storage: Vec::new(),
        peers: Vec::new(),
        nat: None,
        version: String::new(),
        uptime_secs: 0,
        devices: 0,
        disk_free_bytes: None,
        transfer_places: 0,
        upload_measured_mbps: None,
        problems: Vec::new(),
        trust_requests: 0,
        reply_requests: 0,
        activity_unread: 0,
        community_activity_unread: 0,
        tor: None,
        endpoints: None,
        machine: false,
        directory: None,
        found_people: 0,
        directories_answered_secs_ago: None,
        shared: SharedStatus::default(),
        served_lately_bytes: 0,
        space_bytes: 0,
        carrier: None,
        max_video_secs: None,
        community_fixtures: false,
    }
}

fn subscription(state: SubscriptionState, catch_up: Option<CatchUp>) -> CommunitySubscription {
    CommunitySubscription {
        community: CommunityId::from_bytes([30; 32]),
        state,
        since_ms: SINCE_MS as i64,
        catch_up,
        held_bytes: 1_000,
        records_bytes: 2_000,
        share_bytes: 3_000,
        limit_mb: Some(100),
        files: 4,
        problems: vec!["no peers".into()],
        conditions: vec![SubscriptionCondition::RecordsNeedRoom],
        name: Some("Gardeners".into()),
        recognized_member: true,
        check: None,
        contacts: Vec::new(),
        short_of_nodes: None,
        discussion: None,
        membership: None,
    }
}

/// An active subscription whose owner's membership is `status`: with an open
/// offer to be a Writer for a member who's a Reader.
fn membership(status: MembershipStatus, role: Option<MemberRole>) -> CommunitySubscription {
    let offered = (status, role) == (MembershipStatus::Member, Some(MemberRole::Reader));
    CommunitySubscription {
        membership: Some(CommunityMembership {
            status,
            role,
            vouching: true,
            offers: offered.then(offer).into_iter().collect(),
        }),
        ..subscription(SubscriptionState::Active, None)
    }
}

/// Alice's offer to be a Writer.
fn offer() -> WriterOffer {
    WriterOffer {
        recognition: id(48),
        moderator: key(ALICE).public(),
        moderator_name: Some("Alice".into()),
        published_ms: SINCE_MS as i64,
        open_until_ms: SINCE_MS as i64 + 86_400_000,
    }
}

/// A check with a contact of each answer, as its owner reads it.
fn check(ended: Option<CheckEnd>) -> CommunityCheck {
    let answers = [
        ContactAnswer::NotAsked,
        ContactAnswer::NoAnswer,
        ContactAnswer::Busy,
        ContactAnswer::NotServing,
        ContactAnswer::BadRecord,
        ContactAnswer::Served,
    ];
    CommunityCheck {
        community: CommunityId::from_bytes([30; 32]),
        began_ms: SINCE_MS as i64,
        ends_ms: Some(SINCE_MS as i64 + 600_000),
        left_ms: ended.is_none().then_some(420_000),
        contacts: answers
            .into_iter()
            .zip(14u8..)
            .map(|(answer, n)| ContactStatus {
                endpoint: endpoint(n),
                answer,
                asks: n - 14,
            })
            .collect(),
        asked: 5,
        ended,
    }
}

fn requests() -> Vec<Sample> {
    use ClientRequest as Q;
    let c = CommunityId::from_bytes([30; 32]);
    let alice = key(ALICE).public();
    let kim = key(KIM).public();
    let upload = || Upload {
        name: "clip.mp4".into(),
        size: 1_000_000,
    };
    let mut out = vec![
        sent("App Status", &Q::Status),
        sent("App PhoneRelays", &Q::PhoneRelays),
        sent(
            "App CommunitySubscribe",
            &Q::CommunitySubscribe {
                community: c,
                contact: Some(endpoint(14)),
                contacts: vec![],
            },
        ),
        sent(
            "App CommunitySubscribe bare",
            &Q::CommunitySubscribe {
                community: c,
                contact: None,
                contacts: vec![],
            },
        ),
        sent(
            "App CommunitySubscribe several",
            &Q::CommunitySubscribe {
                community: c,
                contact: Some(endpoint(14)),
                contacts: vec![endpoint(15), endpoint(16)],
            },
        ),
        sent("App CommunityCheck", &Q::CommunityCheck { community: c }),
        sent(
            "App CommunityCancelCheck",
            &Q::CommunityCancelCheck { community: c },
        ),
        sent("App CommunityPause", &Q::CommunityPause { community: c }),
        sent("App CommunityResume", &Q::CommunityResume { community: c }),
        sent(
            "App CommunityUnsubscribe",
            &Q::CommunityUnsubscribe { community: c },
        ),
        sent("App CommunitySubscriptions", &Q::CommunitySubscriptions),
        sent("App CommunityBudget", &Q::CommunityBudget),
        sent(
            "App SetCommunityBudget",
            &Q::SetCommunityBudget { mb: 2_048 },
        ),
        sent(
            "App CommunityLimit",
            &Q::CommunityLimit {
                community: c,
                mb: Some(100),
            },
        ),
        sent(
            "App CommunityLimit bare",
            &Q::CommunityLimit {
                community: c,
                mb: None,
            },
        ),
        sent(
            "App CommunityContact",
            &Q::CommunityContact {
                community: c,
                endpoint: endpoint(14),
            },
        ),
        sent(
            "App CommunityContactRemove",
            &Q::CommunityContactRemove {
                community: c,
                endpoint: endpoint(14),
            },
        ),
        sent(
            "App CommunityVouching",
            &Q::CommunityVouching {
                community: c,
                on: false,
            },
        ),
        sent(
            "App CommunityNominate",
            &Q::CommunityNominate {
                community: c,
                subject: kim,
            },
        ),
        sent(
            "App CommunityRecognizeWriter",
            &Q::CommunityRecognizeWriter {
                community: c,
                subject: kim,
            },
        ),
        sent(
            "App CommunityAcceptWriter",
            &Q::CommunityAcceptWriter {
                community: c,
                recognition: id(48),
            },
        ),
        sent(
            "App CommunityResignWriter",
            &Q::CommunityResignWriter { community: c },
        ),
        sent(
            "App CommunityWriterSuggestions",
            &Q::CommunityWriterSuggestions { community: c },
        ),
        sent(
            "App CommunitySponsors",
            &Q::CommunitySponsors { community: c },
        ),
        sent(
            "App CommunityAskSponsor",
            &Q::CommunityAskSponsor {
                community: c,
                post: id(49),
                sponsor: key(2).public(),
                note: "Could you have a look?".into(),
            },
        ),
        sent(
            "App CommunityAskSponsorBack",
            &Q::CommunityAskSponsorBack {
                community: c,
                post: id(49),
            },
        ),
        sent("App SponsorRequests", &Q::SponsorRequests),
        sent(
            "App SponsorAnswer",
            &Q::SponsorAnswer {
                community: c,
                post: id(49),
                yes: true,
            },
        ),
        sent(
            "App CommunitySponsorships",
            &Q::CommunitySponsorships { community: c },
        ),
        sent(
            "App CommunitySponsor",
            &Q::CommunitySponsor {
                community: c,
                post: id(49),
                author: kim,
            },
        ),
        sent(
            "App CommunityPlace",
            &Q::CommunityPlace {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityPlaceCancel",
            &Q::CommunityPlaceCancel {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityPlacements",
            &Q::CommunityPlacements {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityWithdraw",
            &Q::CommunityWithdraw {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityVisit",
            &Q::CommunityVisit {
                community: c,
                from: endpoint(14),
            },
        ),
        sent(
            "App CommunityVisitThread",
            &Q::CommunityVisitThread {
                community: c,
                post: id(49),
                from: endpoint(14),
            },
        ),
        sent(
            "App CommunityVisitForget",
            &Q::CommunityVisitForget { community: c },
        ),
        sent("App CommunityVisits", &Q::CommunityVisits),
        sent(
            "App CommunityLinked",
            &Q::CommunityLinked {
                community: c,
                post: id(49),
                reply: Some(id(53)),
                from: vec![key(12).public()],
            },
        ),
        sent(
            "App CommunityReply, reasons by name",
            &Q::CommunityReply {
                community: c,
                post: id(49),
                parent: Some(id(50)),
                text: "Mine too".into(),
                named: true,
                salt: Some("00112233445566778899aabbccddeeff".into()),
            },
        ),
        sent(
            "App CommunityShowProfile",
            &Q::CommunityShowProfile {
                community: c,
                show: true,
            },
        ),
        sent(
            "App CommunityTellReplies",
            &Q::CommunityTellReplies {
                community: c,
                on: false,
            },
        ),
        sent(
            "App CommunityProfile",
            &Q::CommunityProfile {
                community: c,
                actor: kim,
            },
        ),
        sent(
            "App CommunityFollow",
            &Q::CommunityFollow {
                community: c,
                actor: kim,
            },
        ),
        sent(
            "App CommunityPosts, the first page of every community",
            &Q::CommunityPosts {
                community: None,
                order: crate::rpc::PostOrder::Talk,
                after: None,
                limit: 30,
            },
        ),
        sent(
            "App CommunityPosts, on from a post of one",
            &Q::CommunityPosts {
                community: Some(c),
                order: crate::rpc::PostOrder::Newest,
                after: Some(crate::rpc::PostPlace {
                    ms: 1_767_225_600_000,
                    community: c,
                    post: id(49),
                }),
                limit: 30,
            },
        ),
        sent(
            "App CommunityThreadPage",
            &Q::CommunityThreadPage {
                community: c,
                post: id(49),
                under: None,
                order: crate::rpc::ReplyOrder::Oldest,
                after: None,
            },
        ),
        sent(
            "App CommunityThreadPage, more under a reply",
            &Q::CommunityThreadPage {
                community: c,
                post: id(49),
                under: Some(id(50)),
                order: crate::rpc::ReplyOrder::Newest,
                after: Some(crate::rpc::ReplyPlace {
                    ms: 1_767_229_200_000,
                    reply: id(51),
                }),
            },
        ),
        sent(
            "App CommunityThreadLooked",
            &Q::CommunityThreadLooked {
                community: c,
                post: id(49),
                upto: 812,
            },
        ),
        sent("App CommunityAbout", &Q::CommunityAbout { community: c }),
        sent(
            "App CommunityThreadOpen",
            &Q::CommunityThreadOpen {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityThreadClose",
            &Q::CommunityThreadClose {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityThreadReopen",
            &Q::CommunityThreadReopen {
                community: c,
                post: id(49),
            },
        ),
        sent(
            "App CommunityWithdrawSponsorship",
            &Q::CommunityWithdrawSponsorship {
                community: c,
                sponsorship: id(51),
            },
        ),
        sent("App Invite", &Q::Invite),
        sent("App InviteFor", &Q::InviteFor { actor: kim }),
        sent(
            "App Follow",
            &Q::Follow {
                ticket: "osp1follow".into(),
            },
        ),
        sent("App FollowPerson", &Q::FollowPerson { actor: alice }),
        sent("App Unfollow", &Q::Unfollow { actor: alice }),
        sent("App Following", &Q::Following),
        sent(
            "App Post",
            &Q::Post {
                content: "Tomatoes are in".into(),
                attachments: vec!["clip.mp4".into()],
                uploads: vec![upload()],
                upload: Some(upload_id()),
            },
        ),
        sent(
            "App PostIn",
            &Q::PostIn {
                communities: vec![c],
                content: "Tomatoes are in".into(),
                attachments: Vec::new(),
                uploads: vec![upload()],
                upload: Some(upload_id()),
            },
        ),
        sent(
            "App CommunityDestinations",
            &Q::CommunityDestinations { post: None },
        ),
        sent(
            "App CommunityDestinations of a post",
            &Q::CommunityDestinations { post: Some(id(49)) },
        ),
        sent(
            "App Post bare",
            &Q::Post {
                content: "Hello".into(),
                attachments: Vec::new(),
                uploads: Vec::new(),
                upload: None,
            },
        ),
        sent("App Feed", &Q::Feed { limit: 50 }),
        sent("App Show", &Q::Show { id: id(9) }),
        sent(
            "App OpenPost",
            &Q::OpenPost {
                id: id(9),
                ticket: "osp1follow".into(),
            },
        ),
        sent("App ForgetOpened", &Q::ForgetOpened { id: id(9) }),
        sent(
            "App Search",
            &Q::Search {
                words: "tomato".into(),
                limit: 20,
            },
        ),
        sent("App People", &Q::People { limit: 20 }),
        sent(
            "App Reshare",
            &Q::Reshare {
                id: id(9),
                host: true,
            },
        ),
        sent("App Delete", &Q::Delete { id: id(9) }),
        sent(
            "App Fetch",
            &Q::Fetch {
                id: id(9),
                out_dir: Some("media".into()),
            },
        ),
        sent(
            "App Fetch bare",
            &Q::Fetch {
                id: id(9),
                out_dir: None,
            },
        ),
        sent("App Sync", &Q::Sync),
        sent("App NewPairing", &Q::NewPairing),
        sent(
            "App NewReviewPairing",
            &Q::NewReviewPairing {
                days: 14,
                devices: 2,
            },
        ),
        sent("App EndReview", &Q::EndReview),
        sent("App Devices", &Q::Devices),
        sent(
            "App Unpair",
            &Q::Unpair {
                device: endpoint(16),
            },
        ),
        sent("App Blocks", &Q::Blocks),
        sent("App HideList", &Q::HideList),
        sent(
            "App SetCarrying",
            &Q::SetCarrying {
                paused: Some(false),
                metered: Some(true),
                jobs: Some(2),
                upload_share: Some(50),
                upload_mbps: Some(10),
                monthly_gb: Some(100),
                data_cap_gb: Some(500),
            },
        ),
        sent(
            "App SetCarrying bare",
            &Q::SetCarrying {
                paused: None,
                metered: None,
                jobs: None,
                upload_share: None,
                upload_mbps: None,
                monthly_gb: None,
                data_cap_gb: None,
            },
        ),
        sent("App SetHops", &Q::SetHops { yes: true }),
        sent("App SetHideList", &Q::SetHideList { on: true }),
        sent(
            "App ApplyHideList",
            &Q::ApplyHideList {
                list: "a signed list".into(),
            },
        ),
        sent(
            "App HideException",
            &Q::HideException {
                actor: alice,
                except: true,
            },
        ),
        sent(
            "App Pair",
            &Q::Pair {
                secret: "a pairing secret".into(),
                name: "Kim's phone".into(),
            },
        ),
        sent(
            "App ReadBlob",
            &Q::ReadBlob {
                blob: blob(2),
                offset: 1024,
                len: Some(4096),
                community: None,
            },
        ),
        sent(
            "App ReadBlob in a community",
            &Q::ReadBlob {
                blob: blob(2),
                offset: 0,
                len: None,
                community: Some(c),
            },
        ),
        sent(
            "App ReadBlob bare",
            &Q::ReadBlob {
                blob: blob(2),
                offset: 0,
                len: None,
                community: None,
            },
        ),
        sent(
            "App ResumeUpload",
            &Q::ResumeUpload {
                upload: upload_id(),
                content: "Tomatoes are in".into(),
                uploads: vec![upload()],
                again: false,
            },
        ),
        sent(
            "App ResumePostIn, tried again after it failed",
            &Q::ResumePostIn {
                communities: vec![c],
                upload: upload_id(),
                content: "Tomatoes are in".into(),
                uploads: vec![upload()],
                again: true,
            },
        ),
        sent(
            "App CancelUpload",
            &Q::CancelUpload {
                upload: upload_id(),
            },
        ),
        sent(
            "App UploadStatus",
            &Q::UploadStatus {
                upload: upload_id(),
            },
        ),
        sent(
            "App ExportBackup",
            &Q::ExportBackup {
                path: "backup.osp".into(),
                media: true,
            },
        ),
        sent("App Peers", &Q::Peers),
        sent("App Vouches", &Q::Vouches { gather: true }),
        sent("App TrustRequests", &Q::TrustRequests),
        sent(
            "App AnswerTrust",
            &Q::AnswerTrust {
                node: endpoint(14),
                allow: true,
            },
        ),
        sent("App TrustFollowed", &Q::TrustFollowed { actor: alice }),
        sent("App Untrust", &Q::Untrust { actor: alice }),
        sent(
            "App AskTrust",
            &Q::AskTrust {
                actor: alice,
                note: "We met at the market".into(),
            },
        ),
        sent(
            "App Reply",
            &Q::Reply {
                post: id(9),
                content: "Mine too".into(),
            },
        ),
        sent(
            "App Thread",
            &Q::Thread {
                post: id(9),
                after: 3,
            },
        ),
        sent(
            "App Like",
            &Q::Like {
                post: id(9),
                liked: true,
            },
        ),
        sent("App Likes", &Q::Likes { post: id(9) }),
        sent(
            "App Activity",
            &Q::Activity {
                before: Some(40),
                limit: Some(20),
                communities: true,
            },
        ),
        sent(
            "App Activity bare",
            &Q::Activity {
                before: None,
                limit: None,
                communities: false,
            },
        ),
        sent(
            "App ActivityRead",
            &Q::ActivityRead {
                keys: vec!["reply:1".into()],
                through: Some(40),
                communities: true,
            },
        ),
        sent("App SentReplies", &Q::SentReplies),
        sent("App ReplyRequests", &Q::ReplyRequests),
        sent(
            "App HideReply",
            &Q::HideReply {
                reply: kim_reply().id(),
                hidden: true,
            },
        ),
        sent("App TorPing", &Q::TorPing { node: endpoint(14) }),
        sent("App DirectContacts", &Q::DirectContacts),
        sent("App AllowDirect", &Q::AllowDirect { node: endpoint(14) }),
        sent("App RemoveDirect", &Q::RemoveDirect { node: endpoint(14) }),
        sent("App Followers", &Q::Followers),
        sent(
            "App RemoveFollower",
            &Q::RemoveFollower { node: endpoint(14) },
        ),
        sent(
            "App AllowFollower",
            &Q::AllowFollower { node: endpoint(14) },
        ),
        sent("App MachineName", &Q::MachineName),
        sent(
            "App MachineHello",
            &Q::MachineHello {
                machine: endpoint(14),
            },
        ),
        sent("App ReadDirectories", &Q::ReadDirectories),
        sent("App DropListed", &Q::DropListed { actor: alice }),
        sent("App Profile", &Q::Profile { actor: alice }),
        sent(
            "App RegionItems",
            &Q::RegionItems {
                region: "eu".into(),
                limit: 20,
            },
        ),
        sent(
            "App Universe",
            &Q::Universe {
                level: Level::Galaxy,
                region: Some("eu".into()),
                layers: vec![
                    Layer::People,
                    Layer::Machines,
                    Layer::Network,
                    Layer::Posts,
                    Layer::Video,
                    Layer::Shared,
                ],
                since: Some("v7".into()),
            },
        ),
        sent(
            "App Universe bare",
            &Q::Universe {
                level: Level::Local,
                region: None,
                layers: Vec::new(),
                since: None,
            },
        ),
        sent("App UniverseEvents", &Q::UniverseEvents { since: Some(12) }),
        sent("App HowConnected", &Q::HowConnected { actor: alice }),
        sent("App ShareCard", &Q::ShareCard { named: vec![alice] }),
        sent(
            "App EmergingGroups",
            &Q::EmergingGroups {
                dismissed: true,
                page: 1,
            },
        ),
        sent(
            "App AnswerGroup bare",
            &Q::AnswerGroup {
                handle: 5,
                answer: None,
            },
        ),
        sent("App TakeBackGroup", &Q::TakeBackGroup { record: 6 }),
    ];
    for (target, name) in [
        (BlockTarget::Account { actor: alice }, "account"),
        (BlockTarget::Post { id: id(9) }, "post"),
        (BlockTarget::File { hash: blob(2) }, "file"),
    ] {
        out.push(sent(&format!("App Block {name}"), &Q::Block { target }));
        out.push(sent(&format!("App Unblock {name}"), &Q::Unblock { target }));
    }
    for answer in [
        ReplyAnswer::Publish,
        ReplyAnswer::PublishAndAllow,
        ReplyAnswer::Decline,
        ReplyAnswer::Block,
    ] {
        out.push(sent(
            &format!("App AnswerReply {answer:?}"),
            &Q::AnswerReply {
                reply: kim_reply().id(),
                answer,
            },
        ));
    }
    for policy in [ReplyPolicy::Off, ReplyPolicy::Circle, ReplyPolicy::Network] {
        out.push(sent(
            &format!("App SetReplyPolicy {}", policy.as_str()),
            &Q::SetReplyPolicy {
                post: id(9),
                policy,
            },
        ));
    }
    for choice in [None, Some(ReplierChoice::Allow), Some(ReplierChoice::Block)] {
        out.push(sent(
            &format!("App SetReplier {choice:?}"),
            &Q::SetReplier { actor: kim, choice },
        ));
    }
    for (icon, name) in [
        (IconChange::Keep, "keep"),
        (IconChange::Remove, "remove"),
        (IconChange::Upload { file: upload() }, "upload"),
        (
            IconChange::File {
                path: "me.webp".into(),
            },
            "file",
        ),
    ] {
        out.push(sent(
            &format!("App SetProfile icon {name}"),
            &Q::SetProfile {
                name: "Kim".into(),
                summary: Some("Baker".into()),
                links: vec![ProfileLink {
                    name: "Site".into(),
                    value: "https://example.org".into(),
                }],
                icon,
            },
        ));
    }
    for kind in [
        ProfileItemKind::Posts,
        ProfileItemKind::Media,
        ProfileItemKind::Reshares,
    ] {
        out.push(sent(
            &format!("App ProfileItems {kind:?}"),
            &Q::ProfileItems {
                actor: alice,
                kind,
                before: Some(id(9)),
                limit: 20,
            },
        ));
    }
    for answer in [GroupAnswer::Interested, GroupAnswer::Later, GroupAnswer::No] {
        out.push(sent(
            &format!("App AnswerGroup {answer:?}"),
            &Q::AnswerGroup {
                handle: 5,
                answer: Some(answer),
            },
        ));
    }
    out.extend(values(
        "Universe level",
        [
            Level::Universe,
            Level::Galaxy,
            Level::Cluster,
            Level::Local,
            Level::Close,
        ],
    ));
    out
}

fn bob() -> crate::rpc::NamedPerson {
    crate::rpc::NamedPerson {
        identity: key(2).public(),
        name: Some("Bob".into()),
    }
}

fn answers() -> Vec<Sample> {
    use ClientResponse as A;
    let c = CommunityId::from_bytes([30; 32]);
    let alice = key(ALICE).public();
    let kim = key(KIM).public();
    let person = |n: u8| ActivityPerson {
        actor: key(n).public(),
        name: if n == ALICE { "Alice" } else { "Kim" }.into(),
    };
    let mut out = vec![
        sent("App answer Status", &A::Status(status_full())),
        sent("App answer Status bare", &A::Status(status_bare())),
        sent(
            "App answer PhoneRelays",
            &A::PhoneRelays {
                relays: Some(PairingRelays {
                    urls: vec!["https://relay.example.org./".into()],
                    token: "a relay token".into(),
                    fallback: true,
                }),
            },
        ),
        sent(
            "App answer PhoneRelays bare",
            &A::PhoneRelays { relays: None },
        ),
        sent(
            "App answer Ticket",
            &A::Ticket {
                ticket: "osp1follow".into(),
            },
        ),
        sent("App answer Community", &A::Community { id: c }),
        sent(
            "App answer Subscription",
            &A::Subscription(subscription(
                SubscriptionState::Active,
                Some(CatchUp::Synchronizing),
            )),
        ),
        sent(
            "App answer Subscription checking",
            &A::Subscription(CommunitySubscription {
                check: Some(check(None)),
                ..subscription(SubscriptionState::Checking, None)
            }),
        ),
        sent(
            "App answer Subscription short of nodes",
            &A::Subscription(CommunitySubscription {
                contacts: vec![endpoint(14), endpoint(15)],
                short_of_nodes: Some(ShortOfNodes {
                    nodes: 1,
                    for_ms: 2 * 60 * 60 * 1000,
                    tried: 3,
                }),
                ..subscription(SubscriptionState::Active, None)
            }),
        ),
        sent(
            "App answer Subscription, what it keeps of the discussion",
            &A::Subscription(CommunitySubscription {
                discussion: Some(crate::rpc::DiscussionKept {
                    since_ms: Some(1_764_633_600_000),
                    no_longer_fits: false,
                }),
                ..subscription(SubscriptionState::Active, None)
            }),
        ),
        sent(
            "App answer Subscription, the whole discussion no longer fits",
            &A::Subscription(CommunitySubscription {
                discussion: Some(crate::rpc::DiscussionKept {
                    since_ms: Some(1_764_633_600_000),
                    no_longer_fits: true,
                }),
                ..subscription(SubscriptionState::Active, None)
            }),
        ),
        sent(
            "App answer CommunityThread, earlier replies may not be here",
            &A::CommunityThread {
                replies: Vec::new(),
                reading: crate::rpc::ThreadReading {
                    since_ms: Some(1_764_633_600_000),
                    missing: 12,
                    earlier: true,
                    found: 0,
                    members_uncertain: false,
                    newcomers_uncertain: true,
                    opened_ms: None,
                    more: false,
                },
            },
        ),
        sent(
            "App answer NotReplied",
            &A::NotReplied {
                why: crate::rpc::NoReply::DayFull,
                again_ms: Some(1_767_312_000_000),
            },
        ),
        sent(
            "App answer CommunityPosts",
            &A::CommunityPosts {
                posts: vec![
                    crate::rpc::CommunityPost {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        post: id(49),
                        author: kim,
                        placed_ms: 1_767_225_600_000,
                        item: Some(feed_item_bare()),
                        not_shown: None,
                        confirmed: true,
                        paused: false,
                        closed_ms: Some(1_767_240_000_000),
                        replies: 24,
                        new_replies: Some(3),
                        may_lack: true,
                        talk_ms: 1_767_229_200_000,
                        author_can: crate::rpc::PersonCan {
                            profile: true,
                            follow: true,
                            suggest: false,
                        },
                    },
                    crate::rpc::CommunityPost {
                        community: c,
                        community_name: None,
                        post: id(48),
                        author: kim,
                        placed_ms: 1_767_139_200_000,
                        item: None,
                        not_shown: Some(crate::rpc::NotShown::Withdrawn),
                        confirmed: false,
                        paused: false,
                        closed_ms: None,
                        replies: 1,
                        new_replies: None,
                        may_lack: false,
                        talk_ms: 1_767_142_800_000,
                        author_can: crate::rpc::PersonCan::default(),
                    },
                ],
                next: Some(crate::rpc::PostPlace {
                    ms: 1_767_142_800_000,
                    community: c,
                    post: id(48),
                }),
            },
        ),
        sent(
            "App answer CommunityThreadPage",
            &A::CommunityThreadPage(Box::new(crate::rpc::CommunityThreadPage {
                post: crate::rpc::CommunityPost {
                    community: c,
                    community_name: Some("Gardeners".into()),
                    post: id(49),
                    author: kim,
                    placed_ms: 1_767_225_600_000,
                    item: None,
                    not_shown: Some(crate::rpc::NotShown::Deleted),
                    confirmed: false,
                    paused: true,
                    closed_ms: None,
                    replies: 2,
                    new_replies: Some(1),
                    may_lack: false,
                    talk_ms: 1_767_229_200_000,
                    author_can: crate::rpc::PersonCan::default(),
                },
                reactions: crate::rpc::Reactions {
                    kinds: vec![
                        crate::rpc::Reaction {
                            emoji: "👍".into(),
                            count: 2,
                            own: Some(id(53)),
                        },
                        crate::rpc::Reaction {
                            emoji: "🍅".into(),
                            count: 1,
                            own: None,
                        },
                    ],
                    others: 4,
                },
                above: Vec::new(),
                above_more: false,
                replies: vec![
                    crate::rpc::CommunityReply {
                        reply: id(50),
                        parent: None,
                        author: kim,
                        author_name: Some("Kim".into()),
                        author_picture: Some(blob(1)),
                        own: true,
                        published_ms: 1_767_229_200_000,
                        text: Some("Mine too".into()),
                        not_shown: None,
                        is_new: false,
                        waiting: true,
                        depth: 0,
                        answers: 5,
                        answers_left: 4,
                        reactions: crate::rpc::Reactions::default(),
                        author_can: crate::rpc::PersonCan::default(),
                    },
                    crate::rpc::CommunityReply {
                        reply: id(51),
                        parent: Some(id(50)),
                        author: kim,
                        author_name: None,
                        author_picture: None,
                        own: false,
                        published_ms: 1_767_232_800_000,
                        text: None,
                        not_shown: Some(crate::rpc::NotShown::Blocked),
                        is_new: true,
                        waiting: false,
                        depth: 1,
                        answers: 1,
                        answers_left: 1,
                        reactions: crate::rpc::Reactions::default(),
                        author_can: crate::rpc::PersonCan {
                            profile: true,
                            follow: false,
                            suggest: true,
                        },
                    },
                ],
                next: Some(crate::rpc::ReplyPlace {
                    ms: 1_767_229_200_000,
                    reply: id(50),
                }),
                reading: crate::rpc::ThreadReading::default(),
                upto: 812,
                may: crate::rpc::MayReply {
                    active: true,
                    text: true,
                    left: 97,
                    a_day: 100,
                    day_ends_ms: 1_767_312_000_000,
                    close: false,
                    profile: crate::rpc::ShowsProfile::Yes,
                },
            })),
        ),
        sent(
            "App answer CommunityAbout",
            &A::CommunityAbout(Box::new(crate::rpc::CommunityAboutInfo {
                community: c,
                name: Some("Gardeners".into()),
                founded_ms: Some(1_764_547_200_000),
                founders: vec![
                    crate::rpc::CommunityPerson {
                        actor: kim,
                        name: Some("Kim".into()),
                    },
                    crate::rpc::CommunityPerson {
                        actor: key(ALICE).public(),
                        name: None,
                    },
                ],
                rules: "Be kind.\nNo peat.".into(),
                discussion: Some(crate::rpc::DiscussionKept {
                    since_ms: Some(1_764_633_600_000),
                    no_longer_fits: false,
                }),
                profile: crate::rpc::ShowsProfile::No,
                tells_replies: Some(true),
            })),
        ),
        sent(
            "App answer CommunityDestinations",
            &A::CommunityDestinations {
                communities: vec![
                    crate::rpc::Destination {
                        community: c,
                        name: Some("Gardeners".into()),
                        may: crate::rpc::MayPost::Yes,
                        profile: crate::rpc::ShowsProfile::NotAsked,
                    },
                    crate::rpc::Destination {
                        community: c,
                        name: None,
                        may: crate::rpc::MayPost::NeedsSponsor,
                        profile: crate::rpc::ShowsProfile::Posted,
                    },
                ],
            },
        ),
        sent(
            "App answer Item in communities",
            &A::Item {
                item: FeedItem {
                    places: vec![
                        crate::rpc::PlacedIn {
                            community: c,
                            name: Some("Gardeners".into()),
                            state: crate::rpc::PlacedState::Waiting,
                            why: Some(crate::rpc::NotPlacedYet::NobodyRead),
                            until_ms: None,
                            paused: false,
                            ask: None,
                            sponsored_by: None,
                        },
                        crate::rpc::PlacedIn {
                            community: c,
                            name: None,
                            state: crate::rpc::PlacedState::TooFew,
                            why: None,
                            until_ms: Some(1_767_225_600_000),
                            paused: false,
                            ask: Some(crate::rpc::AskInfo {
                                sponsor: bob(),
                                asked_ms: 1_764_633_600_000,
                                state: crate::rpc::AskStanding::No,
                            }),
                            sponsored_by: Some(bob()),
                        },
                    ],
                    ..feed_item_bare()
                },
            },
        ),
        sent(
            "App answer CommunityVisited",
            &A::CommunityVisited {
                name: Some("Gardeners".into()),
                threads: vec![crate::rpc::VisitedThread {
                    post: id(49),
                    placement: id(52),
                    author: kim,
                    published_ms: 1_767_225_600_000,
                    content: "Tomatoes are in".into(),
                    files: 0,
                    not_shown: None,
                }],
                more: false,
                full: false,
            },
        ),
        sent(
            "App answer CommunityVisitedThread",
            &A::CommunityVisitedThread {
                replies: vec![
                    crate::rpc::VisitedReply {
                        reply: id(53),
                        parent: None,
                        author: kim,
                        published_ms: 1_767_225_600_000,
                        basis: crate::rpc::VisitedBasis::Founding,
                        text: Some("Lovely".into()),
                        not_shown: None,
                    },
                    crate::rpc::VisitedReply {
                        reply: id(54),
                        parent: Some(id(53)),
                        author: kim,
                        published_ms: 1_767_225_600_000,
                        basis: crate::rpc::VisitedBasis::Unchecked,
                        text: None,
                        not_shown: Some(crate::rpc::NotShown::Deleted),
                    },
                ],
                more: true,
                full: false,
            },
        ),
        sent(
            "App answer CommunityVisits",
            &A::CommunityVisits {
                visits: vec![crate::rpc::VisitInfo {
                    community: c,
                    name: Some("Gardeners".into()),
                    from: endpoint(14),
                    bytes: 20_480,
                    until_ms: 1_767_312_000_000,
                }],
            },
        ),
        sent(
            "App answer CommunityLinked",
            &A::CommunityLinked {
                post: true,
                reply: Some(crate::rpc::LinkedReply::Here),
            },
        ),
        sent(
            "App answer CommunityThreadOpened",
            &A::CommunityThreadOpened {
                stored: 100,
                not_kept: 0,
                replies: 96,
                recovered: 9,
                reading: crate::rpc::ThreadReading {
                    since_ms: Some(1_764_633_600_000),
                    missing: 3,
                    earlier: true,
                    found: 96,
                    members_uncertain: false,
                    newcomers_uncertain: false,
                    opened_ms: Some(1_767_225_600_000),
                    more: true,
                },
            },
        ),
        sent(
            "App answer CommunityCheck",
            &A::CommunityCheck {
                check: Some(check(Some(CheckEnd::TimedOut))),
            },
        ),
        sent(
            "App answer CommunityCheck none",
            &A::CommunityCheck { check: None },
        ),
        sent(
            "App answer Subscriptions",
            &A::Subscriptions {
                subscriptions: vec![
                    subscription(SubscriptionState::Checking, None),
                    subscription(SubscriptionState::Paused, Some(CatchUp::Unavailable)),
                    subscription(SubscriptionState::Active, Some(CatchUp::OutOfDate)),
                ],
                leavings: Vec::new(),
            },
        ),
        sent(
            "App answer Subscriptions membership",
            &A::Subscriptions {
                subscriptions: vec![
                    membership(MembershipStatus::Member, Some(MemberRole::Reader)),
                    membership(
                        MembershipStatus::Lapsed {
                            at_ms: Some(SINCE_MS as i64),
                        },
                        Some(MemberRole::Writer),
                    ),
                    membership(
                        MembershipStatus::Lapsed { at_ms: None },
                        Some(MemberRole::Reader),
                    ),
                    membership(
                        MembershipStatus::Withdrawn {
                            since_ms: SINCE_MS as i64,
                            again_ms: Some(SINCE_MS as i64 + 86_400_000),
                        },
                        Some(MemberRole::Reader),
                    ),
                    membership(MembershipStatus::Restricted, Some(MemberRole::Moderator)),
                    membership(MembershipStatus::Pending, None),
                    membership(MembershipStatus::Never, None),
                    membership(MembershipStatus::Member, Some(MemberRole::Founder)),
                ],
                leavings: [
                    (LeavingState::Delivering, 0),
                    (LeavingState::GaveUp, 2),
                    (LeavingState::Unsettled, 0),
                ]
                .into_iter()
                .map(|(state, confirmed)| CommunityLeaving {
                    community: c,
                    name: (state != LeavingState::Unsettled).then(|| "Gardeners".into()),
                    state,
                    confirmed,
                })
                .collect(),
            },
        ),
        sent(
            "App answer CommunityBudget",
            &A::CommunityBudget(CommunityBudgetInfo {
                budget_mb: 2_048,
                counted_bytes: 5_000,
                under_floor: true,
            }),
        ),
        sent(
            "App answer WriterSuggestions",
            &A::WriterSuggestions {
                suggestions: vec![WriterSuggestion {
                    subject: kim,
                    nominators: 2,
                    served_here: true,
                    name: Some("Kim".into()),
                    offered_until_ms: Some(SINCE_MS as i64 + 86_400_000),
                }],
            },
        ),
        sent(
            "App answer SponsorsToAsk",
            &A::SponsorsToAsk {
                people: vec![crate::rpc::SponsorToAsk {
                    person: bob(),
                    picture: None,
                    followed: true,
                }],
            },
        ),
        sent(
            "App answer SponsorAsk",
            &A::SponsorAsk {
                ask: crate::rpc::AskInfo {
                    sponsor: bob(),
                    asked_ms: 1_764_633_600_000,
                    state: crate::rpc::AskStanding::OnItsWay,
                },
            },
        ),
        sent(
            "App answer SponsorRequests",
            &A::SponsorRequests {
                requests: vec![crate::rpc::SponsorRequest {
                    community: c,
                    community_name: Some("Gardeners".into()),
                    author: bob(),
                    followed: true,
                    member: true,
                    post: id(49),
                    content: "Tomatoes are in".into(),
                    files: 1,
                    code: "osp:post/31?by=OSP1".into(),
                    note: "Could you have a look?".into(),
                    asked_ms: 1_764_633_600_000,
                    again_ms: Some(1_764_720_000_000),
                }],
            },
        ),
        sent(
            "App answer NotGiven",
            &A::NotGiven {
                why: crate::rpc::NotGiven::Limit,
                again_ms: Some(1_764_720_000_000),
            },
        ),
        sent(
            "App answer SponsorshipsGiven",
            &A::SponsorshipsGiven {
                given: vec![crate::rpc::GivenSponsorship {
                    sponsorship: id(50),
                    post: id(49),
                    author: key(2).public(),
                    name: Some("Kim".into()),
                    given_ms: 1_764_633_600_000,
                    state: crate::rpc::GivenState::Placed,
                }],
                again_ms: None,
            },
        ),
        sent(
            "App answer Sponsored",
            &A::Sponsored {
                sponsorship: id(51),
            },
        ),
        sent("App answer Placed", &A::Placed { placement: id(52) }),
        sent(
            "App answer Placements",
            &A::Placements {
                placements: vec![PlacementInfo {
                    placement: id(52),
                    published_ms: 1_767_225_600_000,
                    confirmed: false,
                    shown: true,
                    receipts: 1,
                }],
                waiting: None,
                post: Some(PostState::Shown),
                closed: false,
            },
        ),
        sent(
            "App answer PlacementWaits",
            &A::PlacementWaits {
                waiting: PlacementWaiting {
                    requested_ms: 1_767_225_600_000,
                    why: "no node has read your node's list of this community's posts in the \
                          last 24 hours"
                        .into(),
                },
            },
        ),
        sent(
            "App answer Placements, one waiting",
            &A::Placements {
                placements: Vec::new(),
                waiting: Some(PlacementWaiting {
                    requested_ms: 1_767_225_600_000,
                    why: "no node has read your node's list of this community's posts in the \
                          last 24 hours"
                        .into(),
                }),
                post: None,
                closed: false,
            },
        ),
        sent("App answer Ok", &A::Ok),
        sent("App answer Posted", &A::Posted { id: id(9) }),
        sent(
            "App answer Following",
            &A::Following {
                follows: vec![
                    FollowInfo {
                        actor: alice,
                        name: Some("Alice".into()),
                        cursor: 7,
                        last_sync: Some(at(10)),
                        last_error: Some("timed out".into()),
                    },
                    FollowInfo {
                        actor: kim,
                        name: None,
                        cursor: 0,
                        last_sync: None,
                        last_error: None,
                    },
                ],
            },
        ),
        sent(
            "App answer Feed",
            &A::Feed {
                items: vec![feed_item(), feed_item_bare()],
            },
        ),
        sent("App answer Item", &A::Item { item: feed_item() }),
        sent(
            "App answer Found",
            &A::Found {
                people: vec![person_info(), person_info_bare()],
                posts: vec![feed_item_bare()],
            },
        ),
        sent(
            "App answer People",
            &A::People {
                people: vec![person_info()],
            },
        ),
        sent("App answer Blocked", &A::Blocked { posts: 2, files: 3 }),
        sent(
            "App answer Blocks",
            &A::Blocks {
                blocks: vec![
                    BlockInfo {
                        target: BlockTarget::Account { actor: alice },
                        name: Some("Alice".into()),
                        since: at(5),
                    },
                    BlockInfo {
                        target: BlockTarget::File { hash: blob(2) },
                        name: None,
                        since: at(6),
                    },
                ],
            },
        ),
        sent(
            "App answer HideList",
            &A::HideList {
                info: HideListInfo {
                    on: true,
                    key: Some(key(17).public()),
                    seq: Some(4),
                    published: Some(at(0)),
                    entries: Some(12),
                    fetched: Some(at(1)),
                    exceptions: vec![HideException {
                        actor: alice,
                        name: Some("Alice".into()),
                    }],
                    signed: Some("a signed list".into()),
                },
            },
        ),
        sent(
            "App answer HideList bare",
            &A::HideList {
                info: HideListInfo {
                    on: false,
                    key: None,
                    seq: None,
                    published: None,
                    entries: None,
                    fetched: None,
                    exceptions: Vec::new(),
                    signed: None,
                },
            },
        ),
        sent(
            "App answer Fetched",
            &A::Fetched {
                files: vec![
                    FetchedFile {
                        blob: blob(2),
                        media_type: "video/mp4".into(),
                        size: 1_000_000,
                        path: Some("media/clip.mp4".into()),
                    },
                    FetchedFile {
                        blob: blob(3),
                        media_type: "image/webp".into(),
                        size: 4096,
                        path: None,
                    },
                ],
            },
        ),
        sent("App answer Synced", &A::Synced { new_objects: 4 }),
        sent(
            "App answer Pairing",
            &A::Pairing {
                ticket: "osp1pair".into(),
                expires_in_secs: 600,
            },
        ),
        sent(
            "App answer Devices",
            &A::Devices {
                devices: vec![DeviceInfo {
                    id: endpoint(16),
                    name: Some("Kim's phone".into()),
                    paired: at(0),
                    connected: true,
                    review: true,
                }],
            },
        ),
        sent(
            "App answer ReviewEnded",
            &A::ReviewEnded {
                code: true,
                unpaired: 2,
            },
        ),
        sent(
            "App answer Paired",
            &A::Paired {
                identity: kim,
                name: "Kim".into(),
            },
        ),
        sent("App answer Blob", &A::Blob { size: 4096 }),
        sent("App answer Resume", &A::Resume { received: 2048 }),
        sent(
            "App answer BackedUp",
            &A::BackedUp {
                path: "backup.osp".into(),
                info: BackupInfo {
                    posts: 1,
                    follows: 2,
                    followers: 3,
                    media_files: 4,
                    media_missing: 5,
                    bytes: 6,
                    trusted: 7,
                    direct_contacts: 8,
                    vouches: 9,
                },
            },
        ),
        sent(
            "App answer Peers",
            &A::Peers {
                peers: vec![PeerRecord {
                    node: endpoint(14),
                    actor: Some(alice),
                    name: Some("Alice".into()),
                    followed: true,
                    follower: true,
                    host: true,
                    trusted: true,
                    asks_trust: false,
                    contacted: true,
                    first_contact_secs_ago: 9000,
                    last_contact_secs_ago: 60,
                    counts: PeerCounts {
                        tries: 1.0,
                        unreached: 2.0,
                        requests: 3.0,
                        answered: 4.0,
                        answer_ms: 5.5,
                        completed: 6.0,
                        busy: 7.0,
                        not_hosting: 8.0,
                        bad_data: 9.0,
                        failed: 10.0,
                        handed_on: 11.0,
                        received_bytes: 12.0,
                        receive_ms: 13.5,
                        first_byte_ms: 14.5,
                        first_bytes: 15.0,
                        sent_bytes: 16.0,
                        transfers: 17.0,
                        refused_busy: 18.0,
                    },
                }],
            },
        ),
        sent(
            "App answer Vouches",
            &A::Vouches {
                vouchers: vec![VoucherInfo {
                    actor: alice,
                    name: Some("Alice".into()),
                    reshares: 2,
                    credits: 1,
                }],
                side: vec![SideInfo {
                    actor: kim,
                    step: 2,
                }],
                gathered_secs_ago: Some(30),
                gathering: true,
            },
        ),
        sent(
            "App answer Trust",
            &A::Trust {
                requests: vec![TrustInfo {
                    node: endpoint(14),
                    actor: alice,
                    name: "Alice".into(),
                    note: "We met at the market".into(),
                    secs_ago: 60,
                    followed: true,
                    trusted_elsewhere: false,
                    follower_secs: Some(9000),
                    reached: Some(Reached::Tor),
                    copies: 2,
                }],
                trusted: vec![TrustInfo {
                    node: endpoint(15),
                    actor: kim,
                    name: "Kim".into(),
                    note: String::new(),
                    secs_ago: 0,
                    followed: false,
                    trusted_elsewhere: true,
                    follower_secs: None,
                    reached: None,
                    copies: 0,
                }],
            },
        ),
        sent(
            "App answer Thread",
            &A::Thread {
                policy: ReplyPolicy::Circle,
                replies: vec![
                    reply_info(ReplyStatus::Published),
                    reply_info(ReplyStatus::Hidden),
                    reply_info(ReplyStatus::Request),
                ],
                more: true,
                likes: 5,
                liked: true,
            },
        ),
        sent(
            "App answer Likes",
            &A::Likes {
                likes: vec![LikeInfo {
                    actor: kim,
                    name: "Kim".into(),
                    published: at(7),
                }],
            },
        ),
        sent(
            "App answer Activity",
            &A::Activity {
                entries: [
                    ActivityWhat::Reply {
                        post: id(9),
                        post_text: "Tomatoes are in".into(),
                        reply: kim_reply().id(),
                        actor: kim,
                        name: "Kim".into(),
                        content: "Mine too".into(),
                        waiting: true,
                    },
                    ActivityWhat::Liked {
                        post: id(9),
                        post_text: "Tomatoes are in".into(),
                        people: vec![person(KIM)],
                        count: 3,
                    },
                    ActivityWhat::Reshared {
                        post: id(9),
                        post_text: "Tomatoes are in".into(),
                        people: vec![person(KIM)],
                        count: 1,
                    },
                    ActivityWhat::Followed {
                        node: endpoint(12),
                        person: Some(person(KIM)),
                    },
                    ActivityWhat::Followed {
                        node: endpoint(15),
                        person: None,
                    },
                    ActivityWhat::KnowsYou {
                        node: endpoint(12),
                        person: person(KIM),
                        note: "We met at the market".into(),
                    },
                    ActivityWhat::ReplyPublished {
                        post: id(9),
                        reply: kim_reply().id(),
                        creator: alice,
                        creator_name: Some("Alice".into()),
                        content: "Mine too".into(),
                    },
                    ActivityWhat::ReplyPublished {
                        post: id(9),
                        reply: kim_reply().id(),
                        creator: alice,
                        creator_name: None,
                        content: "Mine too".into(),
                    },
                ]
                .into_iter()
                .zip(1..)
                .map(|(what, seq)| ActivityEntry {
                    key: format!("entry:{seq}"),
                    seq,
                    at_ms: SINCE_MS as i64 + seq as i64,
                    read: seq % 2 == 0,
                    what,
                })
                .collect(),
                unread: 4,
                more: true,
            },
        ),
        sent(
            "App answer Activity communities",
            &A::Activity {
                entries: [
                    ActivityWhat::WriterOffered {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        recognition: id(48),
                        moderator: person(ALICE),
                        open_until_ms: SINCE_MS as i64 + 86_400_000,
                        accepted: false,
                    },
                    ActivityWhat::WriterSuggested {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        subject: person(KIM),
                        recognized: true,
                    },
                    ActivityWhat::MembershipEarned {
                        community: c,
                        community_name: None,
                    },
                    ActivityWhat::SubscriptionStopped {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        why: StoppedBy::NoNode,
                    },
                    ActivityWhat::SubscriptionStopped {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        why: StoppedBy::NoRoom,
                    },
                    ActivityWhat::LeavingGivenUp {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        confirmed: 2,
                    },
                    ActivityWhat::CommunityReplied(CommunityAnswered {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        post: id(49),
                        reply: None,
                        count: 3,
                        people: vec![person(ALICE), person(KIM)],
                        text: "Water them in the evening".into(),
                    }),
                    ActivityWhat::CommunityReacted(CommunityAnswered {
                        community: c,
                        community_name: None,
                        post: id(49),
                        reply: Some(id(50)),
                        count: 1,
                        people: vec![person(KIM)],
                        text: "Mine too".into(),
                    }),
                    ActivityWhat::SponsorAsked {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        post: id(49),
                        author: person(KIM),
                    },
                    ActivityWhat::SponsorAnswered {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        post: id(49),
                        sponsor: person(ALICE),
                        answer: crate::rpc::AskStanding::No,
                        waits: false,
                    },
                    ActivityWhat::PostNotConfirmed {
                        community: c,
                        community_name: Some("Gardeners".into()),
                        post: id(49),
                        until_ms: SINCE_MS as i64 + 7 * 86_400_000,
                    },
                ]
                .into_iter()
                .zip(1..)
                .map(|(what, seq)| ActivityEntry {
                    key: format!("community:{seq}"),
                    seq,
                    at_ms: SINCE_MS as i64 + seq as i64,
                    read: false,
                    what,
                })
                .collect(),
                unread: 11,
                more: false,
            },
        ),
        sent(
            "App answer ReplySent",
            &A::ReplySent {
                reply: sent_reply(SentStatus::Sending),
            },
        ),
        sent(
            "App answer SentReplies",
            &A::SentReplies {
                replies: [
                    SentStatus::Sending,
                    SentStatus::Published,
                    SentStatus::AwaitingApproval,
                    SentStatus::NotPublished,
                    SentStatus::Closed,
                    SentStatus::Deleted,
                    SentStatus::Refused,
                    SentStatus::GaveUp,
                    SentStatus::Deleting,
                ]
                .into_iter()
                .map(sent_reply)
                .collect(),
            },
        ),
        sent(
            "App answer ReplyRequests",
            &A::ReplyRequests {
                requests: vec![reply_info(ReplyStatus::Request)],
            },
        ),
        sent(
            "App answer TorPinged",
            &A::TorPinged {
                connect_ms: Some(900),
                round_trip_ms: 400,
            },
        ),
        sent(
            "App answer TorPinged bare",
            &A::TorPinged {
                connect_ms: None,
                round_trip_ms: 400,
            },
        ),
        sent(
            "App answer DirectContacts",
            &A::DirectContacts {
                nodes: vec![endpoint(14)],
            },
        ),
        sent(
            "App answer Followers",
            &A::Followers {
                followers: vec![FollowerInfo {
                    node: endpoint(14),
                    actor: Some(alice),
                    name: Some("Alice".into()),
                    since_ms: SINCE_MS as i64,
                    seen_ms: SINCE_MS as i64 + 60_000,
                    shares: true,
                    trusted: true,
                }],
                removed: vec![endpoint(15)],
            },
        ),
        sent(
            "App answer FollowerRemoved",
            &A::FollowerRemoved {
                was_following: true,
            },
        ),
        sent(
            "App answer FollowerAllowed",
            &A::FollowerAllowed { was_removed: true },
        ),
        sent(
            "App answer MachineName",
            &A::MachineName {
                machine: endpoint(12),
                words: "amber-river-stone".into(),
                heard_of: 9,
                met: 4,
                known: 2,
            },
        ),
        sent(
            "App answer DirectoriesRead",
            &A::DirectoriesRead {
                found: 40,
                failed: vec!["Directory 2".into()],
            },
        ),
        sent(
            "App answer Profile",
            &A::Profile {
                profile: Box::new(ProfileInfo {
                    from_community: true,
                    person: Person {
                        actor: alice,
                        name: "Alice".into(),
                        summary: Some("Gardener".into()),
                        discoverable: true,
                        nodes: vec![endpoint(10)],
                        media_endpoints: Vec::new(),
                        icon: Some(BlobRef {
                            blob: blob(1),
                            size: 2048,
                            media_type: "image/webp".into(),
                        }),
                        attachment: Vec::new(),
                        published: at(0),
                    },
                    icon_local: true,
                    followed: true,
                    known: true,
                    posts: 4,
                    media: 2,
                    reshares: 1,
                    followers: Some(30),
                    following: Some(12),
                }),
            },
        ),
        sent(
            "App answer ProfileItems",
            &A::ProfileItems {
                items: vec![feed_item()],
                next: Some(id(10)),
            },
        ),
        sent(
            "App answer MachineGreeted",
            &A::MachineGreeted {
                words: "amber-river-stone".into(),
                offers: vec!["directory".into()],
                connect_ms: 900,
                round_trip_ms: 400,
            },
        ),
        sent(
            "App answer Universe",
            &A::Universe {
                snapshot: Box::new(Snapshot {
                    version: "v7".into(),
                    level: Level::Cluster,
                    region: "eu".into(),
                    path: vec!["eu".into(), "eu-north".into()],
                    groups: vec![GroupPoint {
                        id: 1,
                        parent: Some(0),
                        from: Some(2),
                        people: 30,
                        bright: 200,
                        at: [0.25, -0.5],
                        lit: 3,
                    }],
                    people: vec![
                        PersonPoint {
                            actor: alice,
                            name: "Alice".into(),
                            picture: Some(blob(1)),
                            step: Some(1),
                            followed: true,
                            known: true,
                            found_through: Some("Kim".into()),
                            posts: 4,
                            media: 2,
                            reshares: 1,
                            last_post: Some(at(2)),
                            at: [0.5, 0.75],
                            group: Some(1),
                            bright: 255,
                            lit: 2,
                        },
                        PersonPoint {
                            actor: kim,
                            name: "Kim".into(),
                            picture: None,
                            step: None,
                            followed: false,
                            known: false,
                            found_through: None,
                            posts: 0,
                            media: 0,
                            reshares: 0,
                            last_post: None,
                            at: [0.0, 0.0],
                            group: None,
                            bright: 0,
                            lit: 0,
                        },
                    ],
                    lines: vec![
                        Line {
                            kind: LineKind::Reshared,
                            from: 0,
                            to: 1,
                            count: 2,
                            last: at(4),
                        },
                        Line {
                            kind: LineKind::CreditedEarly,
                            from: 1,
                            to: 0,
                            count: 1,
                            last: at(9),
                        },
                    ],
                    more_people: 12,
                    machines: [
                        (MachineState::HeardOf, ActivityBand::None),
                        (MachineState::Met, ActivityBand::Some),
                        (MachineState::AnsweredLately, ActivityBand::ALot),
                        (MachineState::Faded, ActivityBand::None),
                    ]
                    .into_iter()
                    .map(|(state, activity)| MachinePoint {
                        words: "amber-river-stone".into(),
                        state,
                        directory: state == MachineState::AnsweredLately,
                        activity,
                    })
                    .collect(),
                    network: Some(NetworkTotals {
                        posts_hosted: 6,
                        bytes_served: 5_000_000,
                        people_found: 40,
                    }),
                    sky: vec![SkyCell {
                        level: 2,
                        x: 3,
                        y: 4,
                        people: 5,
                        creators: 1,
                        at: [-0.25, 0.125],
                        lit: 1,
                    }],
                }),
            },
        ),
        sent(
            "App answer Universe bare",
            &A::Universe {
                snapshot: Box::new(Snapshot {
                    version: "v1".into(),
                    level: Level::Local,
                    region: String::new(),
                    path: Vec::new(),
                    groups: Vec::new(),
                    people: Vec::new(),
                    lines: Vec::new(),
                    more_people: 0,
                    machines: Vec::new(),
                    network: None,
                    sky: Vec::new(),
                }),
            },
        ),
        sent("App answer UniverseUnchanged", &A::UniverseUnchanged),
        sent(
            "App answer UniverseEvents",
            &A::UniverseEvents {
                events: [
                    EventWhat::Found {
                        directory: "Directory 1".into(),
                        people: 4,
                    },
                    EventWhat::Reshared {
                        from: kim,
                        author: alice,
                        post: id(9),
                    },
                    EventWhat::Fetched {
                        author: Some(alice),
                        post: Some(id(9)),
                        bytes: 1_000_000,
                        host: Some(kim),
                        kept_by_copy: true,
                        from_author: true,
                    },
                    EventWhat::Fetched {
                        author: None,
                        post: None,
                        bytes: 4096,
                        host: None,
                        kept_by_copy: false,
                        from_author: false,
                    },
                    EventWhat::Served {
                        author: Some(alice),
                        post: Some(id(9)),
                        bytes: 2_000_000,
                    },
                    EventWhat::Machine {
                        words: "amber-river-stone".into(),
                        met: true,
                    },
                ]
                .into_iter()
                .zip(1..)
                .map(|(what, seq)| Event {
                    seq,
                    first: SINCE_MS + seq,
                    last: SINCE_MS + seq * 2,
                    count: seq as u32,
                    what,
                })
                .collect(),
            },
        ),
        sent(
            "App answer ShareCard",
            &A::ShareCard {
                card: ShareCard {
                    people: 30,
                    direct: 4,
                    paths: 9,
                    bytes_served: 5_000_000,
                    points: vec![
                        CardPoint {
                            at: [0.25, 0.5],
                            people: 1,
                            you: true,
                            name: Some("Alice".into()),
                        },
                        CardPoint {
                            at: [-0.5, 0.0],
                            people: 3,
                            you: false,
                            name: None,
                        },
                    ],
                    lines: vec![[0, 1]],
                },
            },
        ),
        sent(
            "App answer EmergingGroups",
            &A::EmergingGroups {
                groups: vec![EmergingGroup {
                    handle: 5,
                    tag: "gardens".into(),
                    people: 12,
                    founders: vec![person_info()],
                    members: vec![person_info_bare()],
                    posts: vec![feed_item_bare()],
                    days: 9,
                    answer: Some(GroupAnswer::Later),
                }],
                dismissed: vec![DismissedGroup {
                    record: 6,
                    tag: "bread".into(),
                    people: 4,
                    members: vec![person_info_bare()],
                    at: at(20),
                }],
                more: true,
            },
        ),
        sent(
            "App answer Error",
            &A::Error {
                message: "not now".into(),
            },
        ),
    ];
    for (side, name) in [
        (SideFrom::Replied, "replied"),
        (SideFrom::Asked { vouches: 3 }, "asked"),
        (SideFrom::NoAnswer, "no answer"),
        (SideFrom::NotAsked, "not asked"),
    ] {
        out.push(sent(
            &format!("App answer Connected {name}"),
            &A::Connected {
                connection: Connection {
                    actor: alice,
                    paths: vec![connected::Path {
                        hops: [
                            How::Follows,
                            How::Knows,
                            How::Reshared,
                            How::CreditedEarly,
                            How::Gap { steps: 2 },
                        ]
                        .into_iter()
                        .map(|how| Hop { to: kim, how })
                        .collect(),
                    }],
                    people: vec![
                        Named {
                            actor: kim,
                            name: Some("Kim".into()),
                            regions: vec!["eu".into()],
                        },
                        Named {
                            actor: alice,
                            name: None,
                            regions: Vec::new(),
                        },
                    ],
                    side,
                },
            },
        ));
    }
    for (status, name) in [
        (UploadStatus::Unknown, "unknown"),
        (
            UploadStatus::Receiving {
                received: 2048,
                total: 4096,
            },
            "receiving",
        ),
        (UploadStatus::Preparing, "preparing"),
        (UploadStatus::Posted { id: id(9) }, "posted"),
        (
            UploadStatus::Failed {
                reason: "too long".into(),
            },
            "failed",
        ),
    ] {
        out.push(sent(
            &format!("App answer UploadStatus {name}"),
            &A::UploadStatus { status },
        ));
    }
    out.extend(values(
        "NatKind",
        [
            NatKind::Consistent,
            NatKind::VariesByDestination,
            NatKind::NoUdp,
        ],
    ));
    out.extend(values(
        "Direction",
        [Direction::Outgoing, Direction::Incoming, Direction::Both],
    ));
    out.extend(values(
        "Reached",
        [Reached::Direct, Reached::Relay, Reached::Tor],
    ));
    out.extend(values(
        "SubscriptionCondition",
        [
            SubscriptionCondition::RecordsNeedRoom,
            SubscriptionCondition::OutOfDate,
            SubscriptionCondition::WantsRoom,
            SubscriptionCondition::RecentHistoryOnly,
            SubscriptionCondition::OwnPostNoRoom,
            SubscriptionCondition::DiskNearlyFull,
            SubscriptionCondition::EarlierLeavingUnsettled,
            SubscriptionCondition::MembershipRecordsNotBack,
            SubscriptionCondition::NoNodeToAsk,
        ],
    ));
    out.extend(values(
        "CheckEnd",
        [
            CheckEnd::Subscribed,
            CheckEnd::TimedOut,
            CheckEnd::Cancelled,
            CheckEnd::NoRoom,
        ],
    ));
    out
}

pub(super) fn samples() -> Vec<Sample> {
    let mut out = requests();
    out.extend(answers());
    out
}
