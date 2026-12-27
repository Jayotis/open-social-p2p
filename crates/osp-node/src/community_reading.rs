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
//! **What the peer sees.** The questions go from the viewing endpoint for
//! what the owner opened from that peer, the one a fetch of a file he
//! opened there uses, never from the one his node's automatic pulls use,
//! nor from the media endpoint, whose binding his public ID signed. So
//! the endpoint doesn't tie the reading to his node. That's all it hides:
//! the relay that carries it sees his node's IP address and which peer it
//! asks, and a peer may link the two endpoints by their timing.
//!
//! **Bounds.** One request of the owner's is one page: at most
//! `OPEN_PEERS` peers asked, the one whose list is being read first, then
//! those that answered most lately; at most `OPEN_LIST_PAGES` pages of a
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
    rpc::{DiscussionKept, ThreadReading},
};
use tracing::debug;

use crate::{
    community::{Pull, Pulled},
    community_diag::ConnKind,
    db::now_ms,
    node::Core,
    viewing::ViewingFor,
};

/// Peers asked for one page.
const OPEN_PEERS: usize = 3;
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
    pub reading: ThreadReading,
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
        // The peer whose list is being read, while it goes on; then the
        // others, those that answered most lately first; and a peer whose
        // list was read to its end last.
        let mut peers: Vec<(EndpointId, u64)> = Vec::new();
        if let Some(peer) = read.peer.filter(|_| read.more) {
            peers.push((peer, read.after));
        }
        let ready = self.db.reachable_ready(community, now)?;
        for peer in ready.iter().filter(|p| Some(**p) != read.peer) {
            peers.push((*peer, 0));
        }
        if let Some(peer) = read.peer.filter(|p| !read.more && ready.contains(p)) {
            peers.push((peer, 0));
        }
        peers.truncate(OPEN_PEERS);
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
        page.reading = self.thread_reading(community, &thread)?;
        Ok(page)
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
        };
        let mut pulled = Pulled::default();
        let got = pull.thread_page(thread, after, &mut pulled).await;
        conn.close(0u32.into(), b"done");
        let got = got?;
        self.db.thread_page_read(
            community,
            thread,
            &peer,
            got.after,
            got.more,
            after == 0,
            got.unkept == 0,
            now_ms(),
        )?;
        Ok(got)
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
        Ok(ThreadReading {
            since_ms,
            part_unkept: read.part_unkept(began, since_ms),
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
