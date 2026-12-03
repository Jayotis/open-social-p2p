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
//! deletes first. Bob never sends what wasn't asked for.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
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
        COMMUNITY_ALPN, CommunityId, CommunityRequest, CommunityResponse, HeldRecord, MAX_GET_IDS,
        MAX_GET_PAGE_BYTES, MAX_IDS_PAGE, Participation, Scope, Withdrawal,
    },
    framing::{read_frame_max, write_frame},
    rfc3339_from_ms,
    rpc::{CommunitySubscription, SubscriptionState},
    social::MAX_REQUEST_LEN,
};
use tokio::sync::Semaphore;
use tracing::{debug, info};

use crate::{
    db::{now_ms, subscriptions::Subscription},
    node::{Core, Node},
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
    /// Pulls that stopped on an error, such as a peer out of reach.
    pub failed: usize,
}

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
/// Most `ids` pages in one pull of a community from one peer, so a busy one
/// can't take all of the node's sync time (§2.4).
const MAX_PAGES: usize = 10;
/// How often subscribed communities are pulled. Stage 4 measures the
/// cadence.
const PULL_EVERY: Duration = Duration::from_secs(3 * 60);

/// Answers `osp/community/0` on the media endpoint.
#[derive(Clone)]
pub(crate) struct CommunityProtocol {
    core: Arc<Core>,
    served: Arc<Semaphore>,
}

impl CommunityProtocol {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            served: Arc::new(Semaphore::new(MAX_SERVED)),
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
                        self.core.answer_community(&req).unwrap_or_else(|e| {
                            CommunityResponse::Error {
                                message: format!("{e:#}"),
                            }
                        })
                    }
                    Err(_) => CommunityResponse::Error {
                        message: crate::social::BUSY.to_string(),
                    },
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
            }),
        }))?;
        match self.receive_community(&founding, None)? {
            Received::Stored { .. } | Received::Had => {}
            other => bail!("the founding record wasn't stored: {other:?}"),
        }
        let id = CommunityId::of_founding(founding.id());
        self.activate_subscription(&id)?;
        info!(%id, "made a test community");
        Ok(id)
    }

    /// Runs a community record through the checking path (ADR 0045 §2.3),
    /// as from `from`, or from the owner if none. Its signature is checked
    /// as any received object's, with the key's revocation.
    pub(crate) fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
    ) -> Result<Received> {
        self.db
            .receive_community(obj, from, now_ms(), |o| self.verify_received(o))
    }

    /// One answer on `osp/community/0`.
    fn answer_community(&self, req: &CommunityRequest) -> Result<CommunityResponse> {
        match req {
            CommunityRequest::Ids {
                community,
                scope,
                after,
                epoch,
            } => {
                let mine = self.db.community_epoch()?;
                let after = if *epoch == mine { *after } else { 0 };
                let mut records =
                    self.db
                        .community_ids(community, *scope, after, MAX_IDS_PAGE + 1)?;
                let more = records.len() > MAX_IDS_PAGE;
                records.truncate(MAX_IDS_PAGE);
                Ok(CommunityResponse::Ids {
                    epoch: mine,
                    records,
                    more,
                })
            }
            CommunityRequest::Get { community, ids } => {
                ensure!(
                    ids.len() <= MAX_GET_IDS,
                    "ask for at most {MAX_GET_IDS} records at once"
                );
                let mut records = Vec::new();
                let mut bytes = 0;
                for id in ids {
                    let Some(obj) = self.db.community_servable(community, id)? else {
                        continue;
                    };
                    let size = serde_json::to_vec(&obj)?.len();
                    if !records.is_empty() && bytes + size > MAX_GET_PAGE_BYTES {
                        break;
                    }
                    bytes += size;
                    records.push(obj);
                }
                Ok(CommunityResponse::Records { records })
            }
        }
    }

    /// Pulls every active subscription from each peer it's pulled from, one
    /// round, one at a time (ADR 0045 §2.4), after trying again the founding
    /// records of subscriptions still checking. Records waiting too long are
    /// let go first, so they can be fetched again, and subscriptions
    /// checking for 10 minutes are removed.
    pub(crate) async fn pull_communities(&self) -> Result<Pulled> {
        let _one = self.pulling_communities.lock().await;
        let expired = self.db.expire_community_pending(now_ms())?;
        if expired > 0 {
            debug!("{expired} community records waited too long and were let go");
        }
        for community in self.db.expire_checking(now_ms())? {
            info!(
                "no contact for community {} answered in 10 minutes: not subscribed",
                community.fmt_short()
            );
        }
        for (community, peer) in self.db.subscription_peers(SubscriptionState::Checking)? {
            // An earlier contact may have settled it.
            if self.subscription_state(&community)? == Some(SubscriptionState::Checking) {
                self.check_founding(&community, peer).await?;
            }
        }
        let mut pulled = Pulled::default();
        for (community, peer) in self.db.subscription_peers(SubscriptionState::Active)? {
            if let Err(e) = self.pull_community(&community, peer, &mut pulled).await {
                pulled.failed += 1;
                debug!(
                    "pulling community {} from {} stopped: {e:#}",
                    community.fmt_short(),
                    peer.fmt_short()
                );
            }
        }
        Ok(pulled)
    }

    fn subscription_state(&self, community: &CommunityId) -> Result<Option<SubscriptionState>> {
        Ok(self.db.subscription(community)?.map(|s| s.state))
    }

    /// The owner's subscribe request (ADR 0047 §4.1). Active at once if the
    /// founding record is already here; otherwise checking, through
    /// `contact`, until it's pulled and checked. Subscribing to an active
    /// one changes nothing, and to a paused one resumes it.
    pub(crate) async fn subscribe_community(
        &self,
        community: &CommunityId,
        contact: Option<EndpointId>,
    ) -> Result<CommunitySubscription> {
        match self.subscription_state(community)? {
            Some(SubscriptionState::Active) => {}
            Some(SubscriptionState::Paused) => self.resume_subscription(community)?,
            None | Some(SubscriptionState::Checking) => {
                if self.db.community_founded(community)? {
                    self.activate_subscription(community)?;
                } else {
                    ensure!(
                        contact.is_some(),
                        "name a node to reach the community through: \
                         its founding record isn't on this node"
                    );
                    self.db.begin_subscription(community, now_ms())?;
                }
            }
        }
        // The owner's contact is always taken (§4.2).
        if let Some(contact) = contact {
            self.db.add_contact(community, &contact, now_ms())?;
            if self.subscription_state(community)? == Some(SubscriptionState::Checking) {
                self.check_founding(community, contact).await?;
            }
        }
        let sub = self
            .db
            .subscription(community)?
            .context("its founding record didn't check out: not subscribed")?;
        Ok(shown(sub))
    }

    /// Asks `peer` for a checking subscription's founding record and runs
    /// it through the checking path. If it passes, the subscription is
    /// active. If the peer answers without it, or with one that fails, the
    /// subscription is removed, leaving nothing. If the peer doesn't answer,
    /// it stays checking, for the next round to try again.
    async fn check_founding(&self, community: &CommunityId, peer: EndpointId) -> Result<()> {
        let answer = match self.fetch_founding(community, peer).await {
            Ok(answer) => answer,
            Err(e) => {
                debug!(
                    "the founding record of {} didn't come from {}: {e:#}",
                    community.fmt_short(),
                    peer.fmt_short()
                );
                return Ok(());
            }
        };
        let checked = answer
            .context("its node doesn't have the community")
            .and_then(|obj| self.store_founding(community, &obj, peer));
        match checked {
            Ok(()) => self.activate_subscription(community),
            Err(e) => {
                if self.db.drop_checking(community)? {
                    info!(
                        "community {} from {}: {e:#}; not subscribed",
                        community.fmt_short(),
                        peer.fmt_short()
                    );
                }
                Ok(())
            }
        }
    }

    /// `community`'s founding record from `peer`'s media endpoint, if it
    /// sent it.
    async fn fetch_founding(
        &self,
        community: &CommunityId,
        peer: EndpointId,
    ) -> Result<Option<SignedObject>> {
        let lease = self.viewing.lease(peer, || self.viewing_endpoint()).await?;
        let conn = tokio::time::timeout(
            PULL_WAIT,
            lease
                .inner
                .endpoint
                .connect(EndpointAddr::new(peer), COMMUNITY_ALPN),
        )
        .await
        .map_err(|_| anyhow!("its media endpoint didn't answer in time"))??;
        let asked = ask(
            &conn,
            &CommunityRequest::Get {
                community: *community,
                ids: vec![community.founding()],
            },
        )
        .await;
        conn.close(0u32.into(), b"done");
        let CommunityResponse::Records { records } = asked? else {
            bail!("it answered `get` with something else");
        };
        Ok(records
            .into_iter()
            .find(|obj| obj.id() == community.founding()))
    }

    /// A founding record a contact sent, checked as founding `community`
    /// before it's stored through the checking path.
    fn store_founding(
        &self,
        community: &CommunityId,
        obj: &SignedObject,
        peer: EndpointId,
    ) -> Result<()> {
        let Payload::Community(record) = self.verify_received(obj)? else {
            bail!("what it sent isn't a community record");
        };
        ensure!(
            record.body.is_founding() && CommunityId::of_founding(obj.id()) == *community,
            "what it sent doesn't found the community"
        );
        match self.receive_community(obj, Some(peer))? {
            Received::Stored { .. } | Received::Had => {}
            other => bail!("the founding record wasn't stored: {other:?}"),
        }
        ensure!(
            self.db.community_founded(community)?,
            "the founding record wasn't stored"
        );
        Ok(())
    }

    /// Makes a new or checking subscription active and signs its
    /// participation record (Doc 36, decision 35), kept on this node only.
    fn activate_subscription(&self, community: &CommunityId) -> Result<()> {
        let _held = self
            .subscribing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.db.activate_subscription(community, now_ms())? {
            return Ok(());
        }
        let declared =
            self.sign_community(community, CommunityBody::Participation(Participation {}))?;
        self.db.set_declaration(community, &declared)?;
        info!(%community, "subscribed");
        Ok(())
    }

    /// Signs a record in `community` with the node's identity and stores it
    /// through the checking path.
    fn sign_community(&self, community: &CommunityId, body: CommunityBody) -> Result<ObjectId> {
        let obj = self.signer.sign(&Payload::Community(CommunityRecord {
            actor: self.signer.identity(),
            published: rfc3339_from_ms(now_ms() as u64),
            community: Some(*community),
            body,
        }))?;
        match self.receive_community(&obj, None)? {
            Received::Stored { .. } | Received::Had => Ok(obj.id()),
            other => bail!("the record wasn't stored: {other:?}"),
        }
    }

    /// Stops the community's network work at once, serving included, and
    /// keeps what it holds.
    pub(crate) fn pause_subscription(&self, community: &CommunityId) -> Result<()> {
        let _held = self
            .subscribing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.subscription_state(community)? {
            Some(SubscriptionState::Paused) => Ok(()),
            Some(SubscriptionState::Active) => {
                self.db.move_subscription(
                    community,
                    SubscriptionState::Active,
                    SubscriptionState::Paused,
                )?;
                Ok(())
            }
            Some(SubscriptionState::Checking) => {
                bail!("the community is still being checked: unsubscribe instead")
            }
            None => bail!("not subscribed to that community"),
        }
    }

    pub(crate) fn resume_subscription(&self, community: &CommunityId) -> Result<()> {
        let _held = self
            .subscribing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.subscription_state(community)? {
            Some(SubscriptionState::Active | SubscriptionState::Checking) => Ok(()),
            Some(SubscriptionState::Paused) => {
                self.db.move_subscription(
                    community,
                    SubscriptionState::Paused,
                    SubscriptionState::Active,
                )?;
                Ok(())
            }
            None => bail!("not subscribed to that community"),
        }
    }

    /// Ends the subscription at once: no more pulling or serving, its peers
    /// and cursors forgotten, before anything else. Then signs the
    /// withdrawal of its declaration, kept on this node only. Records stay
    /// until 4.5 removes them; partners fade as they do.
    pub(crate) fn unsubscribe(&self, community: &CommunityId) -> Result<()> {
        let _held = self
            .subscribing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ended = self
            .db
            .end_subscription(community)?
            .context("not subscribed to that community")?;
        if let Some(declaration) = ended.declaration {
            self.sign_community(
                community,
                CommunityBody::Withdrawal(Withdrawal { declaration }),
            )?;
        }
        info!(%community, "unsubscribed");
        Ok(())
    }

    pub(crate) fn community_subscriptions(&self) -> Result<Vec<CommunitySubscription>> {
        Ok(self.db.subscriptions()?.into_iter().map(shown).collect())
    }

    /// One community from one peer's media endpoint, through a viewing
    /// endpoint.
    async fn pull_community(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        pulled: &mut Pulled,
    ) -> Result<()> {
        let lease = self.viewing.lease(peer, || self.viewing_endpoint()).await?;
        let conn = tokio::time::timeout(
            PULL_WAIT,
            lease
                .inner
                .endpoint
                .connect(EndpointAddr::new(peer), COMMUNITY_ALPN),
        )
        .await
        .map_err(|_| anyhow!("its media endpoint didn't answer in time"))??;
        let pull = Pull {
            core: self,
            conn: &conn,
            community,
            peer,
        };
        let done = pull.run(pulled).await;
        conn.close(0u32.into(), b"done");
        done
    }
}

/// One community being pulled from one peer, over one connection.
struct Pull<'a> {
    core: &'a Core,
    conn: &'a Connection,
    community: &'a CommunityId,
    peer: EndpointId,
}

impl Pull<'_> {
    async fn run(&self, pulled: &mut Pulled) -> Result<()> {
        let db = &self.core.db;
        let mut pages = 0;
        for scope in Scope::SYNC_ORDER {
            loop {
                if pages == MAX_PAGES {
                    return Ok(());
                }
                // Paused or ended meanwhile: its work stops at once.
                if !db.subscription_active(self.community)? {
                    return Ok(());
                }
                pages += 1;
                let (after, epoch) = db
                    .community_cursor(&self.peer, self.community, scope)?
                    .unwrap_or_default();
                let req = CommunityRequest::Ids {
                    community: *self.community,
                    scope,
                    after,
                    epoch: epoch.clone(),
                };
                let CommunityResponse::Ids {
                    epoch: theirs,
                    records,
                    more,
                } = self.ask(&req).await?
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
                    0
                };
                ensure!(
                    records.len() <= MAX_IDS_PAGE,
                    "it listed more than a page holds"
                );
                let mut last = after;
                for r in &records {
                    ensure!(r.seq > last, "it listed records out of order");
                    last = r.seq;
                }
                pulled.listed += records.len();
                let (held_back, fetch_error) = self.fetch_lacking(&records, pulled).await?;
                // The cursor moves past a record only once it's stored, or
                // was refused for good: one still waiting, dropped or not
                // fetched is listed again next time (§2.3: offered again).
                let cursor = cursor_after(after, &records, |id| {
                    Ok(held_back.contains(id) || db.community_pending(id)?)
                })?;
                db.set_community_cursor(&self.peer, self.community, scope, cursor, &theirs)?;
                if let Some(e) = fetch_error {
                    return Err(e);
                }
                if !more || cursor != last {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Fetches the listed records this node lacks, deletes first, then the
    /// rest oldest first, and runs each through the checking path, then
    /// what any of them waits for. Returns those held back: dropped as the
    /// pending table was full, or never fetched for an error, which comes
    /// too, after what came before it was kept.
    async fn fetch_lacking(
        &self,
        listed: &[HeldRecord],
        pulled: &mut Pulled,
    ) -> Result<(HashSet<ObjectId>, Option<anyhow::Error>)> {
        let db = &self.core.db;
        let mut lacking = Vec::new();
        for r in listed {
            if !db.community_has(&r.id)? {
                lacking.push(r);
            }
        }
        // Stable: oldest first within each.
        lacking.sort_by_key(|r| r.kind != "delete");
        let ids: Vec<ObjectId> = lacking.iter().map(|r| r.id).collect();
        let mut held_back = HashSet::new();
        let mut missing = Vec::new();
        if let Err(e) = self.fetch(&ids, pulled, &mut held_back, &mut missing).await {
            return Ok((held_back, Some(e)));
        }
        // What they wait for, from the peer that sent them (§2.3, step 3).
        let mut seen = HashSet::new();
        missing.retain(|id| seen.insert(*id));
        let mut wanted = Vec::new();
        for id in missing {
            if !db.community_has(&id)? {
                wanted.push(id);
            }
        }
        wanted.truncate(MAX_GET_IDS);
        let mut ignored = Vec::new();
        if let Err(e) = self
            .fetch(&wanted, pulled, &mut HashSet::new(), &mut ignored)
            .await
        {
            return Ok((held_back, Some(e)));
        }
        Ok((held_back, None))
    }

    /// Asks for `ids`, a `get` at a time, until each has come or been
    /// passed by. The peer goes through those asked in order, leaves out
    /// any it may not serve and stops at the page bound, so those asked up
    /// to the last that came are settled and the rest are asked again.
    async fn fetch(
        &self,
        ids: &[ObjectId],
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
            let records = match self.ask(&req).await {
                Ok(CommunityResponse::Records { records }) => Ok(records),
                Ok(_) => Err(anyhow!("it answered `get` with something else")),
                Err(e) => Err(e),
            }
            .inspect_err(|_| held_back.extend(left.iter().copied()))?;
            let mut came: HashMap<ObjectId, SignedObject> =
                records.into_iter().map(|obj| (obj.id(), obj)).collect();
            came.retain(|id, _| asked.contains(id));
            pulled.fetched += came.len();
            let mut settled = asked.len();
            if !came.is_empty() {
                settled = 1 + asked
                    .iter()
                    .rposition(|id| came.contains_key(id))
                    .unwrap_or(0);
            }
            for id in &asked[..settled] {
                let Some(obj) = came.get(id) else { continue };
                match self.core.receive_community(obj, Some(self.peer)) {
                    Ok(Received::Stored { woke }) => pulled.stored += 1 + woke,
                    Ok(Received::Had) => {}
                    Ok(Received::Waiting { missing: m }) => missing.extend(m),
                    Ok(Received::Dropped) => {
                        held_back.insert(*id);
                    }
                    Err(e) => debug!("a community record from a peer was refused: {e:#}"),
                }
            }
            left = &left[settled..];
        }
        Ok(())
    }

    /// One request, if the subscription is still active.
    async fn ask(&self, req: &CommunityRequest) -> Result<CommunityResponse> {
        ensure!(
            self.core.db.subscription_active(self.community)?,
            "the subscription was paused or ended"
        );
        ask(self.conn, req).await
    }
}

/// One request in its own stream, and its answer.
async fn ask(conn: &Connection, req: &CommunityRequest) -> Result<CommunityResponse> {
    let asked = async {
        let (mut send, mut recv) = conn.open_bi().await?;
        write_frame(&mut send, req).await?;
        send.finish()?;
        read_frame_max(&mut recv, MAX_ANSWER_FRAME).await
    };
    match tokio::time::timeout(PULL_WAIT, asked).await {
        Ok(Ok(CommunityResponse::Error { message })) => {
            bail!("its node answered: {message}")
        }
        Ok(resp) => resp,
        Err(_) => bail!("its node didn't answer in time"),
    }
}

/// A subscription as the owner's requests show it.
fn shown(sub: Subscription) -> CommunitySubscription {
    CommunitySubscription {
        community: sub.community,
        state: sub.state,
        since_ms: sub.since_ms,
    }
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

    /// A stored community record, as it was signed.
    pub fn community_record(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        self.core.db.community_record(id)
    }

    /// A community's live records: neither deletes nor deleted, in the order
    /// this node stored them.
    pub fn community_live(&self, community: &CommunityId) -> Result<Vec<ObjectId>> {
        self.core.db.community_live(community)
    }

    /// The owner's subscribe request, as `CommunitySubscribe` makes it.
    pub async fn subscribe_community(
        &self,
        community: &CommunityId,
        contact: Option<EndpointId>,
    ) -> Result<CommunitySubscription> {
        self.core.subscribe_community(community, contact).await
    }

    /// Pulls every active subscription from its peers once, now, after
    /// trying again the founding records of those checking.
    pub async fn pull_communities(&self) -> Result<Pulled> {
        self.core.pull_communities().await
    }

    /// Picks a new community epoch, as trimming the records will.
    #[cfg(feature = "community-fixtures")]
    pub fn new_community_epoch(&self) -> Result<()> {
        self.core.db.new_community_epoch()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(seqs: &[u64]) -> Vec<HeldRecord> {
        seqs.iter()
            .map(|&seq| HeldRecord {
                seq,
                id: ObjectId::from_bytes([seq as u8; 32]),
                kind: "fixture_note".into(),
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
}
