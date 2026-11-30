//! Posts after the first, for ADR 0023's gate: does a follower fetch Kim's
//! next post from the followers it swapped her last ones with?
//!
//! Once every follower holds the first video, the creator posts another,
//! and again, each once the last has spread. For each post the report gives
//! B8's figures, and how much of what followers sent one another came from
//! a node the receiver had worked with on an earlier post, either way. At
//! the end, how many pairs of followers worked together, one way and both.
//! Run with partners first (ADR 0023) and without, the rules before.

use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use iroh::EndpointId;
use osp_node::Node;
use osp_proto::rpc::{ClientRequest, ClientResponse, PeerRecord};
use serde::Serialize;
use tracing::info;

use crate::{SETTLE, Scenario, TICK, call, make_video, note_holders, peers, sent};

/// One post after the first.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PostReport {
    /// Media bytes the creator sent for it, in copies of its media.
    pub creator_copies: f64,
    /// When 95% of followers held it, and every one, after it was posted.
    pub most_held_secs: Option<f64>,
    pub all_held_secs: Option<f64>,
    /// Followers that never held it within the time limit.
    pub missing: usize,
    /// Media bytes followers received from other followers for it, and the
    /// share of those from one they had worked with on an earlier post.
    pub from_followers_bytes: f64,
    pub from_worked_with_percent: f64,
    /// Followers that sent any of it to another.
    pub followers_serving: usize,
}

/// The posts after the first, and what followers made of each other.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PostsReport {
    pub partners_first: bool,
    pub posts: Vec<PostReport>,
    /// Pairs of followers where one sent the other media, over all posts:
    /// only one way, and both ways.
    pub pairs_one_way: usize,
    pub pairs_both_ways: usize,
    /// Followers with at least one partner for the creator at the end.
    pub with_partners: usize,
}

/// What a follower's record says it received from and sent to each node.
type Seen = HashMap<EndpointId, (f64, f64)>;

fn seen(records: &[PeerRecord]) -> Seen {
    records
        .iter()
        .map(|p| (p.node, (p.counts.received_bytes, p.counts.sent_bytes)))
        .collect()
}

async fn snapshot(followers: &[&Node]) -> Result<Vec<Seen>> {
    let mut all = Vec::new();
    for node in followers {
        all.push(seen(&peers(node).await?));
    }
    Ok(all)
}

/// Bytes this period, by peer: what came in and went out since `before`.
fn since(now: &Seen, before: &Seen) -> Seen {
    now.iter()
        .map(|(id, (got, gave))| {
            let (got0, gave0) = before.get(id).copied().unwrap_or_default();
            (*id, ((got - got0).max(0.0), (gave - gave0).max(0.0)))
        })
        .collect()
}

/// Notes who worked with whom in `period`, among followers.
fn note_work(worked: &mut [HashSet<EndpointId>], period: &[Seen], ids: &HashSet<EndpointId>) {
    for (i, seen) in period.iter().enumerate() {
        for (id, (got, gave)) in seen {
            if ids.contains(id) && (*got >= 1.0 || *gave >= 1.0) {
                worked[i].insert(*id);
            }
        }
    }
}

/// The time by which `share` of `held` were reached.
fn by_share(held: &[Option<f64>], share: f64) -> Option<f64> {
    let mut times: Vec<f64> = held.iter().flatten().copied().collect();
    times.sort_by(f64::total_cmp);
    let needed = ((held.len() as f64 * share).ceil() as usize).max(1);
    times.get(needed - 1).copied()
}

/// Posts `s.posts - 1` more videos, one after another, each once the last
/// spread or `s.time_limit` passed. `followers` are all of them, in order.
pub(crate) async fn more(s: &Scenario, creator: &Node, followers: &[&Node]) -> Result<PostsReport> {
    let ids: HashSet<EndpointId> = followers.iter().map(|n| n.node_id()).collect();
    let mut worked = vec![HashSet::new(); followers.len()];
    let mut before = snapshot(followers).await?;
    // The first post's work, from no records at all.
    note_work(&mut worked, &before, &ids);
    let mut posts = Vec::new();
    for k in 1..s.posts {
        let dir = s.dir.join(format!("post-{k}"));
        std::fs::create_dir_all(&dir)?;
        let source = make_video(&dir, s.video_bytes).await?;
        let creator_before = sent(&peers(creator).await?);
        let ClientResponse::Posted { id: post } = call(
            creator,
            ClientRequest::Post {
                content: format!("B8 test video {}", k + 1),
                attachments: vec![source],
                uploads: vec![],
                upload: None,
            },
        )
        .await?
        else {
            bail!("post failed");
        };
        let posted = Instant::now();
        let ClientResponse::Item { item } = call(creator, ClientRequest::Show { id: post }).await?
        else {
            bail!("can't show the post");
        };
        let attachment = &item
            .attachments
            .first()
            .context("post has no video")?
            .attachment;
        let video = attachment.blob;
        let media_bytes = attachment.size + attachment.thumbnail.as_ref().map_or(0, |t| t.size);
        info!(post = k + 1, "posted again");

        let mut held = vec![None; followers.len()];
        loop {
            note_holders(
                followers.iter().map(|n| Some(*n)),
                &mut held,
                post,
                video,
                posted,
            )
            .await?;
            if held.iter().all(Option::is_some) || posted.elapsed() >= s.time_limit {
                break;
            }
            tokio::time::sleep(TICK).await;
        }
        tokio::time::sleep(SETTLE).await;

        let after = snapshot(followers).await?;
        let period: Vec<Seen> = after
            .iter()
            .zip(&before)
            .map(|(a, b)| since(a, b))
            .collect();
        let mut from_followers = 0.0;
        let mut from_worked_with = 0.0;
        let mut serving = 0;
        for (i, seen) in period.iter().enumerate() {
            let mut served = false;
            for (id, (got, gave)) in seen {
                if !ids.contains(id) {
                    continue;
                }
                from_followers += got;
                if worked[i].contains(id) {
                    from_worked_with += got;
                }
                served |= *gave >= 1.0;
            }
            serving += usize::from(served);
        }
        note_work(&mut worked, &period, &ids);
        let creator_copies = (sent(&peers(creator).await?) - creator_before) / media_bytes as f64;
        let report = PostReport {
            creator_copies,
            most_held_secs: by_share(&held, 0.95),
            all_held_secs: held
                .iter()
                .all(Option::is_some)
                .then(|| by_share(&held, 1.0))
                .flatten(),
            missing: held.iter().filter(|h| h.is_none()).count(),
            from_followers_bytes: from_followers,
            from_worked_with_percent: match from_followers > 0.0 {
                true => 100.0 * from_worked_with / from_followers,
                false => 0.0,
            },
            followers_serving: serving,
        };
        info!(
            post = k + 1,
            copies = format!("{:.1}", report.creator_copies),
            worked_with = format!("{:.0}%", report.from_worked_with_percent),
            "post spread"
        );
        posts.push(report);
        before = after;
    }

    // Who sent whom anything, by the senders' own records.
    let mut sent_to: HashSet<(EndpointId, EndpointId)> = HashSet::new();
    for (node, seen) in followers.iter().zip(&before) {
        for (id, (_, gave)) in seen {
            if ids.contains(id) && *gave >= 1.0 {
                sent_to.insert((node.node_id(), *id));
            }
        }
    }
    let mut one_way = 0;
    let mut both_ways = 0;
    for (a, b) in &sent_to {
        match sent_to.contains(&(*b, *a)) {
            true if a < b => both_ways += 1,
            true => {}
            false => one_way += 1,
        }
    }
    let author = creator.identity();
    let mut with_partners = 0;
    for node in followers {
        with_partners += usize::from(!node.partners_of(&author)?.is_empty());
    }
    Ok(PostsReport {
        partners_first: s.partners_first,
        posts,
        pairs_one_way: one_way,
        pairs_both_ways: both_ways,
        with_partners,
    })
}

impl PostsReport {
    /// Lines for the run's summary.
    pub fn summary(&self) -> String {
        let time = |t: Option<f64>| t.map_or("not reached".to_string(), |t| format!("{t:.0} s"));
        let mut out = format!(
            "Posts after the first, partners first {}:\n",
            match self.partners_first {
                true => "on (ADR 0023)",
                false => "off",
            }
        );
        for (k, post) in self.posts.iter().enumerate() {
            out += &format!(
                "  post {}: the creator sent {:.1} copies; 95% held it after {}, all after {} ({} missing); {:.0}% of what followers got from followers came from one worked with before; {} followers served\n",
                k + 2,
                post.creator_copies,
                time(post.most_held_secs),
                time(post.all_held_secs),
                post.missing,
                post.from_worked_with_percent,
                post.followers_serving,
            );
        }
        out += &format!(
            "  pairs of followers that worked together: {} one way, {} both ways; {} followers have partners\n",
            self.pairs_one_way, self.pairs_both_ways, self.with_partners
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_of_followers_holding_are_read_in_order() {
        let held = [Some(30.0), Some(10.0), None, Some(20.0)];
        assert_eq!(by_share(&held, 0.5), Some(20.0));
        assert_eq!(by_share(&held, 0.75), Some(30.0));
        assert_eq!(by_share(&held, 1.0), None);
    }
}
