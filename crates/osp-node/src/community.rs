//! Communities (P12). Stage 2 (ADR 0045): records are checked and kept in
//! the community store (`db::community`), whoever they came from, and pulled
//! between nodes that subscribe to a community over `osp/community/0`
//! (§2.4). Stage 4 (ADR 0047 §4.1): a subscription, made only by the owner's
//! request, is checking until its founding record is pulled and checked,
//! then active, or paused; only an active one is pulled and served.
//!
//! Bob's media endpoint answers two requests: `ids`, what he holds in one
//! community and scope after a place in his own order of arrival, and `get`,
//! records by ID. Kim's node asks from a viewing endpoint, so Bob's node
//! doesn't see her address, for each community she subscribes to and each peer
//! she pulls it from: scope by scope, governance first, only what she lacks,
//! deletes first. Bob never sends what wasn't asked for. Her node fetches
//! the community's files from viewing endpoints too: those it fetches on its
//! own from the one its pulls from that node use, and those she opened from
//! another (ADR 0047, the route's correction of 2026-12-14).

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

pub use crate::community_copies::{CommunityDecision, PassedWhy, SourceTier};
pub use crate::community_diag::{
    Announcements, AskOutcomes, AttemptsByOutcome, ByBest, ByReferral, BySource, BySources,
    CommunityDiag, Distribution, Exclusion, Failures, FetchAttempts, FetchFailures, FetchSources,
    Fills, NotCarrying, Phase, PieceChecks, Place, Profiles, ScarcityCounts, Selection,
    ServedFetch, TryFailure,
};
pub use crate::community_distribution::FetchWhy;
pub use crate::community_lacked::LackedSeen;
pub use crate::community_traffic::{CommunityTraffic, Refusals};
pub use crate::db::community_distribution::RoomSplit;
pub use crate::db::community_fill::FillEnd;
pub use crate::db::community_lacked::FileState;
#[cfg(feature = "community-fixtures")]
pub use crate::db::community_work::WorkTables;
use crate::standing_events::RoundRecord;
pub use crate::standing_events::{
    AskedAs, AtLimit, CameAs, CommunityPull, Logged, Noted, Removal, StandingEvent, TakenAs, Timed,
    WorkDbTime,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::{
    EndpointAddr, EndpointId,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use osp_proto::{
    CommunityBody, CommunityRecord, ObjectId, Payload, SignedObject,
    community::{
        Beside, COMMUNITY_ALPN, CommunityId, CommunityRequest, CommunityResponse, HeldRecord,
        IntroductionOutcome, KindScope, MAX_GET_IDS, MAX_GET_PAGE_BYTES, MAX_HAVE_BLOBS,
        MAX_IDS_PAGE, MAX_REFERRALS, MAX_THREAD_PAGE, Participation, Scope, Withdrawal,
    },
    framing::{read_frame_max, read_frame_sized, write_frame},
    rfc3339_from_ms,
    rpc::{CommunitySubscription, SubscriptionState},
    social::MAX_REQUEST_LEN,
    standing::{MembershipReactivation, MembershipWithdrawal},
};

use tokio::sync::Semaphore;
use tracing::{debug, info};

use crate::{
    busy::{PeerBusy, closed_busy, is_busy},
    community_budget::{ROOM_RESUME_EVERY_MS, room_returned},
    community_copies::{known_holder, rank_sources},
    community_diag::{
        AnnounceCount, Ask, BusyPath, ConnKind, Connected, FailureCount, Fetch, Heard, PhaseKind,
        PlaceKind, PlaceOutcome, SourceKnown, Try,
    },
    db::{
        BlobHold,
        community::Came,
        community_discussion::DiscussionRoom,
        community_peers::{Referral, ReferralTurn, TriesOut},
        community_reopened::Before,
        membership_outbox::{Due as OutboxDue, Leave, Outcome},
        now_ms,
        partners::Way,
    },
    introductions::{Answer, Due},
    node::{Core, Node},
    store::{Source, Sources},
};

/// What became of a community record that passed its checks so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    /// Checked and stored, with how many records waiting for it were
    /// checked and stored in turn.
    Stored { woke: usize },
    /// Already stored, or already waiting.
    Had,
    /// Waits for these, at most 20 minutes.
    Waiting { missing: Vec<ObjectId> },
    /// Would have waited, but too many records wait already. It isn't lost:
    /// it's offered again on the next sync.
    Dropped,
    /// Not taken: its community has no room for it (ADR 0047 §4.5). An
    /// ordinary record is passed over until room comes; nothing more comes
    /// in after an essential one until then.
    NoRoom { essential: bool },
    /// Not kept, and not offered again by this peer's list: a membership
    /// voucher past its 60 days that nothing here names, or one older
    /// than this node keeps (ADR 0048, "Keeping the chain").
    Unneeded,
    /// Not held, and nothing is wrong with it: a reply past its author's
    /// limit for its day, or dated ahead of this node's clock (ADR 0049,
    /// 6.0e). It isn't bad data and costs whoever sent it nothing. This
    /// peer's list passes it.
    NotHeld { why: &'static str },
}

/// What a node's pulls received from its peers, in the bytes of the
/// answers' frames, by what was asked for (ADR 0049, stage 6.5: what a
/// reply costs on the wire, its lists included). Counted with the `sim`
/// feature only, for `osp-sim`: a built node has neither the counters
/// nor the code that adds to them.
#[cfg(feature = "sim")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PullReceived {
    /// Pages of the discussion scope's list, and their bytes.
    pub discussion_lists: u64,
    pub discussion_list_bytes: u64,
    /// Pages of every other scope's list.
    pub other_lists: u64,
    pub other_list_bytes: u64,
    /// Pages of paths: the records above a reply, up to its thread's top.
    pub paths: u64,
    pub path_bytes: u64,
    /// Pages of a thread the owner opened.
    pub threads: u64,
    pub thread_bytes: u64,
    /// Answers to `get`, with whatever came beside the records, and
    /// the records in them.
    pub gets: u64,
    pub get_bytes: u64,
    pub records: u64,
    /// Of those records the replies, and their bytes as signed.
    pub replies: u64,
    pub reply_bytes: u64,
}

#[cfg(feature = "sim")]
impl PullReceived {
    pub fn add(&mut self, other: &PullReceived) {
        self.discussion_lists += other.discussion_lists;
        self.discussion_list_bytes += other.discussion_list_bytes;
        self.other_lists += other.other_lists;
        self.other_list_bytes += other.other_list_bytes;
        self.paths += other.paths;
        self.path_bytes += other.path_bytes;
        self.threads += other.threads;
        self.thread_bytes += other.thread_bytes;
        self.gets += other.gets;
        self.get_bytes += other.get_bytes;
        self.records += other.records;
        self.replies += other.replies;
        self.reply_bytes += other.reply_bytes;
    }

    /// One answer of `bytes` bytes to `req`.
    fn note(&mut self, req: &CommunityRequest, answer: &CommunityResponse, bytes: u32) {
        let bytes = u64::from(bytes);
        match req {
            CommunityRequest::Ids {
                scope: Scope::Discussion,
                ..
            } => {
                self.discussion_lists += 1;
                self.discussion_list_bytes += bytes;
            }
            CommunityRequest::Ids { .. } => {
                self.other_lists += 1;
                self.other_list_bytes += bytes;
            }
            CommunityRequest::Path { .. } => {
                self.paths += 1;
                self.path_bytes += bytes;
            }
            CommunityRequest::Thread { .. } => {
                self.threads += 1;
                self.thread_bytes += bytes;
            }
            CommunityRequest::Get { .. } => {
                self.gets += 1;
                self.get_bytes += bytes;
                if let CommunityResponse::Records { records, .. } = answer {
                    self.records += records.len() as u64;
                    for obj in records {
                        let reply = matches!(
                            obj.stored_payload(),
                            Ok(Payload::Community(record)) if record.body.kind() == "reply"
                        );
                        if reply {
                            self.replies += 1;
                            self.reply_bytes += obj.payload_bytes().len() as u64;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// What one round of pulling did, over every community and peer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pulled {
    /// Records peers listed.
    pub listed: usize,
    /// Records asked for, because this node lacked them.
    pub fetched: usize,
    /// Records stored, those woken from waiting among them.
    pub stored: usize,
    /// Times a peer's epoch was new, so its list began from the start.
    pub new_epochs: usize,
    /// Pulls made of a peer: a connection to it was asked for. One that a
    /// pause stopped before that isn't one.
    pub pulls: usize,
    /// Pulls that stopped on an error, such as a peer out of reach.
    pub failed: usize,
    /// Of those that failed, the ones that stopped on a wait that ran out:
    /// the peer's endpoint didn't connect within it, or a request had no
    /// answer within it. The others are a busy peer, a refusal or a
    /// connection that broke.
    pub timed_out: usize,
    /// The peer of each pull that timed out. A node does nothing with
    /// them; a harness that switched nodes off counts their pulls apart.
    pub timed_out_of: Vec<EndpointId>,
    /// Records listed that weren't fetched and that the cursor moved past
    /// (ADR 0049, 6.0f): discussion outside the horizon or with no room,
    /// and what waited out its 20 minutes from that peer.
    pub passed_by: usize,
    /// Pages of `path` read.
    pub path_pages: usize,
    /// Records that came and weren't what the peer's list said of them:
    /// bad data from that peer.
    pub false_hints: usize,
    /// Tombstones kept from signed deletes of records this node doesn't
    /// hold (ADR 0049, 6.0g).
    pub tombstones: usize,
}

/// What the owner is told when a record of her own finds no room: what the
/// community holds is hers or essential (ADR 0047, amended 2026-12-11).
/// Copies and others' ordinary records already went for it.
pub(crate) const NO_ROOM_FOR_OWN: &str = "no room for it: this community's share holds only your own \
     posts and records it can't do without; raise its budget";
/// Most pulls served at once, from everyone together. Viewing endpoints are
/// new keys, so a limit per key would hold nobody back.
const MAX_SERVED: usize = 16;
/// Most requests in one connection: a pull's 10 `ids` pages, the `get`s for
/// 10,000 records, and the dependencies they wait for.
const MAX_REQUESTS: usize = 256;
/// Longest one request may take, or a connection may sit idle.
const STREAM_TIMEOUT: Duration = Duration::from_secs(20);
/// How long Kim waits for one answer.
const PULL_WAIT: Duration = Duration::from_secs(20);
/// Largest answer Kim takes. A `get` page holds at least one record, even
/// one past `MAX_GET_PAGE_BYTES`.
const MAX_ANSWER_FRAME: u32 = 2 * MAX_GET_PAGE_BYTES as u32;
/// Most `path` pages in one pull of a community from one peer, whatever
/// number of replies they're for (ADR 0049, 6.0e).
const MAX_PATH_PAGES: usize = 10;
/// Most `ids` pages in one pull of a community from one peer, so a busy one
/// can't take all of the node's sync time (§2.4).
const MAX_PAGES: usize = 10;
/// Community files fetched at once, on the whole node (ADR 0047 §4.5).
const MAX_FILES_AT_ONCE: usize = 2;
/// How often a community's fetch checks that its subscription is active.
const INACTIVE_CHECK: Duration = Duration::from_secs(1);
/// Candidates one place of a round tries before it's given up (ADR 0047
/// §4.2: a busy or absent node gives its place to the next).
const MAX_ATTEMPTS: usize = 3;
/// How often subscribed communities are pulled. Stage 4 measures the
/// cadence.
const PULL_EVERY: Duration = Duration::from_secs(3 * 60);

/// Answers `osp/community/0` on the media endpoint.
#[derive(Clone)]
pub(crate) struct CommunityProtocol {
    core: Arc<Core>,
    served: Arc<Semaphore>,
    /// Endpoints with a `deliver` being answered: one at a time from each.
    delivering: OneAtATime,
    /// The key of the endpoint this answers on, which signs its day
    /// assignments (ADR 0048 §5.1): the media endpoint's. None on a host
    /// circuit, whose key no profile binds, so work there credits nobody
    /// for now (a stated, temporary limit).
    signing: Option<iroh::SecretKey>,
}

impl CommunityProtocol {
    pub fn new(core: Arc<Core>, signing: Option<iroh::SecretKey>) -> Self {
        Self {
            core,
            served: Arc::new(Semaphore::new(MAX_SERVED)),
            delivering: OneAtATime::default(),
            signing,
        }
    }
}

impl std::fmt::Debug for CommunityProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CommunityProtocol")
    }
}

impl ProtocolHandler for CommunityProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let permit = self.served.clone().try_acquire_owned();
        for _ in 0..MAX_REQUESTS {
            let Ok(Ok((mut send, mut recv))) =
                tokio::time::timeout(STREAM_TIMEOUT, conn.accept_bi()).await
            else {
                return Ok(());
            };
            let answered = tokio::time::timeout(STREAM_TIMEOUT, async {
                let resp = match &permit {
                    Ok(_) => {
                        let req: CommunityRequest =
                            read_frame_max(&mut recv, MAX_REQUEST_LEN).await?;
                        #[cfg(feature = "sim")]
                        have_answer_delay(&req).await;
                        let asker = conn.remote_id();
                        // A second delivery at once from one endpoint is
                        // busy: a temporary failure, tried again later.
                        let _one = match &req {
                            CommunityRequest::Deliver { .. } => Some(self.delivering.enter(asker)),
                            _ => None,
                        };
                        match (_one, &req) {
                            (Some(None), _) => {
                                self.core.community_diag.refused_request();
                                CommunityResponse::Error {
                                    message: crate::social::BUSY.to_string(),
                                }
                            }
                            (_, CommunityRequest::Worker { community, day }) => match &self.signing
                            {
                                Some(key) => self.core.answer_worker(community, *day, key, &asker),
                                None => Err(anyhow!(
                                    "this endpoint isn't bound to anyone: its work credits nobody"
                                )),
                            }
                            .unwrap_or_else(|e| CommunityResponse::Error {
                                message: format!("{e:#}"),
                            }),
                            _ => self
                                .core
                                .answer_community(&req, &asker)
                                .unwrap_or_else(|e| CommunityResponse::Error {
                                    message: format!("{e:#}"),
                                }),
                        }
                    }
                    Err(_) => {
                        self.core.community_diag.refused_request();
                        CommunityResponse::Error {
                            message: crate::social::BUSY.to_string(),
                        }
                    }
                };
                write_frame(&mut send, &resp).await?;
                send.finish()?;
                anyhow::Ok(permit.is_ok())
            })
            .await;
            if !matches!(answered, Ok(Ok(true))) {
                break;
            }
        }
        // Wait for the last answer to be read.
        let _ = tokio::time::timeout(STREAM_TIMEOUT, conn.closed()).await;
        Ok(())
    }
}

/// Who's being answered now, by endpoint: one at a time from each.
#[derive(Clone, Default)]
pub(crate) struct OneAtATime(Arc<std::sync::Mutex<HashSet<EndpointId>>>);

/// Held while one endpoint's request is answered.
pub(crate) struct Turn(OneAtATime, EndpointId);

impl OneAtATime {
    /// Its turn, or None if one of its requests is being answered already.
    pub(crate) fn enter(&self, who: EndpointId) -> Option<Turn> {
        let mut now = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        now.insert(who).then(|| Turn(self.clone(), who))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        (self.0)
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.1);
    }
}

impl Core {
    /// `osp community fixture` (ADR 0045 §2.5): signs a test community's
    /// founding record with the node's identity, stores it through the
    /// checking path and subscribes to the community.
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn found_fixture(
        &self,
        name: String,
        members: Vec<iroh::PublicKey>,
    ) -> Result<CommunityId> {
        use osp_proto::community::FixtureFounding;
        let founding = self.signer.sign(&Payload::Community(CommunityRecord {
            actor: self.signer.identity(),
            published: rfc3339_from_ms(now_ms() as u64),
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name,
                members,
                rules: String::new(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        }))?;
        match self.receive_community(&founding, None)? {
            Received::Stored { .. } | Received::Had => {}
            other => bail!("the founding record wasn't stored: {other:?}"),
        }
        let id = CommunityId::of_founding(founding.id());
        self.activate_subscription(&id, &self.subscribing())?;
        info!(%id, "made a test community");
        Ok(id)
    }

    /// Imports the file at `path` for `community`, held as its author's
    /// node holds a post's files: see `Node::import_community_file`.
    #[cfg(feature = "community-fixtures")]
    pub(crate) async fn import_community_file(
        &self,
        community: &CommunityId,
        path: &std::path::Path,
    ) -> Result<osp_proto::community::CommunityMedia> {
        let (blob, size) = self
            .store
            .import(path, BlobHold::to_post(community))
            .await?;
        self.store
            .hold_if_complete(&blob, BlobHold::community(community))
            .await?;
        Ok(osp_proto::community::CommunityMedia { blob, size })
    }

    /// Signs a test note in `community` as the node's owner, naming
    /// `media`: see `Node::post_community_note`.
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn post_community_note(
        &self,
        community: &CommunityId,
        text: &str,
        media: Vec<osp_proto::community::CommunityMedia>,
    ) -> Result<ObjectId> {
        let body = CommunityBody::FixtureNote(osp_proto::community::FixtureNote {
            content: text.into(),
            media,
        });
        self.sign_community(community, body)
    }

    /// Runs a community record through the checking path (ADR 0045 §2.3),
    /// as from `from`, or from the owner if none. Its signature is checked
    /// as any received object's, with the key's revocation.
    pub(crate) fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
    ) -> Result<Received> {
        self.receive_community_as(obj, from, None)
    }

    /// `receive_community`, for a record that came in answer to the
    /// logged `request` (the standing event log, ADR 0048 §5.6).
    pub(crate) fn receive_community_as(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
        request: Option<u64>,
    ) -> Result<Received> {
        self.receive_community_beside(obj, None, from, request)
    }

    /// `receive_community_as`, with what came beside the record: a
    /// placement's post (ADR 0049, 6.1), checked with it, taken only with
    /// it, and counted in its room; or a reply's text (6.2).
    pub(crate) fn receive_community_beside(
        &self,
        obj: &SignedObject,
        beside: Option<&Came>,
        from: Option<EndpointId>,
        request: Option<u64>,
    ) -> Result<Received> {
        let received = self.receive_community_unlogged(obj, beside, from);
        if let Some(peer) = from {
            self.log_came(request, peer, obj, &received);
        }
        received
    }

    fn receive_community_unlogged(
        &self,
        obj: &SignedObject,
        came: Option<&Came>,
        from: Option<EndpointId>,
    ) -> Result<Received> {
        // A delete takes the own holds of the post it names only if it's by
        // the post's author: who that is, read before the delete is stored.
        let deleted_by_author = match obj.stored_payload() {
            Ok(Payload::Community(record)) => match record.deletes() {
                Some(target) => (self.db.community_record_actor(&target)? == Some(record.actor))
                    .then_some(target),
                None => None,
            },
            _ => None,
        };
        // Every record, the owner's own too, comes in only within its
        // community's room (§4.5), taken before it's checked; anything
        // removed for it goes only once it has passed its checks.
        let beside = match came {
            Some(came) => came.bytes()?,
            None => 0,
        };
        let gate = self.gate(obj, beside, from.is_none())?;
        let admitted = self.db.receive_admitted_with(
            obj,
            came,
            from,
            now_ms(),
            |o| self.verify_received(o),
            gate.admission().as_ref(),
        );
        // A peer's declaration is discussion's too: it's taken only as
        // the evidence of a reply waiting here (change 8). Filed with
        // membership's records, one that found no room marked the
        // community behind, and every list started again.
        let discussion = matches!(
            obj.stored_payload(),
            Ok(Payload::Community(record))
                if record.body.scope() == KindScope::Is(Scope::Discussion)
                    || (from.is_some() && matches!(record.body, CommunityBody::Participation(_)))
        );
        self.settle(&gate, &admitted, discussion)?;
        let received = admitted?.received;
        // A delete, a post's withdrawal, or records woken by one, may
        // leave a file no live record of the community uses: its hold
        // goes at once (§4.3; ADR 0049, 6.3).
        if let Received::Stored { woke } = received
            && let Ok(Payload::Community(record)) = obj.stored_payload()
            && (record.deletes().is_some()
                || matches!(record.body, CommunityBody::PlacementWithdrawal(_))
                || woke > 0)
        {
            let freed = self
                .db
                .release_unused_community_files(&record.community_of(obj.id()))?;
            self.letting_go
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(freed);
        }
        if let Received::Stored { .. } = received
            && let Ok(Payload::Community(record)) = obj.stored_payload()
        {
            self.own_post_files(obj.id(), &record, from, deleted_by_author)?;
            // A record of an author's, come from a peer: she's back (part F).
            if from.is_some()
                && let Some(back) = osp_proto::parse_rfc3339_ms(&record.published)
            {
                self.author_back(&record.actor, back)?;
            }
        }
        Ok(received)
    }

    /// The author's own files (ADR 0047, amended 2026-12-10): a post
    /// written through this node, not received from a peer, holds the files
    /// of it the node has as its own; its author's delete, however it came,
    /// lets them go.
    fn own_post_files(
        &self,
        id: ObjectId,
        record: &CommunityRecord,
        from: Option<EndpointId>,
        deleted_by_author: Option<ObjectId>,
    ) -> Result<()> {
        let community = record.community_of(id);
        let now = now_ms();
        if let Some(post) = deleted_by_author {
            let (released, freed) = self.db.release_own_post_files(&post)?;
            for blob in released {
                self.record(|| {
                    Ok(CommunityDecision::OwnLetGo {
                        community,
                        blob,
                        post,
                        at_ms: now,
                    })
                });
            }
            self.letting_go
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(freed);
            return Ok(());
        }
        if from.is_some() || record.deletes().is_some() {
            return Ok(());
        }
        let blobs: Vec<osp_proto::BlobHash> = record.media().iter().map(|m| m.blob).collect();
        if blobs.is_empty() {
            return Ok(());
        }
        for blob in self.db.hold_own_post_files(&id, &community, &blobs)? {
            self.record(|| {
                Ok(CommunityDecision::OwnKept {
                    community,
                    blob,
                    post: id,
                    at_ms: now,
                })
            });
            // Announced once to the author's peers (ADR 0047, amended
            // 2026-12-13).
            self.queue_own_announce(&community, &blob)?;
        }
        Ok(())
    }

    /// One answer on `osp/community/0`. Asking is never a relationship:
    /// an introduction notes `asker`, and only as a potential peer (ADR
    /// 0047 §4.2). So does a request for referrals, at a node short of
    /// leads (`take_asker`). Both come from the asker's community media
    /// endpoint. Nothing asked from a viewing endpoint notes anyone.
    pub(crate) fn answer_community(
        &self,
        req: &CommunityRequest,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        let began = Instant::now();
        let answered = self.answer_community_unmeasured(req, asker);
        let kind = match req {
            CommunityRequest::Ids { .. }
            | CommunityRequest::Path { .. }
            | CommunityRequest::Thread { .. } => PhaseKind::ServeIds,
            CommunityRequest::Get { .. } => PhaseKind::ServeGet,
            _ => PhaseKind::ServeOther,
        };
        self.community_diag.phase(kind, began.elapsed());
        let resp = answered?;
        let traffic = &self.store.traffic;
        let size = || serde_json::to_vec(&resp).map_or(0, |v| v.len());
        match &resp {
            CommunityResponse::Have { .. } => traffic.have(size()),
            CommunityResponse::Records { records, beside } => {
                let bytes: usize = records
                    .iter()
                    .chain(beside.iter().filter_map(|b| b.delete.as_ref()))
                    .chain(beside.iter().filter_map(|b| b.withdrawal.as_ref()))
                    .chain(beside.iter().filter_map(|b| b.post.as_ref()))
                    .map(|r| serde_json::to_vec(r).map_or(0, |v| v.len()))
                    .sum::<usize>()
                    + beside
                        .iter()
                        .filter_map(|b| b.text.as_ref())
                        .map(|t| t.bytes())
                        .sum::<usize>();
                traffic.records(bytes, records.len());
            }
            CommunityResponse::Ids { .. } | CommunityResponse::Peers { .. } => {
                traffic.records(size(), 0)
            }
            CommunityResponse::Profiles { .. } => traffic.profiles(size()),
            _ => {}
        }
        Ok(resp)
    }

    /// The date `community`'s discussion is listed after on this node, its
    /// horizon, if it has one (ADR 0049, 6.0c): 30 days before the node
    /// first listed it, moved forward when discussion gave room and back
    /// when room was given, and none on a founder's node
    /// (`Db::discussion_since`). A test may set one in memory, which is
    /// read first.
    pub(crate) fn discussion_since(&self, community: &CommunityId) -> Option<i64> {
        let set = self
            .community_room
            .horizons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(community)
            .copied();
        if set.is_some() {
            return set;
        }
        self.db
            .discussion_since(community, &self.signer.identity(), now_ms())
            .unwrap_or_else(|e| {
                tracing::warn!(%community, "discussion's horizon can't be read: {e:#}");
                None
            })
    }

    /// Whether this node answers `asker` for its communities' records and
    /// files: anyone, unless `osp-sim` has it serve only some nodes
    /// (`SimSettings::serve_only_to`, part 7's circle).
    fn serves(&self, asker: &EndpointId) -> bool {
        #[cfg(feature = "sim")]
        if let Some(only) = &self.sim.serve_only_to {
            return only
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .any(|place| place.carries(asker));
        }
        let _ = asker;
        true
    }

    /// The owner, if `osp-sim` has this node serve its owner's records
    /// alone (`SimSettings::serve_own_only`, part 7's Sam).
    fn own_only(&self) -> Option<iroh::PublicKey> {
        self.sim.serve_own_only.then(|| self.signer.identity())
    }

    fn answer_community_unmeasured(
        &self,
        req: &CommunityRequest,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        match req {
            CommunityRequest::Peers { community } => {
                let now = now_ms();
                let peers = self.db.referrals_for(community, asker, now)?;
                // A node short of leads takes the asker as one (amended
                // 2026-12-23). The answer is the one it had:
                // a lead is named nobody.
                if self.sim.take_askers
                    && let Err(e) = self.take_asker(community, asker, now)
                {
                    debug!("taking an asker as a lead: {e:#}");
                }
                Ok(CommunityResponse::Peers { peers })
            }
            CommunityRequest::Have { community, blobs } => {
                ensure!(
                    blobs.len() <= MAX_HAVE_BLOBS,
                    "ask about at most {MAX_HAVE_BLOBS} files at once"
                );
                if !self.serves(asker) || self.sim.serve_own_only {
                    return Ok(CommunityResponse::Have { blobs: Vec::new() });
                }
                let mut held = self.db.holds_for_community(community, blobs)?;
                // An established peer's question about new posts' files
                // this node lacks: noted, to tell it first (ADR 0047,
                // amended 2026-12-13, item 9).
                if let Err(e) = self.note_question(community, blobs, &held, asker) {
                    debug!("noting a question: {e:#}");
                }
                if let Some(claims) = &self.sim.false_claims {
                    let lies: Vec<_> = blobs
                        .iter()
                        .filter(|b| !held.contains(b) && (claims.0)(community, b))
                        .copied()
                        .collect();
                    held.extend(lies);
                }
                Ok(CommunityResponse::Have { blobs: held })
            }
            CommunityRequest::Deliver { community, record } => {
                self.answer_deliver(community, record, asker)
            }
            // Answered with the endpoint's key, in `accept`.
            CommunityRequest::Worker { .. } => bail!("asked on an endpoint that can't sign"),
            CommunityRequest::Profiles {
                community,
                authors,
                from,
            } => self.answer_profiles(community, authors, from, asker),
            CommunityRequest::Announce {
                community,
                blobs,
                from,
            } => self.answer_announce(community, blobs, from, asker),
            CommunityRequest::Introduce { community } => {
                let taken = self.db.add_introduction(community, asker, now_ms())?;
                self.community_diag.introduction(asker, taken);
                debug!(?taken, "an introduction for {}", community.fmt_short());
                Ok(CommunityResponse::Introduced {
                    outcome: Some(introduction_outcome(taken)),
                })
            }
            CommunityRequest::Ids {
                community,
                scope,
                after,
                epoch,
                since_ms,
            } => {
                let mine = self.db.community_epoch()?;
                if !self.serves(asker) {
                    return Ok(CommunityResponse::Ids {
                        epoch: mine,
                        records: Vec::new(),
                        more: false,
                    });
                }
                let after = if *epoch == mine { *after } else { 0 };
                let owner = self.own_only();
                let mut records = self.db.community_ids_by(
                    community,
                    *scope,
                    after,
                    MAX_IDS_PAGE + 1,
                    owner.as_ref(),
                    *since_ms,
                )?;
                let more = records.len() > MAX_IDS_PAGE;
                records.truncate(MAX_IDS_PAGE);
                // Some node has read this one's list of the community's
                // posts to its end: an author's node signs a placement
                // only where a witness could see it (ADR 0049, 6.1). The
                // time is kept, and nothing of who asked.
                if *scope == Scope::Content
                    && !more
                    && let Err(e) = self.db.list_served(community, now_ms())
                {
                    debug!("noting that a list was read: {e:#}");
                }
                Ok(CommunityResponse::Ids {
                    epoch: mine,
                    records,
                    more,
                })
            }
            // The records above one in its thread, and one thread's
            // records (ADR 0049, 6.0f): lists, answered as `ids` is and
            // under the limits it has. A node that serves only its
            // owner's records (`osp-sim`) lists neither.
            CommunityRequest::Path { community, record } => {
                let epoch = self.db.community_epoch()?;
                let (records, more) = match self.serves(asker) && !self.sim.serve_own_only {
                    true => self.db.community_path(community, record, MAX_THREAD_PAGE)?,
                    false => (Vec::new(), false),
                };
                Ok(CommunityResponse::Ids {
                    epoch,
                    records,
                    more,
                })
            }
            CommunityRequest::Thread {
                community,
                thread,
                after,
            } => {
                let epoch = self.db.community_epoch()?;
                let mut records = match self.serves(asker) && !self.sim.serve_own_only {
                    true => {
                        self.db
                            .community_thread(community, thread, *after, MAX_THREAD_PAGE + 1)?
                    }
                    false => Vec::new(),
                };
                let more = records.len() > MAX_THREAD_PAGE;
                records.truncate(MAX_THREAD_PAGE);
                Ok(CommunityResponse::Ids {
                    epoch,
                    records,
                    more,
                })
            }
            CommunityRequest::Get { community, ids } => {
                ensure!(
                    ids.len() <= MAX_GET_IDS,
                    "ask for at most {MAX_GET_IDS} records at once"
                );
                if !self.serves(asker) {
                    return Ok(CommunityResponse::Records {
                        records: Vec::new(),
                        beside: Vec::new(),
                    });
                }
                let owner = self.own_only();
                let mut records = Vec::new();
                let mut beside = Vec::new();
                let mut bytes = 0;
                for id in ids {
                    let Some(obj) = self.db.community_servable(community, id)? else {
                        continue;
                    };
                    if let Some(owner) = &owner
                        && self.db.community_record_actor(id)?.as_ref() != Some(owner)
                    {
                        continue;
                    }
                    // A deleted structure record goes with its delete, so
                    // the asking node takes both together (ADR 0049, 6.0g).
                    let delete = self.db.community_delete_beside(community, id)?;
                    // A placement goes with its post (6.1): the asking
                    // node takes neither without the other.
                    let post = self.db.community_post_beside(id)?;
                    // A reply held live goes with its text and salt
                    // (6.2). A deleted one has neither here.
                    let text = self.db.community_text_beside(id)?;
                    // A placement its author took out goes with her
                    // withdrawal (6.3): it has no post here, and the
                    // asking node takes it only if it can tell why.
                    let withdrawal = self.db.community_withdrawal_beside(community, id)?;
                    let mut size = serde_json::to_vec(&obj)?.len();
                    for with in [&delete, &post, &withdrawal].into_iter().flatten() {
                        size += serde_json::to_vec(with)?.len();
                    }
                    size += text.as_ref().map_or(0, |t| t.bytes());
                    if !records.is_empty() && bytes + size > MAX_GET_PAGE_BYTES {
                        break;
                    }
                    bytes += size;
                    records.push(obj);
                    if delete.is_some() || post.is_some() || text.is_some() || withdrawal.is_some()
                    {
                        beside.push(Beside {
                            record: *id,
                            delete,
                            post,
                            text,
                            withdrawal,
                        });
                    }
                }
                // `osp-sim`'s pushy peer: its founding record, unasked.
                if self.sim.send_unasked
                    && !ids.contains(&community.founding())
                    && let Some(founding) = self
                        .db
                        .community_servable(community, &community.founding())?
                {
                    records.push(founding);
                }
                Ok(CommunityResponse::Records { records, beside })
            }
        }
    }

    /// Pulls every active subscription from each peer it's pulled from, one
    /// round, one at a time (ADR 0045 §2.4). Records waiting too long are
    /// let go first, so they can be fetched again. A subscription being
    /// checked gets nothing here: its contacts are asked, and its 10
    /// minutes ended, by the checks' scheduler (`community_checks`).
    pub(crate) async fn pull_communities(&self) -> Result<Pulled> {
        let _one = self.pulling_communities.lock().await;
        let round = Instant::now();
        // Each community's pull, for part 5's mark, while the standing
        // event log is on (ADR 0048 §5.6); a round a restart cuts short
        // logs nothing.
        let mut record = RoundRecord::begin(self.db.standing_log());
        let pulled = self.pull_communities_phases(record.as_mut()).await;
        self.community_diag.phase(PhaseKind::Round, round.elapsed());
        if let Some(record) = record {
            self.db.standing_log().push(|| record.event(pulled.is_ok()));
        }
        pulled
    }

    /// `pull_communities`, each phase timed, and each community's pull and
    /// the worker questions in `record`, if there is one.
    async fn pull_communities_phases(
        &self,
        mut record: Option<&mut RoundRecord>,
    ) -> Result<Pulled> {
        let mut timer = Timer::new(&self.community_diag);
        // The node's own running time, for ADR 0051's deferrals.
        self.db.advance_online(now_ms())?;
        let expired = self.db.expire_community_pending(now_ms())?;
        if expired > 0 {
            debug!("{expired} community records waited too long and were let go");
        }
        // Nothing here for a subscription being checked: its contacts are
        // asked by the checks' own scheduler (`community_checks`), so one
        // that doesn't answer holds up no community's pull.
        let mut freed = std::mem::take(
            &mut *self
                .letting_go
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        // Files imported to post a day ago that no post took (ADR 0047,
        // amended 2026-12-17).
        let unposted = self.db.expire_to_post(now_ms())?;
        if !unposted.is_empty() {
            info!(
                "{} files imported to post a day ago were never posted: let go",
                unposted.len()
            );
        }
        freed.extend(unposted);
        self.store.let_go(&freed).await;
        timer.lap(PhaseKind::Expire);
        // The owner's limits first, at once (§4.4).
        self.fit_community_room().await?;
        // Then a subscription this node paused for room, if its room has
        // returned (amended 2026-12-17).
        self.resume_for_room(now_ms())?;
        timer.lap(PhaseKind::FitRoom);
        // Authors with no post here any more: their profiles go.
        self.db.prune_community_authors()?;
        let forgotten = self.db.forget_quiet_peers(now_ms())?;
        if forgotten > 0 {
            debug!("{forgotten} community peers served nothing checked for 14 days");
        }
        // Nodes worked with 90 days ago or more, so the record that a node
        // short of leads tries from is bounded whether or not it credits
        // anyone again (amended 2026-12-22, "what is kept").
        self.db.forget_old_partners(now_ms())?;
        // And what's kept of the anchors a node took or left alone, 30 days
        // on, whether or not it ever takes one again.
        self.db.forget_old_anchors(now_ms())?;
        timer.lap(PhaseKind::ForgetQuiet);
        let mut pulled = Pulled::default();
        let mut active: Vec<CommunityId> = self
            .db
            .subscriptions()?
            .into_iter()
            .filter(|s| s.state == SubscriptionState::Active)
            .map(|s| s.community)
            .collect();
        // A different community first each round, so the node's tries for
        // the day are shared among them in turn.
        if !active.is_empty() {
            let round = (now_ms() / PULL_EVERY.as_millis() as i64).max(0) as usize;
            let first = round % active.len();
            active.rotate_left(first);
        }
        if let Some(r) = record.as_deref_mut() {
            r.active(&active);
        }
        // The round's time for questions about files the owner opened,
        // shared by the communities in turn, so they never hold up the
        // other communities or the fetches for long (amended 2026-12-17).
        let mut opened_time = crate::community_opened::OPENED_TIME;
        for community in &active {
            // Short of leads, it takes a contact its owner gave or a node
            // it worked with as a lead, for this round to try (amended
            // 2026-12-22, part 4).
            self.leads_round(community)?;
            let began = record.is_some().then(|| (Instant::now(), pulled.clone()));
            let answered = self.pull_places(community, &mut pulled).await;
            if let (Some(r), Some((began, before))) = (record.as_deref_mut(), began) {
                r.pulled(*community, began, answered.is_ok(), &before, &pulled);
            }
            let answered = answered?;
            // Files that missed every announcement, asked about from one
            // of the peers just pulled (ADR 0047, amended 2026-12-13, item
            // 9).
            if let Err(e) = self.recovery_round(community, &answered).await {
                debug!("recovery: {e:#}");
            }
            // The files the owner opened that only their authors' nodes
            // are known to hold, asked about of some peers before the
            // fetches fall back to them (ADR 0047, amended 2026-12-17).
            if let Err(e) = self
                .opened_round(community, &answered, &mut opened_time)
                .await
            {
                debug!("asking about opened files: {e:#}");
            }
            // The authors of posts it holds whose profile it lacks, asked
            // about from one of its peers (ADR 0047 item 5).
            if let Err(e) = self.ask_profiles(community).await {
                debug!("asking about authors' profiles: {e:#}");
            }
            timer.lap(PhaseKind::PullPlaces);
            // Nobody counts copies (ADR 0047, amended 2026-12-10): a
            // subscriber asks what peers hold only in a first fill.
            self.fill_survey(community).await?;
            timer.lap(PhaseKind::SurveyCopies);
            // One batch of its vouchers' walks a round, so a long walk
            // takes turns with sync and never crowds it out (ADR 0048,
            // "Issuer basis").
            let walked = self.walk_logged(community)?;
            if walked.decided > 0 {
                debug!(
                    community = %community.fmt_short(),
                    ?walked,
                    "walked membership vouchers"
                );
            }
            // Then the standing those verdicts, new links and the clock
            // changed, and nothing else (ADR 0048 §5.3).
            self.refresh_logged(community)?;
            // Whether the owner holds membership, noted for leaving later
            // after the vouchers that show it have gone.
            self.db
                .note_owner_held(community, &self.signer.identity(), now_ms())?;
            self.rejoin_if_due(community)?;
            // Its placements: those that wait for their receipts looked at
            // again, those unconfirmed for 72 hours no longer shown, and
            // the owner's own receipts signed (ADR 0049, 6.1).
            if let Err(e) = self.placements_round(community) {
                debug!("placements: {e:#}");
            }
            timer.lap(PhaseKind::Standing);
        }
        // Work waiting for its day's worker: its endpoints asked, on new
        // connections, at most hourly each (ADR 0048 §5.1). And this node's
        // own day workers, fixed before their day starts.
        self.db
            .fix_day_workers(|c| self.day_candidates(c), now_ms())?;
        let credited = if self.sim.ask_workers {
            let asking = record.is_some().then(Instant::now);
            let credited = self.ask_workers().await;
            if let (Some(r), Some(asking)) = (record, asking) {
                r.workers(asking.elapsed());
            }
            credited?
        } else {
            0
        };
        if credited > 0 {
            debug!(credited, "community work credited to its day's workers");
        }
        // Once a day, the owner's vouchers due, after the walks so its own
        // standing is as known as it can be (ADR 0048 §5.2).
        self.vouch_if_due(now_ms())?;
        // The owner's withdrawals from communities it left, pushed.
        self.deliver_withdrawals().await?;
        // Shares by what each community wants now; then each community's
        // wanted files in turn.
        let mut budget = self.community_budget(now_ms())?;
        timer.lap(PhaseKind::Owner);
        for community in &active {
            // Announcements that waited for their posts, now seen (ADR
            // 0047, amended 2026-12-13).
            if let Err(e) = self.take_unseen_now_seen(community) {
                debug!("taking announcements of posts now seen: {e:#}");
            }
            self.fetch_community_files(community, &mut budget).await?;
            // The files that came, and the owner's new posts' files,
            // announced once.
            if let Err(e) = self.announce_round(community).await {
                debug!("announcing: {e:#}");
            }
        }
        timer.lap(PhaseKind::FetchFiles);
        // Nothing runs in this lap since copy counting went; its place in
        // the diagnostics stays so saved runs read as before.
        timer.lap(PhaseKind::Releases);
        Ok(pulled)
    }

    /// One round of `community` (ADR 0047 §4.2): 3 places, one for a
    /// partner, one for a reachable peer not worked with, one for a
    /// potential peer due a try, each at random among its kind, but a
    /// potential peer that introduced itself or the owner added, not tried
    /// yet, ahead of those referrals brought (amended 2026-12-16). A place
    /// with no one of its kind goes to a reachable peer, and a busy or
    /// absent node gives its place to the next of its kind at once, up to
    /// `MAX_ATTEMPTS` a place. A peer that isn't carrying the community has
    /// no place but the third, after the potential peers, when it's due to
    /// be asked for the founding record again (amended 2026-12-22, part 2).
    /// Returns the reachable peers that answered, in turn, but for those
    /// not carrying it.
    async fn pull_places(
        &self,
        community: &CommunityId,
        pulled: &mut Pulled,
    ) -> Result<Vec<EndpointId>> {
        let now = now_ms();
        // Partners and other reachable peers, less any that didn't answer
        // in the last hour: a failed attempt waits as a potential peer's
        // tries do. Less any that answered busy lately, until their wait
        // ends (§4.2, busy peers).
        let mut reachable = self.db.reachable_ready(community, now)?;
        reachable.retain(|p| !self.waiting_for(p, BusyPath::Pull));
        let partners: Vec<EndpointId> = self
            .db
            .partners(community, now)?
            .into_iter()
            .map(|(node, _)| node)
            .filter(|node| reachable.contains(node))
            .collect();
        let unworked: Vec<EndpointId> = reachable
            .iter()
            .filter(|p| !partners.contains(p))
            .copied()
            .collect();
        let mut potential = self.db.potential_due(community, now)?;
        potential.retain(|p| !self.waiting_for(p, BusyPath::Try));
        // Those that introduced themselves or the owner added, not tried
        // yet, go first, oldest first; the rest at random (ADR 0047 §4.2,
        // amended 2026-12-16).
        let mut potential_order: Vec<EndpointId> = self
            .db
            .potential_first(community)?
            .into_iter()
            .filter(|p| potential.contains(p))
            .collect();
        potential_order.extend(shuffled(
            potential
                .iter()
                .filter(|p| !potential_order.contains(p))
                .copied()
                .collect(),
        ));
        // Then those not carrying the community due to be asked again: a
        // node trying to join comes before one that stopped. They're no
        // potential peers, so they draw on none of the node's tries.
        let mut rechecks = self.db.rechecks_due(community, now)?;
        rechecks.retain(|p| !self.waiting_for(p, BusyPath::Pull));
        potential_order.extend(shuffled(rechecks.clone()));
        // One peer's list is read again for the newcomers' talk that was
        // passed by, if there's room for it now (ADR 0049, 6.0f). Of its
        // kind that peer is asked first. It takes no place of its own: if
        // it can't be asked now, its list is read when it next is.
        let again = self.read_again_for_room(community)?;
        let again_first = |mut peers: Vec<EndpointId>| {
            // Stable: the others stay as they were.
            peers.sort_by_key(|peer| Some(*peer) != again);
            peers
        };
        let mut used = HashSet::new();
        let mut answered = false;
        let mut answered_by = Vec::new();
        let diag = &self.community_diag;
        let result = async {
            // First, the peers that announced a post not seen yet, within
            // the hour's limits (ADR 0047, amended 2026-12-13): an extra
            // pull each, not a place.
            for peer in self.announce.pulls_due(community) {
                if !reachable.contains(&peer) || !used.insert(peer) {
                    continue;
                }
                if !self.db.subscription_active(community)? {
                    return Ok(());
                }
                match self.pull_community(community, peer, pulled).await {
                    Ok(PullAnswer::Stopped) => return Ok(()),
                    Ok(answer) => {
                        self.note_not_busy(&peer);
                        self.db.note_answered(community, &peer)?;
                        diag.announce(AnnounceCount::PullsForwardAnswered, 1);
                        if answer == PullAnswer::NotCarrying {
                            self.note_not_carrying(community, &peer)?;
                        } else {
                            answered = true;
                            answered_by.push(peer);
                        }
                    }
                    Err(e) => {
                        pulled.failed += 1;
                        let busy = is_busy(&e);
                        if busy {
                            self.note_busy(peer, BusyPath::Pull);
                        } else {
                            self.db.note_unanswered(community, &peer, now_ms())?;
                        }
                        diag.announce(AnnounceCount::PullsForwardFailed, 1);
                    }
                }
            }
            for (ordered, place) in [
                (again_first(shuffled(partners)), PlaceKind::Partner),
                (again_first(shuffled(unworked)), PlaceKind::Unworked),
                (potential_order, PlaceKind::Potential),
            ] {
                let mut place = place;
                let mut candidates = ordered;
                candidates.retain(|p| !used.contains(p));
                if candidates.is_empty() {
                    place = PlaceKind::Fallback;
                    candidates = again_first(shuffled(reachable.clone()));
                    candidates.retain(|p| !used.contains(p));
                }
                let mut attempts = 0;
                // The node's tries for today are spent: no potential peer is
                // tried, but a recheck is no try and still goes.
                let mut no_tries = false;
                for peer in candidates {
                    let is_try = potential.contains(&peer);
                    if is_try && no_tries {
                        continue;
                    }
                    if attempts == MAX_ATTEMPTS {
                        break;
                    }
                    if !self.db.subscription_active(community)? {
                        return Ok(());
                    }
                    used.insert(peer);
                    if is_try && !self.db.note_try(community, &peer, now_ms())? {
                        diag.try_(community, &peer, Try::NoneLeft);
                        debug!("the node's tries for today are used up");
                        no_tries = true;
                        continue;
                    }
                    attempts += 1;
                    if is_try {
                        diag.try_(community, &peer, Try::Attempted);
                    }
                    if rechecks.contains(&peer) {
                        self.db.note_recheck(community, &peer, now_ms())?;
                        diag.recheck();
                    }
                    diag.place(place, PlaceOutcome::Attempt);
                    let before = pulled.stored;
                    let done = self.pull_community(community, peer, pulled).await;
                    // A pause stopped it: nothing is made of the peer, and
                    // nobody else is asked.
                    if matches!(done, Ok(PullAnswer::Stopped)) {
                        return Ok(());
                    }
                    diag.place(
                        place,
                        match &done {
                            Ok(_) => PlaceOutcome::Answered {
                                records: pulled.stored - before,
                            },
                            Err(_) => PlaceOutcome::Failed,
                        },
                    );
                    let failure = match &done {
                        Ok(PullAnswer::Served) => None,
                        Ok(_) => Some(TryFailure::Unserved),
                        Err(e) if is_busy(e) => Some(TryFailure::Busy),
                        Err(e) => Some(match e.downcast_ref::<ConnectFailure>() {
                            Some(ConnectFailure::TimedOut) => TryFailure::ConnectTimeout,
                            Some(ConnectFailure::Errored) => TryFailure::ConnectError,
                            None => TryFailure::RequestFailed,
                        }),
                    };
                    if is_try {
                        diag.try_(community, &peer, failure.map_or(Try::Served, Try::Failed));
                    }
                    match done {
                        Ok(answer) => {
                            self.note_not_busy(&peer);
                            if !is_try {
                                self.db.note_answered(community, &peer)?;
                            }
                            match answer {
                                PullAnswer::NotCarrying => {
                                    self.note_not_carrying(community, &peer)?;
                                }
                                PullAnswer::Stopped => {}
                                PullAnswer::Served | PullAnswer::Unserved => {
                                    answered = true;
                                    if !is_try {
                                        answered_by.push(peer);
                                    } else if answer == PullAnswer::Unserved {
                                        self.try_failed(community, &peer, false)?;
                                    }
                                }
                            }
                            break;
                        }
                        Err(e) => {
                            pulled.failed += 1;
                            // Busy isn't unanswered: the peer waits out its
                            // delay instead of the hour (§4.2, busy peers).
                            let busy = is_busy(&e);
                            if busy {
                                let path = if is_try {
                                    BusyPath::Try
                                } else {
                                    BusyPath::Pull
                                };
                                self.note_busy(peer, path);
                            }
                            if is_try {
                                self.try_failed(community, &peer, busy)?;
                            } else if !busy {
                                self.db.note_unanswered(community, &peer, now_ms())?;
                            }
                            debug!(
                                "pulling community {} from {} stopped: {e:#}",
                                community.fmt_short(),
                                peer.fmt_short()
                            );
                        }
                    }
                }
            }
            anyhow::Ok(())
        }
        .await;
        // A community catching up shows as unavailable while none of its
        // peers answers (§4.5): one that isn't carrying it can't bring it.
        crate::community_copies::mark(&self.community_room.unanswered, community, !answered);
        result.map(|()| answered_by)
    }

    /// Notes that `peer` answered without `community`'s founding record: it
    /// isn't carrying the community, or is dropped if it was a potential
    /// peer (ADR 0047, amended 2026-12-22, part 2).
    pub(crate) fn note_not_carrying(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
    ) -> Result<()> {
        if let Some(sign) = self.db.note_not_carrying(community, peer, now_ms())? {
            self.community_diag.sign(community, peer, sign);
            debug!(
                ?sign,
                "{} doesn't carry community {}",
                peer.fmt_short(),
                community.fmt_short()
            );
        }
        Ok(())
    }

    /// Notes a failed try of the potential peer `peer`, `busy` if it
    /// answered busy, and counts what became of it if it was its last.
    pub(crate) fn try_failed(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        busy: bool,
    ) -> Result<()> {
        let now = now_ms();
        match self.db.note_try_failed(community, peer, busy, now)? {
            Some(TriesOut::Excluded) => self.community_diag.excluded(community, peer, now),
            Some(TriesOut::Dropped) => self.community_diag.dropped(community, peer),
            None => {}
        }
        Ok(())
    }

    /// Fetches files live records of `community` use that this node doesn't
    /// hold for it (ADR 0047 §4.3), at most `MAX_FILES_AT_ONCE` at once for
    /// the whole node, as rounds take the communities in turn: those
    /// `files_to_distribute` picks, within its share of `budget`. One
    /// already here for another reason is only held for the community too.
    /// Each comes from the community's reachable peers, one at a time,
    /// known holders first and a few peers nothing current is known of
    /// after them
    /// (`rank_sources`, ADR 0047 §4.4, amended 2026-12-07), then the
    /// nodes of its authors, whatever is known of them
    /// (amended 2026-12-13, second, part 2), and is checked against its
    /// hash; if the subscription is paused or ended meanwhile,
    /// the fetch is cancelled.
    async fn fetch_community_files(
        &self,
        community: &CommunityId,
        budget: &mut crate::community_copies::Budget,
    ) -> Result<()> {
        if !self.db.subscription_active(community)? {
            return Ok(());
        }
        let hold = BlobHold::community(community);
        let mut fetches = Vec::new();
        let diag = &self.community_diag;
        for (f, room_for) in self
            .files_to_distribute(community, budget, MAX_FILES_AT_ONCE)
            .await?
        {
            let (blob, size) = (f.blob, f.size);
            diag.fetch(Fetch::Picked);
            let log = self.db.standing_log();
            if self.store.hold_if_complete(&blob, hold).await? {
                // Here already, for another reason: all of it takes room
                // now (ADR 0047, amended 2026-12-11: when copies go).
                if let Some(mut room) = room_for {
                    self.make_room(community, &mut room, size);
                }
                self.drop_part(&blob);
                self.db.note_community_fetched(community, &blob, now_ms())?;
                self.note_came(community, &blob)?;
                self.queue_announce(community, &blob)?;
                diag.fetch(Fetch::AlreadyHeld);
                log.push(|| crate::standing_events::StandingEvent::FileAsked {
                    community: *community,
                    blob,
                    held_before: true,
                    peers: Vec::new(),
                    at_ms: now_ms(),
                });
                continue;
            }
            let ready = self.db.reachable_ready(community, now_ms())?;
            if ready.is_empty() {
                log.push(|| crate::standing_events::StandingEvent::FileAsked {
                    community: *community,
                    blob,
                    held_before: false,
                    peers: Vec::new(),
                    at_ms: now_ms(),
                });
                diag.fetch(Fetch::NoPeers);
                break;
            }
            // Known holders first, then a few peers to find out about
            // (ADR 0047 §4.4, amended 2026-12-07); none that answered busy
            // lately, till its delay ends (§4.2, busy peers).
            let now = now_ms();
            let evidence = self.db.source_evidence(community, &blob, now)?;
            // The nodes of its authors are its fallback, offered after every
            // other source whatever was heard of them for it, even when one
            // is a peer (ADR 0047, amended 2026-12-13, second, part 2).
            let authors_of = self.blob_author_endpoints(community, &blob)?;
            let ready: Vec<EndpointId> = ready
                .into_iter()
                .filter(|p| !authors_of.contains(p))
                .collect();
            // A new post's file comes only from sources known to hold it,
            // never from peers asked at random (ADR 0047, amended
            // 2026-12-13).
            // What picked it judged its sources the same way
            // (`Core::sourcing`, amended 2026-12-18).
            let explore = self.explore_for(community, &blob, now)?;
            let (waited, ready): (Vec<EndpointId>, Vec<EndpointId>) =
                ready.into_iter().partition(|p| self.busy.waiting(p, now));
            for p in &waited {
                if evidence.get(p).is_some_and(|e| known_holder(e, now)) {
                    diag.busy_skipped(BusyPath::Fetch);
                }
            }
            // The known sources left out only for their busy delays: busy,
            // if the fetch brings nothing (amended 2026-12-12).
            let left_out = self.busy_left_out(community, &blob, &waited, &evidence, now)?;
            let ranked = rank_sources(ready, &evidence, now, explore);
            let mut tiers: Vec<(EndpointId, SourceTier)> = ranked.sources.clone();
            // Then the nodes of the file's authors, as their profiles name
            // them (item 5): asked after every peer.
            let offered: Vec<EndpointId> = tiers.iter().map(|(p, _)| *p).collect();
            let authors = self.author_sources(community, &blob, &offered, now)?;
            tiers.extend(authors.iter().map(|(e, _)| (*e, SourceTier::Author)));
            // A cycle asks at most so many sources, however large the
            // community (ADR 0047, amended 2026-12-11: a file's own wait).
            if tiers.len() > self.sim.community_cycle_sources {
                tiers.truncate(self.sim.community_cycle_sources);
                diag.failures(FailureCount::CyclesCut, 1);
            }
            let peers: Vec<EndpointId> = tiers.iter().map(|(p, _)| *p).collect();
            log.push(|| crate::standing_events::StandingEvent::FileAsked {
                community: *community,
                blob,
                held_before: false,
                peers: peers.clone(),
                at_ms: now_ms(),
            });
            if peers.is_empty() {
                // Its last source went since it was picked: a busy answer
                // or a word against the file, in this round.
                diag.no_source();
                continue;
            }
            diag.selected(&ranked);
            let offered_as = |tier: SourceTier| tiers.iter().filter(|(_, t)| *t == tier).count();
            diag.offered_authors(offered_as(SourceTier::Author));
            diag.fetch(Fetch::Started {
                sources: peers.len(),
            });
            // The trace (P12 4.6): what was known of each source as the
            // fetch started. It changes nothing the fetch does.
            let known: Vec<(EndpointId, SourceKnown)> = if self.sim.record_community_decisions {
                let now = now_ms();
                peers
                    .iter()
                    .map(|p| (*p, diag.known(p, &blob, now)))
                    .collect()
            } else {
                Vec::new()
            };
            // Why it's wanted, for the failed asks (part F), and for the
            // viewing endpoints it's fetched through: automatic
            // distribution's, or those for the files the owner opened
            // (ADR 0047, the route's correction).
            let wanted = self.db.wanted_why(community, &blob)?;
            let opened = wanted == crate::db::community_distribution::Why::Opened;
            let sources = Sources::one_at_a_time(peers.into_iter().map(Source::from).collect());
            // Copies go for it only as its checked bytes come (ADR 0047,
            // amended 2026-12-11: when copies go).
            let making = room_for.map(std::sync::Mutex::new);
            fetches.push(async move {
                let watch = |added: u64| {
                    making.as_ref().is_none_or(|m| {
                        let mut room = m.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        self.make_room(community, &mut room, added)
                    })
                };
                let room: Option<crate::store::RoomWatch<'_>> =
                    making.as_ref().map(|_| &watch as crate::store::RoomWatch<'_>);
                let lease_for = |source: EndpointId| -> crate::store::LeaseFuture<'_> {
                    Box::pin(self.lease_for_files(source, opened))
                };
                let lessor: Option<crate::store::Lessor<'_>> =
                    Some(&lease_for as crate::store::Lessor<'_>);
                let _fetching = Fetching::start(&self.community_room);
                let fetched = self
                    .store
                    .download_observed(&blob, sources, hold, size, room, lessor);
                tokio::select! {
                    seen = fetched => {
                    if !known.is_empty() {
                        trace_sources(diag, &blob, &known, &seen);
                    }
                    // What it showed of the file (amended 2026-12-11): its
                    // evidence first, as a short wait counts on it.
                    if seen.result.is_err()
                        && let Err(e) = self.note_file_wait(community, &blob, &seen, &left_out)
                    {
                        debug!("noting a file's own wait: {e:#}");
                    }
                    if let Err(e) = self.note_sources(community, &blob, &tiers, &seen) {
                        debug!("noting a fetch's sources: {e:#}");
                    }
                    diag.failed_asks(wanted, seen.per_source.iter().map(|(_, o)| *o));
                    if let Err(e) = self.note_author_sources(&authors, &seen) {
                        debug!("noting a fetch's authors' nodes: {e:#}");
                    }
                    match seen.result {
                        Ok(_) => {
                            self.drop_part(&blob);
                            match self.db.note_community_fetched(community, &blob, now_ms()) {
                                // Transfers by cause (ADR 0047, amended
                                // 2026-12-10), and who sent a file the
                                // owner opened (amended 2026-12-17).
                                Ok(why) => {
                                    diag.distribution_done(why, size);
                                    if why == crate::db::community_distribution::Why::Opened {
                                        let (by_author, from_authors, from_others) =
                                            sent_by_authors(&seen, &authors_of);
                                        diag.opened_came(by_author, from_authors, from_others);
                                    }
                                }
                                Err(e) => debug!("noting a community file's coming: {e:#}"),
                            }
                            if let Err(e) = self.note_came(community, &blob) {
                                debug!("noting a failed file's coming: {e:#}");
                            }
                            // Announced once to some of its peers (ADR
                            // 0047, amended 2026-12-13).
                            if let Err(e) = self.queue_announce(community, &blob) {
                                debug!("queueing an announcement: {e:#}");
                            }
                            diag.fetch(Fetch::Done(seen.attempts));
                            debug!(blob = %blob.fmt_short(), "fetched a community's file")
                        }
                        Err(e) => {
                            diag.fetch(Fetch::Failed(
                                seen.failure.unwrap_or(crate::store::DownloadFailure::Other),
                                seen.attempts,
                            ));
                            // What came is kept for the next try, counted
                            // in the budget (ADR 0047, amended 2026-12-11).
                            self.keep_part(community, &blob, size).await;
                            // It waits behind the files not failed on
                            // (part F), unless a source answered busy: a
                            // holder busy now isn't a file nobody can send.
                            let busy = seen
                                .per_source
                                .iter()
                                .any(|(_, o)| *o == crate::store::Outcome::Busy);
                            if !busy {
                                match self.db.note_fetch_failed(community, &blob, now_ms()) {
                                    Ok(1) => diag.failures(FailureCount::FilesFailed, 1),
                                    Ok(_) => diag.failures(FailureCount::FilesFailedAgain, 1),
                                    Err(e) => debug!("noting a failed fetch: {e:#}"),
                                }
                            }
                            log.push(|| crate::standing_events::StandingEvent::FileNotDone {
                                community: *community,
                                blob,
                                why: format!("{e:#}"),
                                at_ms: now_ms(),
                            });
                            debug!(blob = %blob.fmt_short(), "a community's file didn't come: {e:#}")
                        }
                    }},
                    () = self.until_inactive(community) => {
                        self.drop_part(&blob);
                        diag.fetch(Fetch::Stopped);
                        log.push(|| crate::standing_events::StandingEvent::FileNotDone {
                            community: *community,
                            blob,
                            why: "its subscription stopped".into(),
                            at_ms: now_ms(),
                        });
                        debug!(blob = %blob.fmt_short(), "a community's fetch stopped with its subscription");
                    }
                }
            });
        }
        n0_future::join_all(fetches).await;
        // What went for the fetches' room, off the disk now.
        let freed = std::mem::take(
            &mut *self
                .letting_go
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        self.store.let_go(&freed).await;
        Ok(())
    }

    /// `blob` came for `community`: if its fetches had failed, it's no
    /// longer a failed file, and its wait since the first is counted (part
    /// F).
    fn note_came(&self, community: &CommunityId, blob: &osp_proto::BlobHash) -> Result<()> {
        if let Some(f) = self.db.lift_failed(community, blob)? {
            self.community_diag.recovered(now_ms() - f.first_ms);
        }
        self.db.file_came(community, blob)
    }

    /// What a fetch of `blob` showed of its sources `tiers`: each that said
    /// it doesn't host the file, or couldn't be reached, or whose attempt
    /// failed otherwise, isn't asked for it again for a while, longer each
    /// time (ADR 0047 §4.4, amended 2026-12-07, and part F); one that
    /// sent part of it was confirmed as the store checked it. Counted by
    /// tier, and, while decisions are recorded, who sent the file.
    fn note_sources(
        &self,
        community: &CommunityId,
        blob: &osp_proto::BlobHash,
        tiers: &[(EndpointId, SourceTier)],
        seen: &crate::store::Observed,
    ) -> Result<()> {
        use crate::{community_diag::Noted, db::community_copies::Unheld, store::Outcome};
        let diag = &self.community_diag;
        let tier_of = |n: &EndpointId| {
            tiers
                .iter()
                .find(|(p, _)| p == n)
                .map_or(SourceTier::Explored, |(_, t)| *t)
        };
        let attempts: Vec<(SourceTier, Outcome)> = seen
            .per_source
            .iter()
            .map(|(n, o)| (tier_of(n), *o))
            .collect();
        diag.selection_attempts(&attempts);
        let now = now_ms();
        for (n, o) in &seen.per_source {
            // Busy says nothing of its copy: it waits out its delay (§4.2, busy peers).
            match o {
                Outcome::Busy => self.note_busy(*n, BusyPath::Fetch),
                Outcome::Completed
                | Outcome::NotHosting
                | Outcome::BadData
                | Outcome::Stopped
                | Outcome::NoRoom => self.note_not_busy(n),
                Outcome::Unreachable | Outcome::Failed | Outcome::HandedOn | Outcome::NotTried => {}
            }
            // An attempt that failed otherwise, on a connection kept from
            // before that no longer answers say, didn't reach it either:
            // the file waits for it as for one out of reach (part F).
            // A new post's file known to exist: a short wait for a peer
            // that may not have fetched it yet (amended 2026-12-11).
            if *o == Outcome::NotHosting && self.short_wait(community, blob, n, now)? {
                diag.noted(Noted::NoFetch, 1);
                continue;
            }
            let (why, noted) = match o {
                Outcome::NotHosting => (Unheld::SaidNo, Noted::NoFetch),
                Outcome::Unreachable | Outcome::Failed => {
                    (Unheld::Unreachable, Noted::UnreachableFetch)
                }
                _ => continue,
            };
            let strike = self.db.note_unheld(community, blob, n, why, now)?;
            diag.noted(noted, 1);
            diag.wait_begun(strike.strikes, strike.again);
        }
        for (n, o) in &seen.per_source {
            if *o != Outcome::NotTried {
                self.record(|| {
                    Ok(CommunityDecision::Attempt {
                        community: *community,
                        blob: *blob,
                        peer: *n,
                        tier: tier_of(n),
                        outcome: format!("{o:?}"),
                        partial: seen.partial.contains(n),
                        at_ms: now,
                    })
                });
            }
        }
        if self.sim.record_community_decisions && seen.result.is_ok() {
            for (position, (n, o)) in seen.per_source.iter().enumerate() {
                if *o == Outcome::Completed {
                    diag.served(crate::community_diag::ServedFetch {
                        server: *n,
                        blob: *blob,
                        tier: tier_of(n),
                        position,
                        offered: tiers.len(),
                        known_others: tiers
                            .iter()
                            .filter(|(q, t)| q != n && *t != SourceTier::Explored)
                            .count(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Whether `community`'s subscription was paused or ended since work
    /// on it began in `run` (`subscription_run`), even if it has been
    /// resumed since: that work stops (ADR 0047 §4.1).
    fn interrupted(&self, community: &CommunityId, run: i64) -> Result<bool> {
        Ok(self.db.subscription_run(community)? != Some(run))
    }

    /// Returns once `community` isn't actively subscribed to.
    async fn until_inactive(&self, community: &CommunityId) {
        loop {
            tokio::time::sleep(INACTIVE_CHECK).await;
            if !self.db.subscription_active(community).unwrap_or(false) {
                return;
            }
        }
    }

    /// After a checked pull from the reachable peer `peer`: introduces this
    /// node to it if an introduction is due, and asks it for referrals if
    /// that ask is due, taking them as potential peers within their
    /// bounds; both on one connection from this node's stable, relay-only
    /// media endpoint when both are due. Pulls go on from throwaway viewing
    /// endpoints, and neither shows this node's address or machine.
    ///
    /// An introduction is due while this node needs peers, fewer than 4
    /// usable, and not to a peer that took it or knew it in the last day
    /// (ADR 0047 §4.2, amended for run E). It's how two new subscribers
    /// with one contact in common come to know each other: `peer` may try
    /// this node, and once this node has served it checked records it
    /// refers this node, and others to it. An ask for referrals is due
    /// once a day once it answered with one; after an unsuccessful ask,
    /// again at least an hour apart, up to 6 times in a UTC day,
    /// within the node's allowance (`take_referral_turn`).
    ///
    /// Not `served`: the pull was answered to its end with nothing new, by
    /// a peer that has served the founding record since this node's
    /// subscription came back from a pause. Then only the introduction for
    /// being back is due (amended 2026-12-22, part 2, item 8), and of the
    /// asks for referrals only the repeat of one a peer new to this node
    /// left unanswered, while the node is short of leads (part 4, as
    /// decided 2026-12-23; `take_referral_turn`). In a community where
    /// nothing is published no pull brings a record for a day. An
    /// introduction a peer put off would wait until the day it may be sent
    /// in is over, and a new peer's names until the day after it was
    /// reached.
    ///
    /// The first pull from a peer that served the founding record in a
    /// check counts as `served`, whatever it brings (amended 2026-12-26):
    /// the check asked for that record in the pull's place.
    ///
    /// `run` is the stretch of being active the pull began in
    /// (`subscription_run`): once a pause has ended it nothing is sent,
    /// and no turn is taken (§4.1).
    async fn ask_referrals(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        served: bool,
        run: i64,
    ) -> Result<()> {
        let Some(media) = self.endpoints.as_ref().and_then(|e| e.media.as_ref()) else {
            return Ok(());
        };
        // Paused or ended since the pull began: nothing more is sent for
        // it, and no turn is spent (§4.1).
        if self.interrupted(community, run)? {
            return Ok(());
        }
        // A peer that answered busy lately isn't asked till its wait ends,
        // and no turn is spent on it (§4.2, busy peers).
        if self.waiting_for(&peer, BusyPath::Referral) {
            return Ok(());
        }
        let introduce = self.introduction_due(community, &peer, served)?;
        let turn = match self
            .db
            .take_referral_turn(community, &peer, !served, now_ms())?
        {
            ReferralTurn::Ask { id, retry } => Some((id, retry)),
            ReferralTurn::NotDue => None,
            ReferralTurn::Spent => {
                self.community_diag.ask(Ask::Spent);
                None
            }
            ReferralTurn::NoAllowance => {
                let new = self.subscribed_lately(community)?;
                self.community_diag.ask(Ask::NoAllowance { new });
                None
            }
        };
        if !introduce && turn.is_none() {
            return Ok(());
        }
        if let Some((_, retry)) = turn {
            let new = retry > 0 && self.subscribed_lately(community)?;
            self.community_diag.ask(Ask::Asked { retry, new });
            if !served {
                self.community_diag.ask(Ask::Quiet);
            }
        }
        let exchange = self
            .ask_referrals_of(community, peer, media, introduce, turn.is_some(), run)
            .await;
        if exchange.busy {
            self.note_busy(peer, BusyPath::Referral);
        } else if exchange.answered {
            self.note_not_busy(&peer);
        }
        // Not sent if a pause came first: then none is counted.
        if let Some(introduced) = &exchange.introduced {
            let answer = match introduced {
                Ok(outcome) => Answer::from(*outcome),
                Err(_) => Answer::Unanswered,
            };
            self.introductions.sent(community, peer, now_ms(), answer);
            self.community_diag.introduction_sent(answer);
            debug!(?answer, "introduced to {}", peer.fmt_short());
        }
        let (Some((id, retry)), Some(asked)) = (turn, exchange.referrals) else {
            return Ok(());
        };
        let referred = matches!(&asked, Ok(peers) if !peers.is_empty());
        let waited_ms = self.db.note_referral_answer(id, referred)?;
        self.community_diag.ask(match &asked {
            Ok(peers) => Ask::Answered {
                referrals: peers.len(),
                retry,
                waited_ms,
            },
            Err(_) => Ask::Failed,
        });
        let me = media.endpoint.id();
        for referred in asked?.into_iter().take(MAX_REFERRALS) {
            if referred == me || referred == peer {
                continue;
            }
            let taken = self
                .db
                .add_referral(community, &referred, &peer, now_ms())?;
            self.community_diag.referral(taken);
            debug!(?taken, "a referral for {}", community.fmt_short());
        }
        Ok(())
    }

    /// Whether to introduce this node to `peer` in `community` now (ADR
    /// 0047 §4.2, amended for run E): while it has fewer than 4 usable
    /// reachable peers, and not to a peer that took it or knew it in the
    /// last day. Every peer counts the same, whoever runs it.
    ///
    /// Also for a day after its subscription came back from a pause,
    /// however many peers it has: those are nodes it pulls from, and say
    /// nothing of who pulls from it (amended 2026-12-22, part 2, item 8).
    /// When that was is in the database, so a restart doesn't end it.
    ///
    /// After a pull that was answered and brought no record (not `served`),
    /// only for being back: a node short of peers introduces itself after
    /// a checked record, as before.
    fn introduction_due(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        served: bool,
    ) -> Result<bool> {
        let now = now_ms();
        let back = self
            .introductions
            .back_since(community, self.db.resumed_ms(community)?, now);
        if !served && back.is_none() {
            return Ok(false);
        }
        let needed = served && {
            let usable = self.db.reachable_ready(community, now)?.len();
            let (needed, change) = self.introductions.needs_peers(community, usable, now);
            if let Some(c) = change {
                self.community_diag.introductions_changed(c);
            }
            needed
        };
        let due = if needed || back.is_some() {
            self.introductions.due(community, peer, now, back)
        } else {
            Due::NotNeeded
        };
        self.community_diag.introduction_skipped(due);
        Ok(due == Due::Yes)
    }

    /// Whether `community` was subscribed to less than a day ago, for the
    /// diagnostic of referral retries.
    fn subscribed_lately(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .db
            .subscription(community)?
            .is_some_and(|s| s.since_ms > now_ms() - crate::db::carriers::DAY_MS))
    }

    /// The introduction and the ask of `ask_referrals`, each if asked for,
    /// on one connection: what became of the introduction, as the peer
    /// answered, and the referrals it answered with. If the introduction
    /// fails, the ask isn't made and fails with it.
    ///
    /// The subscription is read again before each of the two is sent: one
    /// paused or ended while the connection was made, or while the
    /// introduction was answered, sends no more (§4.1), even if it's
    /// active again (`interrupted`). What wasn't sent is `None`.
    async fn ask_referrals_of(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        media: &crate::endpoints::OwnEndpoint,
        introduce: bool,
        ask_peers: bool,
        run: i64,
    ) -> Exchange {
        let mut exchange = Exchange::default();
        let conn = match self
            .measured_connect(
                ConnKind::Referral,
                media
                    .endpoint
                    .connect(EndpointAddr::new(peer), COMMUNITY_ALPN),
            )
            .await
        {
            Ok(conn) => conn,
            Err(e) => {
                exchange.busy = is_busy(&e);
                exchange.introduced = introduce.then(|| Err(anyhow!("{e:#}")));
                exchange.referrals = ask_peers.then_some(Err(e));
                return exchange;
            }
        };
        let going = || !self.interrupted(community, run).unwrap_or(true);
        if introduce && going() {
            let answer = ask(
                &conn,
                &CommunityRequest::Introduce {
                    community: *community,
                },
            )
            .await;
            let introduced = match answer {
                Ok(CommunityResponse::Introduced { outcome }) => Ok(outcome),
                Ok(_) => Err(anyhow!("it answered `introduce` with something else")),
                Err(e) => Err(e),
            };
            match &introduced {
                Ok(_) => exchange.answered = true,
                Err(e) => {
                    exchange.busy = is_busy(e);
                    if ask_peers {
                        exchange.referrals = Some(Err(anyhow!("the introduction failed: {e:#}")));
                    }
                }
            }
            exchange.introduced = Some(introduced);
        }
        if ask_peers && exchange.referrals.is_none() && going() {
            let asked = ask(
                &conn,
                &CommunityRequest::Peers {
                    community: *community,
                },
            )
            .await;
            let referrals = match asked {
                Ok(CommunityResponse::Peers { peers }) => Ok(peers),
                Ok(_) => Err(anyhow!("it answered `peers` with something else")),
                Err(e) => Err(e),
            };
            match &referrals {
                Ok(_) => exchange.answered = true,
                Err(e) => exchange.busy |= is_busy(e),
            }
            exchange.referrals = Some(referrals);
        }
        conn.close(0u32.into(), b"done");
        exchange
    }

    pub(crate) fn subscription_state(
        &self,
        community: &CommunityId,
    ) -> Result<Option<SubscriptionState>> {
        Ok(self.db.subscription(community)?.map(|s| s.state))
    }

    /// Asks `peer` for `community`'s founding record over `conn`: the
    /// record, if it sent it, and the request's number in the standing
    /// event log, which also gets anything else it sent.
    pub(crate) async fn founding_over(
        &self,
        conn: &Connection,
        community: &CommunityId,
        peer: EndpointId,
    ) -> Result<(Option<SignedObject>, Option<u64>)> {
        let request = self.log_asked(community, peer, &[community.founding()], AskedAs::Needed);
        let mut found = None;
        for obj in founding_records(conn, community).await? {
            if obj.id() == community.founding() && found.is_none() {
                found = Some(obj);
            } else {
                self.log_unasked(request, peer, &obj);
            }
        }
        Ok((found, request))
    }

    /// One question to `peer`'s media endpoint, through a viewing endpoint,
    /// on a connection of its own.
    pub(crate) async fn ask_community(
        &self,
        peer: EndpointId,
        req: &CommunityRequest,
    ) -> Result<CommunityResponse> {
        self.ask_community_from(peer, req, false).await
    }

    /// `ask_community`, from automatic distribution's viewing endpoint for
    /// `peer`, or with `opened` from the one for the files the owner opened,
    /// which a fetch of such a file from `peer` uses too (ADR 0047, the
    /// route's correction; amended 2026-12-17).
    pub(crate) async fn ask_community_from(
        &self,
        peer: EndpointId,
        req: &CommunityRequest,
        opened: bool,
    ) -> Result<CommunityResponse> {
        let kind = match req {
            CommunityRequest::Have { .. } => ConnKind::Have,
            _ => ConnKind::Pull,
        };
        let of = if opened {
            crate::viewing::ViewingFor::Opened(peer)
        } else {
            crate::viewing::ViewingFor::Peer(peer)
        };
        let (_lease, conn) = self.connect_viewing_as(of, peer, kind).await?;
        let answer = ask(&conn, req).await;
        conn.close(0u32.into(), b"done");
        answer
    }

    /// A connection to `peer`'s media endpoint from a viewing endpoint, so
    /// it doesn't see this node's address.
    /// The lease comes with it: the viewing endpoint stays while it's held.
    async fn connect_viewing(
        &self,
        peer: EndpointId,
        kind: ConnKind,
    ) -> Result<(crate::viewing::Lease<'_>, Connection)> {
        self.connect_viewing_as(crate::viewing::ViewingFor::Peer(peer), peer, kind)
            .await
    }

    /// `connect_viewing`, from a viewing endpoint leased `of` its kind.
    pub(crate) async fn connect_viewing_as(
        &self,
        of: crate::viewing::ViewingFor,
        peer: EndpointId,
        kind: ConnKind,
    ) -> Result<(crate::viewing::Lease<'_>, Connection)> {
        let lease = self.viewing.lease(of, || self.viewing_endpoint()).await?;
        let conn = self
            .measured_connect(
                kind,
                lease
                    .inner
                    .endpoint
                    .connect(EndpointAddr::new(peer), COMMUNITY_ALPN),
            )
            .await?;
        Ok((lease, conn))
    }

    /// A viewing endpoint to fetch a community file from `source` through
    /// (ADR 0047, the route's correction): automatic distribution's, which
    /// its pulls and `have` questions to that node share, or, for a file
    /// the owner opened, one for those alone. Counted, with how long it
    /// waited for one to be free.
    async fn lease_for_files(
        &self,
        source: EndpointId,
        opened: bool,
    ) -> Result<crate::viewing::Lease<'_>> {
        use crate::community_diag::RouteCount;
        let of = if opened {
            crate::viewing::ViewingFor::Opened(source)
        } else {
            crate::viewing::ViewingFor::Peer(source)
        };
        let diag = &self.community_diag;
        diag.route(RouteCount::Asked, 1);
        match self.viewing.lease(of, || self.viewing_endpoint()).await {
            Ok(lease) => {
                diag.route(
                    if opened {
                        RouteCount::LeasedOpened
                    } else {
                        RouteCount::LeasedAutomatic
                    },
                    1,
                );
                if !lease.waited.is_zero() {
                    diag.lease_waited(lease.waited);
                }
                Ok(lease)
            }
            Err(e) => {
                diag.route(RouteCount::Failed, 1);
                Err(e)
            }
        }
    }

    /// `connect` within the pull wait, counted by `kind`. A failure says
    /// whether it timed out (`ConnectFailure`).
    pub(crate) async fn measured_connect<E>(
        &self,
        kind: ConnKind,
        connect: impl std::future::Future<Output = std::result::Result<Connection, E>>,
    ) -> Result<Connection>
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        let began = Instant::now();
        let done = tokio::time::timeout(network_wait(PULL_WAIT), connect).await;
        let diag = &self.community_diag;
        match done {
            Ok(Ok(conn)) => {
                diag.conn(kind, Connected::Done(began.elapsed()));
                Ok(conn)
            }
            Ok(Err(e)) => {
                diag.conn(kind, Connected::Errored);
                let e = anyhow::Error::new(e);
                let busy = is_busy(&e);
                let e = e.context(ConnectFailure::Errored);
                Err(if busy { e.context(PeerBusy) } else { e })
            }
            Err(_) => {
                diag.conn(kind, Connected::TimedOut);
                Err(anyhow::Error::new(ConnectFailure::TimedOut))
            }
        }
    }

    /// A founding record a peer sent, checked as founding `community`
    /// before it's stored through the checking path. True if this node
    /// lacked it. Serving one this node already holds keeps a peer
    /// reachable and is never partner work. One that passed and found no
    /// room fails with `NoRoomForFounding`: that says nothing against the
    /// record or the peer.
    pub(crate) fn store_founding(
        &self,
        community: &CommunityId,
        obj: &SignedObject,
        peer: EndpointId,
        request: Option<u64>,
    ) -> Result<bool> {
        let founds = self.verify_received(obj).and_then(|payload| {
            let Payload::Community(record) = payload else {
                bail!("what it sent isn't a community record");
            };
            ensure!(
                record.body.is_founding() && CommunityId::of_founding(obj.id()) == *community,
                "what it sent doesn't found the community"
            );
            Ok(())
        });
        if let Err(e) = founds {
            self.log_came(request, peer, obj, &Err(anyhow!("{e:#}")));
            return Err(e);
        }
        let new = match self.receive_community_as(obj, Some(peer), request)? {
            Received::Stored { .. } => true,
            Received::Had | Received::Unneeded => false,
            Received::NoRoom { .. } => return Err(anyhow::Error::new(NoRoomForFounding)),
            other => bail!("the founding record wasn't stored: {other:?}"),
        };
        ensure!(
            self.db.community_founded(community)?,
            "the founding record wasn't stored"
        );
        Ok(new)
    }

    /// Held while a subscription changes: see `Core::subscribing`.
    pub(crate) fn subscribing(&self) -> Subscribing<'_> {
        self.subscribing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Makes a new or checking subscription active and signs its
    /// participation record (Doc 36, decision 35), kept on this node only.
    pub(crate) fn activate_subscription(
        &self,
        community: &CommunityId,
        _held: &Subscribing<'_>,
    ) -> Result<()> {
        if !self.db.activate_subscription(community, now_ms())? {
            return Ok(());
        }
        // Its room first: the declaration counts in it (§4.5). With no room
        // for it, the subscription isn't made.
        let declared = self.refresh_rooms_now().and_then(|()| {
            self.sign_community(community, CommunityBody::Participation(Participation {}))
        });
        let declared = match declared {
            Ok(declared) => declared,
            Err(e) => {
                self.db.end_subscription(community)?;
                bail!("no room in the community budget to subscribe: {e:#}");
            }
        };
        self.db.set_declaration(community, &declared)?;
        self.begin_fill(community)?;
        info!(%community, "subscribed");
        Ok(())
    }

    /// Signs a record in `community` with the node's identity, dated now,
    /// and stores nothing.
    pub(crate) fn sign_community_record(
        &self,
        community: &CommunityId,
        body: CommunityBody,
    ) -> Result<SignedObject> {
        self.signer.sign(&Payload::Community(CommunityRecord {
            actor: self.signer.identity(),
            published: rfc3339_from_ms(now_ms() as u64),
            community: Some(*community),
            body,
        }))
    }

    /// Signs a record in `community` with the node's identity and stores it
    /// through the checking path.
    pub(crate) fn sign_community(
        &self,
        community: &CommunityId,
        body: CommunityBody,
    ) -> Result<ObjectId> {
        let obj = self.sign_community_record(community, body)?;
        match self.receive_community(&obj, None)? {
            Received::Stored { .. } | Received::Had => Ok(obj.id()),
            Received::NoRoom { .. } => bail!(NO_ROOM_FOR_OWN),
            other => bail!("the record wasn't stored: {other:?}"),
        }
    }

    /// Stops the community's network work at once, serving included, and
    /// keeps what it holds. Its peers are kept as they are until it resumes:
    /// the days of the pause don't count against them (ADR 0047, amended
    /// 2026-12-22, part 2, item 8).
    pub(crate) fn pause_subscription(&self, community: &CommunityId) -> Result<()> {
        let _held = self.subscribing();
        match self.subscription_state(community)? {
            // The owner's pause is hers to end: the node doesn't resume
            // it, even one it had paused for room before she did (ADR
            // 0047, amended 2026-12-17).
            Some(SubscriptionState::Paused) => self.db.keep_room_pause(community),
            Some(SubscriptionState::Active) => {
                self.db.move_subscription(
                    community,
                    SubscriptionState::Active,
                    SubscriptionState::Paused,
                    now_ms(),
                )?;
                self.db.keep_room_pause(community)
            }
            Some(SubscriptionState::Checking) => {
                bail!("the community is still being checked: unsubscribe instead")
            }
            None => bail!("not subscribed to that community"),
        }
    }

    /// Resumes a subscription the owner or the node paused. Nobody pulls
    /// from a node that was paused for long: its peers noted that it wasn't
    /// carrying the community, and let it go after a week. So from here the
    /// node asks each of its peers for the founding record first, and for a
    /// day introduces itself to those that serve it (`introduction_due`;
    /// ADR 0047, amended 2026-12-22, part 2, item 8).
    pub(crate) fn resume_subscription(
        &self,
        community: &CommunityId,
        _held: &Subscribing<'_>,
    ) -> Result<()> {
        match self.subscription_state(community)? {
            Some(SubscriptionState::Active | SubscriptionState::Checking) => Ok(()),
            Some(SubscriptionState::Paused) => {
                let room_paused = self
                    .db
                    .subscription(community)?
                    .is_some_and(|s| s.room_paused);
                if !room_paused {
                    self.db.move_subscription(
                        community,
                        SubscriptionState::Paused,
                        SubscriptionState::Active,
                        now_ms(),
                    )?;
                    return Ok(());
                }
                self.resume_room_paused(community)
            }
            None => bail!("not subscribed to that community"),
        }
    }

    /// Resumes a subscription paused for room (§4.5), with `subscribing`
    /// held: its founding record is checked again, pulled if it went, and
    /// it catches up before it shows anything. If it still doesn't fit,
    /// it's paused again.
    fn resume_room_paused(&self, community: &CommunityId) -> Result<()> {
        self.db.clear_room_pause(community)?;
        if !self.db.community_founded(community)? {
            self.db.move_subscription(
                community,
                SubscriptionState::Paused,
                SubscriptionState::Checking,
                now_ms(),
            )?;
            // Its peers are asked for the founding record by the checks'
            // scheduler, apart from the pull round (part 3, item 9).
            self.checks.wake();
            return Ok(());
        }
        self.db.move_subscription(
            community,
            SubscriptionState::Paused,
            SubscriptionState::Active,
            now_ms(),
        )?;
        self.refresh_rooms_now()?;
        let declared = self
            .db
            .subscription(community)?
            .and_then(|s| s.declaration)
            .map(|d| self.db.community_stored(&d))
            .transpose()?
            .unwrap_or(false);
        if !declared {
            let declared =
                self.sign_community(community, CommunityBody::Participation(Participation {}))?;
            self.db.set_declaration(community, &declared)?;
        }
        Ok(())
    }

    /// Resumes a subscription this node paused for room, once its room has
    /// returned (ADR 0047, amended 2026-12-17): the share it could have is
    /// a quarter more than its essential records took when it was paused
    /// ([`room_returned`]). Never one the owner paused. One a round, and
    /// each once a day at most, so a share that comes and goes doesn't have
    /// the node remove a community's records and fetch them again over and
    /// over. One resumed is reckoned in the budget at what it needed until
    /// it has caught up, so the next is judged with it. Not while the disk
    /// is under its floor.
    pub(crate) fn resume_for_room(&self, now: i64) -> Result<()> {
        self.db.settle_room_needs()?;
        if self.community_room.under_floor() {
            return Ok(());
        }
        let budget = self.community_budget(now)?;
        for sub in self.db.subscriptions()? {
            let Some(needed) = sub.room_needed else {
                continue;
            };
            if sub.state != SubscriptionState::Paused
                || !sub.room_paused
                || sub
                    .room_resumed_ms
                    .is_some_and(|at| now - at < ROOM_RESUME_EVERY_MS)
            {
                continue;
            }
            let community = sub.community;
            let ceiling = budget.shares.get(&community).map_or(0, |s| s.ceiling);
            if !room_returned(needed, ceiling) {
                continue;
            }
            let _held = self.subscribing();
            // The owner may have paused, resumed or left it meanwhile.
            let still = self.db.subscription(&community)?.is_some_and(|s| {
                s.state == SubscriptionState::Paused && s.room_paused && s.room_needed.is_some()
            });
            if !still {
                continue;
            }
            self.db.note_room_resumed(&community, now)?;
            self.resume_room_paused(&community)?;
            info!(
                community = %community.fmt_short(),
                needed,
                room = ceiling,
                "paused for room, and its share has room again: resumed"
            );
            return Ok(());
        }
        Ok(())
    }

    /// Ends the subscription at once: no more pulling or serving, its peers
    /// and cursors forgotten, before anything else. Then signs the
    /// withdrawal of its declaration, kept on this node only, and removes
    /// its records but for its founding record and the owner's own
    /// declarations (§4.5); partners fade as they do.
    pub(crate) async fn unsubscribe(&self, community: &CommunityId) -> Result<()> {
        // A new subscription still being checked is cancelled: there's
        // nothing to withdraw, and nothing is left (amended 2026-12-22,
        // part 3).
        if self.cancel_check(community)? {
            return Ok(());
        }
        let freed = {
            let _held = self.subscribing();
            // Leaving recognized membership is public (ADR 0048, "Leaving
            // and rejoining"): in the transaction that ends it, the
            // withdrawal is signed, kept and queued with its delivery list,
            // before the peers are forgotten.
            let owner = self.signer.identity();
            let now = now_ms();
            let (ended, leave, peers) = self
                .db
                .end_subscription_leaving(community, &owner, now, |after| {
                    self.sign_link(
                        community,
                        CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after }),
                        now,
                    )
                })?
                .context("not subscribed to that community")?;
            match leave {
                Leave::Public { .. } => info!(
                    %community,
                    peers,
                    "left as a recognized member: the withdrawal goes to the community's nodes"
                ),
                Leave::Undecided => info!(
                    %community,
                    "left; a membership record signed on another of your devices hasn't \
                     reached this node, so whether you left as a recognized member is \
                     settled when you subscribe again and it has"
                ),
                Leave::Private => {}
            }
            // Its holds go at once; a file nothing else keeps is refused
            // from now and its bytes go (§4.3).
            let freed = self.db.release_community(community)?;
            self.db.forget_use(community)?;
            self.db.forget_failed(community)?;
            self.db.forget_file_waits(community)?;
            self.db.forget_fill(community)?;
            self.db.forget_announcements(community)?;
            // A declaration removed for room has nothing to withdraw.
            let declaration = match ended.declaration {
                Some(d) if self.db.community_stored(&d)? => Some(d),
                _ => None,
            };
            self.db
                .leave_remains(community, declaration.as_ref(), now_ms())?;
            // Remains stay within the budget at once, the oldest going.
            self.fit_former(&self.community_budget(now_ms())?)?;
            self.refresh_rooms_now()?;
            // Kept within the room left, like any record: without it, there's
            // nothing to say on this node alone that wasn't said by ending it.
            if let Some(declaration) = declaration
                && let Err(e) = self.sign_community(
                    community,
                    CommunityBody::Withdrawal(Withdrawal { declaration }),
                )
            {
                info!(%community, "the withdrawal wasn't kept: {e:#}");
            }
            freed
        };
        self.store.let_go(&freed).await;
        info!(%community, "unsubscribed");
        Ok(())
    }

    /// Signs a link of the owner's in `community`, dated `now`, without
    /// storing it.
    fn sign_link(
        &self,
        community: &CommunityId,
        body: CommunityBody,
        now: i64,
    ) -> Result<SignedObject> {
        self.signer.sign(&Payload::Community(CommunityRecord {
            actor: self.signer.identity(),
            published: rfc3339_from_ms(now as u64),
            community: Some(*community),
            body,
        }))
    }

    /// Signs a link of the owner's, keeps it among their own for good, then
    /// stores it like any record. A crash between leaves it kept, and it's
    /// stored again the next round.
    fn sign_own_link(&self, community: &CommunityId, body: CommunityBody) -> Result<()> {
        let record = self.sign_link(community, body, now_ms())?;
        self.db.keep_own_link(community, &record)?;
        match self.receive_community(&record, None)? {
            Received::Stored { .. } | Received::Had => Ok(()),
            Received::NoRoom { .. } => bail!(NO_ROOM_FOR_OWN),
            other => bail!("the record wasn't stored: {other:?}"),
        }
    }

    /// One round of delivering the owner's withdrawals (ADR 0048,
    /// "Delivering the withdrawal"): for each, the one peer whose turn has
    /// come. Those 30 days old are given up, and the owner told.
    pub(crate) async fn deliver_withdrawals(&self) -> Result<()> {
        for community in self.db.give_up_deliveries(now_ms())? {
            info!(
                %community,
                "your leaving couldn't be delivered; it'll go out if you subscribe again"
            );
        }
        for due in self.db.deliveries_due(now_ms())? {
            let outcome = match self.push_withdrawal(&due).await {
                Ok(CommunityResponse::Held) => Outcome::Held,
                Ok(CommunityResponse::Refused { reason }) => {
                    info!(
                        community = %due.community,
                        peer = %due.peer.fmt_short(),
                        "a node refused the withdrawal: {reason}"
                    );
                    Outcome::Refused
                }
                Ok(other) => {
                    debug!("a withdrawal not taken now: {other:?}");
                    Outcome::NotNow
                }
                Err(e) => {
                    debug!(peer = %due.peer.fmt_short(), "delivering a withdrawal: {e:#}");
                    Outcome::NotNow
                }
            };
            if self
                .db
                .delivered(&due.community, &due.peer, outcome, now_ms())?
            {
                info!(community = %due.community, "your leaving reached the community");
            }
        }
        Ok(())
    }

    /// Pushes one withdrawal to one peer, from the media endpoint: it's
    /// one endpoint, so the peer can take one at a time from it.
    async fn push_withdrawal(&self, due: &OutboxDue) -> Result<CommunityResponse> {
        self.ask_once(
            due.peer,
            &CommunityRequest::Deliver {
                community: due.community,
                record: due.record.clone(),
            },
        )
        .await
    }

    /// One request to `peer`'s media endpoint, from this node's, on a
    /// connection of its own, and the answer.
    async fn ask_once(
        &self,
        peer: EndpointId,
        req: &CommunityRequest,
    ) -> Result<CommunityResponse> {
        let media = self
            .endpoints
            .as_ref()
            .and_then(|e| e.media.as_ref())
            .context("no media endpoint to ask from")?;
        let conn = tokio::time::timeout(
            network_wait(PULL_WAIT),
            media
                .endpoint
                .connect(EndpointAddr::new(peer), COMMUNITY_ALPN),
        )
        .await
        .map_err(|_| anyhow!("its media endpoint didn't answer in time"))??;
        let answer = ask(&conn, req).await;
        conn.close(0u32.into(), b"done");
        answer
    }

    /// Takes a withdrawal pushed by `asker` (ADR 0048, "Delivering the
    /// withdrawal"): a `membership_withdrawal` in a community this node
    /// subscribes to, through the ordinary checks, and nothing else. Never
    /// work: nothing about `asker` is noted.
    fn answer_deliver(
        &self,
        community: &CommunityId,
        record: &SignedObject,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        let refused = |reason: &str| {
            Ok(CommunityResponse::Refused {
                reason: reason.into(),
            })
        };
        let Ok(Payload::Community(r)) = record.verify() else {
            return refused("not a signed community record");
        };
        if !matches!(r.body, CommunityBody::MembershipWithdrawal(_)) {
            return refused("only a membership withdrawal is taken this way");
        }
        if r.community_of(record.id()) != *community {
            return refused("the record is in another community");
        }
        if !self.db.subscription_active(community)? {
            return refused("this node doesn't carry the community");
        }
        match self.receive_community(record, Some(*asker)) {
            Ok(_) if self.db.community_stored(&record.id())? => Ok(CommunityResponse::Held),
            Ok(other) => Ok(CommunityResponse::Error {
                message: format!("not taken now: {other:?}"),
            }),
            Err(e) => refused(&format!("{e:#}")),
        }
    }

    /// After a resubscription, each round: the owner's own links are stored
    /// again, the earliest first, so pull sync carries any that didn't get
    /// out, and a peer that never got them can't make the owner a member
    /// again. Once the community has caught up and read its membership, a
    /// leaving left undecided is decided, and its withdrawal signed if it was
    /// public. Then, 24 hours after the owner's withdrawal, the reactivation
    /// is signed and the outbox empties.
    fn rejoin_if_due(&self, community: &CommunityId) -> Result<()> {
        for link in self.db.own_links(community)? {
            if !self.db.community_stored(&link.id())?
                && let Err(e) = self.receive_community(&link, None)
            {
                debug!(%community, "an own link isn't taken yet: {e:#}");
            }
        }
        let owner = self.signer.identity();
        let now = now_ms();
        if let Some(after) = self.db.departure_due(community, &owner, now)? {
            self.sign_own_link(
                community,
                CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after }),
            )?;
            info!(%community, "you'd left as a recognized member: signed the withdrawal");
            return Ok(());
        }
        let Some((withdrawal, from)) = self.db.reactivation_due(community, &owner, now)? else {
            return Ok(());
        };
        if now < from {
            return Ok(());
        }
        self.sign_own_link(
            community,
            CommunityBody::MembershipReactivation(MembershipReactivation { withdrawal }),
        )?;
        self.db.empty_outbox(community)?;
        info!(%community, "a recognized member again: signed the reactivation");
        Ok(())
    }

    /// One community from one peer's media endpoint, through a viewing
    /// endpoint. First, for a potential peer, or a reachable one that has
    /// served nothing checked for a day, its founding record is asked for
    /// and checked, so a quiet community's peers stay reachable. If the
    /// answer ends without it, the peer doesn't carry the community now,
    /// and nothing more is asked of it. A peer that served a record that
    /// passed the checking path is reachable; then it's asked for
    /// referrals, once a day.
    ///
    /// A peer already not carrying the community is asked for the founding
    /// record alone, and pulled from only once it has served it (ADR 0047,
    /// amended 2026-12-22, part 2). A record that fails its checks is a
    /// failure then, not the sign.
    async fn pull_community(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        pulled: &mut Pulled,
    ) -> Result<PullAnswer> {
        let before = pulled.stored;
        let done = self.pull_community_once(community, peer, pulled).await;
        if done.as_ref().is_err_and(timed_out) {
            pulled.timed_out += 1;
            pulled.timed_out_of.push(peer);
        }
        self.record(|| {
            Ok(CommunityDecision::Pulled {
                community: *community,
                peer,
                records: pulled.stored.saturating_sub(before),
                served: match &done {
                    // What it stored before a pause stopped it.
                    Ok(PullAnswer::Stopped) => Some(pulled.stored > before),
                    Ok(answer) => Some(*answer == PullAnswer::Served),
                    Err(_) => None,
                },
                at_ms: now_ms(),
            })
        });
        done
    }

    async fn pull_community_once(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        pulled: &mut Pulled,
    ) -> Result<PullAnswer> {
        // The stretch of being active this pull belongs to: it ends with
        // it.
        let Some(run) = self.db.subscription_run(community)? else {
            return Ok(PullAnswer::Stopped);
        };
        pulled.pulls += 1;
        let (_lease, conn) = self.connect_viewing(peer, ConnKind::Pull).await?;
        // Paused or ended while the connection was made.
        if self.interrupted(community, run)? {
            conn.close(0u32.into(), b"done");
            return Ok(PullAnswer::Stopped);
        }
        let mut served = false;
        let recheck = self.db.not_carrying(community, &peer)?;
        let check = recheck || self.db.needs_check(community, &peer, now_ms())?;
        if check {
            // Set if the pull ends here.
            let ended = match self.founding_over(&conn, community, peer).await {
                Ok((Some(obj), request)) => {
                    let stored = self.store_founding(community, &obj, peer, request);
                    served = stored.is_ok();
                    if matches!(stored, Ok(true)) {
                        self.note_work(community, peer, BTreeSet::from([obj.signer()]))?;
                    }
                    match stored {
                        Err(e) if recheck => {
                            Some(Err(e.context("its founding record didn't check out")))
                        }
                        _ => None,
                    }
                }
                Ok((None, _)) => Some(Ok(PullAnswer::NotCarrying)),
                Err(e) => Some(Err(e)),
            };
            if self.interrupted(community, run)? {
                conn.close(0u32.into(), b"done");
                return Ok(PullAnswer::Stopped);
            }
            if let Some(ended) = ended {
                conn.close(0u32.into(), b"done");
                return ended;
            }
        }
        let pull = Pull {
            core: self,
            conn: &conn,
            community,
            peer,
            run,
        };
        let before = pulled.stored;
        let done = pull.run(pulled).await;
        conn.close(0u32.into(), b"done");
        // A pause stopped it (§4.1). What came in before is kept and
        // credited, and nothing more is made of the pull: the peer isn't
        // noted as having served or failed, the node refused to go on, and
        // nothing is sent from the media endpoint after it. So too if the
        // subscription is active again: a peer is asked for the founding
        // record first after a resume, and introduced to after that
        // (`needs_check`), which a pull begun before the pause can't stand
        // in for.
        if self.interrupted(community, run)? {
            return Ok(PullAnswer::Stopped);
        }
        served |= pulled.stored > before;
        if served && self.db.note_served(community, &peer, now_ms())? {
            self.community_diag.returned();
        }
        // Answered to its end with nothing new, by a peer whose founding
        // record needed no check: it carries the community, and has served
        // that record since this node last resumed (`needs_check`).
        let quiet = !served && !check && done.is_ok();
        // The founding record a check brought (`founding_served`) counts as
        // served in the first pull after it: where nothing else is
        // published, no pull brings a record for a day, and until then no
        // node would know of this one (amended 2026-12-26).
        let first = quiet && self.db.never_asked(community, &peer, now_ms())?;
        if (served || quiet)
            && let Err(e) = self
                .ask_referrals(community, peer, served || first, run)
                .await
        {
            debug!("no referrals from {}: {e:#}", peer.fmt_short());
        }
        done.map(|()| match served {
            true => PullAnswer::Served,
            false => PullAnswer::Unserved,
        })
    }
}

/// Why a request for a community wasn't sent: its network work stops at
/// once when it's paused or ended (ADR 0047 §4.1).
pub(crate) const STOPPED: &str = "the subscription was paused or ended";

/// How a peer answered a pull of a community. One that didn't answer, was
/// busy or broke off is an error instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PullAnswer {
    /// With a record that passed the checking path.
    Served,
    /// With none.
    Unserved,
    /// Without the founding record it was asked for: it doesn't carry the
    /// community now.
    NotCarrying,
    /// The subscription was paused or ended before the pull was over: its
    /// work stops at once (ADR 0047 §4.1), and this says nothing of the
    /// peer.
    Stopped,
}

/// A peer's answer to `get` the founding record of `community`, if it sent
/// it.
/// Everything `peer` sends in answer to a `get` of `community`'s founding
/// record over `conn`, asked or not.
async fn founding_records(conn: &Connection, community: &CommunityId) -> Result<Vec<SignedObject>> {
    let asked = ask(
        conn,
        &CommunityRequest::Get {
            community: *community,
            ids: vec![community.founding()],
        },
    )
    .await?;
    let CommunityResponse::Records { records, .. } = asked else {
        bail!("it answered `get` with something else");
    };
    Ok(records)
}

/// Core's `subscribing`, held: what changes a subscription, or opens or
/// ends its check, takes it by reference.
pub(crate) type Subscribing<'a> = std::sync::MutexGuard<'a, ()>;

/// A founding record passed its checks and found no room in the community
/// budget. On the error, so a check can tell it from a record that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoRoomForFounding;

impl std::fmt::Display for NoRoomForFounding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the founding record found no room in the community budget")
    }
}

impl std::error::Error for NoRoomForFounding {}

/// Why a connection to a peer's media endpoint failed: it didn't answer
/// within the wait, or the attempt failed. On the error, so a try's
/// failure can be counted by cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnectFailure {
    TimedOut,
    Errored,
}

impl std::fmt::Display for ConnectFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TimedOut => "its media endpoint didn't answer in time",
            Self::Errored => "couldn't connect to its media endpoint",
        })
    }
}

impl std::error::Error for ConnectFailure {}

/// A request that had no answer within the wait. On the error, so a pull
/// that timed out can be counted apart from one that failed otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AnswerTimedOut;

impl std::fmt::Display for AnswerTimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("its node didn't answer in time")
    }
}

impl std::error::Error for AnswerTimedOut {}

/// Whether a pull stopped on a wait that ran out: the connection's
/// (`ConnectFailure::TimedOut`) or a request's (`AnswerTimedOut`).
fn timed_out(e: &anyhow::Error) -> bool {
    e.downcast_ref::<ConnectFailure>() == Some(&ConnectFailure::TimedOut)
        || e.downcast_ref::<AnswerTimedOut>().is_some()
}

/// Times the phases of a round, one after another.
struct Timer<'a> {
    diag: &'a crate::community_diag::Diag,
    since: Instant,
}

impl<'a> Timer<'a> {
    fn new(diag: &'a crate::community_diag::Diag) -> Self {
        Self {
            diag,
            since: Instant::now(),
        }
    }

    /// The time since the last lap, to `phase`.
    fn lap(&mut self, phase: PhaseKind) {
        let now = Instant::now();
        self.diag.phase(phase, now - self.since);
        self.since = now;
    }
}

/// What came of `ask_referrals_of`: the introduction's answer and the
/// referrals, each if asked; whether the peer answered anything, and
/// whether it answered busy.
#[derive(Default)]
struct Exchange {
    introduced: Option<Result<Option<IntroductionOutcome>>>,
    referrals: Option<Result<Vec<EndpointId>>>,
    answered: bool,
    busy: bool,
}

/// The answer to an introduction that came to `taken` (ADR 0047 §4.2,
/// amended for run E). Deferred doesn't say why: too many today, the
/// tables full, an exclusion, or no active subscription.
fn introduction_outcome(taken: Referral) -> IntroductionOutcome {
    match taken {
        Referral::Taken => IntroductionOutcome::Accepted,
        // One noted as not carrying the community is a peer too, and is
        // told no more than any: what this node made of it stays here.
        Referral::Known | Referral::Back => IntroductionOutcome::Known,
        Referral::Excluded | Referral::TooMany | Referral::Full | Referral::NotSubscribed => {
            IntroductionOutcome::Deferred
        }
    }
}

/// `v` in a random order.
pub(crate) fn shuffled<T>(mut v: Vec<T>) -> Vec<T> {
    v.sort_by_cached_key(|_| {
        let mut bytes = [0; 8];
        let _ = getrandom::fill(&mut bytes);
        u64::from_le_bytes(bytes)
    });
    v
}

/// One community being pulled from one peer, over one connection.
pub(crate) struct Pull<'a> {
    pub(crate) core: &'a Core,
    pub(crate) conn: &'a Connection,
    pub(crate) community: &'a CommunityId,
    pub(crate) peer: EndpointId,
    /// The stretch of being active it began in (`subscription_run`).
    pub(crate) run: i64,
}

impl Pull<'_> {
    async fn run(&self, pulled: &mut Pulled) -> Result<()> {
        let db = &self.core.db;
        self.fetch_waited_for(pulled).await?;
        let mut pages = 0;
        let mut path_pages = MAX_PATH_PAGES;
        for scope in Scope::SYNC_ORDER {
            // Discussion is asked for from this node's horizon on, if it
            // has one (ADR 0049, 6.0f).
            let since = match scope {
                Scope::Discussion => self.core.discussion_since(self.community),
                _ => None,
            };
            loop {
                if pages == MAX_PAGES {
                    return Ok(());
                }
                // Paused or ended meanwhile: its work stops at once.
                if self.core.interrupted(self.community, self.run)? {
                    return Ok(());
                }
                pages += 1;
                let known = db.community_cursor(&self.peer, self.community, scope)?;
                let never_answered = known.is_none();
                let (after, epoch) = known.unwrap_or_default();
                let req = CommunityRequest::Ids {
                    community: *self.community,
                    scope,
                    after,
                    epoch: epoch.clone(),
                    since_ms: since,
                };
                let answer = match self.ask(&req).await {
                    Ok(answer) => answer,
                    // A node built before stage 6 can't read a request
                    // for discussion, and ends the connection on it. It
                    // has served the scopes before it: the pull ends here
                    // and isn't a failure. A peer that has answered for
                    // discussion before fails as it does anywhere else,
                    // and so does one that says it's busy.
                    Err(e) if scope == Scope::Discussion && never_answered && !is_busy(&e) => {
                        debug!(
                            peer = %self.peer.fmt_short(),
                            "no answer for discussion from a peer that never gave one: {e:#}"
                        );
                        return Ok(());
                    }
                    Err(e) => return Err(e),
                };
                let CommunityResponse::Ids {
                    epoch: theirs,
                    records,
                    more,
                } = answer
                else {
                    bail!("it answered `ids` with something else");
                };
                // A new epoch lists from the start.
                let after = if theirs == epoch {
                    after
                } else {
                    if !epoch.is_empty() {
                        pulled.new_epochs += 1;
                    }
                    if scope == Scope::Discussion {
                        db.discussion_list_restarted(self.community, &self.peer)?;
                    }
                    0
                };
                let before = match scope {
                    Scope::Discussion => db.discussion_before(&self.peer, self.community)?,
                    _ => Before::default(),
                };
                let last = last_listed(after, &records)?;
                pulled.listed += records.len();
                // How far this list of discussion was tried already, when
                // its cursor waits behind a record that waits.
                let tried = match scope {
                    Scope::Discussion if theirs == epoch => {
                        db.community_tried(&self.peer, self.community, scope)?
                    }
                    _ => 0,
                };
                let (held_back, fetch_error) = self
                    .fetch_lacking(scope, since, tried, &records, &mut path_pages, pulled)
                    .await?;
                // The cursor moves past a record once it's stored, or was
                // refused for good: one still waiting, dropped or not
                // fetched is listed again next time (§2.3: offered again).
                // It also moves past what this node passed by without
                // fetching it (ADR 0049, 6.0f): discussion outside its
                // horizon or with no room, and a record that waited out
                // its 20 minutes from this peer. None of those is held
                // back, and none marks the community behind.
                let cursor = cursor_after(after, &records, |id| {
                    Ok(held_back.contains(id) || db.community_pending(id)?)
                })?;
                // In discussion a record let go or refused for room isn't
                // asked for again. While the cursor waits behind a record
                // that waits, what was settled past it is noted, so a
                // round doesn't fetch it all again for those 20 minutes.
                let noted = if scope == Scope::Discussion {
                    let settled = cursor_after(after, &records, |id| Ok(held_back.contains(id)))?;
                    let tried = settled.max(tried).max(cursor);
                    db.set_discussion_cursor(
                        &self.peer,
                        self.community,
                        cursor,
                        tried,
                        &theirs,
                        before,
                    )?
                } else {
                    db.set_community_cursor(&self.peer, self.community, scope, cursor, &theirs)?;
                    true
                };
                if let Some(e) = fetch_error {
                    return Err(e);
                }
                // A thread was reopened while this page was read, and what
                // it passed by may be in now: it's read again.
                if !noted {
                    continue;
                }
                if cursor != last {
                    break;
                }
                // This peer's list read to its end: one is enough to
                // catch up in this scope (§4.5).
                if !more {
                    // When each scope was last read to its end: a witness
                    // signs nothing on older news (ADR 0049, 6.1).
                    db.list_read(self.community, scope, now_ms())?;
                    if scope == Scope::Membership {
                        db.membership_read(self.community)?;
                    }
                    // A first fill knows of every file from here (ADR
                    // 0047, amended 2026-12-10).
                    if scope == Scope::Content {
                        db.fill_posts_listed(self.community, now_ms())?;
                    }
                    if db.scope_read(self.community, scope)? {
                        info!(community = %self.community.fmt_short(), "caught up");
                    }
                    break;
                }
            }
        }
        // Last, in what's left of the pull's pages: after a reopening
        // dated far back it lists a great deal, and what's new doesn't
        // wait for it.
        self.read_reopened(pages, path_pages, pulled).await
    }

    /// After a thread was reopened, reads this peer's list of discussion
    /// once more: from its start to where this node's cursor was when the
    /// reopening came, and only what's dated from the reopening on, less
    /// the 10 minutes a clock may run ahead (ADR 0049, amended
    /// 2026-12-29; `community_reopened`). What the node passed by or let
    /// go while the thread was closed, and is in again, is all there.
    /// Each record is treated as in any page of the list.
    async fn read_reopened(
        &self,
        mut pages: usize,
        mut path_pages: usize,
        pulled: &mut Pulled,
    ) -> Result<()> {
        let db = &self.core.db;
        while pages < MAX_PAGES && !self.core.interrupted(self.community, self.run)? {
            let Some((again, before)) = db.discussion_again(&self.peer, self.community)? else {
                break;
            };
            pages += 1;
            // No further back than this node's horizon is now.
            let since = match self.core.discussion_since(self.community) {
                Some(horizon) => again.since_ms.max(horizon),
                None => again.since_ms,
            };
            let req = CommunityRequest::Ids {
                community: *self.community,
                scope: Scope::Discussion,
                after: again.after,
                epoch: again.epoch.clone(),
                since_ms: Some(since),
            };
            let CommunityResponse::Ids {
                epoch,
                mut records,
                more,
            } = self.ask(&req).await?
            else {
                bail!("it answered `ids` with something else");
            };
            // A new epoch: the cursor starts over at the next pull, and
            // what the reopening lets in is offered with the rest.
            if epoch != again.epoch {
                db.set_discussion_again(&self.peer, self.community, None, before)?;
                break;
            }
            let last = last_listed(again.after, &records)?;
            pulled.listed += records.len();
            // What's past the reading's end is the cursor's.
            records.retain(|r| r.seq <= again.until);
            let (held_back, fetch_error) = self
                .fetch_lacking(
                    Scope::Discussion,
                    Some(since),
                    again.tried,
                    &records,
                    &mut path_pages,
                    pulled,
                )
                .await?;
            let after = cursor_after(again.after, &records, |id| {
                Ok(held_back.contains(id) || db.community_pending(id)?)
            })?;
            let settled = cursor_after(again.after, &records, |id| Ok(held_back.contains(id)))?;
            let waits = records.last().is_some_and(|r| after < r.seq);
            let to = match waits || (more && last < again.until) {
                true => Some((after, settled.max(again.tried).max(after))),
                false => None,
            };
            db.set_discussion_again(&self.peer, self.community, to, before)?;
            if let Some(e) = fetch_error {
                return Err(e);
            }
            // It's listed again next time, as any record that waits is.
            if waits {
                break;
            }
        }
        Ok(())
    }

    /// Asks this peer, by ID, for vouchers this community's walks wait for
    /// (ADR 0048, "Issuer basis": a walk fetches what's missing with
    /// `get`). A voucher past its 60 days is taken only once something
    /// here names it or waits for it, and a list read oldest first offers
    /// it before that, once: without this a node new to a community older
    /// than that held the newest vouchers for good with none of them
    /// proved. A page of them a peer a round, starting somewhere else in
    /// their order each time, so ones nobody has don't keep the rest from
    /// being asked for. Each that comes wakes the vouchers waiting for it,
    /// and the next walk finds what it waits for in turn: a generation of
    /// the chain a round.
    async fn fetch_waited_for(&self, pulled: &mut Pulled) -> Result<()> {
        let mut start = [0; 16];
        let _ = getrandom::fill(&mut start);
        let from: String = start.iter().map(|b| format!("{b:02x}")).collect();
        let waited = self
            .core
            .db
            .walk_missing(self.community, &from, MAX_GET_IDS)?;
        if waited.is_empty() {
            return Ok(());
        }
        // None is held back for a list to offer again, and a voucher
        // waits for nothing but its founding record, which is here.
        self.fetch(
            AskedAs::Needed,
            &waited,
            &HashMap::new(),
            pulled,
            &mut HashSet::new(),
            &mut Vec::new(),
        )
        .await
    }

    /// Fetches the listed records this node lacks, deletes first, then the
    /// rest oldest first, and runs each through the checking path, then
    /// what any of them waits for. Returns those held back: dropped as the
    /// pending table was full, or never fetched for an error, which comes
    /// too, after what came before it was kept.
    ///
    /// Some it passes by without fetching, and the cursor moves past them
    /// (ADR 0049, 6.0f): in any scope, a record that waited out its 20
    /// minutes after this peer sent it; in discussion, one the list dates
    /// at or before `since`, this node's horizon, one at or before
    /// `tried` in the list, a reply its author took back, any while
    /// discussion has no room and none of its own to give, and a delete of
    /// a record this node doesn't hold. While newcomers' talk is under
    /// pressure, also a newcomer's reply the store would refuse, and one
    /// whose entry gives no author or no date: those are offered again
    /// once there's room (`community_room_again`). Only a record with
    /// no room, in the other scopes, marks the community behind.
    async fn fetch_lacking(
        &self,
        scope: Scope,
        since: Option<i64>,
        tried: u64,
        listed: &[HeldRecord],
        path_pages: &mut usize,
        pulled: &mut Pulled,
    ) -> Result<(HashSet<ObjectId>, Option<anyhow::Error>)> {
        let db = &self.core.db;
        let discussion = scope == Scope::Discussion;
        // With no room for another ordinary record, only essential ones
        // are fetched; the rest are passed over until room comes (§4.5).
        // Discussion makes its own room from what it holds past its half
        // (ADR 0049, 6.0d), and is passed by only when it couldn't.
        let full = match discussion {
            true => self.core.discussion_full(self.community)?,
            false => self.core.ordinary_full(self.community),
        };
        // Whether newcomers' talk is under pressure here, in the room this
        // community has for it: then the store is asked of each reply a
        // newcomer signed whether it would take it (6.0f, amended
        // 2026-12-30).
        let pressed_in = match discussion {
            true => self.core.newcomers_pressed_in(self.community)?,
            false => None,
        };
        let now = now_ms();
        let mut lacking = Vec::new();
        let mut deletes = Vec::new();
        let mut passed_over = false;
        let mut past_level = false;
        // For the simulator's log: the discussion passed by, with why.
        #[cfg(feature = "sim")]
        let mut passed: Vec<(ObjectId, &'static str)> = Vec::new();
        #[cfg(feature = "sim")]
        let logging = discussion && db.standing_log().on();
        #[cfg(feature = "sim")]
        let mut pass = |id: ObjectId, why: &'static str| {
            if logging {
                passed.push((id, why));
            }
        };
        #[cfg(not(feature = "sim"))]
        let pass = |_: ObjectId, _: &'static str| {};
        // Members' talk passed by for want of room, as bytes: what has
        // to be free before discussion is listed again.
        let mut short = None::<u64>;
        for r in listed {
            if db.community_has(&r.id)? {
                continue;
            }
            if db.community_waited_out(&self.peer, &r.id, now)? {
                pulled.passed_by += 1;
                pass(r.id, "waited_out");
                continue;
            }
            // Tried from this list already, and not here: let go since,
            // or refused for room (`Db::set_discussion_cursor`).
            if discussion && r.seq <= tried {
                pulled.passed_by += 1;
                pass(r.id, "tried");
                continue;
            }
            if discussion && before_horizon(r, since) {
                pulled.passed_by += 1;
                pass(r.id, "before_horizon");
                continue;
            }
            // A reply whose author's day is full here, by the replies this
            // node holds (6.0e): not held if fetched, so not fetched.
            if discussion
                && r.kind == "reply"
                && let (Some(author), Some(published_ms)) = (r.author, r.published_ms)
                && db.discussion_day_full(self.community, &author, published_ms)?
            {
                pulled.passed_by += 1;
                pass(r.id, "day_full");
                continue;
            }
            // A reply its author took back, by a tombstone here (6.0g):
            // its text wouldn't be taken. It's fetched only where another
            // reply is held under it (`fetch_path`).
            if discussion
                && r.kind == "reply"
                && let Some(author) = r.author
                && db.discussion_entombed(&r.id, &author)?
            {
                pulled.passed_by += 1;
                pass(r.id, "entombed");
                continue;
            }
            if let Some(room) = &pressed_in
                && let Some(why) = self.past_level(r, room)?
            {
                past_level = true;
                pulled.passed_by += 1;
                pass(r.id, why);
                continue;
            }
            if full
                && !crate::community_budget::essential_on_arrival(self.community, &r.id, &r.kind)
            {
                match discussion {
                    true => {
                        pulled.passed_by += 1;
                        pass(r.id, "no_room");
                        // A list gives no sizes: a small record's for a
                        // recognized member's reply, and nothing for a
                        // newcomer's, which is owed no room.
                        let members = r.kind == "reply"
                            && match r.author {
                                Some(author) => db.discussion_member(self.community, &author)?,
                                None => false,
                            };
                        *short.get_or_insert(0) += match members {
                            true => crate::community_budget::SMALL_RECORD,
                            false => 0,
                        };
                    }
                    false => passed_over = true,
                }
                continue;
            }
            // A delete of discussion whose entry names what it deletes:
            // taken up below, once it's known what else is fetched.
            if discussion
                && r.kind == "delete"
                && let Some(target) = r.target
            {
                deletes.push((r, target));
                continue;
            }
            lacking.push(r);
        }
        // A delete of discussion is for the nodes that hold what it
        // deletes (ADR 0049, 6.0g). A peer lists every delete signed since
        // this node's horizon, of older records too, since this node may
        // hold one as the context of a newer one. It takes those of records
        // it holds, or is about to fetch, and passes the others by: fetched,
        // such a delete would wait for its record and bring it in, and the
        // records above it. If it fetches that record later, the delete
        // comes beside it.
        //
        // Of a delete it passes by it keeps a tombstone (6.0g, change 10),
        // made from the signed delete and never from the entry: the
        // delete is fetched by itself, with nothing it names, its
        // signature checked, and the tombstone is under its signer.
        let mut unheld = Vec::new();
        for (r, target) in deletes {
            if db.community_has(&target)? || lacking.iter().any(|l| l.id == target) {
                lacking.push(r);
            } else {
                pulled.passed_by += 1;
                pass(r.id, "unheld");
                unheld.push((r.id, target));
            }
        }
        #[cfg(feature = "sim")]
        self.core
            .log_passed_by(self.community, self.peer, std::mem::take(&mut passed));
        if passed_over {
            db.set_behind(self.community, true)?;
        }
        if past_level {
            db.newcomers_passed_by(self.community)?;
        }
        if let Some(bytes) = short {
            db.discussion_passed_for_room(self.community, &self.peer, bytes)?;
        }
        // Stable: deletes first, and the rest as listed. Discussion by
        // the dates its entries give, the oldest first: with room short,
        // each that comes takes the place of an older reply, never of a
        // newer one (ADR 0049, 6.0d). A reply is dated no earlier than
        // the one it answers, so that one still comes before it.
        lacking.sort_by_key(|r| {
            let dated = match discussion {
                true => r.published_ms.unwrap_or(0),
                false => 0,
            };
            (r.kind != "delete", dated)
        });
        // What the list said of each, to hold what comes against.
        let hints: HashMap<ObjectId, &HeldRecord> = lacking
            .iter()
            .filter(|r| gives_hints(r))
            .map(|r| (r.id, *r))
            .collect();
        let mut held_back = HashSet::new();
        let mut missing = Vec::new();
        // A reply waits for its author's declaration, which a node asks
        // for once the reply has named it (6.2). So that a pull's replies
        // by an author this node holds nothing from don't all wait at
        // once, in room that waiting replies may not have (6.0d), the
        // oldest of each such author is fetched first, with what it waits
        // for. The rest then find the declaration here.
        if discussion {
            match self
                .fetch_unheard_first(
                    AskedAs::List,
                    &lacking,
                    &hints,
                    pulled,
                    &mut held_back,
                    &mut missing,
                )
                .await
            {
                Ok(came) => lacking.retain(|r| !came.contains(&r.id)),
                Err(e) => return Ok((held_back, Some(e))),
            }
        }
        if let Err(e) = self
            .fetch_listed(
                scope,
                &lacking,
                &hints,
                pulled,
                &mut held_back,
                &mut missing,
            )
            .await
        {
            return Ok((held_back, Some(e)));
        }
        if let Err(e) = self.fetch_tombstones(&unheld, pulled).await {
            return Ok((held_back, Some(e)));
        }
        // A listed record of discussion that waits for the record it's
        // under: the path above it is read and fetched from its far end
        // down, in place of asking for one missing parent a round (ADR
        // 0049, 6.0f). One still waiting from an earlier round is tried
        // again, while this pull has pages of `path` left.
        let mut parents = HashSet::new();
        let mut refused = HashSet::new();
        if discussion {
            for r in listed {
                let Some(parent) = db.community_waits_under(&r.id)? else {
                    continue;
                };
                parents.insert(parent);
                if let Err(e) = self
                    .fetch_path(r.id, path_pages, &mut refused, pulled)
                    .await
                {
                    return Ok((held_back, Some(e)));
                }
            }
        }
        // What they wait for, from the peer that sent them (§2.3, step 3).
        // Not a parent the path didn't bring: fetched alone it would wait
        // too, for its own.
        let mut seen = HashSet::new();
        missing.retain(|id| seen.insert(*id) && !parents.contains(id));
        let mut wanted = Vec::new();
        for id in missing {
            if !db.community_has(&id)? {
                wanted.push(id);
            }
        }
        wanted.truncate(MAX_GET_IDS);
        let mut ignored = Vec::new();
        if let Err(e) = self
            .fetch(
                AskedAs::Needed,
                &wanted,
                &HashMap::new(),
                pulled,
                &mut HashSet::new(),
                &mut ignored,
            )
            .await
        {
            return Ok((held_back, Some(e)));
        }
        Ok((held_back, None))
    }

    /// Whether the reply `entry` names is passed by in this peer's list
    /// while newcomers' talk is under pressure in `room`, and why (6.0f,
    /// amended 2026-12-30): a newcomer's reply this node's store would
    /// refuse, held against what the node has of its author and of the
    /// others now; or one its entry gives no author or no date of, which
    /// the store can't be asked of. Fetched, the first would be refused,
    /// or take the place of one that the next list offers.
    fn past_level(
        &self,
        entry: &HeldRecord,
        room: &DiscussionRoom,
    ) -> Result<Option<&'static str>> {
        if entry.kind != "reply" {
            return Ok(None);
        }
        let (Some(author), Some(published_ms)) = (entry.author, entry.published_ms) else {
            return Ok(Some("no_hint"));
        };
        let refused = self.core.db.discussion_would_refuse(
            self.community,
            &author,
            published_ms,
            &entry.id,
            room,
            &self.core.signer.identity(),
        )?;
        Ok(refused.then_some("past_level"))
    }

    /// Fetches the records that `entries` of this peer's list in `scope`
    /// name, in that order ([`Pull::fetch`]). A page of a list can be a
    /// thousand entries, and what this node's store would take of
    /// newcomers' talk changes as they come: so of discussion it's asked
    /// again before each request ([`Pull::past_level`]). What's asked for
    /// before an error ends it is settled, and the rest is held back.
    async fn fetch_listed(
        &self,
        scope: Scope,
        entries: &[&HeldRecord],
        hints: &HashMap<ObjectId, &HeldRecord>,
        pulled: &mut Pulled,
        held_back: &mut HashSet<ObjectId>,
        missing: &mut Vec<ObjectId>,
    ) -> Result<()> {
        let mut left = entries.iter();
        while left.len() > 0 {
            let pressed_in = match scope {
                Scope::Discussion => self.core.newcomers_pressed_in(self.community)?,
                _ => None,
            };
            let (mut asked, mut passed) = (Vec::new(), Vec::new());
            while asked.len() < MAX_GET_IDS
                && let Some(entry) = left.next()
            {
                let why = match &pressed_in {
                    Some(room) => self.past_level(entry, room)?,
                    None => None,
                };
                match why {
                    Some(why) => passed.push((entry.id, why)),
                    None => asked.push(entry.id),
                }
            }
            if !passed.is_empty() {
                pulled.passed_by += passed.len();
                self.core.db.newcomers_passed_by(self.community)?;
                #[cfg(feature = "sim")]
                self.core.log_passed_by(self.community, self.peer, passed);
            }
            self.fetch(AskedAs::List, &asked, hints, pulled, held_back, missing)
                .await
                .inspect_err(|_| held_back.extend(left.clone().map(|entry| entry.id)))?;
        }
        Ok(())
    }

    /// Of the listed replies `lacking`, fetches the oldest of each author
    /// this node holds nothing from, and then what those wait for: their
    /// authors' declarations, and the vouchers their bases name. The rest
    /// of each author's then find the declaration here. Returns the IDs
    /// asked for, which the caller needn't ask for again. `asked_as`: as
    /// what the replies are asked for, for the log.
    async fn fetch_unheard_first(
        &self,
        asked_as: AskedAs,
        lacking: &[&HeldRecord],
        hints: &HashMap<ObjectId, &HeldRecord>,
        pulled: &mut Pulled,
        held_back: &mut HashSet<ObjectId>,
        missing: &mut Vec<ObjectId>,
    ) -> Result<HashSet<ObjectId>> {
        let db = &self.core.db;
        let mut heard: HashMap<iroh::PublicKey, bool> = HashMap::new();
        let mut unheard = Vec::new();
        for r in lacking.iter().filter(|r| r.kind == "reply") {
            let Some(author) = r.author else { continue };
            if let std::collections::hash_map::Entry::Vacant(new) = heard.entry(author)
                && !*new.insert(db.discussion_heard(self.community, &author)?)
            {
                unheard.push(*r);
            }
        }
        if unheard.is_empty() {
            return Ok(HashSet::new());
        }
        let first: Vec<ObjectId> = unheard.iter().map(|r| r.id).collect();
        match asked_as {
            AskedAs::List => {
                self.fetch_listed(
                    Scope::Discussion,
                    &unheard,
                    hints,
                    pulled,
                    held_back,
                    missing,
                )
                .await?;
            }
            _ => {
                self.fetch(asked_as, &first, hints, pulled, held_back, missing)
                    .await?;
            }
        }
        let mut seen = HashSet::new();
        let mut early = Vec::new();
        for id in std::mem::take(missing) {
            if seen.insert(id) && !db.community_has(&id)? {
                early.push(id);
            }
        }
        self.fetch(
            AskedAs::Needed,
            &early,
            &HashMap::new(),
            pulled,
            &mut HashSet::new(),
            missing,
        )
        .await?;
        Ok(first.iter().chain(&early).copied().collect())
    }

    /// The next page of `thread` from this peer's list of it, for an
    /// owner who opened the thread (ADR 0049, 6.4): the list is read on
    /// from `after`, whatever its records' dates, up to the first page
    /// that names a record this node lacks, and at most
    /// `OPEN_LIST_PAGES` pages. That page's records are fetched in the
    /// order listed, which is the order the peer stored them, so each
    /// finds the one it's under here; then what they wait for. Each is
    /// taken only if there's room for it, by discussion's rules.
    ///
    /// Not passed by here, as a pull's list would: a record dated before
    /// the horizon, which is what opening is for, and one that waited out
    /// its 20 minutes from this peer, which opening asks for again
    /// (6.0f). Still passed by: a reply whose author's day is full here.
    pub(crate) async fn thread_page(
        &self,
        thread: &osp_proto::community::ThreadId,
        after: u64,
        pulled: &mut Pulled,
    ) -> Result<crate::community_reading::PageRead> {
        let db = &self.core.db;
        let listed_as = ObjectId::from_bytes(*thread.as_bytes());
        let mut after = after;
        let mut pages = 0;
        let (records, more) = loop {
            let req = CommunityRequest::Thread {
                community: *self.community,
                thread: listed_as,
                after,
            };
            let CommunityResponse::Ids { records, more, .. } = self.ask(&req).await? else {
                bail!("it answered `thread` with something else");
            };
            ensure!(
                records.len() <= MAX_THREAD_PAGE,
                "it listed more of a thread than a page holds"
            );
            let mut last = after;
            for r in &records {
                ensure!(r.seq > last, "it listed records out of order");
                last = r.seq;
            }
            pulled.listed += records.len();
            pages += 1;
            let mut lacks = false;
            for r in &records {
                if !db.community_stored(&r.id)? {
                    lacks = true;
                    break;
                }
            }
            after = last;
            if lacks || !more || pages == crate::community_reading::OPEN_LIST_PAGES {
                break (records, more);
            }
        };
        let mut lacking = Vec::new();
        for r in &records {
            if db.community_has(&r.id)? {
                continue;
            }
            if r.kind == "reply"
                && let (Some(author), Some(published_ms)) = (r.author, r.published_ms)
                && db.discussion_day_full(self.community, &author, published_ms)?
            {
                pulled.passed_by += 1;
                continue;
            }
            lacking.push(r);
        }
        let hints: HashMap<ObjectId, &HeldRecord> = lacking
            .iter()
            .filter(|r| gives_hints(r))
            .map(|r| (r.id, *r))
            .collect();
        let mut ids: Vec<ObjectId> = lacking.iter().map(|r| r.id).collect();
        let mut held_back = HashSet::new();
        let mut missing = Vec::new();
        let came = self
            .fetch_unheard_first(
                AskedAs::Thread,
                &lacking,
                &hints,
                pulled,
                &mut held_back,
                &mut missing,
            )
            .await?;
        ids.retain(|id| !came.contains(id));
        self.fetch(
            AskedAs::Thread,
            &ids,
            &hints,
            pulled,
            &mut held_back,
            &mut missing,
        )
        .await?;
        // One that waits for the record it's under: this peer stored
        // that one later, or this node let it go. The path above it.
        let mut path_pages = MAX_PATH_PAGES;
        let mut parents = HashSet::new();
        let mut refused = HashSet::new();
        for r in &records {
            let Some(parent) = db.community_waits_under(&r.id)? else {
                continue;
            };
            parents.insert(parent);
            self.fetch_path(r.id, &mut path_pages, &mut refused, pulled)
                .await?;
        }
        let mut seen = HashSet::new();
        let mut wanted = Vec::new();
        for id in missing {
            if seen.insert(id) && !parents.contains(&id) && !db.community_has(&id)? {
                wanted.push(id);
            }
        }
        wanted.truncate(MAX_GET_IDS);
        self.fetch(
            AskedAs::Needed,
            &wanted,
            &HashMap::new(),
            pulled,
            &mut HashSet::new(),
            &mut Vec::new(),
        )
        .await?;
        let mut stored = 0;
        let mut unkept = 0;
        for r in &records {
            match db.community_stored(&r.id)? {
                true if lacking.iter().any(|l| l.id == r.id) => stored += 1,
                true => {}
                false => unkept += 1,
            }
        }
        Ok(crate::community_reading::PageRead {
            after,
            more,
            stored,
            unkept,
        })
    }

    /// Fetches the signed deletes this peer listed of records this node
    /// doesn't hold, each named with the record its entry said it
    /// deletes, and keeps a tombstone from each (ADR 0049, 6.0g; change
    /// 10). Nothing else is fetched for them: not the record, nor what's
    /// above it. A delete that isn't of the record its entry named is bad
    /// data from this peer and makes nothing. One the peer doesn't send
    /// is left: its list's entry alone keeps nothing out.
    async fn fetch_tombstones(
        &self,
        unheld: &[(ObjectId, ObjectId)],
        pulled: &mut Pulled,
    ) -> Result<()> {
        let db = &self.core.db;
        for asked in unheld.chunks(MAX_GET_IDS) {
            let req = CommunityRequest::Get {
                community: *self.community,
                ids: asked.iter().map(|(id, _)| *id).collect(),
            };
            let CommunityResponse::Records { records, .. } = self.ask(&req).await? else {
                bail!("it answered `get` with something else");
            };
            for obj in records {
                let Some((_, target)) = asked.iter().find(|(id, _)| *id == obj.id()) else {
                    continue;
                };
                pulled.fetched += 1;
                let named = match obj.stored_payload() {
                    Ok(Payload::Community(record)) => record.deletes(),
                    _ => None,
                };
                if named != Some(*target) {
                    pulled.false_hints += 1;
                    continue;
                }
                match db.entomb_unheld(&obj, now_ms(), |o| self.core.verify_received(o)) {
                    Ok(true) => {
                        pulled.tombstones += 1;
                        #[cfg(feature = "sim")]
                        self.core
                            .log_entombed(self.community, self.peer, obj.id(), *target);
                    }
                    Ok(false) => {}
                    Err(e) => {
                        debug!(id = %obj.id().fmt_short(), "a listed delete was refused: {e:#}")
                    }
                }
            }
        }
        Ok(())
    }

    /// Reads the path above `record`, which waits for the record it's
    /// under, from this peer (ADR 0049, 6.0f): a page at a time, nearest
    /// first, until a record this node holds or the path's end. Then
    /// fetches the ones it lacks from that end down, so each is stored
    /// with its parent already there and only `record` waits; it's woken
    /// when the last of them is stored. What they wait for besides each
    /// other is fetched after them. The entries' hints pass nothing
    /// by: context is taken whatever its date. A path not read to a held
    /// record or its end within the pull's pages isn't fetched: `record`
    /// waits on, and is tried again next round, until its 20 minutes end.
    /// One whose path came whole and was refused doesn't wait on.
    async fn fetch_path(
        &self,
        record: ObjectId,
        pages: &mut usize,
        refused: &mut HashSet<ObjectId>,
        pulled: &mut Pulled,
    ) -> Result<()> {
        let db = &self.core.db;
        let mut lacking: Vec<HeldRecord> = Vec::new();
        let mut from = record;
        let mut known = false;
        loop {
            if *pages == 0 {
                return Ok(());
            }
            *pages -= 1;
            pulled.path_pages += 1;
            let req = CommunityRequest::Path {
                community: *self.community,
                record: from,
            };
            let CommunityResponse::Ids { records, more, .. } = self.ask(&req).await? else {
                bail!("it answered `path` with something else");
            };
            ensure!(
                records.len() <= MAX_THREAD_PAGE,
                "it listed more of a path than a page holds"
            );
            pulled.listed += records.len();
            let mut met = records.is_empty();
            for r in records {
                if db.community_stored(&r.id)? {
                    met = true;
                    break;
                }
                // An ID is the hash of bytes that hold its parent's, so
                // an honest path names no record twice.
                ensure!(
                    r.id != record && !lacking.iter().any(|l| l.id == r.id),
                    "it listed a record twice in one path"
                );
                // This pull fetched the path from here up already, and a
                // record of it was refused: it isn't read or fetched again.
                if refused.contains(&r.id) {
                    known = true;
                    break;
                }
                from = r.id;
                lacking.push(r);
            }
            if met || known || !more {
                break;
            }
        }
        lacking.reverse();
        let ids: Vec<ObjectId> = lacking.iter().map(|r| r.id).collect();
        let hints: HashMap<ObjectId, &HeldRecord> = lacking.iter().map(|r| (r.id, r)).collect();
        let mut missing = Vec::new();
        if !known {
            self.fetch(
                AskedAs::Path,
                &ids,
                &hints,
                pulled,
                &mut HashSet::new(),
                &mut missing,
            )
            .await?;
        }
        // What the path's records wait for besides each other (6.2): a
        // reply's author's declaration, and the vouchers its basis names.
        // Without them the context would wait out its 20 minutes, and
        // `record` with it.
        let mut seen = HashSet::new();
        let mut wanted = Vec::new();
        for id in missing {
            if seen.insert(id) && id != record && !ids.contains(&id) && !db.community_has(&id)? {
                wanted.push(id);
            }
        }
        self.fetch(
            AskedAs::Needed,
            &wanted,
            &HashMap::new(),
            pulled,
            &mut HashSet::new(),
            &mut Vec::new(),
        )
        .await?;
        // The path came whole. A record of it that is neither held nor
        // waiting now was refused, for room or by a limit, and would be
        // again: what waits below it on this path, `record` too, can't be
        // completed from this list, so it goes at once, as a reply with
        // no room for itself does. Left waiting, it held the list for its
        // 20 minutes, and its path was fetched again every round.
        let mut broken = known;
        for id in ids.iter().chain([&record]) {
            if db.community_stored(id)? {
                continue;
            }
            if !db.community_pending(id)? {
                broken = true;
                refused.insert(*id);
            } else if broken && self.core.let_waiting_go(self.community, id)? {
                refused.insert(*id);
                pulled.passed_by += 1;
            }
        }
        Ok(())
    }

    /// Asks for `ids`, a `get` at a time, until each has come or been
    /// passed by. The peer goes through those asked in order, leaves out
    /// any it may not serve and stops at the page bound, so those asked up
    /// to the last that came are settled and the rest are asked again.
    ///
    /// `asked_as` is for the event log alone. `hints`: what this peer's
    /// list said of some of them. A record that
    /// comes and isn't what its entry said is bad data from this peer (ADR
    /// 0049, 6.0f): it isn't taken from it, and the answer counts for
    /// nothing. A deleted structure record comes with its author's delete
    /// beside it (6.0g): the delete goes through the checking path first,
    /// so the record is never shown.
    async fn fetch(
        &self,
        asked_as: AskedAs,
        ids: &[ObjectId],
        hints: &HashMap<ObjectId, &HeldRecord>,
        pulled: &mut Pulled,
        held_back: &mut HashSet<ObjectId>,
        missing: &mut Vec<ObjectId>,
    ) -> Result<()> {
        let mut left = ids;
        while !left.is_empty() {
            let asked = &left[..left.len().min(MAX_GET_IDS)];
            let req = CommunityRequest::Get {
                community: *self.community,
                ids: asked.to_vec(),
            };
            let request = self
                .core
                .log_asked(self.community, self.peer, asked, asked_as);
            let (records, beside) = match self.ask(&req).await {
                Ok(CommunityResponse::Records { records, beside }) => Ok((records, beside)),
                Ok(_) => Err(anyhow!("it answered `get` with something else")),
                Err(e) => Err(e),
            }
            .inspect_err(|_| held_back.extend(left.iter().copied()))?;
            let mut deletes: HashMap<ObjectId, SignedObject> = HashMap::new();
            // A placement's post, beside it (ADR 0049, 6.1).
            // And a reply's text (6.2).
            let mut besides: HashMap<ObjectId, Came> = HashMap::new();
            // A placement's withdrawal, beside it (6.3).
            let mut withdrawals: HashMap<ObjectId, SignedObject> = HashMap::new();
            for b in beside {
                if let Some(delete) = b.delete {
                    deletes.insert(b.record, delete);
                }
                if let Some(withdrawal) = b.withdrawal {
                    withdrawals.insert(b.record, withdrawal);
                }
                if let Some(post) = b.post {
                    besides.insert(b.record, Came::Post(post));
                } else if let Some(text) = b.text {
                    besides.insert(b.record, Came::Text(text));
                }
            }
            let mut came: HashMap<ObjectId, SignedObject> =
                records.into_iter().map(|obj| (obj.id(), obj)).collect();
            came.retain(|id, obj| {
                let wanted = asked.contains(id);
                if !wanted {
                    self.core.log_unasked(request, self.peer, obj);
                }
                wanted
            });
            pulled.fetched += came.len();
            let mut settled = asked.len();
            if !came.is_empty() {
                settled = 1 + asked
                    .iter()
                    .rposition(|id| came.contains_key(id))
                    .unwrap_or(0);
            }
            // Records Kim lacked that passed the checking path are work
            // for the partner record (ADR 0047 §4.2), as their size; an
            // answer with any that failed counts for nothing.
            let (mut new_bytes, mut refused) = (0u64, false);
            let mut authors = BTreeSet::new();
            for id in &asked[..settled] {
                let Some(obj) = came.get(id) else { continue };
                if let Some(entry) = hints.get(id)
                    && !as_listed(entry, obj)
                {
                    refused = true;
                    pulled.false_hints += 1;
                    let bad = Err(anyhow!("it isn't what this peer's list said of it"));
                    self.core.log_came(request, self.peer, obj, &bad);
                    debug!(
                        id = %id.fmt_short(),
                        peer = %self.peer.fmt_short(),
                        "a record isn't what its peer's list said of it: bad data"
                    );
                    continue;
                }
                // Its author's delete, beside it: taken first. It waits
                // for the record, or is kept if a member's, and either way
                // the record that follows is never shown.
                if let Some(delete) = deletes.get(id) {
                    let its_own = matches!(
                        delete.stored_payload(),
                        Ok(Payload::Community(record)) if record.deletes() == Some(*id)
                    );
                    let taken = match its_own {
                        true => self
                            .core
                            .receive_community_as(delete, Some(self.peer), request),
                        false => Err(anyhow!("beside a record came what isn't its delete")),
                    };
                    pulled.fetched += 1;
                    match taken {
                        Ok(Received::Stored { woke }) => {
                            pulled.stored += 1 + woke;
                            if self.core.db.community_work_to_carry(&delete.id())? {
                                new_bytes += serde_json::to_vec(delete)?.len() as u64;
                                authors.insert(delete.signer());
                            }
                        }
                        Ok(_) => {}
                        Err(e) => {
                            refused = true;
                            debug!("a delete beside a record was refused: {e:#}")
                        }
                    }
                }
                // Its author's withdrawal, beside a placement: taken
                // first as well. It waits for the placement, which may
                // then come without its post (6.3).
                if let Some(withdrawal) = withdrawals.get(id) {
                    let its_own = matches!(
                        withdrawal.stored_payload(),
                        Ok(Payload::Community(record))
                            if matches!(&record.body, CommunityBody::PlacementWithdrawal(w)
                                if w.placement == *id)
                    );
                    let taken = match its_own {
                        true => {
                            self.core
                                .receive_community_as(withdrawal, Some(self.peer), request)
                        }
                        false => Err(anyhow!("beside a record came what isn't its withdrawal")),
                    };
                    pulled.fetched += 1;
                    match taken {
                        Ok(Received::Stored { woke }) => pulled.stored += 1 + woke,
                        Ok(_) => {}
                        Err(e) => {
                            refused = true;
                            debug!("a withdrawal beside a placement was refused: {e:#}")
                        }
                    }
                }
                let began = Instant::now();
                let beside = besides.get(id);
                let received =
                    self.core
                        .receive_community_beside(obj, beside, Some(self.peer), request);
                self.core
                    .community_diag
                    .phase(PhaseKind::Intake, began.elapsed());
                match received {
                    // Work for whoever served it, unless it's a record
                    // no recognized member's standing is behind (ADR
                    // 0049, 6.0i): a newcomer's reply or its delete, a
                    // declaration.
                    Ok(Received::Stored { woke }) => {
                        pulled.stored += 1 + woke;
                        if self.core.db.community_work_to_carry(id)? {
                            new_bytes += serde_json::to_vec(obj)?.len() as u64;
                            if let Some(beside) = beside {
                                new_bytes += beside.bytes()?;
                            }
                            authors.insert(obj.signer());
                        }
                    }
                    Ok(Received::Had | Received::Unneeded) => {}
                    // Past its author's day, or dated ahead: passed in
                    // this peer's list, and no fault of the peer's (6.0e).
                    Ok(Received::NotHeld { .. }) => pulled.passed_by += 1,
                    Ok(Received::Waiting { missing: m }) => missing.extend(m),
                    Ok(Received::Dropped) => {
                        held_back.insert(*id);
                    }
                    // Nothing after it comes in until there's room.
                    Ok(Received::NoRoom { essential: true }) => {
                        held_back.insert(*id);
                    }
                    // Passed over; its community is behind.
                    Ok(Received::NoRoom { essential: false }) => {}
                    Err(e) => {
                        refused = true;
                        debug!("a community record from a peer was refused: {e:#}")
                    }
                }
            }
            if !refused && new_bytes > 0 {
                self.core.db.credit_partner(
                    self.community,
                    &self.peer,
                    &self.peer,
                    Way::ServedMe,
                    new_bytes,
                    now_ms(),
                )?;
                // And work for vouching (ADR 0048 §5.1): one item for
                // each author, so one not by the day's worker credits it.
                for author in authors {
                    self.core
                        .note_work(self.community, self.peer, BTreeSet::from([author]))?;
                }
            }
            left = &left[settled..];
        }
        Ok(())
    }

    /// One request, if the subscription hasn't been paused or ended since
    /// the pull began.
    async fn ask(&self, req: &CommunityRequest) -> Result<CommunityResponse> {
        ensure!(!self.core.interrupted(self.community, self.run)?, STOPPED);
        let (answer, _bytes) = ask_sized(self.conn, req).await?;
        // For `osp-sim`: what the answer cost on the wire.
        #[cfg(feature = "sim")]
        self.core
            .pull_received
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .note(req, &answer, _bytes);
        Ok(answer)
    }
}

/// With the `sim` feature, `osp-sim` may cap the waits for a peer that
/// doesn't answer, for every node in the process (`set_network_wait`): on
/// the simulated network a peer cut off drops everything, so each try
/// waits out its timeout in real time while the test clock is meant to run
/// days. A live peer there answers in milliseconds, so a shorter wait
/// still tells the two apart. Zero: the real waits.
static NETWORK_WAIT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `wait`, or the cap `osp-sim` set if it's shorter.
pub(crate) fn network_wait(wait: Duration) -> Duration {
    match NETWORK_WAIT_MS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => wait,
        ms => wait.min(Duration::from_millis(ms)),
    }
}

/// Caps every node's waits for a peer that doesn't answer, in this process
/// (`network_wait`). For `osp-sim` only.
#[cfg(feature = "sim")]
pub fn set_network_wait(wait: Duration) {
    NETWORK_WAIT_MS.store(
        wait.as_millis().max(1) as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// With the `sim` feature, a test may slow every node's `have` answers in
/// the process (`set_have_answer_delay`): a peer that takes its time over
/// one, which the simulated network has no other way to make. Zero: none.
/// A built node has neither this nor the wait it adds.
#[cfg(feature = "sim")]
static HAVE_ANSWER_DELAY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Waits, before `req` is answered, the time a test set, if `req` is a
/// `have` and one is set.
#[cfg(feature = "sim")]
async fn have_answer_delay(req: &CommunityRequest) {
    let ms = HAVE_ANSWER_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed);
    if ms > 0 && matches!(req, CommunityRequest::Have { .. }) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
}

/// Makes every node in this process wait `delay` before it answers a
/// `have`, until set to zero again (`have_answer_delay`). For tests only.
#[cfg(feature = "sim")]
pub fn set_have_answer_delay(delay: Duration) {
    HAVE_ANSWER_DELAY_MS.store(
        delay.as_millis() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// One request in its own stream, and its answer.
pub(crate) async fn ask(conn: &Connection, req: &CommunityRequest) -> Result<CommunityResponse> {
    Ok(ask_sized(conn, req).await?.0)
}

/// `ask`, and the bytes the answer's frame held.
async fn ask_sized(conn: &Connection, req: &CommunityRequest) -> Result<(CommunityResponse, u32)> {
    let asked = async {
        let (mut send, mut recv) = conn.open_bi().await?;
        write_frame(&mut send, req).await?;
        send.finish()?;
        read_frame_sized(&mut recv, MAX_ANSWER_FRAME).await
    };
    match tokio::time::timeout(network_wait(PULL_WAIT), asked).await {
        // Busy, as the community protocol answers it, or as the strangers'
        // limit closes the connection (ADR 0047 §4.2, busy peers).
        Ok(Ok((CommunityResponse::Error { message }, _))) if message == crate::social::BUSY => {
            Err(anyhow::Error::new(PeerBusy))
        }
        Ok(Ok((CommunityResponse::Error { message }, _))) => {
            bail!("its node answered: {message}")
        }
        Ok(Ok(resp)) => Ok(resp),
        Ok(Err(e)) => match conn.close_reason() {
            Some(reason) if closed_busy(&reason) => Err(e.context(PeerBusy)),
            _ => Err(e),
        },
        Err(_) => Err(anyhow::Error::new(AnswerTimedOut)),
    }
}

/// Whether one of `authors` sent the last bytes of `seen`'s download, as
/// the source whose attempt completed it; and the checked bytes `authors`
/// and the other nodes sent of it.
fn sent_by_authors(seen: &crate::store::Observed, authors: &[EndpointId]) -> (bool, u64, u64) {
    let by_author = seen
        .per_source
        .iter()
        .rev()
        .find(|(_, o)| *o == crate::store::Outcome::Completed)
        .is_some_and(|(n, _)| authors.contains(n));
    let (mut from_authors, mut from_others) = (0, 0);
    for (n, bytes) in &seen.sent {
        if authors.contains(n) {
            from_authors += bytes;
        } else {
            from_others += bytes;
        }
    }
    (by_author, from_authors, from_others)
}

/// One community file being fetched, counted while it lasts.
struct Fetching<'a>(&'a crate::community_copies::Room);

impl<'a> Fetching<'a> {
    fn start(room: &'a crate::community_copies::Room) -> Self {
        use std::sync::atomic::Ordering;
        let now = room.fetching.fetch_add(1, Ordering::Relaxed) + 1;
        room.most_fetching.fetch_max(now, Ordering::Relaxed);
        Self(room)
    }
}

impl Drop for Fetching<'_> {
    fn drop(&mut self) {
        self.0
            .fetching
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Whether a list's entry dates a record of discussion at or before this
/// node's horizon, so it's passed by without being fetched (ADR 0049,
/// 6.0f). A hint, never a fact: it only passes the record in this one
/// peer's list. Never a delete, which is taken with the record it deletes
/// whatever its own date. With no horizon, or no date in the entry,
/// nothing is passed.
///
/// The day's limit for each author (6.0e) joins this with replies (6.2):
/// counted from the records this node holds, never from what lists say.
fn before_horizon(entry: &HeldRecord, since: Option<i64>) -> bool {
    entry.kind != "delete"
        && matches!((since, entry.published_ms), (Some(since), Some(at)) if at <= since)
}

/// Whether a list's entry says more of its record than its ID and kind:
/// an author, a date, or for a delete the record it deletes. Any one of
/// them is held against the record when it comes (`as_listed`), so an
/// entry can't escape that by leaving the others out. The entries of the
/// scopes before discussion give none, and are taken as they were.
fn gives_hints(entry: &HeldRecord) -> bool {
    entry.author.is_some() || entry.published_ms.is_some() || entry.target.is_some()
}

/// Whether `obj` is what this peer's list said of it: its kind and its
/// author, a date no later than the one it signs, and for a delete the
/// record the entry said it deletes. A node dates a record it stores no
/// later than its arrival, so an honest peer may list a date before the
/// signed one, never after it.
fn as_listed(entry: &HeldRecord, obj: &SignedObject) -> bool {
    let Ok(Payload::Community(record)) = obj.stored_payload() else {
        return false;
    };
    let signed_ms = osp_proto::parse_rfc3339_ms(&record.published);
    entry.kind == record.body.kind()
        && entry.author.is_none_or(|author| author == record.actor)
        && entry
            .published_ms
            .is_none_or(|at| signed_ms.is_some_and(|signed| at <= signed))
        && entry
            .target
            .is_none_or(|target| record.deletes() == Some(target))
}

/// The last place in a page of a list read after `after`: its records come
/// in the list's order, and are no more than a page holds.
fn last_listed(after: u64, records: &[HeldRecord]) -> Result<u64> {
    ensure!(
        records.len() <= MAX_IDS_PAGE,
        "it listed more than a page holds"
    );
    let mut last = after;
    for r in records {
        ensure!(r.seq > last, "it listed records out of order");
        last = r.seq;
    }
    Ok(last)
}

/// Where a cursor moves to after a page listed after `after`: past each
/// record in turn until the first one `held` (still waiting, dropped or
/// not fetched), which is listed again next time.
fn cursor_after(
    after: u64,
    listed: &[HeldRecord],
    held: impl Fn(&ObjectId) -> Result<bool>,
) -> Result<u64> {
    let mut cursor = after;
    for r in listed {
        if held(&r.id)? {
            break;
        }
        cursor = r.seq;
    }
    Ok(cursor)
}

/// Pulls subscribed communities every few minutes. Waits first, so a node just
/// started settles, and tests pull when they choose.
pub(crate) async fn pull_loop(core: Arc<Core>) {
    loop {
        tokio::time::sleep(PULL_EVERY).await;
        match core.pull_communities().await {
            Ok(pulled) if pulled.stored > 0 => {
                info!("{} community records came from peers", pulled.stored)
            }
            Ok(_) => {}
            Err(e) => debug!("pulling communities failed: {e:#}"),
        }
    }
}

impl Node {
    /// Runs a community record through the checking path, as if a peer
    /// sent it, or the owner if `from` is none. For tests, and the fixture
    /// command.
    pub fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
    ) -> Result<Received> {
        self.core.receive_community(obj, from)
    }

    /// `receive_community` for a reply, with its text beside it: for a
    /// test that signs for someone whose node it doesn't run.
    #[cfg(feature = "community-fixtures")]
    pub fn receive_reply(
        &self,
        obj: &SignedObject,
        text: &osp_proto::reply::ReplyText,
    ) -> Result<Received> {
        let beside = Came::Text(text.clone());
        self.core
            .receive_community_beside(obj, Some(&beside), None, None)
    }

    /// A stored community record, as it was signed.
    pub fn community_record(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        self.core.db.community_record(id)
    }

    /// A community's live records: neither deletes nor deleted, in the order
    /// this node stored them.
    pub fn community_live(&self, community: &CommunityId) -> Result<Vec<ObjectId>> {
        self.core.db.community_live(community)
    }

    /// The owner's subscribe request, as `CommunitySubscribe` makes it
    /// with one node to reach the community through, or none.
    pub async fn subscribe_community(
        &self,
        community: &CommunityId,
        contact: Option<EndpointId>,
    ) -> Result<CommunitySubscription> {
        self.subscribe_community_through(community, contact.as_slice())
            .await
    }

    /// The owner's subscribe request with several nodes to reach the
    /// community through, asked in this order (ADR 0047, amended
    /// 2026-12-22, part 3).
    pub async fn subscribe_community_through(
        &self,
        community: &CommunityId,
        contacts: &[EndpointId],
    ) -> Result<CommunitySubscription> {
        self.core.subscribe_community(community, contacts).await
    }

    /// The check of `community`'s founding record, open or lately ended,
    /// as `CommunityCheck` answers.
    pub fn community_check(
        &self,
        community: &CommunityId,
    ) -> Result<Option<osp_proto::rpc::CommunityCheck>> {
        self.core.community_check(community)
    }

    /// Makes every ask the checks have due now, one at a time, and ends
    /// those whose 10 minutes have passed, as the node's scheduler does by
    /// itself: when it returns, none is under way. True if a check is
    /// still open. For tests.
    #[cfg(feature = "sim")]
    pub async fn run_checks(&self) -> Result<bool> {
        self.core.run_checks().await
    }

    /// Every ask the node's checks made since it started, oldest first.
    /// For tests.
    #[cfg(feature = "sim")]
    pub fn check_asks(&self) -> Vec<crate::community_checks::CheckAsk> {
        self.core.checks.log()
    }

    /// Whether the node keeps the note that its owner is rejoining
    /// `community`: no reactivation is signed until a peer's membership
    /// list is read. For tests.
    #[cfg(feature = "sim")]
    pub fn community_rejoining(&self, community: &CommunityId) -> Result<bool> {
        self.core.db.rejoining(community)
    }

    /// Takes one of the node's viewing endpoints as a transfer does, a
    /// private viewing of an author nobody else views, waiting for one if
    /// none is free, and holds it until what it returns is dropped or sent
    /// to. For tests of what gives way to transfers.
    #[cfg(feature = "sim")]
    pub async fn hold_viewing_endpoint(&self) -> Result<tokio::sync::oneshot::Sender<()>> {
        let (release, released) = tokio::sync::oneshot::channel::<()>();
        let (held, has_it) = tokio::sync::oneshot::channel();
        let core = self.core.clone();
        tokio::spawn(async move {
            let of = crate::viewing::ViewingFor::Author(iroh::SecretKey::generate().public());
            let lease = core.viewing.lease(of, || core.viewing_endpoint()).await;
            let _ = held.send(lease.as_ref().map(|_| ()).map_err(|e| anyhow!("{e:#}")));
            let _ = released.await;
            drop(lease);
        });
        has_it.await??;
        Ok(release)
    }

    /// What the node has sent for communities since it started, by kind
    /// (ADR 0047 §4.6). For `osp-sim`.
    pub fn community_traffic(&self) -> crate::community_traffic::CommunityTraffic {
        self.core.store.traffic.now()
    }

    /// A fault for tests: while `busy`, this node answers busy at once to
    /// a request for a whole community file, as one with no place free
    /// answers after its wait. Its owner's followers and devices are
    /// served, and so are piece checks.
    #[cfg(feature = "sim")]
    pub fn answer_busy_for_files(&self, busy: bool) {
        self.core.store.answer_busy_for_files(busy);
    }

    /// Starts or stops counting what each statement this node runs on its
    /// database costs, in steps of SQLite's engine. For tests and
    /// `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn count_statements(&self, on: bool) -> Result<()> {
        self.core.db.count_statements(on)
    }

    /// What each statement cost since counting started or was last taken,
    /// by its text. For tests and `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn take_statements(
        &self,
    ) -> std::collections::BTreeMap<String, crate::db::statements::StatementCost> {
        self.core.db.take_statements()
    }

    /// What the node's community rounds did since it started, counted
    /// (P12 4.6's diagnostic). For `osp-sim`.
    pub fn community_diag(&self) -> CommunityDiag {
        let mut diag = self.core.community_diag.now();
        diag.route.endpoints_made = self.core.viewing.made() as u64;
        diag
    }

    /// The potential peers excluded since the last call, with the causes
    /// of their failed tries. For `osp-sim`.
    pub fn take_community_exclusions(&self) -> Vec<Exclusion> {
        self.core.community_diag.take_exclusions()
    }

    /// Introductions received since the last call, by the endpoint that
    /// sent them, with what became of them. For `osp-sim`.
    pub fn take_community_introductions(&self) -> Vec<(EndpointId, ByReferral)> {
        self.core.community_diag.take_introductions()
    }

    /// Whole community files fetched since the last call, while decisions
    /// are recorded, with the source that sent each and what else was
    /// offered. For `osp-sim`.
    pub fn take_community_served(&self) -> Vec<ServedFetch> {
        self.core.community_diag.take_served()
    }

    /// Whether this node introduces itself in `community` now: not once it
    /// has had 4 usable peers, until it has been short of them for an hour
    /// (ADR 0047 §4.2, amended for run E). For tests and `osp-sim`.
    pub fn community_introducing(&self, community: &CommunityId) -> bool {
        self.core.introductions.introducing(community)
    }

    /// Whether `community`'s ordinary records were passed over for room,
    /// and it waits for room to fetch them (ADR 0047, amended 2026-12-11,
    /// room in order). For `osp-sim`.
    pub fn community_behind(&self, community: &CommunityId) -> Result<bool> {
        self.core.db.behind(community)
    }

    /// Each of `community`'s files with copies elsewhere this node has
    /// confirmed in the last 7 days, by receiving checked bytes from
    /// their holders, and how many. For `osp-sim`.
    pub fn community_confirmed_copies(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<(osp_proto::BlobHash, usize)>> {
        self.core.db.confirmed_copies_by_file(community, now_ms())
    }

    /// Rows in each community table, by table name. For `osp-sim`.
    pub fn community_table_rows(&self) -> Result<Vec<(String, u64)>> {
        self.core.db.community_table_rows()
    }

    /// `community`'s peers: reachable, then potential (ADR 0047 §4.2). For
    /// tests and `osp-sim`.
    pub fn community_peers(
        &self,
        community: &CommunityId,
    ) -> Result<(Vec<EndpointId>, Vec<EndpointId>)> {
        Ok((
            self.core.db.reachable_peers(community)?,
            self.core.db.potential_peers(community)?,
        ))
    }

    /// Of `community`'s reachable peers, those that aren't carrying it: how
    /// many rechecks of each counted, and when the next is due, in Unix
    /// milliseconds (ADR 0047, amended 2026-12-22, part 2). For tests and
    /// `osp-sim`.
    pub fn community_not_carrying(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<(EndpointId, i64, i64)>> {
        self.core.db.rechecks(community)
    }

    /// The contacts the owner gave for `community`, in the order given
    /// (ADR 0047, amended 2026-12-22, part 4). For tests and `osp-sim`.
    pub fn community_contacts(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.core.db.contacts(community)
    }

    /// The anchors `community` took as leads while short of them and still
    /// remembers, with when each was last taken, in Unix milliseconds,
    /// oldest first: its owner's contacts and nodes it worked with (part
    /// 4). For tests and `osp-sim`.
    pub fn community_anchors(&self, community: &CommunityId) -> Result<Vec<(EndpointId, i64)>> {
        self.core.db.anchors_taken(community)
    }

    /// The nodes this node worked with in `community`'s swarm under 90
    /// days ago, the most work first: those it may try as anchors, where
    /// `community_partners` is a round's 4. For tests.
    pub fn community_worked_with(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.core.db.worked_with(community, now_ms())
    }

    /// This node's partners for `community`'s swarm, the most work first.
    /// For tests and `osp-sim`.
    pub fn community_partners(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        let partners = self.core.db.partners(community, now_ms())?;
        Ok(partners.into_iter().map(|(node, _)| node).collect())
    }

    /// Pulls every active subscription from its peers once, now. Nothing
    /// for one being checked: `run_checks`.
    pub async fn pull_communities(&self) -> Result<Pulled> {
        self.core.pull_communities().await
    }

    /// Copies a local file into the store to post in `community`, and
    /// returns the reference a `fixture_note` names it by. The file is its
    /// owner's from here (ADR 0047, amended 2026-12-17), so nothing that
    /// makes room takes it before its post is written, and it's held for
    /// the community as the files of its posts are (§4.3). If no post
    /// written through this node names it within a day, it's let go.
    #[cfg(feature = "community-fixtures")]
    pub async fn import_community_file(
        &self,
        community: &CommunityId,
        path: &std::path::Path,
    ) -> Result<osp_proto::community::CommunityMedia> {
        self.core.import_community_file(community, path).await
    }

    /// Whether this node holds `blob` whole, and for which communities. For
    /// tests.
    pub async fn community_file(
        &self,
        blob: &osp_proto::BlobHash,
    ) -> Result<(bool, Vec<CommunityId>)> {
        Ok((
            self.core.store.stored_size(blob).await?.is_some(),
            self.core.db.community_holds_of(blob)?,
        ))
    }

    /// Sets the community budget, `storage.community_quota_mb`, in bytes,
    /// as the owner lowering or raising it does: copies over it go at once.
    pub async fn set_community_quota(&self, bytes: u64) -> Result<()> {
        self.core.set_community_quota(bytes).await
    }

    /// The owner's cap on one community, as `CommunityLimit` sets it.
    pub async fn set_community_limit(
        &self,
        community: &CommunityId,
        mb: Option<u64>,
    ) -> Result<()> {
        self.core.set_community_limit(community, mb).await
    }

    /// Turns the owner's vouching in `community` on or off (ADR 0048
    /// §5.2); it's on unless turned off.
    pub fn set_community_vouching(&self, community: &CommunityId, on: bool) -> Result<()> {
        ensure!(
            self.core.db.set_vouching(community, on)?,
            "not subscribed to that community"
        );
        Ok(())
    }

    /// Every subscription, as `CommunitySubscriptions` shows it.
    pub fn community_subscriptions(&self) -> Result<Vec<CommunitySubscription>> {
        self.core.community_subscriptions()
    }

    /// Bytes of the records this node keeps for `community`, and of the
    /// essential ones among them. For tests and `osp-sim`.
    pub fn community_record_bytes(&self, community: &CommunityId) -> Result<(u64, u64)> {
        let b = self.core.db.community_record_bytes(community)?;
        Ok((b.all, b.essential))
    }

    /// This node's community epoch. For tests.
    pub fn community_epoch(&self) -> Result<String> {
        self.core.db.community_epoch()
    }

    /// Whether `community`'s record `id` is stored, live or not. For tests.
    pub fn community_stored(&self, id: &ObjectId) -> Result<bool> {
        self.core.db.community_stored(id)
    }

    /// Former subscriptions whose remains this node keeps, the oldest
    /// first. For tests.
    pub fn former_communities(&self) -> Result<Vec<CommunityId>> {
        Ok(self
            .core
            .db
            .former_subscriptions()?
            .into_iter()
            .map(|(c, _)| c)
            .collect())
    }

    /// The most community files fetched at once since the node started.
    pub fn most_community_fetches(&self) -> usize {
        self.core.most_community_fetches()
    }

    /// The files this node holds whole for `community`. For `osp-sim`.
    pub fn community_held(&self, community: &CommunityId) -> Result<Vec<osp_proto::BlobHash>> {
        Ok(self
            .core
            .db
            .held_for(community, now_ms())?
            .into_iter()
            .map(|f| f.blob)
            .collect())
    }

    /// Lets go of this node's copy of `blob` for `community` at once, as
    /// if its owner removed it by hand. For `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub async fn drop_community_file(
        &self,
        community: &CommunityId,
        blob: &osp_proto::BlobHash,
    ) -> Result<()> {
        if let Some(gone) = self.core.db.release_community_file(community, blob)? {
            self.core.store.let_go(&[gone]).await;
        }
        Ok(())
    }

    /// The standing events logged since the last call, with
    /// `SimSettings::record_standing_events` (ADR 0048 §5.6). For `osp-sim`.
    pub fn take_standing_events(&self) -> Vec<Logged> {
        self.core.db.standing_log().take()
    }

    /// What left this node's discussions since the last call, and why,
    /// with `SimSettings::record_standing_events` (ADR 0049, stage 6.5).
    /// For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn take_discussion_gone(&self) -> Result<Vec<crate::db::discussion_gone::Gone>> {
        self.core.db.take_gone()
    }

    /// The bytes `community`'s discussion holds on this node: replies
    /// with their texts, their deletes, the declarations held for them
    /// and deleted marks (ADR 0049, 6.0d). For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn community_discussion_bytes(&self, community: &CommunityId) -> Result<u64> {
        Ok(self.core.db.discussion_bytes(community)?.all())
    }

    /// `community`'s horizon for discussion once this node has started
    /// one (none inside: it lists from the start), the bytes of its
    /// owner's own replies, which give way to nothing, and the bytes of
    /// the replies that could give way to another record. Unlike
    /// `discussion_horizon` it starts no horizon. For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn community_discussion_stands(
        &self,
        community: &CommunityId,
    ) -> Result<(Option<Option<i64>>, u64, u64)> {
        self.core.db.discussion_stands(
            &community.to_string(),
            &self.core.signer.identity().to_string(),
        )
    }

    /// The room for records this node last started a community's lists
    /// over with, or the least it has had since, if it did since it
    /// started: behind, it starts them over again only with a tenth of
    /// the room more. For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn community_room_tried(&self, community: &CommunityId) -> Option<u64> {
        self.core
            .community_room
            .tried_room
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(community)
            .copied()
    }

    /// The records waiting in this node's pending table, and in the
    /// community with the most of them (ADR 0049's bounds are 1,000 and
    /// 200). For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn community_pending_stands(&self) -> Result<(u64, u64)> {
        self.core.db.pending_stands()
    }

    /// What this node's pulls received since the last call, in the bytes
    /// of its peers' answers (`PullReceived`). For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn take_pull_received(&self) -> PullReceived {
        std::mem::take(
            &mut *self
                .core
                .pull_received
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// What `community`'s records and files may grow to on this node, as
    /// its budget stands now: its share's ceiling. For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn community_room_bytes(&self, community: &CommunityId) -> Result<u64> {
        Ok(self
            .core
            .community_budget(now_ms())?
            .shares
            .get(community)
            .map_or(0, |s| s.ceiling))
    }

    /// What this node knows deleted in `community`: the IDs of replies
    /// and other records, each with the ID of the delete if the node
    /// holds it, and with true the names of threads whose post it knows
    /// deleted (ADR 0049, stage 6.5). For `osp-sim`.
    #[cfg(feature = "sim")]
    pub fn community_deletes_known(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<(String, bool, Option<String>)>> {
        self.core.db.deletes_known(&community.to_string())
    }

    /// The time this node's writes to its work tables took since the last
    /// call, with `SimSettings::record_standing_events` (part 5's database
    /// time). For `osp-sim`.
    pub fn take_work_db_time(&self) -> WorkDbTime {
        self.core.db.standing_log().take_work_time()
    }

    /// The community decisions recorded since the last call, with
    /// `SimSettings::record_community_decisions`. For `osp-sim`.
    pub fn take_community_decisions(&self) -> Vec<CommunityDecision> {
        std::mem::take(
            &mut *self
                .core
                .community_decisions
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// Every file this node lacks for `community` and what it knows of
    /// each, read without moving anything on. For `osp-sim`, to follow
    /// files step by step.
    pub fn community_lacked(&self, community: &CommunityId) -> Result<Vec<LackedSeen>> {
        self.core.lacked_seen(community, now_ms())
    }

    /// How `community`'s room is taken now, in bytes: records and vouchers,
    /// the files the owner opened in and past their share, automatic
    /// copies and parts (ADR 0047, amended 2026-12-12). Read without moving
    /// anything on. For `osp-sim`'s hourly room split.
    pub fn community_room_split(&self, community: &CommunityId) -> Result<RoomSplit> {
        self.core.room_split(community, now_ms())
    }

    /// Notes that `peer` claims to hold `blob` for `community`, as an
    /// answer to `have` does: unchecked.
    #[cfg(feature = "community-fixtures")]
    pub fn note_community_claim(
        &self,
        community: &CommunityId,
        blob: &osp_proto::BlobHash,
        peer: &EndpointId,
    ) -> Result<()> {
        let one = std::slice::from_ref(blob);
        let core = &self.core;
        let ended = core.db.note_claims(community, peer, one, one, now_ms())?;
        core.community_diag
            .failures(FailureCount::EndedClaim, ended as u64);
        // Fresh word, as a fill's claim is (part F).
        if core.db.lift_failed(community, blob)?.is_some() {
            core.community_diag.failures(FailureCount::LiftedClaim, 1);
        }
        Ok(())
    }

    /// Whether `peer`'s claim to `blob` for `community` stands, checked or
    /// not.
    #[cfg(feature = "community-fixtures")]
    pub fn community_claimed(
        &self,
        community: &CommunityId,
        blob: &osp_proto::BlobHash,
        peer: &EndpointId,
    ) -> Result<bool> {
        Ok(self.core.db.claimed_at(community, blob, peer)?.is_some())
    }

    /// Sets the free disk below which community copies go at once.
    #[cfg(feature = "community-fixtures")]
    pub fn set_community_disk_floor(&self, bytes: u64) {
        self.core.community_room.set_floor(bytes);
    }

    /// Notes a qualifying day of `subject`'s node's work for this one in
    /// `community`, on the UTC day of `at_ms`, as part 5.1's recording will
    /// (ADR 0048, "Order of building").
    #[cfg(feature = "community-fixtures")]
    pub fn fixture_work(
        &self,
        community: &CommunityId,
        subject: &iroh::PublicKey,
        at_ms: i64,
    ) -> Result<()> {
        self.core.db.note_work_day(community, subject, at_ms)
    }

    /// The UTC days `subject` has in this node's work table for
    /// `community`, each with how many endpoints it came from (ADR 0048
    /// §5.1). For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub fn community_work_rows(
        &self,
        community: &CommunityId,
        subject: &iroh::PublicKey,
    ) -> Result<Vec<(i64, i64)>> {
        self.core.db.work_rows(community, subject)
    }

    /// Every subject in this node's work table for `community`, with its
    /// number of UTC days, in one query. For `osp-sim`'s reports, which
    /// change nothing.
    #[cfg(feature = "community-fixtures")]
    pub fn community_work_days_by_subject(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<(String, i64)>> {
        self.core.db.work_days_by_subject(community)
    }

    /// The sizes of `community`'s work tables at this node, each against its
    /// bound (`WorkTables::BOUNDS`). For `osp-sim`'s reports, which change
    /// nothing.
    #[cfg(feature = "community-fixtures")]
    pub fn community_work_tables(&self, community: &CommunityId) -> Result<WorkTables> {
        self.core.db.work_tables(community)
    }

    /// The vouchers of `community` this node keeps only as another's basis:
    /// past their own 60 days, and kept because a held record names them or
    /// a walk waits on them (ADR 0048, "Keeping the chain"). For `osp-sim`'s
    /// reports, which change nothing.
    #[cfg(feature = "community-fixtures")]
    pub fn community_vouchers_kept_as_basis(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<ObjectId>> {
        self.core.db.vouchers_kept_as_basis(community, now_ms())
    }

    /// This node's database in bytes, every table and index, and of them
    /// those of `tables` with their indexes. For `osp-sim`'s reports, which
    /// change nothing.
    #[cfg(feature = "community-fixtures")]
    pub fn db_bytes(&self, tables: &[&str]) -> Result<(u64, u64)> {
        self.core.db.db_bytes(tables)
    }

    /// The vouchers of `community` this node's walk found valid, as
    /// `(issuer, subject)`, in one query. For `osp-sim`'s reports, which
    /// change nothing.
    #[cfg(feature = "community-fixtures")]
    pub fn community_valid_vouchers(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<(String, String)>> {
        self.core.db.valid_vouchers(community)
    }

    /// Signs the owner's vouchers due now, whatever the node's hour, and
    /// returns how many. For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub fn community_vouch_now(&self) -> Result<usize> {
        self.core.vouch(now_ms())
    }

    /// The owner's withdrawals still being delivered, or given up on: the
    /// owner is told "Your leaving hasn't reached other members yet", or
    /// that it couldn't be delivered and goes out on subscribing again
    /// (ADR 0048). The app shows them from 5.7.
    pub fn membership_leaving(&self) -> Result<Vec<crate::Leaving>> {
        self.core.db.leaving()
    }

    /// One round of delivering the owner's withdrawals now, as a pull round
    /// does. For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub async fn deliver_withdrawals_now(&self) -> Result<()> {
        self.core.deliver_withdrawals().await
    }

    /// Pushes `record` to `peer` with `deliver`, from the media endpoint,
    /// as a withdrawal's delivery does, and returns the answer. For tests.
    #[cfg(feature = "community-fixtures")]
    pub async fn deliver_community_record(
        &self,
        peer: EndpointId,
        community: CommunityId,
        record: SignedObject,
    ) -> Result<CommunityResponse> {
        self.core
            .push_withdrawal(&OutboxDue {
                community,
                peer,
                record,
            })
            .await
    }

    /// Asks `peer`'s media endpoint one community request, from this
    /// node's media endpoint, and returns the answer. For tests.
    #[cfg(feature = "community-fixtures")]
    pub async fn ask_community(
        &self,
        peer: EndpointId,
        request: CommunityRequest,
    ) -> Result<CommunityResponse> {
        self.core.ask_once(peer, &request).await
    }

    /// Signs the owner's reactivation in `community` now if it's due, as a
    /// pull round does. For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub fn rejoin_community_now(&self, community: &CommunityId) -> Result<()> {
        self.core.rejoin_if_due(community)
    }

    /// How this subscription's first fill of `community` ended (ADR 0047,
    /// amended 2026-12-10), if it began and has. For tests and `osp-sim`.
    pub fn community_fill_ended(&self, community: &CommunityId) -> Result<Option<FillEnd>> {
        self.core.db.fill_ended(community)
    }

    /// Notes that the owner opened `blob` of `community` now, as the app
    /// will when Kim opens a post's file (ADR 0047, amended 2026-12-10):
    /// fetched if the node lacks it, kept as used if it holds it. For tests
    /// and `osp-sim` until the app's reading path (stage 6, 6.4 and 6.6).
    #[cfg(feature = "community-fixtures")]
    pub fn open_community_file(
        &self,
        community: &CommunityId,
        blob: &osp_proto::BlobHash,
    ) -> Result<()> {
        self.core
            .db
            .note_community_opened(community, blob, now_ms())
    }

    /// Signs the delete of `object`, a record of `community` its owner
    /// wrote, as the owner's app will, and stores it through the checking
    /// path. For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub fn delete_community_record(
        &self,
        community: &CommunityId,
        object: ObjectId,
    ) -> Result<ObjectId> {
        let body = CommunityBody::Delete(osp_proto::community::CommunityDelete::own(object));
        self.core.sign_community(community, body)
    }

    /// Signs a note in `community` as the node's owner, naming `media`
    /// (files already imported for it), and stores it through the checking
    /// path, as the owner's app will post one. For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub fn post_community_note(
        &self,
        community: &CommunityId,
        text: &str,
        media: Vec<osp_proto::community::CommunityMedia>,
    ) -> Result<ObjectId> {
        self.core.post_community_note(community, text, media)
    }

    /// Every identity's standing row in `community` as the node last
    /// derived it, without bringing it up to now, as `level status
    /// status_ms office link_pending next_change_ms`. For `osp-sim`'s
    /// end-of-day lines (ADR 0048 §5.6), which mustn't change what they
    /// read.
    #[cfg(feature = "community-fixtures")]
    pub fn community_standing_rows(
        &self,
        community: &CommunityId,
    ) -> Result<std::collections::BTreeMap<String, String>> {
        self.core.db.standing_snapshot(community)
    }

    /// `identity`'s standing in `community`, refreshed now. For tests.
    #[cfg(feature = "community-fixtures")]
    pub fn community_standing_now(
        &self,
        community: &CommunityId,
        identity: &iroh::PublicKey,
    ) -> Result<osp_proto::standing::Standing> {
        self.core.refresh_logged(community)?;
        self.core.db.community_standing(community, identity)
    }

    /// Removes a former subscription's remains now, as room or the count
    /// of former subscriptions would. For tests.
    #[cfg(feature = "community-fixtures")]
    pub fn remove_former_now(&self, community: &CommunityId) -> Result<()> {
        self.core.db.remove_former(community)
    }

    /// Walks one batch of `community`'s undecided vouchers now, as a pull
    /// round does. For tests and `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub fn walk_community_vouchers(&self, community: &CommunityId) -> Result<()> {
        self.core.walk_logged(community)?;
        Ok(())
    }

    /// Picks a new community epoch, as rebuilding the community tables
    /// would. Removing records picks none (ADR 0049, 6.0f).
    #[cfg(feature = "community-fixtures")]
    pub fn new_community_epoch(&self) -> Result<()> {
        self.core.db.new_community_epoch()
    }

    /// One pull of `community` from the peer at `peer`, outside a round's
    /// places, which are drawn at random among a node's peers: for a test
    /// that says which node hears from which.
    #[cfg(feature = "community-fixtures")]
    pub async fn pull_community_from(
        &self,
        community: &CommunityId,
        peer: EndpointId,
    ) -> Result<Pulled> {
        let _one = self.core.pulling_communities.lock().await;
        let mut pulled = Pulled::default();
        self.core
            .pull_community(community, peer, &mut pulled)
            .await?;
        Ok(pulled)
    }

    /// `community`'s horizon for discussion on this node, if it has one
    /// (`Core::discussion_since`). For tests.
    #[cfg(feature = "community-fixtures")]
    pub fn discussion_horizon(&self, community: &CommunityId) -> Option<i64> {
        self.core.discussion_since(community)
    }

    /// Makes `since_ms` the horizon `community`'s discussion has in this
    /// node's store, as if it had first listed the discussion 30 days
    /// after that date. For tests.
    #[cfg(feature = "community-fixtures")]
    pub fn keep_discussion_since(&self, community: &CommunityId, since_ms: i64) -> Result<()> {
        self.core.db.set_discussion_since(community, since_ms)
    }

    /// Sets `community`'s horizon for discussion on this node in place of
    /// the one it keeps (ADR 0049, 6.0c), or takes that setting away: its
    /// pulls ask for discussion dated after it and pass by what a list
    /// dates at or before it. For tests.
    #[cfg(feature = "community-fixtures")]
    pub fn set_discussion_horizon(&self, community: &CommunityId, since_ms: Option<i64>) {
        let mut horizons = self
            .core
            .community_room
            .horizons
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match since_ms {
            Some(since) => horizons.insert(*community, since),
            None => horizons.remove(community),
        };
    }
}

/// Counts a fetch's attempts by what was `known` of each source as it
/// started, and notes what the attempts showed of each one's copy: the
/// trace of P12 4.6.
fn trace_sources(
    diag: &crate::community_diag::Diag,
    blob: &osp_proto::BlobHash,
    known: &[(EndpointId, SourceKnown)],
    seen: &crate::store::Observed,
) {
    let kind_of = |n: &EndpointId| {
        known
            .iter()
            .find(|(p, _)| p == n)
            .map_or(SourceKnown::Unknown, |(_, k)| *k)
    };
    let attempts: Vec<(SourceKnown, crate::store::Outcome)> = seen
        .per_source
        .iter()
        .map(|(n, o)| (kind_of(n), *o))
        .collect();
    let best = known.iter().map(|(_, k)| *k).min();
    diag.fetch_sources(seen.result.is_ok(), &attempts, best, known.len());
    let at = now_ms();
    for (n, o) in &seen.per_source {
        match o {
            crate::store::Outcome::Completed => diag.heard(n, blob, Heard::Confirmed, at),
            crate::store::Outcome::NotHosting => diag.heard(n, blob, Heard::SaidNo, at),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use iroh::{Endpoint, RelayMode, endpoint::presets, protocol::Router};

    use super::*;

    async fn local_endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .secret_key(iroh::SecretKey::generate())
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0".parse::<std::net::SocketAddr>().unwrap())
            .unwrap()
            .bind()
            .await
            .unwrap()
    }

    /// A community peer that answers each request with `Error`.
    #[derive(Debug)]
    struct Answers(&'static str);
    impl ProtocolHandler for Answers {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            let answered = async {
                let (mut send, mut recv) = conn.accept_bi().await?;
                let _: CommunityRequest = read_frame_max(&mut recv, MAX_REQUEST_LEN).await?;
                let answer = CommunityResponse::Error {
                    message: self.0.to_string(),
                };
                write_frame(&mut send, &answer).await?;
                send.finish()?;
                anyhow::Ok(())
            }
            .await;
            if answered.is_ok() {
                conn.closed().await;
            }
            Ok(())
        }
    }

    /// A node with all its places for strangers taken
    /// (`strangers::Limited`).
    #[derive(Debug)]
    struct Full;
    impl ProtocolHandler for Full {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            conn.close(crate::strangers::BUSY, b"busy");
            Ok(())
        }
    }

    /// The community protocol's busy answer, and a connection closed as
    /// busy, are both heard as busy (ADR 0047 §4.2, busy peers), whether the close
    /// comes before or after the question; any other answer isn't.
    #[tokio::test]
    async fn a_busy_answer_or_close_is_heard_as_busy() {
        let kim = local_endpoint().await;
        let req = CommunityRequest::Peers {
            community: CommunityId::from_bytes([1; 32]),
        };
        for (name, busy) in [("busy", true), ("other", false), ("full", true)] {
            let peer = local_endpoint().await;
            let addr = peer.addr();
            let builder = Router::builder(peer);
            let _router = match name {
                "busy" => builder.accept(COMMUNITY_ALPN, Answers(crate::social::BUSY)),
                "other" => builder.accept(COMMUNITY_ALPN, Answers("no such community")),
                _ => builder.accept(COMMUNITY_ALPN, Full),
            }
            .spawn();
            let asked = async {
                let conn = kim.connect(addr, COMMUNITY_ALPN).await?;
                ask(&conn, &req).await
            }
            .await;
            let e = asked.expect_err(name);
            assert_eq!(is_busy(&e), busy, "{name}: {e:#}");
        }
    }

    /// A node on the simulated network that doesn't carry the community it's
    /// asked about: it answers a `get` with nothing, and counts them.
    #[cfg(feature = "sim")]
    #[derive(Debug, Clone, Default)]
    struct Gone(Arc<std::sync::atomic::AtomicUsize>);
    #[cfg(feature = "sim")]
    impl ProtocolHandler for Gone {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                let asked = read_frame_max::<_, CommunityRequest>(&mut recv, MAX_REQUEST_LEN).await;
                if !matches!(asked, Ok(CommunityRequest::Get { .. })) {
                    break;
                }
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let answer = CommunityResponse::Records {
                    records: Vec::new(),
                    beside: Vec::new(),
                };
                let _ = write_frame(&mut send, &answer).await;
                let _ = send.finish();
            }
            Ok(())
        }
    }

    /// A round's third place goes to a potential peer that's due before a
    /// peer not carrying the community whose recheck is. Once the node's
    /// tries for today are spent no potential peer has it, however many
    /// wait, and the recheck goes: it's no try (ADR 0047, amended
    /// 2026-12-22, part 2).
    #[cfg(feature = "sim")]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_recheck_waits_for_a_lead_but_not_for_the_days_tries() {
        use crate::{
            Config, SimSettings,
            db::carriers::DAY_MS,
            simnet::{Link, SimNet},
        };
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(131);
        let mut config = Config::local_test("Kim");
        config.endpoints.enabled = true;
        Node::init(dir.path(), &config).unwrap();
        let sim = SimSettings {
            network: Some(net.link(Link::default())),
            ..SimSettings::default()
        };
        let kim = Node::spawn_sim(dir.path(), sim).await.unwrap();
        let db = &kim.core.db;
        let (bob, carol) = (Gone::default(), Gone::default());
        let mut routers = Vec::new();
        for (n, peer) in [(1, &bob), (2, &carol)] {
            let key = iroh::SecretKey::from_bytes(&[n; 32]);
            let endpoint = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .clear_ip_transports()
                .add_custom_transport(net.link(Link::default()).transport(key.public()))
                .secret_key(key)
                .bind()
                .await
                .unwrap();
            let router = Router::builder(endpoint).accept(COMMUNITY_ALPN, peer.clone());
            routers.push(router.spawn());
        }
        let node = |n: u8| iroh::SecretKey::from_bytes(&[n; 32]).public();
        let gardeners = CommunityId::from_bytes([1; 32]);
        let now = now_ms();
        db.activate_subscription(&gardeners, now).unwrap();
        // Bob stopped carrying it 2 days ago: his first recheck is due.
        db.add_contact(&gardeners, &node(1), now - 3 * DAY_MS)
            .unwrap();
        db.note_served(&gardeners, &node(1), now - 3 * DAY_MS)
            .unwrap();
        db.note_not_carrying(&gardeners, &node(1), now - 2 * DAY_MS)
            .unwrap();
        let asked = || [&bob, &carol].map(|p| p.0.load(std::sync::atomic::Ordering::Relaxed));
        let round = || async {
            let mut pulled = Pulled::default();
            kim.core.pull_places(&gardeners, &mut pulled).await.unwrap()
        };

        // Carol, a lead, has the place first.
        db.add_referral(&gardeners, &node(2), &node(9), now)
            .unwrap();
        assert!(round().await.is_empty(), "neither carries it");
        assert_eq!(asked(), [0, 1]);
        // More leads than a place tries, and no try left for any.
        while db.note_try(&gardeners, &node(9), now).unwrap() {}
        let leads = MAX_ATTEMPTS as u8 + 1;
        for n in 10..10 + leads {
            db.add_referral(&gardeners, &node(n), &node(9), now)
                .unwrap();
        }
        round().await;
        assert_eq!(asked(), [1, 1]);
        let due = db.rechecks(&gardeners).unwrap();
        assert_eq!((due.len(), due[0].1), (1, 1), "it counted");
        let waiting = db.potential_due(&gardeners, now_ms()).unwrap();
        assert_eq!(waiting.len(), leads as usize, "none was tried");
        let n = kim.community_diag();
        assert_eq!((n.not_carrying.rechecks, n.not_carrying.leads), (1, 1));
        assert_eq!(n.tries.none_left, 1, "said once a round");
    }

    /// A second `deliver` from one endpoint while its first is answered is
    /// busy; another endpoint isn't held up, and the first's turn ends with
    /// its answer.
    #[test]
    fn one_delivery_at_a_time_from_each_endpoint() {
        let one = OneAtATime::default();
        let (kim, bob) = (
            iroh::SecretKey::from_bytes(&[1; 32]).public(),
            iroh::SecretKey::from_bytes(&[2; 32]).public(),
        );
        let first = one.enter(kim).expect("Kim's first");
        assert!(one.enter(kim).is_none(), "busy");
        let _bobs = one.enter(bob).expect("Bob isn't held up");
        drop(first);
        assert!(one.enter(kim).is_some(), "her next, once answered");
    }

    fn listed(seqs: &[u64]) -> Vec<HeldRecord> {
        seqs.iter()
            .map(|&seq| {
                HeldRecord::bare(seq, ObjectId::from_bytes([seq as u8; 32]), "fixture_note")
            })
            .collect()
    }

    /// Kim's cursor stops before the first record still waiting, dropped or
    /// not fetched, so Bob lists it again; it moves over all the rest.
    #[test]
    fn the_cursor_stops_before_a_record_held_back() {
        let page = listed(&[3, 5, 9, 12]);
        let held = |seqs: &'static [u8]| move |id: &ObjectId| Ok(seqs.contains(&id.as_bytes()[0]));
        assert_eq!(cursor_after(2, &page, held(&[])).unwrap(), 12);
        assert_eq!(cursor_after(2, &page, held(&[9, 12])).unwrap(), 5);
        assert_eq!(cursor_after(2, &page, held(&[3])).unwrap(), 2);
        assert_eq!(cursor_after(2, &[], held(&[])).unwrap(), 2);
    }

    /// ADR 0049, 6.0f: a list's entry passes a record of discussion by
    /// only if it dates it at or before the horizon, and never a delete.
    #[test]
    fn only_a_date_at_or_before_the_horizon_passes_a_record_by() {
        let entry = |kind: &str, at| HeldRecord {
            published_ms: at,
            ..HeldRecord::bare(1, ObjectId::from_bytes([1; 32]), kind)
        };
        assert!(before_horizon(
            &entry("fixture_remark", Some(99)),
            Some(100)
        ));
        assert!(before_horizon(
            &entry("fixture_remark", Some(100)),
            Some(100)
        ));
        assert!(!before_horizon(
            &entry("fixture_remark", Some(101)),
            Some(100)
        ));
        assert!(!before_horizon(&entry("delete", Some(99)), Some(100)));
        assert!(!before_horizon(&entry("fixture_remark", Some(99)), None));
        assert!(!before_horizon(&entry("fixture_remark", None), Some(100)));
    }

    /// ADR 0049, 6.0g: a delete is what its entry said of it only if it
    /// deletes the record the entry named. An entry that names none says
    /// nothing of it.
    #[test]
    fn a_delete_is_as_listed_only_if_it_deletes_what_its_entry_named() {
        let kim = osp_proto::SecretKey::generate();
        let (said, other) = (ObjectId::from_bytes([2; 32]), ObjectId::from_bytes([3; 32]));
        let payload = Payload::Community(CommunityRecord {
            actor: kim.public(),
            published: rfc3339_from_ms(1_000),
            community: Some(CommunityId::of_founding(ObjectId::from_bytes([9; 32]))),
            body: CommunityBody::Delete(osp_proto::community::CommunityDelete::own(said)),
        });
        let delete = SignedObject::sign(&kim, &payload).unwrap();
        let entry = |target| HeldRecord {
            author: Some(kim.public()),
            published_ms: Some(1_000),
            target,
            ..HeldRecord::bare(1, delete.id(), "delete")
        };
        assert!(as_listed(&entry(Some(said)), &delete));
        assert!(as_listed(&entry(None), &delete));
        assert!(!as_listed(&entry(Some(other)), &delete));
    }

    /// An entry that gives any one hint is held against its record: one
    /// that names only the record a delete deletes, as much as one with an
    /// author or a date. An entry with none says nothing to check.
    #[test]
    fn an_entry_with_any_one_hint_is_checked() {
        let bare = || HeldRecord::bare(1, ObjectId::from_bytes([1; 32]), "delete");
        assert!(!gives_hints(&bare()));
        assert!(gives_hints(&HeldRecord {
            author: Some(osp_proto::SecretKey::generate().public()),
            ..bare()
        }));
        assert!(gives_hints(&HeldRecord {
            published_ms: Some(1_000),
            ..bare()
        }));
        assert!(gives_hints(&HeldRecord {
            target: Some(ObjectId::from_bytes([2; 32])),
            ..bare()
        }));
    }
}
