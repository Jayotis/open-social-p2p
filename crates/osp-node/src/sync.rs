//! Gathering: syncing followed outboxes, prefetching their media (spread
//! out if this node joins the follower swarm, and tried again later when
//! the nodes with it are busy), holding new posts out of the feed until
//! their media is here, and finding nodes that can serve a blob.
//!
//! A followed node decides what its outbox says, so everything it sends is
//! checked and bounded: each page must move our position forward, a sync
//! takes a limited number of pages and a limited time, and only so many new
//! objects are taken from one identity per day.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, MutexGuard},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, bail, ensure};
use iroh::{EndpointAddr, EndpointId, PublicKey};
use n0_future::{BufferedStreamExt, StreamExt, stream};
use osp_proto::{
    BlobHash, Delete, ForwardDelete, Note, ObjectId, Payload, SignedObject, now_rfc3339,
    social::{CircuitOffer, MAX_GET_OBJECTS, MAX_OUTBOX_PAGE, SocialRequest, SocialResponse},
};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::{
    db::{BlobClass, BlobHold, Follow, now_ms},
    hops::Offers,
    node::{Core, check_addr, remember},
    social::profile_date,
    store::{self, Source, Sources},
};

/// How often we ask each followed node to keep notifying us.
const RESUBSCRIBE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Hosts taken from one "who hosts" reply. Enough to find a copy.
const MAX_HOSTS_PER_REPLY: usize = 20;
/// How long media someone opened waits for the followed nodes it asked to
/// name other hosts, before the download starts and again if it fails; then
/// it goes on without their answers. A round trip or two, over Tor, for those
/// it already has a connection to (ADR 0014).
const ASK_FIRST_WAIT: Duration = Duration::from_secs(5);
/// Nodes asked at once who hosts a blob.
const ASK_AT_ONCE: usize = 16;
/// However often followed nodes notify us, we sync at most this often.
const MIN_SYNC_GAP: Duration = Duration::from_secs(5);
/// Followed nodes synced at once.
const SYNC_AT_ONCE: usize = 4;
/// Longest one followed node's sync may take. What arrived by then is kept.
const FOLLOW_SYNC_TIMEOUT: Duration = Duration::from_secs(120);
/// Outbox pages taken from one followed node per sync; the rest waits.
const MAX_PAGES_PER_SYNC: usize = 10;
/// New posts and reshares taken from one followed identity per day. Far
/// more than a person posts; it stops a node flooding ours. The rest
/// waits for the next day.
const MAX_NEW_PER_DAY: usize = 500;
/// When we start following someone, we take their latest posts and
/// reshares, not their whole history.
const BACKFILL: u64 = 100;
/// Media larger than this isn't prefetched; it's fetched when it's opened.
const MAX_PREFETCH_BYTES: u64 = 256 << 20;
/// Most files, and bytes, prefetched per sync.
const MAX_PREFETCH_FILES_PER_SYNC: usize = 200;
const MAX_PREFETCH_BYTES_PER_SYNC: u64 = 1 << 30;
/// How long a prefetch that failed, or was refused as busy, waits before it
/// is tried again. Each later wait is twice as long, up to
/// `MAX_RETRY_WAIT`, and each is varied by up to half either way, so
/// followers refused together don't come back together.
pub(crate) const FIRST_RETRY_WAIT: Duration = Duration::from_secs(60);
const MAX_RETRY_WAIT: Duration = Duration::from_secs(15 * 60);
/// Tries again before giving up: about 45 minutes with the waits above.
/// The media is then fetched when it's opened.
const MAX_RETRIES: u32 = 6;
/// A node in the follower swarm waits a random while, up to this long,
/// before fetching a large file, so followers' fetches spread out and the
/// early ones can serve the rest (doc 13).
pub(crate) const PREFETCH_SPREAD: Duration = Duration::from_secs(10 * 60);
/// A node in the follower swarm tells the nodes keeping track of copies
/// when it holds one. One it couldn't tell, as when that node was too busy
/// to check its copy, it tells once more after about this long, varied by
/// up to half either way (doc 13).
pub(crate) const TELL_AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);
/// Prefetches waiting, spread out or to be tried again, at most; more are
/// dropped and fetched when they're opened.
pub(crate) const MAX_WAITING: usize = 1_000;
/// A new post from someone we follow is kept out of the feed until its
/// large media is on this node, so the person never taps a video that
/// isn't here yet, but at most this long. Long enough for a spread-out
/// prefetch and its download.
pub(crate) const MAX_HOLD: Duration = Duration::from_secs(20 * 60);

/// Polls followed nodes on the configured interval, or sooner when woken.
pub(crate) async fn run_loop(core: Arc<Core>) {
    let interval = Duration::from_secs(core.config.sync.interval_secs.max(5));
    loop {
        // Messages wait for Tor, and go nowhere else (ADR 0014).
        if let Some(tor) = &core.tor {
            tor.ready().await;
        }
        let started = Instant::now();
        if let Err(e) = core.sync_all(false).await {
            warn!("sync failed: {e:#}");
        }
        core.sync_rounds.send_modify(|n| *n += 1);
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = core.sync_now.notified() => {}
        }
        tokio::time::sleep(MIN_SYNC_GAP.saturating_sub(started.elapsed())).await;
    }
}

impl Core {
    /// Syncs every follow. Returns how many new objects arrived. With
    /// `wait_for_prefetch`, also waits until their media is downloaded.
    pub(crate) async fn sync_all(self: &Arc<Self>, wait_for_prefetch: bool) -> Result<usize> {
        let mut new_objects = 0;
        {
            let _guard = self.sync_lock.lock().await;
            // A few at once, each within a time limit, so one slow or
            // hostile node can't hold up the others.
            let follows = self.db.follows()?.into_iter();
            // Someone waiting for the sync doesn't wait for the next try.
            let due = follows.filter(|f| wait_for_prefetch || self.sync_due(&f.actor));
            let results: Vec<_> = stream::iter(due)
                .map(|follow| async move {
                    let result =
                        tokio::time::timeout(FOLLOW_SYNC_TIMEOUT, self.sync_follow(&follow))
                            .await
                            .unwrap_or_else(|_| {
                                Err(anyhow!("gave up after {} s", FOLLOW_SYNC_TIMEOUT.as_secs()))
                            });
                    (follow, result)
                })
                .buffered_unordered(SYNC_AT_ONCE)
                .collect()
                .await;
            let mut candidates = Vec::new();
            for (follow, result) in results {
                match result {
                    Ok((n, blobs, forwards)) => {
                        new_objects += n;
                        candidates.extend(blobs);
                        self.lock_sync_retries().remove(&follow.actor);
                        self.retry_replies_to(&follow.actor);
                        for seq in forwards {
                            let core = self.clone();
                            tokio::spawn(async move { core.notify_followers(seq).await });
                        }
                    }
                    Err(e) => {
                        warn!(actor = %follow.actor.fmt_short(), "sync failed: {e:#}");
                        self.db.set_follow_error(&follow.actor, &format!("{e:#}"))?;
                        self.sync_failed(&follow.actor);
                    }
                }
            }
            let to_prefetch = choose_prefetch(candidates);
            self.plan_holds(&to_prefetch)?;
            if self.config.sync.prefetch && !to_prefetch.is_empty() {
                // Counted while still holding the sync lock, so a waiting
                // `Sync` that runs next is guaranteed to see this job.
                self.prefetch_jobs.send_modify(|n| *n += 1);
                let core = self.clone();
                tokio::spawn(async move {
                    core.prefetch(to_prefetch).await;
                    core.prefetch_jobs.send_modify(|n| *n -= 1);
                });
            }
        }
        if new_objects > 0 {
            info!(new_objects, "synced");
        }
        if wait_for_prefetch {
            // Includes prefetches started by earlier background syncs.
            let _ = self.prefetch_jobs.subscribe().wait_for(|n| *n == 0).await;
        }
        Ok(new_objects)
    }

    /// Whether it's time to sync with a followed node. Over Tor, one that
    /// couldn't be reached is tried again after a while, each wait longer
    /// than the last, not at every sync: each try may take a minute, and costs
    /// circuits (ADR 0014).
    fn sync_due(&self, actor: &PublicKey) -> bool {
        self.lock_sync_retries()
            .get(actor)
            .is_none_or(|(_, next)| *next <= Instant::now())
    }

    fn sync_failed(&self, actor: &PublicKey) {
        if self.messages_over_tor() {
            try_later(&mut self.lock_sync_retries(), *actor, Instant::now());
        }
    }

    /// Wakes the sync loop for a followed node, as it's up or has moved.
    pub(crate) fn sync_soon(&self, actor: &PublicKey) {
        self.lock_sync_retries().remove(actor);
        self.sync_now.notify_one();
    }

    fn lock_sync_retries(&self) -> MutexGuard<'_, HashMap<PublicKey, (u32, Instant)>> {
        self.sync_retries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fetches new outbox entries from one followed node. Returns the number
    /// of new objects, the media worth prefetching, and the forwards of
    /// deletes this node put in its own outbox, to tell its followers of.
    async fn sync_follow(&self, follow: &Follow) -> Result<(usize, Vec<Wanted>, Vec<u64>)> {
        let actor = follow.actor.fmt_short();
        // The profile gives us a display name and proves the node speaks for this identity.
        match self
            .social_request(&follow.addr, &SocialRequest::GetProfile)
            .await?
        {
            SocialResponse::Profile { profile } => {
                ensure!(
                    profile.signer() == follow.actor,
                    "node {} speaks for a different identity",
                    follow.addr.id.fmt_short()
                );
                let Payload::Person(person) = self.verify_received(&profile)? else {
                    bail!("profile is not a Person");
                };
                // One dated far ahead would outrank every later move (ADR 0009).
                match profile_date(&person) {
                    Ok(_) => self.db.upsert_profile(&person, &profile)?,
                    Err(e) => warn!(%actor, "keeping the profile we have: {e:#}"),
                }
            }
            _ => bail!("unexpected reply to GetProfile"),
        }
        // What was dropped after a revocation comes back before new posts.
        // If asking fails, the rest is asked for at the next sync.
        if let Err(e) = self.refetch_revoked(follow).await {
            warn!(%actor, "fetching posts again after a revocation failed: {e:#}");
        }

        let mut cursor = follow.cursor;
        if !follow.synced {
            // A new follow starts near the end of the outbox. Asking for no
            // entries still tells us where the end is.
            let req = SocialRequest::GetOutbox { since: 0, limit: 0 };
            let SocialResponse::Outbox { latest, .. } =
                self.social_request(&follow.addr, &req).await?
            else {
                bail!("unexpected reply to GetOutbox");
            };
            cursor = latest.saturating_sub(BACKFILL);
        }

        // Posts from before the follow aren't held back: they'd all land on
        // top as their media came in.
        let hold = follow.synced && self.config.sync.prefetch;
        let day_ago = now_ms() - 24 * 60 * 60 * 1000;
        let mut budget =
            MAX_NEW_PER_DAY.saturating_sub(self.db.objects_received_since(&follow.actor, day_ago)?);
        let mut new_objects = 0;
        let mut blobs = Vec::new();
        let mut forwards = Vec::new();
        for _ in 0..MAX_PAGES_PER_SYNC {
            if budget == 0 {
                warn!(%actor, "took {MAX_NEW_PER_DAY} new objects today; the rest waits");
                break;
            }
            // Never ask for more than today's budget allows.
            let limit = MAX_OUTBOX_PAGE.min(budget as u32);
            let req = SocialRequest::GetOutbox {
                since: cursor,
                limit,
            };
            let SocialResponse::Outbox {
                entries,
                referenced,
                latest,
            } = self.social_request(&follow.addr, &req).await?
            else {
                bail!("unexpected reply to GetOutbox");
            };
            ensure!(
                entries.len() <= limit as usize,
                "outbox page has {} entries; we asked for at most {limit}",
                entries.len()
            );
            // Each reshare may bring the post it points at and that post's author.
            ensure!(
                referenced.len() <= 2 * entries.len(),
                "outbox page bundles more objects than its reshares need"
            );

            // Check every entry first. Sequence numbers must rise, so each
            // page moves us forward; a node can't keep us going round.
            let page_len = entries.len();
            let mut checked = Vec::new();
            for entry in entries {
                ensure!(entry.seq > cursor, "outbox entries are out of order");
                cursor = entry.seq;
                if entry.object.signer() != follow.actor {
                    warn!(%actor, "skipping an outbox entry signed by someone else");
                    continue;
                }
                match self.verify_received(&entry.object) {
                    Ok(Payload::Key(_)) => {
                        warn!(%actor, "skipping a key certificate; they come inside objects")
                    }
                    // A reply goes only to its post's creator (ADR 0028).
                    Ok(Payload::Note(note)) if note.is_reply() => {
                        warn!(%actor, "skipping a reply in an outbox")
                    }
                    Ok(payload) => checked.push((entry.object, payload)),
                    Err(e) => warn!(%actor, "skipping an invalid outbox entry: {e:#}"),
                }
            }

            // Keep only what this page's reshares point at: the reshared
            // post, and its author's profile; and the deletes its forwards
            // carry.
            let mut wanted_posts = HashSet::new();
            let mut wanted_authors = HashSet::new();
            let mut wanted_deletes = HashSet::new();
            for (_, payload) in &checked {
                match payload {
                    Payload::Announce(a) => {
                        wanted_posts.insert(a.object);
                        wanted_authors.insert(a.object_actor);
                    }
                    Payload::ForwardDelete(f) => {
                        wanted_deletes.insert(f.delete);
                    }
                    _ => {}
                }
            }
            let mut notes: HashMap<ObjectId, Note> = HashMap::new();
            let mut deletes: HashMap<ObjectId, (SignedObject, Delete)> = HashMap::new();
            for obj in referenced {
                // What it's for comes first, so a page can't make us learn
                // the keys of identities no reshare names.
                if !wanted_posts.contains(&obj.id())
                    && !wanted_authors.contains(&obj.signer())
                    && !wanted_deletes.contains(&obj.id())
                {
                    debug!(%actor, "ignoring a referenced object no reshare points at");
                    continue;
                }
                let Ok(payload) = self.verify_received(&obj) else {
                    warn!(%actor, "dropping an invalid referenced object");
                    continue;
                };
                match &payload {
                    Payload::Person(person) if wanted_authors.contains(&person.actor) => {
                        // Second-hand, possibly stale: only use it if we know nothing better.
                        if self.db.profile(&person.actor)?.is_none() {
                            self.db.upsert_profile(person, &obj)?;
                        }
                    }
                    Payload::Note(note) if note.is_reply() => {
                        debug!(%actor, "ignoring a reshare of a reply")
                    }
                    Payload::Note(note) if wanted_posts.contains(&obj.id()) => {
                        if self.store_object(&obj, &payload, Some(note), hold).await? {
                            new_objects += 1;
                        }
                        notes.insert(obj.id(), note.clone());
                    }
                    Payload::Delete(d) if wanted_deletes.contains(&obj.id()) => {
                        deletes.insert(obj.id(), (obj.clone(), d.clone()));
                    }
                    _ => debug!(%actor, "ignoring a referenced object no reshare points at"),
                }
            }

            for (object, payload) in checked {
                // A later entry in the page may have revoked the key that signed this one.
                if self.db.signed_by_revoked_key(&object)? {
                    warn!(%actor, "skipping an outbox entry signed by a key revoked since");
                    continue;
                }
                match &payload {
                    // The account's own: kept even for a post never held
                    // here, so a stale copy arriving later is refused. Not
                    // counted against today's limit.
                    Payload::Delete(d) => {
                        self.act_on_delete(&object, d, true, &mut forwards).await?;
                        continue;
                    }
                    // A resharer passing on the author's: acted on only for
                    // a post held here, and only if it's the author's.
                    Payload::ForwardDelete(f) => {
                        match deletes.get(&f.delete) {
                            Some((delete, d)) => {
                                self.act_on_delete(delete, d, false, &mut forwards).await?
                            }
                            None => debug!(%actor, "a forwarded delete came without the delete"),
                        }
                        continue;
                    }
                    // Sent only to its subject's node, never in an outbox (ADR 0029).
                    Payload::Vouch(_) => {
                        debug!(%actor, "skipping a vouch in an outbox");
                        continue;
                    }
                    // Sent only to the post's creator's node (ADR 0038).
                    Payload::Like(_) | Payload::Undo(_) => {
                        debug!(%actor, "skipping a like in an outbox");
                        continue;
                    }
                    // Carried only by community sync (ADR 0045).
                    Payload::Community(_) => {
                        debug!(%actor, "skipping a community record in an outbox");
                        continue;
                    }
                    _ => {}
                }
                // Deleted by its author, or the post it reshares: an old
                // copy stays out, and names no hosts.
                if self.db.is_deleted(&object, &payload)? {
                    debug!(%actor, "skipping a post its author deleted");
                    continue;
                }
                // The post a reshare points at, sent with this page or stored before.
                let reshared = match &payload {
                    Payload::Announce(announce) => match notes.get(&announce.object) {
                        Some(note) => Some(note.clone()),
                        None => self.stored_note(&announce.object)?,
                    },
                    _ => None,
                };
                let note = match &payload {
                    Payload::Note(note) => Some(note),
                    _ => reshared.as_ref(),
                };
                let is_new = self.store_object(&object, &payload, note, hold).await?;
                if is_new {
                    new_objects += 1;
                    budget = budget.saturating_sub(1);
                }
                match &payload {
                    Payload::Note(note) => {
                        // An author's node serves the media of their own posts.
                        for blob in note.blobs() {
                            self.db.add_host(&blob, &follow.addr)?;
                        }
                        let files = prefetchable(note, Some(&follow.addr));
                        blobs.extend(self.ahead(files, is_new, follow.synced).await?);
                    }
                    Payload::Announce(announce) => {
                        if let Some(note) = reshared {
                            // A resharer that hosts the media keeps track of
                            // its followers' copies too.
                            let tracker = announce.hosting.then_some(&follow.addr);
                            if let Some(addr) = tracker {
                                for blob in note.blobs() {
                                    self.db.add_host(&blob, addr)?;
                                }
                            }
                            let files = prefetchable(&note, tracker);
                            blobs.extend(self.ahead(files, is_new, follow.synced).await?);
                        }
                    }
                    Payload::Person(_)
                    | Payload::Key(_)
                    | Payload::Delete(_)
                    | Payload::ForwardDelete(_)
                    | Payload::Vouch(_)
                    | Payload::Like(_)
                    | Payload::Undo(_)
                    | Payload::Community(_) => {}
                }
            }
            self.db.set_follow_synced(&follow.actor, cursor)?;
            if page_len == 0 || cursor >= latest {
                break;
            }
        }
        // Their picture comes with their profile (ADR 0032), from their node.
        if let Some((blob, size)) = self.db.icon_of(&follow.actor)?
            && !self.store.has(&blob).await?
        {
            self.db.add_host(&blob, &follow.addr)?;
            blobs.push(Wanted {
                blob,
                size,
                author: follow.actor,
                trackers: Vec::new(),
            });
        }
        self.subscribe_if_due(follow).await;
        Ok((new_objects, blobs, forwards))
    }

    /// Acts on an author's `Delete` (ADR 0019), whose signature the caller
    /// checked: what it names goes from this node, its files stop being
    /// served and go, and if this node's owner reshared the post, a
    /// `ForwardDelete` in their outbox passes it on to their followers, once.
    /// With `always`, a tombstone is kept even for a post never held here.
    /// One that doesn't hold up is skipped, not the whole sync.
    pub(crate) async fn act_on_delete(
        &self,
        delete: &SignedObject,
        d: &Delete,
        always: bool,
        forwards: &mut Vec<u64>,
    ) -> Result<()> {
        let author = d.actor.fmt_short();
        if self.db.signed_by_revoked_key(delete)? {
            warn!(%author, "skipping a delete signed by a key revoked since");
            return Ok(());
        }
        // The owner's replies to it are over (ADR 0028), even if the post
        // itself never reached this node.
        match self.db.sent_replies_post_deleted(&d.object, &d.actor) {
            Ok(0) => {}
            Ok(n) => {
                info!(%author, post = %d.object.fmt_short(), replies = n, "a post replied to was deleted")
            }
            Err(e) => warn!(%author, "couldn't mark replies to a deleted post: {e:#}"),
        }
        let me = self.signer.identity();
        let deleted = match self.db.apply_delete(delete, d, always, &me) {
            Ok(Some(deleted)) => deleted,
            // Known already; a directory still makes sure it isn't listed.
            Ok(None) => return self.drop_listed(&d.object, &d.actor),
            Err(e) => {
                warn!(%author, "skipping a delete: {e:#}");
                return Ok(());
            }
        };
        if deleted.removed {
            info!(%author, post = %d.object.fmt_short(), "a post was deleted by its author");
        }
        self.store.let_go(&deleted.files).await;
        // A resharer that stopped hosting isn't asked for the files again.
        if !deleted.unhosted.is_empty() {
            for node in self.nodes_of(&d.actor) {
                self.db.forget_hosts(&deleted.unhosted, &node)?;
            }
        }
        self.lock_holds().remove(&d.object);
        self.drop_listed(&d.object, &d.actor)?;
        if deleted.ours {
            let forward = Payload::ForwardDelete(ForwardDelete {
                actor: me,
                delete: delete.id(),
                published: now_rfc3339(),
            });
            let obj = self.signer.sign(&forward)?;
            self.db.insert_object(&obj, &forward)?;
            forwards.push(self.db.append_outbox(&obj.id())?);
        }
        Ok(())
    }

    /// Keeps a file only while a post kept here names it. A post deleted
    /// while its file was on its way (ADR 0019) leaves it named by nothing:
    /// it's let go rather than kept.
    pub(crate) async fn still_named(&self, blob: &BlobHash, size: u64) -> Result<u64> {
        if self.db.is_named(blob)? {
            return Ok(size);
        }
        if self.db.blob_class(blob)? != Some(BlobClass::Own) {
            self.db.remove_blob(blob)?;
            self.store.let_go(&[*blob]).await;
        }
        bail!("its post was deleted while it downloaded")
    }

    /// Asks a followed node again for the objects we dropped when its
    /// identity revoked a key (ADR 0010), `MAX_GET_OBJECTS` at a time. A copy
    /// is kept if it's one we asked for (its ID is the hash of its payload,
    /// which names its author) and passes `verify_received`, so one still
    /// signed by a revoked key isn't. It takes the place of the one dropped,
    /// keeping when that arrived, so it isn't counted against today's limit.
    /// What doesn't come back, such as posts made by whoever had the revoked
    /// key, stays gone.
    async fn refetch_revoked(&self, follow: &Follow) -> Result<()> {
        let actor = follow.actor.fmt_short();
        loop {
            let due = self.db.refetch_due(&follow.actor, MAX_GET_OBJECTS)?;
            if due.is_empty() {
                return Ok(());
            }
            let ids: Vec<ObjectId> = due.iter().map(|(id, _)| *id).collect();
            let req = SocialRequest::GetObjects { ids: ids.clone() };
            let SocialResponse::Objects { objects } =
                self.social_request(&follow.addr, &req).await?
            else {
                bail!("unexpected reply to GetObjects");
            };
            let received: HashMap<ObjectId, i64> = due.into_iter().collect();
            let mut restored = 0;
            for obj in objects {
                let Some(&received_ms) = received.get(&obj.id()) else {
                    warn!(%actor, "skipping an object we didn't ask for");
                    continue;
                };
                match self.verify_received(&obj) {
                    Ok(payload) => {
                        if self
                            .db
                            .insert_object_received(&obj, &payload, received_ms)?
                        {
                            restored += 1;
                        }
                    }
                    Err(e) => warn!(%actor, "skipping an invalid object: {e:#}"),
                }
            }
            self.db.refetch_done(&ids)?;
            info!(%actor, asked = ids.len(), restored, "fetched posts again after a revocation or an unblock");
        }
    }

    /// Asks a followed node to notify us of new posts: after following,
    /// after a restart, and then once a day. Repeating it keeps us from
    /// being forgotten as a silent follower, and updates our address there.
    /// Best effort: polling finds new posts anyway. A node with other endpoints
    /// also asks for the followed node's then, or at any sync while it knows
    /// of none: they're how its media is fetched (ADR 0014).
    async fn subscribe_if_due(&self, follow: &Follow) {
        let due = {
            let mut subscribed = self.lock_subscribed();
            let due = subscribed
                .get(&follow.actor)
                .is_none_or(|last| last.elapsed() >= RESUBSCRIBE_EVERY);
            if due {
                // Counted as done even if it fails, so a busy node isn't asked every sync.
                subscribed.insert(follow.actor, Instant::now());
            }
            due
        };
        if self.endpoints.is_some()
            && (due || !self.knows_endpoints_of(&follow.addr.id).unwrap_or(false))
            && let Err(e) = self.ask_endpoints(&follow.addr).await
        {
            warn!(actor = %follow.actor.fmt_short(), "asking for a node's endpoints failed: {e:#}");
        }
        if !due {
            return;
        }
        let me = self.shareable_addr().await;
        let (media, direct) = self.endpoints_to_subscribe_with().await;
        if let Err(e) = self
            .social_request(
                &follow.addr,
                &SocialRequest::Subscribe {
                    addr: me,
                    shares_prefetched: self.config.swarm.share_prefetched,
                    media: media.map(Box::new),
                    direct: direct.map(Box::new),
                },
            )
            .await
        {
            warn!(actor = %follow.actor.fmt_short(), "subscribing failed: {e:#}");
        }
    }

    pub(crate) fn lock_subscribed(&self) -> MutexGuard<'_, HashMap<PublicKey, Instant>> {
        self.subscribed.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_holds(&self) -> MutexGuard<'_, HashMap<ObjectId, Hold>> {
        self.holds.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stores a post or reshare from a followed node; `note` is the post.
    /// If `hold`, a new one whose large media isn't here yet is kept out of
    /// the feed until it is. Returns false if we already had it.
    async fn store_object(
        &self,
        obj: &SignedObject,
        payload: &Payload,
        note: Option<&Note>,
        hold: bool,
    ) -> Result<bool> {
        let mut waiting = HashSet::new();
        if hold && let Some(note) = note {
            for blob in worth_holding_for(note) {
                if !self.store.has(&blob).await? {
                    waiting.insert(blob);
                }
            }
        }
        if waiting.is_empty() {
            return self.db.insert_object(obj, payload);
        }
        let until = now_ms() + self.sim.max_hold.as_millis() as i64;
        let is_new = self.db.insert_object_held(obj, payload, until)?;
        if is_new {
            let hold = Hold {
                waiting,
                planned: false,
            };
            self.lock_holds().insert(obj.id(), hold);
        }
        Ok(is_new)
    }

    /// Which of a post's `files` to fetch ahead of time: all of a new post's;
    /// and on a follow's first sync, those not here of one that is, as a post
    /// found through a directory is, without its media (ADR 0015). The files
    /// already here are left out, so one opened before the follow isn't then
    /// named to anyone as a copy this node holds.
    async fn ahead(&self, files: Vec<Wanted>, is_new: bool, synced: bool) -> Result<Vec<Wanted>> {
        if is_new {
            return Ok(files);
        }
        let mut missing = Vec::new();
        if !synced {
            for file in files {
                if !self.store.has(&file.blob).await? {
                    missing.push(file);
                }
            }
        }
        Ok(missing)
    }

    /// Once a sync has chosen what to prefetch, shows the posts it held
    /// back that wait for nothing else (see `plan_holds`).
    fn plan_holds(&self, to_prefetch: &[Wanted]) -> Result<()> {
        let ready = plan_holds(&mut self.lock_holds(), to_prefetch);
        self.db.show_held(&ready)
    }

    /// A file fetched ahead of time is on this node, or won't be: shows
    /// the posts held back that waited only for it.
    fn prefetch_done(&self, blob: &BlobHash) {
        let ready = blob_done(&mut self.lock_holds(), blob);
        if let Err(e) = self.db.show_held(&ready) {
            warn!("couldn't show posts held back for their media: {e:#}");
        }
    }

    /// Fetches media ahead of time, one file at a time, in the order given.
    /// A large file this node gets through the follower swarm waits a
    /// random while first (`PREFETCH_SPREAD`), and one that fails or is
    /// refused as busy is tried again later, both in `later_loop`.
    async fn prefetch(&self, wanted: Vec<Wanted>) {
        for wanted in wanted {
            // One already here, as when a post we have is reshared, isn't
            // spread out: there's nothing to fetch, only trackers to tell.
            let here = self.store.has(&wanted.blob).await.unwrap_or(false);
            if self.joins_swarm(&wanted) && !here {
                let wait = self.sim.prefetch_spread.mul_f64(random_fraction());
                self.fetch_later(Later {
                    wanted,
                    due: Instant::now() + wait,
                    failures: 0,
                    telling_again: false,
                    kept: None,
                });
            } else if let Some(later) = self.fetch_ahead(wanted, 0, false).await {
                self.fetch_later(later);
            }
        }
    }

    /// Whether this node gets `wanted` through the follower swarm: it shares
    /// what it prefetches, the file is large, and it follows a node that
    /// knows the followers holding a copy: the author's, or a resharer's
    /// that hosts it.
    fn joins_swarm(&self, wanted: &Wanted) -> bool {
        self.config.swarm.share_prefetched
            && wanted.size > store::SMALL_BLOB
            && !wanted.trackers.is_empty()
    }

    /// Fetches one file ahead of time, which failed or was refused as busy
    /// `failures` times so far. If it fails again, says when to try again,
    /// unless that has happened `MAX_RETRIES` times. Otherwise the file is
    /// here or won't be, and posts held back for it are shown; if it's here
    /// but a node keeping track of copies couldn't be told, says when to
    /// tell it again, unless this was `telling_again`.
    async fn fetch_ahead(
        &self,
        wanted: Wanted,
        failures: u32,
        telling_again: bool,
    ) -> Option<Later> {
        let hash = wanted.blob;
        let later = self.try_fetch_ahead(wanted, failures, telling_again).await;
        if later.as_ref().is_none_or(|l| l.telling_again) {
            self.prefetch_done(&hash);
        }
        later
    }

    async fn try_fetch_ahead(
        &self,
        wanted: Wanted,
        failures: u32,
        telling_again: bool,
    ) -> Option<Later> {
        let blob = wanted.blob.fmt_short();
        // Taken before the fetch, so nothing that arrives is collected
        // between a failure and the wait for the next try.
        let kept = self.store.keep_partial(&wanted.blob).await.ok();
        let fetched = if self.joins_swarm(&wanted) {
            self.fetch_from_swarm(&wanted).await
        } else {
            self.ensure_blob(&wanted.blob, BlobClass::Prefetch, wanted.size)
                .await
                .map(|_| Vec::new())
        };
        match fetched {
            Ok(untold) => {
                if failures > 0 {
                    info!(%blob, failures, "prefetched on a later try");
                }
                let wait = self.sim.tell_again_after;
                tell_again(wanted, untold, telling_again, wait)
            }
            // The nodes with it couldn't send it just then: they may be
            // busy, offline for a while, or on a poor connection. A file
            // too big for the cache, or for its post, won't do better later.
            Err(e) if store::may_come_later(&e) && failures < MAX_RETRIES => {
                if store::is_busy(&e) {
                    info!(%blob, "the nodes with this media are busy; trying again later");
                } else {
                    info!(%blob, "prefetch failed; trying again later: {e:#}");
                }
                let wait = jitter(retry_wait(self.sim.first_retry_wait, failures));
                Some(Later {
                    wanted,
                    due: Instant::now() + wait,
                    failures: failures + 1,
                    telling_again,
                    kept,
                })
            }
            Err(e) => {
                warn!(%blob, "prefetch failed; it's fetched when it's opened: {e:#}");
                None
            }
        }
    }

    fn fetch_later(&self, later: Later) {
        if let Err(e) = self.prefetch_later.try_send(later) {
            warn!("too many prefetches waiting; the rest are fetched when they're opened");
            self.prefetch_done(&e.into_inner().wanted.blob);
        }
    }

    /// Fetches a large file through the follower swarm (doc 13): asks the
    /// trackers who holds a copy, and fetches from the followers they name
    /// first, from several at once. Then the nodes known to host it and
    /// the trackers are asked for anything still missing, one at a time,
    /// and the author's own nodes last. Then tells the trackers that this
    /// node holds a copy too, and returns those it couldn't tell.
    async fn fetch_from_swarm(&self, wanted: &Wanted) -> Result<Vec<EndpointAddr>> {
        let blob = &wanted.blob;
        let mut sources = Sources::default();
        let mut offers = Vec::new();
        if self.store.stored_size(blob).await?.is_none() {
            let mut named: Vec<Source> = Vec::new();
            // Where stage D's time to a usable circuit starts (carrier-lab.md).
            debug!(blob = %blob.fmt_short(), trackers = wanted.trackers.len(), "asking the trackers who hosts it");
            for tracker in &wanted.trackers {
                let (sources, offer) = self.named_hosts(tracker, blob).await;
                for source in sources {
                    if !named.iter().any(|s| s.node == source.node) {
                        named.push(source);
                    }
                }
                offers.extend(offer.map(|offer| (tracker.id, offer)));
            }
            // A crowd asks these first, so they're asked one at a time,
            // after the followers named.
            let mut known = self.known_providers(blob)?;
            for tracker in &wanted.trackers {
                known.extend(self.sources_of(&tracker.id)?);
            }
            // One node may be here twice: by its direct endpoint and its media one.
            for source in known {
                if !sources.in_turn.contains(&source) {
                    sources.in_turn.push(source);
                }
            }
            named.retain(|source| !sources.contains(&source.node));
            // Partners first (ADR 0023), whether or not anyone named them;
            // one that everyone asks stays with them, last.
            let mut partners = self.partner_sources(&wanted.author)?;
            partners.retain(|p| !sources.contains(&p.node));
            let is_partner = |s: &Source| partners.iter().any(|p| p.node == s.node);
            named.retain(|s| !is_partner(s));
            let at_once = with_partners(partners, named);
            let offered = self
                .named_offers(blob, &at_once, &offers, wanted.size)
                .await;
            offers.extend(offered);
            sources.at_once = at_once;
            // The author's own nodes, which a resharer names too, after
            // everyone else: they're the ones to spare.
            let authors = self.nodes_of(&wanted.author);
            sources.spare(&authors);
            sources.in_turn.sort_by_key(|s| authors.contains(&s.node));
        }
        let size = self
            .download_offered(
                blob,
                sources,
                offers,
                (BlobClass::Prefetch.into(), wanted.size),
                None,
            )
            .await?;
        self.still_named(blob, size).await?;
        let mut untold = Vec::new();
        for tracker in &wanted.trackers {
            let told = self
                .social_request(
                    tracker,
                    &SocialRequest::Hosting {
                        blob: *blob,
                        reshare: None,
                    },
                )
                .await;
            if let Err(e) = told {
                debug!(blob = %blob.fmt_short(), "couldn't tell a tracker we hold a copy: {e:#}");
                untold.push(tracker.clone());
            }
        }
        Ok(untold)
    }

    /// How to fetch from this node's partners for `author`'s swarm (ADR
    /// 0023), the most work first: as each told us, else at the endpoint it
    /// was last reached at. Never the author's own nodes: they're asked last.
    fn partner_sources(&self, author: &PublicKey) -> Result<Vec<Source>> {
        let me = self.endpoint.id();
        let authors = self.nodes_of(author);
        let mut sources = Vec::new();
        if !self.sim.partners_first {
            return Ok(sources);
        }
        for (node, endpoint) in self.db.partners(author, now_ms())? {
            if node == me || node == *author || authors.contains(&node) {
                continue;
            }
            let source = self
                .sources_of(&node)?
                .into_iter()
                .next()
                .unwrap_or(Source {
                    node,
                    endpoint,
                    from_direct: false,
                });
            sources.push(source);
        }
        Ok(sources)
    }

    /// The home nodes `actor`'s profile lists, if we have it.
    pub(crate) fn nodes_of(&self, actor: &PublicKey) -> Vec<EndpointId> {
        if let Ok(Some(profile)) = self.db.profile(actor)
            && let Ok(Payload::Person(person)) = profile.verify()
        {
            return person.nodes;
        }
        Vec::new()
    }

    /// The nodes `node` names as hosts of `blob`, other than itself and
    /// this node. An author's node names followers holding a copy to its
    /// followers (doc 13); they're used for this download only (see
    /// `ask_who_hosts`). And how to reach `node`'s own media through its
    /// hop, if it offers a way (ADR 0043).
    async fn named_hosts(
        &self,
        node: &EndpointAddr,
        blob: &BlobHash,
    ) -> (Vec<Source>, Option<CircuitOffer>) {
        let req = SocialRequest::WhoHosts { blob: *blob };
        let (mut named, offer) = match self.social_request(node, &req).await {
            Ok(reply) => self.sources_in(reply),
            Err(_) => (Vec::new(), None),
        };
        named.retain(|source| source.node != node.id);
        (named, offer)
    }

    /// The hosts a `WhoHosts` reply names, other than this node, each once,
    /// within `MAX_HOSTS_PER_REPLY`. They can be found by ID for now. And
    /// the circuit offer for the answering node's own media, if any.
    fn sources_in(&self, reply: SocialResponse) -> (Vec<Source>, Option<CircuitOffer>) {
        let mut offer = None;
        let named: Vec<Source> = match reply {
            SocialResponse::Hosts { nodes } => nodes
                .iter()
                .filter(|addr| check_addr(addr).is_ok())
                .take(MAX_HOSTS_PER_REPLY)
                .map(|addr| {
                    remember(&self.lookup, addr);
                    Source::from(addr.id)
                })
                .collect(),
            SocialResponse::BoundHosts { hosts, circuit } => {
                offer = circuit.map(|c| *c);
                hosts
                    .iter()
                    .take(MAX_HOSTS_PER_REPLY)
                    .filter_map(|host| self.source_named(host))
                    .collect()
            }
            _ => Vec::new(),
        };
        let me = self.endpoint.id();
        let mut sources: Vec<Source> = Vec::new();
        for source in named {
            if source.node != me && !sources.iter().any(|s| s.node == source.node) {
                sources.push(source);
            }
        }
        (sources, offer)
    }

    /// Asks `nodes` at once who hosts `blob`, and returns what each said, in
    /// their order. With someone `waiting`, gives up on them all after
    /// `ASK_FIRST_WAIT`, and asks only those a round trip or two away: a first
    /// connection over Tor isn't waited for, but readied for next time.
    /// With each, its circuit offer for its own media, if it gave one.
    async fn ask_who_hosts_at_once(
        &self,
        nodes: Vec<EndpointAddr>,
        blob: &BlobHash,
        waiting: bool,
    ) -> Vec<(EndpointId, Vec<Source>, Option<CircuitOffer>)> {
        let give_up = waiting.then(|| tokio::time::Instant::now() + ASK_FIRST_WAIT);
        let to_ask = nodes.into_iter().filter(|node| {
            let ask = !waiting || self.answers_quickly(&node.id);
            if !ask {
                self.ready_conn(node.id);
            }
            ask
        });
        stream::iter(to_ask)
            .map(|node| async move {
                let req = SocialRequest::WhoHosts { blob: *blob };
                let ask = self.social_request(&node, &req);
                let reply = match give_up {
                    Some(at) => tokio::time::timeout_at(at, ask).await.ok(),
                    None => Some(ask.await),
                };
                let (sources, offer) = match reply {
                    Some(Ok(reply)) => self.sources_in(reply),
                    _ => (Vec::new(), None),
                };
                (node.id, sources, offer)
            })
            .buffered_ordered(ASK_AT_ONCE)
            .collect()
            .await
    }

    /// Makes sure a blob is stored locally, downloading at most `declared`
    /// bytes of it if needed, and records it under at least `class`. If the
    /// last try failed because a node with it was busy, the error says so
    /// (`store::is_busy`).
    pub(crate) async fn ensure_blob(
        &self,
        blob: &BlobHash,
        hold: impl Into<BlobHold>,
        declared: u64,
    ) -> Result<u64> {
        let hold = hold.into();
        let class = hold.class;
        // A file that only communities' posts name here comes by the
        // community's own way, never from here: that would ask the nodes of
        // people the owner follows, and show them what the owner opens (Doc
        // 46, R10).
        if class != BlobClass::Replica
            && !self.store.has(blob).await?
            && let Some((community, active)) = self.db.only_community_names(blob)?
        {
            ensure!(
                active,
                "that community is paused here, so its files aren't fetched"
            );
            return self.open_community_file(&community, blob).await;
        }
        // A found post that its owner hasn't followed or shared is fetched
        // only through viewing endpoints, never from here (ADR 0024). Hosting
        // it is sharing it, which is public, so that goes on as usual.
        if class != BlobClass::Replica && !self.store.has(blob).await? {
            if let Some(post) = self.db.found_only_post(blob)? {
                return self.watch_found(blob, &post, class, declared).await;
            }
            // So is the picture of someone not followed (ADR 0032).
            if let Some(actor) = self.db.strangers_icon(blob)? {
                return self.watch_icon(blob, &actor, class, declared).await;
            }
            // Its post went, but it's still named only by what a directory
            // brought: never the usual way, which would show who asks.
            if self.db.only_found_names(blob)? {
                bail!("{}", crate::viewing::NO_PRIVATE_SOURCE);
            }
        }
        // Opened on demand, on one of our devices or with `osp fetch`:
        // someone is waiting.
        let waiting = class == BlobClass::Cache;
        let (sources, offers) = if self.store.has(blob).await? {
            (Sources::default(), Vec::new())
        } else if waiting {
            self.sources_asking_first(blob).await?
        } else {
            let known = self.known_providers(blob)?;
            let offers = self.offers_for(blob, &known, declared).await?;
            (Sources::one_at_a_time(known), offers)
        };
        match self
            .download_offered(blob, sources.clone(), offers, (hold, declared), None)
            .await
        {
            Ok(size) => self.still_named(blob, size).await,
            Err(first_error) => {
                // Ask the nodes we follow who else has it, then try again,
                // one at a time. Someone waiting isn't kept waiting on
                // nodes just tried.
                let mut found = self.ask_who_hosts(blob, waiting).await;
                if waiting {
                    found.retain(|source| !sources.contains(&source.node));
                }
                if found.is_empty() {
                    return Err(first_error);
                }
                let found = Sources::one_at_a_time(found);
                let size = self.store.download(blob, found, hold, declared).await?;
                self.still_named(blob, size).await
            }
        }
    }

    /// Fetches media we promised to host by resharing with hosting, but
    /// don't have: after a restore, which leaves replicas out (ADR 0009).
    /// Within the replica quota, like any replica. Runs once at startup.
    pub(crate) async fn refetch_replicas(&self) {
        // Asking who hosts them needs messages, and those wait for Tor.
        if let Some(tor) = &self.tor {
            tor.ready().await;
        }
        let Ok(outbox) = self.db.outbox_since(0, u32::MAX) else {
            return;
        };
        for (_, obj) in outbox {
            let Ok(Payload::Announce(announce)) = obj.verify() else {
                continue;
            };
            if !announce.hosting {
                continue;
            }
            let Ok(Some(note)) = self.stored_note(&announce.object) else {
                continue;
            };
            for (blob, size) in note.sized_blobs() {
                let held = self.db.blob_class(&blob).ok().flatten();
                if held.is_some_and(|c| c.is_public()) {
                    continue;
                }
                match self
                    .ensure_blob(&blob, BlobHold::replica(announce.object), size)
                    .await
                {
                    Ok(_) => info!(blob = %blob.fmt_short(), "fetched media we host again"),
                    Err(e) => warn!(blob = %blob.fmt_short(), "media we host is missing: {e:#}"),
                }
            }
        }
    }

    /// Nodes to fetch media opened on demand from, when it wasn't fetched
    /// ahead of time: first the hosts named by the nodes we follow
    /// among those known to serve it, such as its author's, which may name
    /// followers with a copy, as a prefetch through the swarm does, several
    /// at once; then the nodes known to serve it, and any of the author's
    /// own that a resharer named, one at a time. So everyone who opens a
    /// post doesn't go to its author. With the circuit offers those asked
    /// gave for their own media (ADR 0043).
    async fn sources_asking_first(&self, blob: &BlobHash) -> Result<(Sources, Offers)> {
        let known = self.known_providers(blob)?;
        let is_known = |id: &EndpointId| known.iter().any(|source| source.node == *id);
        let to_ask = self.db.follows()?.into_iter().map(|f| f.addr);
        let to_ask = to_ask.filter(|addr| is_known(&addr.id)).collect();
        // Someone is waiting: a node that doesn't answer at once is only tried
        // for the download, with the rest.
        let mut named: Vec<Source> = Vec::new();
        let mut offers = Vec::new();
        for (asked, hosts, offer) in self.ask_who_hosts_at_once(to_ask, blob, true).await {
            offers.extend(offer.map(|offer| (asked, offer)));
            for host in hosts {
                let again = host.node == asked
                    || is_known(&host.node)
                    || named.iter().any(|s| s.node == host.node);
                if !again {
                    named.push(host);
                }
            }
        }
        let mut sources = Sources {
            at_once: named,
            in_turn: known,
        };
        if let Some(author) = self.db.blob_author(blob)? {
            sources.spare(&self.nodes_of(&author));
        }
        Ok((sources, offers))
    }

    /// Nodes believed to serve `blob`, most recently seen first, those we
    /// know how to fetch from, then its author's own. A node may be here by
    /// two of its endpoints.
    fn known_providers(&self, blob: &BlobHash) -> Result<Vec<Source>> {
        let me = self.endpoint.id();
        let mut sources: Vec<Source> = Vec::new();
        for addr in self.db.hosts(blob)? {
            if addr.id == me || sources.iter().any(|s| s.node == addr.id) {
                continue;
            }
            remember(&self.lookup, &addr);
            sources.extend(self.sources_of(&addr.id)?);
        }
        // Then the media endpoints its author's profile names. Until the first sync
        // with someone just followed, nothing says their node holds the posts
        // a directory brought before, and over Tor that sync can take minutes
        // (P1's journey: a video opened right after following failed).
        if let Some(author) = self.db.blob_author(blob)? {
            for bound in self.db.media_endpoints_of(&author)? {
                if !sources.iter().any(|s| s.endpoint == bound.endpoint) {
                    sources.push(Source::media(&bound));
                }
            }
        }
        Ok(sources)
    }

    /// The circuit offers for their own media of the nodes we follow among
    /// `known`, which serve `blob`, when it's large and this node fetches
    /// through carriers (ADR 0043): a large file through the relays is what
    /// crawls. So a fetch ahead of time that isn't through the swarm
    /// reaches its author through its hop too.
    ///
    /// Only where a circuit could stand in for a relay: a node reached by
    /// its direct endpoint isn't asked. Asked as with someone waiting, so a
    /// slow or failed ask over Tor holds up the download by
    /// `ASK_FIRST_WAIT` at most. Not asked again while another fetch of
    /// `blob` is asking.
    async fn offers_for(&self, blob: &BlobHash, known: &[Source], declared: u64) -> Result<Offers> {
        if declared <= store::SMALL_BLOB || !self.fetches_through_carriers() {
            return Ok(Vec::new());
        }
        let relayed = |id: &EndpointId| {
            known.iter().any(|s| s.node == *id)
                && !known.iter().any(|s| s.node == *id && s.from_direct)
        };
        let to_ask: Vec<EndpointAddr> = self
            .db
            .follows()?
            .into_iter()
            .map(|f| f.addr)
            .filter(|addr| relayed(&addr.id))
            .collect();
        if to_ask.is_empty() {
            return Ok(Vec::new());
        }
        let Some(_asking) = self.offers_asked.start(*blob) else {
            debug!(blob = %blob.fmt_short(), "its hosts are being asked for offers already");
            return Ok(Vec::new());
        };
        let started = tokio::time::Instant::now();
        let asked = self.ask_who_hosts_at_once(to_ask, blob, true).await;
        let offers: Offers = asked
            .into_iter()
            .filter_map(|(node, _, offer)| Some((node, offer?)))
            .collect();
        debug!(
            blob = %blob.fmt_short(),
            offers = offers.len(),
            took_ms = started.elapsed().as_millis() as u64,
            "asked the hosts for circuit offers"
        );
        Ok(offers)
    }

    /// Asks the holders of `blob` a tracker `named`, followers with a copy
    /// and hosting resharers, for a way through their hops (ADR 0043), on
    /// their media endpoints, all at once: a large file through the relays
    /// is what crawls. Only those reached by a relay and not offered
    /// already, and not while another fetch of `blob` is asking. A slow
    /// or failed ask holds up the download by `ASK_HOST_WAIT` at most.
    async fn named_offers(
        &self,
        blob: &BlobHash,
        named: &[Source],
        offered: &Offers,
        declared: u64,
    ) -> Offers {
        if declared <= store::SMALL_BLOB || !self.fetches_through_carriers() {
            return Vec::new();
        }
        // A node named by its ID alone has no media endpoint to ask.
        let to_ask: Vec<Source> = named
            .iter()
            .filter(|s| !s.from_direct && s.endpoint != s.node)
            .filter(|s| !offered.iter().any(|(node, _)| *node == s.node))
            .copied()
            .collect();
        if to_ask.is_empty() {
            return Vec::new();
        }
        let Ok((_, Some(post))) = self.db.media_names(blob) else {
            return Vec::new();
        };
        let Some(_asking) = self.offers_asked.start(*blob) else {
            debug!(blob = %blob.fmt_short(), "its hosts are being asked for offers already");
            return Vec::new();
        };
        let started = tokio::time::Instant::now();
        let offers = self
            .ask_hosts_for_offers(&self.endpoint, &to_ask, &post, blob)
            .await;
        debug!(
            blob = %blob.fmt_short(),
            asked = to_ask.len(),
            offers = offers.len(),
            took_ms = started.elapsed().as_millis() as u64,
            "asked the holders named for circuit offers"
        );
        offers
    }

    /// Asks the nodes we follow who else hosts `blob`. Returns the nodes they
    /// name, then those that answered and those we knew of, which were
    /// likely asked already. What they name is used for this download only,
    /// not remembered: an author's node names followers holding a copy only
    /// to its followers (doc 13), and we mustn't pass them on. With someone
    /// `waiting`, a node that doesn't answer at once is passed over.
    async fn ask_who_hosts(&self, blob: &BlobHash, waiting: bool) -> Vec<Source> {
        let follows = self.db.follows().unwrap_or_default();
        let to_ask = follows.into_iter().map(|f| f.addr).collect();
        let mut found: Vec<Source> = Vec::new();
        let mut answered: Vec<Source> = Vec::new();
        for (asked, hosts, _) in self.ask_who_hosts_at_once(to_ask, blob, waiting).await {
            for host in hosts {
                let list = match host.node == asked {
                    true => &mut answered,
                    false => &mut found,
                };
                if !list.iter().any(|s| s.node == host.node) {
                    list.push(host);
                }
            }
        }
        let known = self.known_providers(blob).unwrap_or_default();
        for source in answered.into_iter().chain(known) {
            if !found.iter().any(|s| s.node == source.node) {
                found.push(source);
            }
        }
        found
    }

    /// A Note we have stored, verified.
    pub(crate) fn stored_note(&self, id: &ObjectId) -> Result<Option<Note>> {
        match self.db.get_object(id)? {
            Some(obj) => match obj.verify()? {
                Payload::Note(note) => Ok(Some(note)),
                _ => Ok(None),
            },
            None => Ok(None),
        }
    }
}

/// Media of a new post worth fetching ahead of time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) blob: BlobHash,
    /// The size its post declares.
    size: u64,
    /// Who made the post.
    author: PublicKey,
    /// Followed nodes that know which of their followers hold a copy (doc
    /// 13): the author's, when the post came from its outbox, and those of
    /// resharers that host it.
    trackers: Vec<EndpointAddr>,
}

impl Wanted {
    /// Adds the trackers of the same file wanted again, each once.
    fn add_trackers(&mut self, trackers: Vec<EndpointAddr>) {
        for tracker in trackers {
            if !self.trackers.iter().any(|t| t.id == tracker.id) {
                self.trackers.push(tracker);
            }
        }
    }
}

/// A post held back from the feed (`Db::insert_object_held`) until the
/// files it waits for are on this node, or won't be.
#[derive(Debug)]
pub(crate) struct Hold {
    waiting: HashSet<BlobHash>,
    /// Whether the sync it came with has chosen what to prefetch. Until
    /// then, `waiting` may hold files that won't be.
    planned: bool,
}

/// Stops holding back the posts a sync brought for files it won't
/// prefetch: over the limits of `choose_prefetch`, or from a followed node
/// whose sync failed partway. Returns the posts that wait for nothing else.
fn plan_holds(holds: &mut HashMap<ObjectId, Hold>, to_prefetch: &[Wanted]) -> Vec<ObjectId> {
    let chosen: HashSet<BlobHash> = to_prefetch.iter().map(|w| w.blob).collect();
    for hold in holds.values_mut().filter(|hold| !hold.planned) {
        hold.waiting.retain(|blob| chosen.contains(blob));
        hold.planned = true;
    }
    take_ready(holds)
}

/// Stops holding back posts for `blob`, which is here or won't be.
/// Returns the posts that wait for nothing else.
fn blob_done(holds: &mut HashMap<ObjectId, Hold>, blob: &BlobHash) -> Vec<ObjectId> {
    for hold in holds.values_mut() {
        hold.waiting.remove(blob);
    }
    take_ready(holds)
}

/// Takes the posts held back that wait for nothing any more.
fn take_ready(holds: &mut HashMap<ObjectId, Hold>) -> Vec<ObjectId> {
    let ready: Vec<ObjectId> = holds
        .iter()
        .filter(|(_, hold)| hold.waiting.is_empty())
        .map(|(id, _)| *id)
        .collect();
    for id in &ready {
        holds.remove(id);
    }
    ready
}

/// A file to fetch ahead of time once it's `due`: spread out, or failed or
/// refused as busy `failures` times so far.
#[derive(Debug)]
pub(crate) struct Later {
    wanted: Wanted,
    due: Instant,
    failures: u32,
    /// The file was fetched before, and its trackers, those that couldn't
    /// be told this node holds a copy, are told again, and not after that.
    telling_again: bool,
    /// What arrived before it failed, kept from the collector until it's
    /// tried again, so that try fetches only the rest. Only held.
    #[allow(dead_code)]
    kept: Option<store::KeptPartial>,
}

/// Fetches, one at a time, the files `prefetch` puts off until later.
/// Runs until the node stops.
pub(crate) async fn later_loop(core: Arc<Core>, mut later: mpsc::Receiver<Later>) {
    let mut waiting: HashMap<BlobHash, Later> = HashMap::new();
    loop {
        let next = waiting.values().map(|l| l.due).min();
        tokio::select! {
            got = later.recv() => {
                let Some(l) = got else { return };
                if let Some(dropped) = wait_for(&mut waiting, l) {
                    // It's fetched when it's opened.
                    core.prefetch_done(&dropped);
                }
            }
            _ = sleep_until(next) => {
                let now = Instant::now();
                let due: Vec<BlobHash> = waiting
                    .iter()
                    .filter(|(_, l)| l.due <= now)
                    .map(|(blob, _)| *blob)
                    .collect();
                for blob in due {
                    let Some(l) = waiting.remove(&blob) else {
                        continue;
                    };
                    let again = core.fetch_ahead(l.wanted, l.failures, l.telling_again).await;
                    if let Some(again) = again {
                        waiting.insert(blob, again);
                    }
                }
            }
        }
    }
}

/// Adds a file to those waiting, within `MAX_WAITING`. One already waiting
/// keeps its time, and gains the new one's trackers, as when a post spread
/// out is then reshared by a node that hosts it. Returns the file if it's
/// dropped.
fn wait_for(waiting: &mut HashMap<BlobHash, Later>, l: Later) -> Option<BlobHash> {
    let blob = l.wanted.blob;
    if let Some(earlier) = waiting.get_mut(&blob) {
        earlier.wanted.add_trackers(l.wanted.trackers);
    } else if waiting.len() < MAX_WAITING {
        waiting.insert(blob, l);
    } else {
        return Some(blob);
    }
    None
}

/// Notes that a sync with `actor`'s node failed at `now`, and when to try again.
fn try_later(retries: &mut HashMap<PublicKey, (u32, Instant)>, actor: PublicKey, now: Instant) {
    let failures = retries.get(&actor).map_or(0, |(failures, _)| *failures);
    let wait = jitter(retry_wait(FIRST_RETRY_WAIT, failures));
    retries.insert(actor, (failures + 1, now + wait));
}

/// How long to wait before trying again a prefetch that failed or was
/// refused as busy `failures` times before this one, before `jitter`.
fn retry_wait(first: Duration, failures: u32) -> Duration {
    first
        .saturating_mul(1 << failures.min(16))
        .min(MAX_RETRY_WAIT)
}

/// Once a file fetched ahead of time is here: when to tell the trackers
/// that couldn't be told this node holds a copy (`untold`) again, after
/// about `wait`. Only once: not if this was `telling_again`.
fn tell_again(
    wanted: Wanted,
    untold: Vec<EndpointAddr>,
    telling_again: bool,
    wait: Duration,
) -> Option<Later> {
    (!untold.is_empty() && !telling_again).then(|| Later {
        wanted: Wanted {
            trackers: untold,
            ..wanted
        },
        due: Instant::now() + jitter(wait),
        failures: 0,
        telling_again: true,
        kept: None,
    })
}

/// Waits until `at`, or forever if there's nothing to wait for.
async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}

/// `d` varied at random by up to half either way.
pub(crate) fn jitter(d: Duration) -> Duration {
    d.mul_f64(0.5 + random_fraction())
}

/// How often a node asks authors it doesn't follow about the posts its
/// owner reshared (ADR 0019).
const RESHARES_CHECKED_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Once a day, at a time of its own, asks the nodes of authors whose posts
/// this node's owner reshared, but who they don't follow, whether those were
/// deleted (ADR 0019). Followed authors' deletes come with their outboxes.
pub(crate) async fn reshares_loop(core: Arc<Core>) {
    let first = Duration::from_secs(60 * 60).mul_f64(random_fraction());
    tokio::time::sleep(first).await;
    loop {
        // Messages wait for Tor, and go nowhere else (ADR 0014).
        if let Some(tor) = &core.tor {
            tor.ready().await;
        }
        if let Err(e) = core.check_unfollowed_reshares().await {
            warn!("asking about reshared posts failed: {e:#}");
        }
        // Again each day, so one missed while an author's node was off
        // gets there, with our newest profile (ADR 0025).
        if let Err(e) = core.tell_authors_hosting().await {
            warn!("telling authors of the copies we host failed: {e:#}");
        }
        tokio::time::sleep(jitter(RESHARES_CHECKED_EVERY)).await;
    }
}

impl Core {
    /// Asks the nodes of authors this node's owner reshared, but doesn't
    /// follow, for those posts with `GetObjects`, which answers one that was
    /// deleted with its `Delete` (ADR 0019). Returns how many were deleted.
    pub(crate) async fn check_unfollowed_reshares(self: &Arc<Self>) -> Result<usize> {
        let me = self.signer.identity();
        let followed: HashSet<PublicKey> = self.db.follows()?.iter().map(|f| f.actor).collect();
        let mut by_author: HashMap<PublicKey, Vec<ObjectId>> = HashMap::new();
        for (post, author) in self.db.own_reshares(&me)? {
            if !followed.contains(&author) && author != me {
                by_author.entry(author).or_default().push(post);
            }
        }
        let mut forwards = Vec::new();
        let mut deleted = 0;
        for (author, posts) in by_author {
            // The node its profile names, as the reshare carried it.
            let Some(node) = self.nodes_of(&author).first().copied() else {
                debug!(author = %author.fmt_short(), "no node known for a reshared post's author");
                continue;
            };
            let addr = EndpointAddr::new(node);
            for asked in posts.chunks(MAX_GET_OBJECTS) {
                let req = SocialRequest::GetObjects {
                    ids: asked.to_vec(),
                };
                let objects = match self.social_request(&addr, &req).await {
                    Ok(SocialResponse::Objects { objects }) => objects,
                    Ok(_) => bail!("unexpected reply to GetObjects"),
                    Err(e) => {
                        debug!(author = %author.fmt_short(), "couldn't ask about reshared posts: {e:#}");
                        break;
                    }
                };
                for obj in objects {
                    if obj.signer() != author {
                        continue;
                    }
                    let Ok(Payload::Delete(d)) = self.verify_received(&obj) else {
                        continue;
                    };
                    if asked.contains(&d.object) {
                        self.act_on_delete(&obj, &d, false, &mut forwards).await?;
                        deleted += 1;
                    }
                }
            }
        }
        for seq in forwards {
            let core = self.clone();
            tokio::spawn(async move { core.notify_followers(seq).await });
        }
        Ok(deleted)
    }
}

/// A random number from 0 to 1.
/// The places partners take in a swarm download (ADR 0023): 1 of
/// `MAX_SOURCES`, so the other 2 go to nodes not worked with. With 2 of 3,
/// fewer followers served a post than without partners (the gate run of
/// 2026-11-29).
const PARTNER_PLACES: usize = 1;

/// The nodes a swarm download asks at once (ADR 0023): partners in
/// `PARTNER_PLACES`, the rest going to nodes the trackers named that this
/// node hasn't worked with, so the swarm keeps mixing; then the other
/// partners, to take a busy node's place.
fn with_partners(mut partners: Vec<Source>, named: Vec<Source>) -> Vec<Source> {
    let first = partners.len().min(PARTNER_PLACES);
    let later = partners.split_off(first);
    partners.extend(named);
    partners.extend(later);
    partners
}

pub(crate) fn random_fraction() -> f64 {
    let mut bytes = [0; 8];
    // Without random numbers, the middle is as good as anything.
    match getrandom::fill(&mut bytes) {
        Ok(()) => u64::from_le_bytes(bytes) as f64 / u64::MAX as f64,
        Err(_) => 0.5,
    }
}

/// A post's media worth fetching ahead of time: thumbnails always, media
/// files up to `MAX_PREFETCH_BYTES`. `tracker` is the followed node it came
/// from, if that node keeps track of its followers' copies.
pub(crate) fn prefetchable(note: &Note, tracker: Option<&EndpointAddr>) -> Vec<Wanted> {
    let mut wanted = Vec::new();
    let mut add = |blob, size| {
        wanted.push(Wanted {
            blob,
            size,
            author: note.actor,
            trackers: tracker.into_iter().cloned().collect(),
        })
    };
    for a in &note.attachment {
        if a.size <= MAX_PREFETCH_BYTES {
            add(a.blob, a.size);
        }
        if let Some(thumb) = &a.thumbnail {
            add(thumb.blob, thumb.size);
        }
    }
    wanted
}

/// The files of a post worth holding it back from the feed for: large ones
/// fetched ahead of time. Small files come within seconds, not spread out.
fn worth_holding_for(note: &Note) -> Vec<BlobHash> {
    prefetchable(note, None)
        .into_iter()
        .filter(|wanted| wanted.size > store::SMALL_BLOB)
        .map(|wanted| wanted.blob)
        .collect()
}

/// Picks what one sync prefetches, within the per-sync limits, smallest
/// first, so thumbnails aren't held up behind videos. A file wanted twice,
/// as when a followed author's post is also reshared, is kept once, with
/// the trackers of both.
fn choose_prefetch(mut candidates: Vec<Wanted>) -> Vec<Wanted> {
    candidates.sort_by_key(|w| w.blob);
    // `dedup_by` hands over the later of two neighbours first.
    candidates.dedup_by(|later, kept| {
        if later.blob != kept.blob {
            return false;
        }
        kept.add_trackers(std::mem::take(&mut later.trackers));
        true
    });
    candidates.sort_by_key(|w| w.size);
    let mut chosen = Vec::new();
    let mut bytes = 0;
    for wanted in candidates {
        if chosen.len() == MAX_PREFETCH_FILES_PER_SYNC {
            break;
        }
        if bytes + wanted.size > MAX_PREFETCH_BYTES_PER_SYNC {
            continue;
        }
        bytes += wanted.size;
        chosen.push(wanted);
    }
    chosen
}

#[cfg(test)]
mod tests {
    use osp_proto::{Attachment, BlobRef, MediaKind};

    use super::*;

    #[test]
    fn a_partner_takes_one_place_and_leaves_two_to_nodes_not_worked_with() {
        let source = |_| Source::from(iroh::SecretKey::generate().public());
        let partners: Vec<Source> = (0..4).map(source).collect();
        let named: Vec<Source> = (0..3).map(source).collect();
        let at_once = with_partners(partners.clone(), named.clone());
        let ids = |s: &[Source]| s.iter().map(|s| s.node).collect::<Vec<_>>();
        assert_eq!(
            ids(&at_once),
            ids(&[&partners[..1], &named[..], &partners[1..]].concat())
        );
        // Nobody else named: partners take every place.
        assert_eq!(
            ids(&with_partners(partners.clone(), Vec::new())),
            ids(&partners)
        );
        // No partners yet: as before.
        assert_eq!(ids(&with_partners(Vec::new(), named.clone())), ids(&named));
    }

    #[test]
    fn prefetches_go_smallest_first_each_once() {
        let [video, thumb, photo] = [1u8, 2, 3].map(|b| BlobHash::from_bytes([b; 32]));
        let author = iroh::SecretKey::generate().public();
        let [authors_node, resharer] =
            [(); 2].map(|_| EndpointAddr::new(iroh::SecretKey::generate().public()));
        let wanted = |blob, size, trackers: &[&EndpointAddr]| Wanted {
            blob,
            size,
            author,
            trackers: trackers.iter().map(|&t| t.clone()).collect(),
        };
        let chosen = choose_prefetch(vec![
            // Reshared by a node that hosts it, then the author's own post,
            // then reshared without hosting.
            wanted(video, 50 << 20, &[&resharer]),
            wanted(thumb, 37 << 10, &[&authors_node]),
            wanted(video, 50 << 20, &[&authors_node]),
            wanted(photo, 2 << 20, &[]),
            wanted(video, 50 << 20, &[]),
        ]);
        assert_eq!(chosen.len(), 3);
        assert_eq!(chosen[0], wanted(thumb, 37 << 10, &[&authors_node]));
        assert_eq!(chosen[1], wanted(photo, 2 << 20, &[]));
        let trackers: HashSet<EndpointId> = chosen[2].trackers.iter().map(|t| t.id).collect();
        assert_eq!(chosen[2].blob, video);
        assert_eq!(trackers, HashSet::from([authors_node.id, resharer.id]));
    }

    #[test]
    fn held_posts_wait_only_for_large_files_fetched_ahead_of_time() {
        let [video, thumb, photo, huge] = [1u8, 2, 3, 4].map(|b| BlobHash::from_bytes([b; 32]));
        let attachment = |blob, size, thumbnail: Option<(BlobHash, u64)>| Attachment {
            kind: MediaKind::Video,
            media_type: "video/mp4".into(),
            blob,
            size,
            width: 1,
            height: 1,
            duration_ms: None,
            name: None,
            thumbnail: thumbnail.map(|(blob, size)| BlobRef {
                blob,
                size,
                media_type: "image/webp".into(),
            }),
            profile: "v1-720p".into(),
        };
        let note = Note {
            actor: iroh::SecretKey::generate().public(),
            content: String::new(),
            published: osp_proto::now_rfc3339(),
            attachment: vec![
                attachment(video, 50 << 20, Some((thumb, 37 << 10))),
                attachment(photo, 1 << 20, None),
                // Not prefetched: fetched when it's opened.
                attachment(huge, MAX_PREFETCH_BYTES + 1, None),
            ],
            in_reply_to: None,
        };
        assert_eq!(worth_holding_for(&note), vec![video]);
    }

    #[test]
    fn held_posts_wait_only_for_files_still_to_be_prefetched() {
        let [video, photo, skipped] = [1u8, 2, 3].map(|b| BlobHash::from_bytes([b; 32]));
        let [earlier, both, too_big] = [b"a", b"b", b"c"].map(|p| ObjectId::of(p));
        let hold = |files: &[BlobHash], planned| Hold {
            waiting: files.iter().copied().collect(),
            planned,
        };
        let mut holds = HashMap::from([
            (earlier, hold(&[video], true)),
            (both, hold(&[video, photo], false)),
            (too_big, hold(&[skipped], false)),
        ]);
        // One of a post's files is done; it still waits for the other.
        assert_eq!(blob_done(&mut holds, &photo), vec![]);
        // The sync chose the video (waiting since an earlier sync too) and
        // the photo, but not the third file.
        let chosen = [video, photo].map(|blob| Wanted {
            blob,
            size: 2 << 20,
            author: iroh::SecretKey::generate().public(),
            trackers: Vec::new(),
        });
        assert_eq!(plan_holds(&mut holds, &chosen), vec![too_big]);
        let ready: HashSet<ObjectId> = blob_done(&mut holds, &video).into_iter().collect();
        assert_eq!(ready, HashSet::from([earlier, both]));
        assert!(holds.is_empty());
    }

    #[test]
    fn a_file_waiting_gains_the_trackers_of_a_later_reshare() {
        let [video, other] = [1u8, 2].map(|b| BlobHash::from_bytes([b; 32]));
        let [authors_node, resharer] =
            [(); 2].map(|_| EndpointAddr::new(iroh::SecretKey::generate().public()));
        let author = iroh::SecretKey::generate().public();
        let soon = Instant::now() + Duration::from_secs(60);
        let later = |blob, tracker: &EndpointAddr, due| Later {
            wanted: Wanted {
                blob,
                size: 50 << 20,
                author,
                trackers: vec![tracker.clone()],
            },
            due,
            failures: 0,
            telling_again: false,
            kept: None,
        };
        let mut waiting = HashMap::new();
        assert_eq!(
            wait_for(&mut waiting, later(video, &authors_node, soon)),
            None
        );
        // Reshared while it waits: it keeps its time, and both are told.
        let much_later = soon + Duration::from_secs(600);
        assert_eq!(
            wait_for(&mut waiting, later(video, &resharer, much_later)),
            None
        );
        assert_eq!(
            wait_for(&mut waiting, later(video, &resharer, much_later)),
            None
        );
        let waited = &waiting[&video];
        assert_eq!(waited.due, soon);
        let ids: Vec<EndpointId> = waited.wanted.trackers.iter().map(|t| t.id).collect();
        assert_eq!(ids, [authors_node.id, resharer.id]);

        // When the queue is full, a new file is dropped, but one waiting
        // still gains trackers.
        for b in 0..MAX_WAITING - 1 {
            let mut bytes = [3; 32];
            bytes[..8].copy_from_slice(&(b as u64).to_le_bytes());
            let blob = BlobHash::from_bytes(bytes);
            assert_eq!(wait_for(&mut waiting, later(blob, &resharer, soon)), None);
        }
        assert_eq!(waiting.len(), MAX_WAITING);
        assert_eq!(
            wait_for(&mut waiting, later(other, &resharer, soon)),
            Some(other)
        );
        let third = EndpointAddr::new(iroh::SecretKey::generate().public());
        assert_eq!(wait_for(&mut waiting, later(video, &third, soon)), None);
        assert_eq!(waiting[&video].wanted.trackers.len(), 3);
    }

    #[test]
    fn retries_wait_longer_each_time_up_to_a_limit() {
        let minute = Duration::from_secs(60);
        let waits: Vec<_> = (0..MAX_RETRIES).map(|t| retry_wait(minute, t)).collect();
        assert_eq!(waits, [1, 2, 4, 8, 15, 15].map(|m| minute * m));
        assert_eq!(retry_wait(minute, u32::MAX), MAX_RETRY_WAIT);
        for _ in 0..100 {
            let varied = jitter(minute);
            assert!(
                varied >= minute / 2 && varied <= minute * 3 / 2,
                "{varied:?}"
            );
        }
    }

    #[test]
    fn syncs_that_fail_are_tried_again_after_longer_and_longer() {
        let actor = iroh::SecretKey::generate().public();
        let now = Instant::now();
        let mut retries = HashMap::new();
        for failures in 0..8 {
            try_later(&mut retries, actor, now);
            let (counted, next) = retries[&actor];
            assert_eq!(counted, failures + 1);
            let usual = retry_wait(FIRST_RETRY_WAIT, failures);
            let wait = next - now;
            assert!(wait >= usual / 2 && wait <= usual * 3 / 2, "{wait:?}");
        }
        assert_eq!(retry_wait(FIRST_RETRY_WAIT, 7), MAX_RETRY_WAIT);
    }

    #[test]
    fn trackers_not_told_of_a_copy_are_told_once_more() {
        let [authors_node, resharer] =
            [(); 2].map(|_| EndpointAddr::new(iroh::SecretKey::generate().public()));
        let wanted = Wanted {
            blob: BlobHash::from_bytes([1; 32]),
            size: 50 << 20,
            author: iroh::SecretKey::generate().public(),
            trackers: vec![authors_node.clone(), resharer.clone()],
        };
        let minute = Duration::from_secs(60);

        // Only the one that wasn't told, after about a minute.
        let before = Instant::now();
        let again = tell_again(wanted.clone(), vec![resharer.clone()], false, minute);
        let again = again.expect("told again");
        let ids: Vec<EndpointId> = again.wanted.trackers.iter().map(|t| t.id).collect();
        assert_eq!(ids, [resharer.id]);
        assert!(again.telling_again);
        let wait = again.due - before;
        assert!(wait >= minute / 2 && wait <= minute * 3 / 2, "{wait:?}");

        // Not when every tracker was told, and not a third time.
        assert!(tell_again(wanted.clone(), Vec::new(), false, minute).is_none());
        assert!(tell_again(wanted, vec![resharer], true, minute).is_none());
    }
}
