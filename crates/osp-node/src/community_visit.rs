//! Reading a community without subscribing (ADR 0049, 6.4; Doc 36,
//! decision 37).
//!
//! Lee has a community's ID and the address of a node that carries it, as
//! a subscriber's contact is given. His node reads the community's
//! threads, and the replies of one he opens, and keeps them in a private
//! cache (`db::visits`). It doesn't subscribe.
//!
//! **What the other node sees.** Every request goes from a viewing
//! endpoint made for visiting that node: a new key, relay-only, bound to
//! nothing and named to nobody, and not the one his node's pulls or
//! opened files use there if he subscribes to something else it carries.
//! His node sends no introduction, declaration, receipt, question about
//! files or request for referrals, and nothing from its public, media or
//! direct endpoint. It asks `get` for the founding record, `ids` for the
//! content scope, `thread` for a thread he opens, and `get` for what
//! those list. The other node answers a viewing endpoint as it answers
//! any pull, and keeps nothing of who asked. Not anonymity: the relay
//! sees his node's IP address and which node it asks.
//!
//! **What his node keeps of it.** The cache, and nothing in the community
//! store: no subscription, record, peer, cursor or work. So it serves
//! none of it on, to anyone.
//!
//! **What is checked.** Everything a record itself can show:
//!
//! - the founding record is the one the community's ID names;
//! - every record's signature, and that it's of this community;
//! - a placement's post is the post it names, by the placement's author,
//!   with the files it lists;
//! - a reply sits under a reply his node read, in the same thread, dated
//!   no later; its text is the text it commits to; a reply that names no
//!   basis carries emoji only; a reply that claims founding standing is
//!   by a founding member;
//! - a delete or a withdrawal takes a placement or a reply out only by
//!   its author's signature, or a post's own signed delete carried in.
//!
//! **What isn't.** His node doesn't read the administration, moderation
//! or membership scopes, so it can't derive standing: whether a
//! placement's author had the authority to place, whether a reply's
//! vouchers hold, whether a thread was closed, or which day's limits
//! apply. For those it has the word of the node it read from, which
//! lists only what it took itself. A visitor is shown that. A node that
//! lies can show a visitor signed replies the community's nodes didn't
//! take, or leave records out; it can't put words in anyone's mouth.
//!
//! **One node's view.** What he's shown of a community is what the node
//! he reads it from listed. Reading it from another node begins again:
//! what the first gave goes from the cache, so a reply only Mallory's
//! node gave isn't shown as Alice's node's. What his node saw taken out,
//! by a signed delete or withdrawal it checked, stays out whichever node
//! he reads from next. A thread is read from the node the community was
//! read from.
//!
//! **Bounds.** One request of the visitor's reads at most
//! `VISIT_LIST_PAGES` pages of the content list, or one page of a
//! thread, and takes at most `VISIT_TIME`. Files aren't fetched. The
//! caches hold `MAX_VISITED_BYTES` together and never more: a record is
//! kept only if it fits, after the caches of other communities, read
//! longest ago, have gone for it. When one doesn't fit, the node reads
//! no further and says so. A cache goes a day after it was begun,
//! whether he visits again or not (`sweep_loop`).

use std::{collections::HashMap, sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::{EndpointId, PublicKey, endpoint::Connection};
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::{
        CommunityBody, CommunityId, CommunityRecord, CommunityRequest, CommunityResponse,
        MAX_GET_IDS, MAX_IDS_PAGE, MAX_THREAD_PAGE, Scope, thread_id,
    },
    placement::{self, PlacementFacts, WithdrawalFacts},
    reply::{ReplyFacts, Standing},
    rpc::{NotShown, SubscriptionState, VisitInfo, VisitedBasis, VisitedReply, VisitedThread},
    standing::IssuerBasis,
};
use tracing::{debug, warn};

use crate::{
    community::ask,
    community_diag::ConnKind,
    db::{
        now_ms,
        visits::{Kept, PLACEMENT, REPLY, Visited, VisitedList, VisitedRecord},
    },
    node::Core,
    viewing::ViewingFor,
};

/// Pages of the content list one request reads: as many as a pull.
const VISIT_LIST_PAGES: usize = 10;
/// The longest one request takes, the endpoint and the connection
/// included (provisional).
const VISIT_TIME: Duration = Duration::from_secs(60);
/// How long a community's cache is kept from when it was begun
/// (provisional): nothing its author took back is shown for longer.
pub(crate) const VISIT_KEEPS_MS: i64 = 24 * 60 * 60 * 1000;
/// What a visitor's caches hold together, and at most one of them
/// (provisional).
pub(crate) const MAX_VISITED_BYTES: u64 = 32 << 20;
/// How often the caches past their day are dropped.
const SWEEP_EVERY: Duration = Duration::from_secs(10 * 60);
/// The content list's name among a visit's lists.
const CONTENT: &str = "content";

/// With the `sim` feature, a test may set what a visitor's caches hold
/// together, for every node in the process (`set_visit_room`): filling
/// 32 MiB with real records would take a test minutes. Zero: the real
/// room.
static VISIT_ROOM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What a visitor's caches hold together: `MAX_VISITED_BYTES`, or what a
/// test set.
fn visit_room() -> u64 {
    match VISIT_ROOM.load(std::sync::atomic::Ordering::Relaxed) {
        0 => MAX_VISITED_BYTES,
        bytes => bytes,
    }
}

/// Sets what a visitor's caches hold together, for every node in this
/// process (`visit_room`). For tests.
#[cfg(feature = "sim")]
pub fn set_visit_room(bytes: u64) {
    VISIT_ROOM.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

/// What a node's visits hold, in all. For tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VisitCache {
    /// Communities with a cache.
    pub communities: u64,
    /// Placements and replies kept, those taken out among them.
    pub records: u64,
    /// The bytes counted against the caches' room.
    pub bytes: u64,
}

impl crate::Node {
    /// What this node's visits hold, in all. For tests.
    pub fn visit_cache(&self) -> Result<VisitCache> {
        self.core.db.visit_cache()
    }

    /// Drops the visits past their day, as the node does every ten
    /// minutes. For tests.
    pub fn sweep_visits(&self) -> Result<usize> {
        self.core.sweep_visits()
    }
}

/// Drops the visits past their day, when the node starts and every
/// `SWEEP_EVERY`: nothing a visit read stays on the node for want of
/// another visit.
pub(crate) async fn sweep_loop(core: Arc<Core>) {
    loop {
        if let Err(e) = core.sweep_visits() {
            warn!("dropping old visits: {e:#}");
        }
        tokio::time::sleep(SWEEP_EVERY).await;
    }
}

/// A community as a visitor's node read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VisitedCommunity {
    pub name: Option<String>,
    pub threads: Vec<VisitedThread>,
    /// The list its threads were read from goes on.
    pub more: bool,
    /// The node's room for visits is used up: it read no further.
    pub full: bool,
}

/// A founding record's name and founding members.
#[cfg(feature = "community-fixtures")]
fn founding_fields(founding: &SignedObject) -> Option<(String, Vec<PublicKey>)> {
    match founding.stored_payload() {
        Ok(Payload::Community(record)) => match record.body {
            CommunityBody::FixtureFounding(f) => Some((f.name, f.members)),
            _ => None,
        },
        _ => None,
    }
}

/// Only fixtures found communities so far: a release build reads none.
#[cfg(not(feature = "community-fixtures"))]
fn founding_fields(_founding: &SignedObject) -> Option<(String, Vec<PublicKey>)> {
    None
}

/// The checked community record in `obj`, if it's one of `community`.
fn record_of(obj: &SignedObject, community: &CommunityId) -> Option<CommunityRecord> {
    match obj.verify() {
        Ok(Payload::Community(record)) if record.community == Some(*community) => Some(record),
        _ => None,
    }
}

/// Whether `delete`, as it came, takes the placement out: its signature
/// holds, and it's the author's own or carries the post's own signed
/// delete, whose signature holds too.
fn deletes_placement(delete: &SignedObject, facts: &PlacementFacts) -> bool {
    let Some(record) = record_of(delete, &facts.community) else {
        return false;
    };
    let proved = match &record.body {
        CommunityBody::Delete(d) => d.proof.as_ref().is_none_or(|p| p.verify().is_ok()),
        _ => false,
    };
    proved
        && (record.actor == facts.author || has_proof(&record))
        && placement::deletes_placement(&record, facts)
}

fn has_proof(record: &CommunityRecord) -> bool {
    matches!(&record.body, CommunityBody::Delete(d) if d.proof.is_some())
}

/// The facts of a cached placement or reply, from its signed record.
fn cached_record(row: &Visited) -> Result<CommunityRecord> {
    let obj: SignedObject = serde_json::from_str(&row.signed).context("corrupt cached record")?;
    match obj.stored_payload()? {
        Payload::Community(record) => Ok(record),
        other => bail!("a cached {} isn't a community record", other.kind()),
    }
}

impl Core {
    /// Lee reads `community`'s threads from the node at `from`, without
    /// subscribing (the module's docs). What his node holds of it after.
    pub(crate) async fn visit_community(
        &self,
        community: &CommunityId,
        from: EndpointId,
    ) -> Result<VisitedCommunity> {
        self.may_visit(community)?;
        self.sweep_visits()?;
        let reading = async {
            let (_lease, conn) = self
                .connect_viewing_as(ViewingFor::Visit(from), from, ConnKind::Pull)
                .await
                .context("no connection to that node")?;
            let read = self.read_placements(&conn, community, from).await;
            conn.close(0u32.into(), b"done");
            read
        };
        let (more, full) = tokio::time::timeout(VISIT_TIME, reading)
            .await
            .map_err(|_| anyhow!("that node didn't answer in time"))??;
        self.db.visit_read(community, now_ms())?;
        self.visited_community(community, more, full)
    }

    /// Drops the visits past their day. How many went.
    pub(crate) fn sweep_visits(&self) -> Result<usize> {
        let gone = self.db.expire_visits(VISIT_KEEPS_MS, now_ms())?;
        if gone > 0 {
            debug!(gone, "dropped visits past their day");
        }
        Ok(gone)
    }

    /// Lee opens the thread `post` starts in `community`, or reads on in
    /// it: one page of its replies from the node at `from`, which is the
    /// node the community was read from. The replies his node holds of
    /// it after, oldest first, whether the list goes on, and whether the
    /// node's room for visits is used up.
    pub(crate) async fn visit_thread(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        from: EndpointId,
    ) -> Result<(Vec<VisitedReply>, bool, bool)> {
        self.may_visit(community)?;
        self.sweep_visits()?;
        ensure!(
            self.db
                .visited_founding(community, VISIT_KEEPS_MS, now_ms())?
                .is_some(),
            "read the community's threads first"
        );
        // One node's view: a thread isn't read from another node into it.
        ensure!(
            self.db.visit_source(community)? == Some(from),
            "this node read that community from another node: read its threads from this \
             one first"
        );
        let thread = thread_id(community, post);
        let name = thread.to_string();
        ensure!(
            self.db
                .visited_placements(community)?
                .iter()
                .any(|p| p.thread == name),
            "this node read no placement of that post there"
        );
        let reading = async {
            let (_lease, conn) = self
                .connect_viewing_as(ViewingFor::Visit(from), from, ConnKind::Pull)
                .await
                .context("no connection to that node")?;
            let at = self.db.visited_list(community, &name)?;
            let after = at.map_or(0, |l| l.after);
            let req = CommunityRequest::Thread {
                community: *community,
                thread: ObjectId::from_bytes(*thread.as_bytes()),
                after,
            };
            let read = async {
                let CommunityResponse::Ids { records, more, .. } = ask(&conn, &req).await? else {
                    bail!("it answered `thread` with something else");
                };
                ensure!(
                    records.len() <= MAX_THREAD_PAGE,
                    "it listed more of a thread than a page holds"
                );
                let mut last = after;
                let mut wanted = Vec::new();
                for r in &records {
                    ensure!(r.seq > last, "it listed records out of order");
                    last = r.seq;
                    // One the cache holds is this node's too, now that
                    // it lists it.
                    if r.kind == REPLY && !self.db.visit_listed(community, &r.id)? {
                        wanted.push(r.id);
                    }
                }
                // A page with a record there was no room for is read
                // again from its start, once there's room.
                if !self.fetch_for_visit(&conn, community, &wanted).await? {
                    return Ok((true, true));
                }
                self.db.set_visited_list(
                    community,
                    &name,
                    &VisitedList {
                        after: last,
                        epoch: String::new(),
                        more,
                    },
                )?;
                Ok((more, false))
            }
            .await;
            conn.close(0u32.into(), b"done");
            read
        };
        let (more, full) = tokio::time::timeout(VISIT_TIME, reading)
            .await
            .map_err(|_| anyhow!("that node didn't answer in time"))??;
        self.db.visit_read(community, now_ms())?;
        let replies = self
            .db
            .visited_replies(community, &name)?
            .into_iter()
            .map(|r| {
                let basis = match r.basis.as_deref() {
                    Some("founding") => VisitedBasis::Founding,
                    Some("unchecked") => VisitedBasis::Unchecked,
                    _ => VisitedBasis::None,
                };
                let text = r.text()?.map(|t| t.text);
                let not_shown = match &text {
                    Some(_) => self.db.visited_not_shown(&r)?,
                    None => Some(NotShown::Deleted),
                };
                Ok(VisitedReply {
                    reply: r.id,
                    parent: r.parent,
                    author: r.author,
                    published_ms: r.published_ms,
                    basis,
                    text: text.filter(|_| not_shown.is_none()),
                    not_shown,
                })
            })
            .collect::<Result<_>>()?;
        Ok((replies, more, full))
    }

    /// Lee's node forgets what it read of `community`.
    pub(crate) fn forget_visit(&self, community: &CommunityId) -> Result<()> {
        self.db.forget_visit(community)
    }

    /// The communities Lee looked at that his node still holds something of,
    /// the one read most lately first.
    pub(crate) fn visits(&self) -> Result<Vec<VisitInfo>> {
        self.sweep_visits()?;
        let mut all = Vec::new();
        for mut visit in self.db.visits(VISIT_KEEPS_MS)? {
            visit.name = self
                .db
                .visited_founding(&visit.community, VISIT_KEEPS_MS, now_ms())?
                .as_ref()
                .and_then(founding_fields)
                .map(|(name, _)| name);
            all.push(visit);
        }
        Ok(all)
    }

    /// A community the node subscribes to is read from its own store. Not
    /// one whose founding record is still being looked for: there's nothing
    /// of it yet, and may never be.
    fn may_visit(&self, community: &CommunityId) -> Result<()> {
        ensure!(
            self.db
                .subscription(community)?
                .is_none_or(|sub| sub.state == SubscriptionState::Checking),
            "this node subscribes to that community: its threads are on the node"
        );
        Ok(())
    }

    /// What the cache holds of `community`, as the node it's read from
    /// listed it: its name, and the posts placed in it that weren't taken
    /// out, newest first, a post once.
    fn visited_community(
        &self,
        community: &CommunityId,
        more: bool,
        full: bool,
    ) -> Result<VisitedCommunity> {
        let founding = self
            .db
            .visited_founding(community, VISIT_KEEPS_MS, now_ms())?;
        let name = founding
            .as_ref()
            .and_then(founding_fields)
            .map(|(name, _)| name);
        let mut threads: Vec<VisitedThread> = Vec::new();
        for row in self.db.visited_placements(community)? {
            let Some(post) = row.post()? else { continue };
            if threads.iter().any(|t| t.post == post.id()) {
                continue;
            }
            let Ok(Payload::Note(note)) = post.stored_payload() else {
                continue;
            };
            let not_shown = self.db.post_not_shown(&post)?;
            threads.push(VisitedThread {
                post: post.id(),
                placement: row.id,
                author: row.author,
                published_ms: row.published_ms,
                content: match not_shown {
                    None => note.content,
                    Some(_) => String::new(),
                },
                files: note.attachment.len() as u32,
                not_shown,
            });
        }
        Ok(VisitedCommunity {
            name,
            threads,
            more,
            full,
        })
    }

    /// Reads the founding record, if the cache has none, and the content
    /// list from where the last reading of this node's got to: from its
    /// start, if the community was read from another node before.
    /// Whether the list goes on, and whether the node's room for visits
    /// is used up.
    async fn read_placements(
        &self,
        conn: &Connection,
        community: &CommunityId,
        from: EndpointId,
    ) -> Result<(bool, bool)> {
        let now = now_ms();
        if self
            .db
            .visited_founding(community, VISIT_KEEPS_MS, now)?
            .is_none()
        {
            let req = CommunityRequest::Get {
                community: *community,
                ids: vec![community.founding()],
            };
            let CommunityResponse::Records { records, .. } = ask(conn, &req).await? else {
                bail!("it answered `get` with something else");
            };
            let founding = records
                .into_iter()
                .find(|obj| obj.id() == community.founding())
                .context("that node doesn't carry the community")?;
            let founded = matches!(
                founding.verify().context("its founding record")?,
                Payload::Community(record) if record.body.is_founding()
            );
            ensure!(founded, "what it sent isn't a founding record");
            ensure!(
                self.db
                    .visit_began(community, &founding, from, now, visit_room())?,
                "this node has no room for another visit"
            );
        } else if self.db.visit_reads_from(community, from)? {
            debug!(%community, "a visit reads from another node: begun again");
        }
        let at = self.db.visited_list(community, CONTENT)?;
        let (mut after, mut epoch) = at.map(|l| (l.after, l.epoch)).unwrap_or_default();
        let mut more = true;
        let mut pages = 0;
        while more && pages < VISIT_LIST_PAGES {
            pages += 1;
            let req = CommunityRequest::Ids {
                community: *community,
                scope: Scope::Content,
                after,
                epoch: epoch.clone(),
                since_ms: None,
            };
            let CommunityResponse::Ids {
                epoch: theirs,
                records,
                more: goes_on,
            } = ask(conn, &req).await?
            else {
                bail!("it answered `ids` with something else");
            };
            ensure!(
                records.len() <= MAX_IDS_PAGE,
                "it listed more than a page holds"
            );
            // A new epoch lists from the start.
            if theirs != epoch {
                after = 0;
                epoch = theirs;
            }
            let mut wanted = Vec::new();
            for r in &records {
                ensure!(r.seq > after, "it listed records out of order");
                after = r.seq;
                match r.kind.as_str() {
                    // One the cache holds is this node's too, now that
                    // it lists it.
                    PLACEMENT if !self.db.visit_listed(community, &r.id)? => wanted.push(r.id),
                    PLACEMENT => {}
                    // What may take a placement out: fetched and checked,
                    // never taken on the list's word.
                    "placement_withdrawal" | "delete" => wanted.push(r.id),
                    _ => {}
                }
            }
            // A page with a record there was no room for is read again
            // from its start, once there's room.
            if !self.fetch_for_visit(conn, community, &wanted).await? {
                debug!(%community, "the visits' room is used up: no more is read");
                return Ok((true, true));
            }
            more = goes_on;
            self.db.set_visited_list(
                community,
                CONTENT,
                &VisitedList {
                    after,
                    epoch: epoch.clone(),
                    more,
                },
            )?;
        }
        Ok((more, false))
    }

    /// Asks for `ids`, a `get` at a time, and keeps what passes the
    /// visitor's checks, in the order asked for, so a reply finds the one
    /// it's under. False: the caches' room didn't take one of them, and
    /// no more was asked for after the `get` it came in.
    async fn fetch_for_visit(
        &self,
        conn: &Connection,
        community: &CommunityId,
        ids: &[ObjectId],
    ) -> Result<bool> {
        let mut left = ids;
        let mut room = true;
        while room && !left.is_empty() {
            let asked = &left[..left.len().min(MAX_GET_IDS)];
            let req = CommunityRequest::Get {
                community: *community,
                ids: asked.to_vec(),
            };
            let CommunityResponse::Records { records, beside } = ask(conn, &req).await? else {
                bail!("it answered `get` with something else");
            };
            let mut besides: HashMap<ObjectId, osp_proto::community::Beside> =
                beside.into_iter().map(|b| (b.record, b)).collect();
            let came: HashMap<ObjectId, SignedObject> = records
                .into_iter()
                .filter(|obj| asked.contains(&obj.id()))
                .map(|obj| (obj.id(), obj))
                .collect();
            // Those asked up to the last that came are settled: the peer
            // goes through them in order and stops at its page's bound.
            let settled = match asked.iter().rposition(|id| came.contains_key(id)) {
                Some(last) => last + 1,
                None => asked.len(),
            };
            for id in &asked[..settled] {
                let Some(obj) = came.get(id) else { continue };
                let beside = besides.remove(id);
                // The rest of what this `get` brought is still looked
                // at: a delete among it takes its record out.
                match self.keep_visited(community, obj, beside) {
                    Ok(kept) => room &= kept,
                    Err(e) => {
                        debug!(id = %id.fmt_short(), "a record a visit read isn't kept: {e:#}")
                    }
                }
            }
            left = &left[settled..];
        }
        Ok(room)
    }

    /// Checks one record a visit read, with what came beside it, and
    /// keeps it (the module's "What is checked"). An error keeps nothing.
    /// False: it passed, and the caches' room doesn't take it.
    fn keep_visited(
        &self,
        community: &CommunityId,
        obj: &SignedObject,
        beside: Option<osp_proto::community::Beside>,
    ) -> Result<bool> {
        let id = obj.id();
        let record = record_of(obj, community).context("not a signed record of this community")?;
        match &record.body {
            CommunityBody::Placement(_) => {
                let facts =
                    PlacementFacts::of(id, &record).context("a placement without a date")?;
                let beside = beside.context("it came without its post, or why it has none")?;
                let post = if beside
                    .delete
                    .as_ref()
                    .is_some_and(|d| deletes_placement(d, &facts))
                    || beside.withdrawal.as_ref().is_some_and(|w| {
                        record_of(w, community)
                            .and_then(|r| WithdrawalFacts::of(w.id(), &r))
                            .is_some_and(|w| w.withdraws(&facts))
                    }) {
                    None
                } else {
                    let post = beside.post.context("it came without its post")?;
                    post.verify().context("its post")?;
                    placement::post_fits(&facts, &post)?;
                    Some(serde_json::to_string(&post)?)
                };
                let kept = self.db.visit_keep(
                    &VisitedRecord {
                        community,
                        kind: PLACEMENT,
                        thread: facts.thread().to_string(),
                        parent: None,
                        author: facts.author,
                        published_ms: facts.published_ms,
                        obj,
                        beside: post,
                        basis: None,
                    },
                    visit_room(),
                )?;
                return Ok(kept != Kept::NoRoom);
            }
            CommunityBody::PlacementWithdrawal(_) => {
                let w = WithdrawalFacts::of(id, &record).context("a withdrawal without a date")?;
                if let Some(row) = self.db.visited(&w.placement)?
                    && let Some(facts) = PlacementFacts::of(row.id, &cached_record(&row)?)
                    && w.withdraws(&facts)
                {
                    self.db.visit_took_out(&row.id)?;
                }
            }
            CommunityBody::Delete(d) => {
                let Some(row) = self.db.visited(&d.object)? else {
                    return Ok(true);
                };
                let cached = cached_record(&row)?;
                let takes_out = match PlacementFacts::of(row.id, &cached) {
                    Some(facts) => deletes_placement(obj, &facts),
                    // A reply: its author's own.
                    None => record.actor == row.author,
                };
                if takes_out {
                    self.db.visit_took_out(&row.id)?;
                }
            }
            CommunityBody::Reply(_) => {
                let facts = ReplyFacts::of(id, &record).context("a reply without a date")?;
                let thread = facts.thread.to_string();
                ensure!(
                    self.db
                        .visited_placements(community)?
                        .iter()
                        .any(|p| p.thread == thread),
                    "a reply of a thread this node read no placement of"
                );
                if let Some(parent) = facts.parent {
                    // Under one this node listed: not under one only
                    // another node gave.
                    let above = self
                        .db
                        .visited(&parent)?
                        .filter(|above| above.listed)
                        .context("the reply it answers wasn't read from this node")?;
                    let above = ReplyFacts::of(parent, &cached_record(&above)?)
                        .context("the record it answers isn't a reply")?;
                    ensure!(
                        facts.sits_under(&above),
                        "a reply answers a reply of its own thread, dated no later than it"
                    );
                }
                // What it claims to stand on. Founding standing is read
                // from the founding record; vouchers aren't read here.
                let (standing, basis) = match &facts.basis {
                    None => (Standing::Newcomer, "none"),
                    Some(IssuerBasis::Founding) => {
                        let founding =
                            self.db
                                .visited_founding(community, VISIT_KEEPS_MS, now_ms())?;
                        match founding.as_ref().and_then(founding_fields) {
                            Some((_, members)) => {
                                ensure!(
                                    members.contains(&facts.author),
                                    "it claims founding standing, and its author has none"
                                );
                                (Standing::Member, "founding")
                            }
                            None => (Standing::Member, "unchecked"),
                        }
                    }
                    Some(IssuerBasis::Vouchers { .. }) => (Standing::Vouched, "unchecked"),
                };
                let beside = beside.context("it came without its text, or its delete")?;
                let taken_back = beside.delete.as_ref().is_some_and(|d| {
                    record_of(d, community)
                        .is_some_and(|r| r.deletes() == Some(id) && r.actor == facts.author)
                });
                let text = if taken_back {
                    None
                } else {
                    let text = beside.text.context("it came without its text")?;
                    facts.carries(&text, standing)?;
                    Some(serde_json::to_string(&text)?)
                };
                let kept = self.db.visit_keep(
                    &VisitedRecord {
                        community,
                        kind: REPLY,
                        thread,
                        parent: facts.parent,
                        author: facts.author,
                        published_ms: facts.published_ms,
                        obj,
                        beside: text,
                        basis: Some(basis),
                    },
                    visit_room(),
                )?;
                return Ok(kept != Kept::NoRoom);
            }
            _ => bail!("not a kind a visit keeps"),
        }
        Ok(true)
    }
}
