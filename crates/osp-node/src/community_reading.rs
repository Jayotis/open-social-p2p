//! Reading older discussion (ADR 0049, 6.4).
//!
//! Jo's node keeps replies since its horizon. When he opens a thread that
//! began before it, or one his node let part of go, the node asks a peer
//! for the thread's records whatever their date: `thread`, which lists a
//! page of at most 100, then `get` for the ones it lacks. Reading on asks
//! for the next page. Each record is checked as any other and taken only
//! if there's room for it, by the rules of the older replies an owner
//! opened (`db::community_reading`).
//!
//! **What he's told** (6.0h, amended 2026-12-29). How many replies his
//! node held and let go that aren't back; whether the thread began before
//! the date his node keeps replies since, and how many earlier ones his
//! looks found; and whether replies of it went that the node no longer
//! knows of. Never that the thread is complete, and nothing of the nodes
//! that were asked. No peer's list changes any of it: only a reply held
//! again, or its author's signed delete, ends what the node knows is
//! missing.
//!
//! **Whom a look asks** (the amendment, point 5). The peer whose list was
//! left partway first, from the place reached. Then peers this thread
//! hasn't been read from, those that answered most lately first. Then
//! the ones it has, the one read longest ago first: a list may have
//! grown. So each peer is asked once before any is asked twice, as far
//! as the thread remembers (`db::community_reading`: 16 peers). No
//! founder's or moderator's node is preferred.
//!
//! **What the peer sees.** The questions go from the viewing endpoint for
//! what the owner opened from that peer, the one a fetch of a file he
//! opened there uses, never from the one his node's automatic pulls use,
//! nor from the media endpoint, whose binding his public ID signed. So
//! the endpoint doesn't tie the reading to his node. That's all it hides:
//! the relay that carries it sees his node's IP address and which peer it
//! asks, and a peer may link the two endpoints by their timing.
//!
//! **Bounds.** One request of the owner's is one page: at most
//! `OPEN_PEERS` peers asked, in the order above; at most `OPEN_LIST_PAGES` pages of a
//! list read past records the node holds; one page of records fetched,
//! with what they wait for; and at most `OPEN_TIME` in all. Nothing is
//! asked while the subscription isn't active. Nothing is fetched on the
//! node's own account: a thread is read on only when its owner asks.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use iroh::EndpointId;
use osp_proto::{
    ObjectId,
    community::{CommunityId, ThreadId, thread_id},
    rpc::{DiscussionKept, LinkedReply, ThreadReading},
};
use tracing::debug;

use crate::{
    community::{Pull, Pulled},
    community_budget::Gate,
    community_diag::ConnKind,
    db::{community_reading::PEER_BYTES, now_ms},
    node::Core,
    viewing::ViewingFor,
};

/// Peers asked for one page.
const OPEN_PEERS: usize = 3;
/// Nodes a link names that are asked for its reply besides.
const LINK_NODES: usize = 2;
/// Pages of one peer's list read past records this node holds, for one
/// page of records: as many as a pull reads of a scope.
pub(crate) const OPEN_LIST_PAGES: usize = 10;
/// The longest one page takes, the endpoint and the connections included
/// (provisional).
const OPEN_TIME: Duration = Duration::from_secs(60);

/// What reading one page of a peer's list of a thread came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PageRead {
    /// The last place read in the list.
    pub after: u64,
    /// The list goes on.
    pub more: bool,
    /// Records the page named that this node lacked and now holds.
    pub stored: usize,
    /// Records it named that this node doesn't hold.
    pub unkept: usize,
}

/// A page of an opened thread, as the owner is answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadPage {
    pub stored: usize,
    pub not_kept: usize,
    /// Replies of the thread the look brought.
    pub replies: usize,
    /// Of those, the ones this node knew were missing.
    pub recovered: usize,
    pub reading: ThreadReading,
}

/// Whom a look asks, and from which place in each one's list (the
/// module's order): the peer whose list was left partway, then the peers
/// of `ready` the thread hasn't been read from, in `ready`'s order, then
/// the ones it has, the one read longest ago first. At most `OPEN_PEERS`.
fn look_order(
    read: &crate::db::community_reading::ThreadRead,
    ready: &[EndpointId],
) -> Vec<(EndpointId, u64)> {
    let mut peers: Vec<(EndpointId, u64)> = Vec::new();
    let partway = read.peer.filter(|_| read.more);
    if let Some(peer) = partway {
        peers.push((peer, read.after));
    }
    let others = |p: &&EndpointId| Some(**p) != partway;
    peers.extend(
        ready
            .iter()
            .filter(others)
            .filter(|p| !read.peers.contains(p))
            .map(|p| (*p, 0)),
    );
    peers.extend(
        read.peers
            .iter()
            .filter(others)
            .filter(|p| ready.contains(p))
            .map(|p| (*p, 0)),
    );
    peers.truncate(OPEN_PEERS);
    peers
}

impl Core {
    /// The owner opens the thread `post` starts in `community`, or reads
    /// on in it: one page of its older records is asked for (the
    /// module's bounds). An error if no peer answered.
    pub(crate) async fn open_thread(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<ThreadPage> {
        let thread = thread_id(community, post);
        let Some(run) = self.db.subscription_run(community)? else {
            bail!("this node isn't pulling that community now");
        };
        ensure!(
            self.db.thread_began(community, &thread)?.is_some(),
            "this node holds no placement of that post in the community"
        );
        let now = now_ms();
        self.db.thread_opened(community, &thread, now)?;
        let read = self.db.thread_read(community, &thread)?;
        let held = self.db.thread_replies_held(community, &thread)?;
        let ready = self.db.reachable_ready(community, now)?;
        let peers = look_order(&read, &ready);
        ensure!(
            !peers.is_empty(),
            "this node knows no node to ask for that thread just now"
        );
        let mut page = ThreadPage::default();
        let mut answered = false;
        let mut failed = None;
        let asking = async {
            for (peer, after) in peers {
                match self
                    .thread_page_from(community, &thread, peer, after, run)
                    .await
                {
                    Ok(got) => {
                        answered = true;
                        page.stored += got.stored;
                        page.not_kept += got.unkept;
                        // A page that brought something, or a list that
                        // goes on: the next is asked for when the owner
                        // reads on.
                        if got.stored > 0 || got.more {
                            break;
                        }
                    }
                    Err(e) => {
                        debug!(
                            peer = %peer.fmt_short(),
                            "no page of an opened thread from it: {e:#}"
                        );
                        failed = Some(e);
                    }
                }
            }
        };
        if tokio::time::timeout(OPEN_TIME, asking).await.is_err() {
            debug!(%community, "a page of an opened thread took too long: what came is kept");
        }
        if !answered {
            return Err(match failed {
                Some(e) => e.context("no node answered for that thread"),
                None => anyhow::anyhow!("no node answered for that thread in time"),
            });
        }
        // What the look brought, in replies: those this node knew were
        // missing, which only a reply held again counts, and the rest.
        let after = self.db.thread_read(community, &thread)?;
        page.recovered = after.back.saturating_sub(read.back) as usize;
        page.replies = (self.db.thread_replies_held(community, &thread)?)
            .saturating_sub(held)
            .max(after.back.saturating_sub(read.back)) as usize;
        page.reading = self.thread_reading(community, &thread)?;
        Ok(page)
    }

    /// The owner opened a link to the thread `post` starts in `community`,
    /// or to `reply` in it (Doc 46, R6). Whether the post is placed there as
    /// far as this node knows, and how the reply was found.
    pub(crate) async fn open_linked(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        reply: Option<&ObjectId>,
        from: &[EndpointId],
    ) -> Result<(bool, Option<LinkedReply>)> {
        let thread = thread_id(community, post);
        if self.db.thread_began(community, &thread)?.is_none() {
            return Ok((false, None));
        }
        let found = match reply {
            Some(reply) => Some(self.linked_reply(community, &thread, reply, from).await?),
            None => None,
        };
        Ok((true, found))
    }

    /// If this node lacks `reply`, it asks the peers a look at the thread
    /// would ask, in that order, for it and for what's above it, until one
    /// gives it. Then the nodes the link names: whoever made it has the
    /// reply, which may be too new for anybody else. Last, since asking them
    /// tells them that somebody opened their link.
    ///
    /// It counts as a look at the thread: an older reply that comes takes
    /// its room as one from an opened thread does.
    async fn linked_reply(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        reply: &ObjectId,
        from: &[EndpointId],
    ) -> Result<LinkedReply> {
        if self.db.reply_in(thread, reply)? {
            return Ok(LinkedReply::Here);
        }
        let Some(run) = self.db.subscription_run(community)? else {
            return Ok(LinkedReply::NotAsked);
        };
        self.db.thread_opened(community, thread, now_ms())?;
        let read = self.db.thread_read(community, thread)?;
        let ready = self.db.reachable_ready(community, now_ms())?;
        let mut peers: Vec<EndpointId> = (look_order(&read, &ready).into_iter())
            .map(|(peer, _)| peer)
            .collect();
        let own = (self.endpoints.as_ref())
            .and_then(|own| own.media.as_ref())
            .map(|media| media.endpoint.id());
        let known = peers.len();
        for node in from {
            if peers.len() < known + LINK_NODES && !peers.contains(node) && Some(*node) != own {
                peers.push(*node);
            }
        }
        let (mut answered, mut sent) = (false, false);
        let mut asked = Vec::new();
        let asking = async {
            for peer in peers {
                asked.push(peer);
                match self.reply_from(community, reply, peer, run).await {
                    Ok(came) => {
                        answered = true;
                        // What one of them sent and this node didn't keep,
                        // it doesn't keep from another either.
                        if came {
                            sent = true;
                            break;
                        }
                    }
                    Err(e) => debug!(peer = %peer.fmt_short(), "no linked reply from it: {e:#}"),
                }
            }
        };
        if tokio::time::timeout(OPEN_TIME, asking).await.is_err() {
            debug!(%community, "asking for a linked reply took too long");
        }
        // Each of them knows by now that somebody wants this one.
        if let Some(author) = self.db.community_author_of(reply)? {
            (self.profile_leads).looked(community, author, &asked, now_ms());
        }
        // It may have come as a round's, or be another thread's: a link can
        // say anything.
        Ok(if self.db.reply_in(thread, reply)? {
            LinkedReply::Here
        } else if self.db.reply_waits_in(thread, reply)? {
            LinkedReply::Checking
        } else if sent && !self.db.community_has(reply)? {
            LinkedReply::NotKept
        } else if answered {
            LinkedReply::Nowhere
        } else {
            LinkedReply::NotAsked
        })
    }

    /// Whether `peer` sent `reply`, asked for through the viewing endpoint
    /// for what the owner opened from it.
    async fn reply_from(
        &self,
        community: &CommunityId,
        reply: &ObjectId,
        peer: EndpointId,
        run: i64,
    ) -> Result<bool> {
        let (_lease, conn) = self
            .connect_viewing_as(ViewingFor::Opened(peer), peer, ConnKind::Pull)
            .await
            .context("no connection to it")?;
        let pull = Pull {
            core: self,
            conn: &conn,
            community,
            peer,
            run,
            looks: true,
        };
        let got = pull.one_reply(*reply, &mut Pulled::default()).await;
        conn.close(0u32.into(), b"done");
        got
    }

    /// One page of `thread` from `peer`'s list after `after`, through the
    /// viewing endpoint for what the owner opened from it.
    async fn thread_page_from(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        peer: EndpointId,
        after: u64,
        run: i64,
    ) -> Result<PageRead> {
        let (_lease, conn) = self
            .connect_viewing_as(ViewingFor::Opened(peer), peer, ConnKind::Pull)
            .await
            .context("no connection to it")?;
        let pull = Pull {
            core: self,
            conn: &conn,
            community,
            peer,
            run,
            looks: true,
        };
        let mut pulled = Pulled::default();
        let got = pull.thread_page(thread, after, &mut pulled).await;
        conn.close(0u32.into(), b"done");
        let got = got?;
        self.page_read(community, thread, &peer, &got)?;
        Ok(got)
    }

    /// Keeps where `peer`'s list of `thread` was read to and, once it's
    /// read to its end, that it was. The 32 bytes that takes go through
    /// the budget's gate as a reply's do, so a node whose budget is full
    /// stays inside it: what gives way is what would for an older reply
    /// of the thread. Written past the gate, a look's three left such a
    /// node 96 bytes over its budget until its next round.
    fn page_read(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        peer: &EndpointId,
        got: &PageRead,
    ) -> Result<()> {
        let size = match got.more {
            true => 0,
            false => PEER_BYTES as u64,
        };
        let gate = self.gate_talk(community, size, false).unwrap_or(Gate::Open);
        let read = self.db.thread_page_read(
            community,
            thread,
            peer,
            (got.after, got.more),
            gate.admission().as_ref(),
            now_ms(),
        );
        self.settle(&gate, &read, true)?;
        read.map(|_| ())
    }

    /// What this node keeps of `thread` in `community` (6.0h).
    pub(crate) fn thread_reading(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<ThreadReading> {
        let read = self.db.thread_read(community, thread)?;
        let since_ms = self.discussion_kept(community)?.and_then(|d| d.since_ms);
        let began = self.db.thread_began(community, thread)?;
        let count = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(ThreadReading {
            since_ms,
            // The entries a closure hides aren't counted while it does.
            missing: match read.gone_members + read.gone_newcomers {
                0 => 0,
                _ => count(self.db.thread_missing(community, thread)?),
            },
            earlier: matches!((began, since_ms), (Some(began), Some(since)) if began <= since),
            found: match read.opened_ms {
                Some(_) => count(self.db.thread_found(community, thread)?),
                None => 0,
            },
            members_uncertain: read.members_fell_ms.is_some(),
            newcomers_uncertain: read.newcomers_fell_ms.is_some(),
            opened_ms: read.opened_ms,
            more: read.opened_ms.is_some() && read.more,
        })
    }

    /// What this node keeps of `community`'s discussion (6.0h), once it
    /// has listed it. Reads only: the horizon is set by the first pull.
    pub(crate) fn discussion_kept(
        &self,
        community: &CommunityId,
    ) -> Result<Option<DiscussionKept>> {
        let Some(since_ms) = self.db.discussion_started(community)? else {
            return Ok(None);
        };
        Ok(Some(DiscussionKept {
            since_ms,
            no_longer_fits: self.db.discussion_no_longer_fits(community)?,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::community_reading::ThreadRead;

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    fn asked(read: &ThreadRead, ready: &[EndpointId]) -> Vec<(EndpointId, u64)> {
        look_order(read, ready)
    }

    /// The order a look asks in (the amendment of 2026-12-29, point 5).
    /// The node could reach peers 1 to 17, the one that answered it most
    /// lately first.
    ///
    /// - A list left partway is read on in first, from its place.
    /// - Then the peers the thread hasn't been read from, in that order.
    /// - Then the ones it has, the one read longest ago first: with 17
    ///   peers, the first is asked again only after the other 16.
    /// - A remembered peer the node can't reach now isn't asked.
    /// - Three at most.
    #[test]
    fn a_look_reads_on_first_then_asks_peers_not_yet_read_then_the_one_read_longest_ago() {
        let ready: Vec<EndpointId> = (1..=17).map(peer).collect();
        // Never read: the three that answered most lately.
        let mut read = ThreadRead::default();
        assert_eq!(
            asked(&read, &ready),
            vec![(peer(1), 0), (peer(2), 0), (peer(3), 0)]
        );
        // Partway through the fifth's list at 100.
        read.peer = Some(peer(5));
        read.after = 100;
        read.more = true;
        assert_eq!(
            asked(&read, &ready),
            vec![(peer(5), 100), (peer(1), 0), (peer(2), 0)]
        );
        // Its list ended: it's remembered, and not asked again while
        // others haven't been.
        read.more = false;
        read.peers = vec![peer(5)];
        assert_eq!(
            asked(&read, &ready),
            vec![(peer(1), 0), (peer(2), 0), (peer(3), 0)]
        );
        // One peer read after another, each look asking whoever comes
        // first: the first is asked a second time only once the other 16
        // have been.
        let mut read = ThreadRead::default();
        let mut order = Vec::new();
        for _ in 0..18 {
            let (next, from) = asked(&read, &ready)[0];
            assert_eq!(from, 0);
            order.push(next);
            read.peers.retain(|p| *p != next);
            read.peers.push(next);
        }
        assert_eq!(order[..17], ready[..]);
        assert_eq!(order[17], peer(1), "the one read longest ago");
        // All 17 read; the thread remembers 16, and the one it forgot
        // counts as not yet asked.
        read.peers = (2..=17).map(peer).collect();
        assert_eq!(
            asked(&read, &ready),
            vec![(peer(1), 0), (peer(2), 0), (peer(3), 0)]
        );
        // The peer read longest ago can't be reached now: the next is.
        let fewer: Vec<EndpointId> = (3..=17).map(peer).collect();
        assert_eq!(
            asked(&read, &fewer),
            vec![(peer(3), 0), (peer(4), 0), (peer(5), 0)]
        );
        // Nobody to ask.
        assert!(asked(&read, &[]).is_empty());
    }
}
