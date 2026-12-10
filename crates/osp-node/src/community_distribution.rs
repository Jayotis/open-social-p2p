//! Ordinary distribution (ADR 0047, amended 2026-12-10): what Kim's node
//! fetches of a community and what it lets go, with nobody's copies
//! counted.
//!
//! **What it fetches.** First the files Kim opened that it doesn't hold,
//! then the files of posts published in the last 7 days
//! (`SimSettings::community_new_for`), the newest first, each once: the
//! first spread. A file of a new post let go later comes back only if Kim
//! opens it. Older files come when opened, or in a newcomer's first fill
//! (`community_fill`), after these and in the room left.
//!
//! **What it lets go.** When a wanted file doesn't fit the community's
//! share, the node lets go at once of the copies used least lately, served
//! to another node or opened, the oldest to come first, until it fits. Never
//! one used since the wanted file was opened or posted, and never the
//! author's own (`db::community_holds`). No wait and no check: the node
//! counts nobody's copies. The owner's limits, the disk floor, deletes and
//! unsubscribing let copies go as before (`fit_community_room`).

use std::time::Duration;

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;

use crate::{
    community_copies::{Budget, CommunityDecision, Sourcing},
    db::{
        community_copies::File,
        community_distribution::{Kept, Why},
        now_ms,
    },
    node::Core,
    scarcity::FetchWhy,
};

/// How long after it's published a post's files count as new (ADR 0047,
/// amended 2026-12-10): a week, so a post stays in circulation while its
/// author is away for a few days. 4.6's runs may change it.
pub(crate) const NEW_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Wanted files of a community looked at a round.
const WANTED_LOOKAHEAD: usize = 64;

impl Core {
    /// The files `community` fetches now, at most `at_most`, the share taken
    /// for each, letting go at once of what was used least lately to make
    /// room. A wanted file that can't get room is passed over, and the owner
    /// told.
    pub(crate) async fn files_to_distribute(
        &self,
        community: &CommunityId,
        budget: &mut Budget,
        at_most: usize,
    ) -> Result<Vec<File>> {
        if self.community_room.under_floor() {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let since = now - self.sim.community_new_for.as_millis() as i64;
        let wanted = self
            .db
            .distribution_wanted(community, since, WANTED_LOOKAHEAD)?;
        let ready = self.db.reachable_ready(community, now)?;
        let (waited, free): (Vec<EndpointId>, Vec<EndpointId>) =
            ready.iter().partition(|p| self.busy.waiting(p, now));
        let mut kept: Option<Vec<Kept>> = None;
        let mut freed = Vec::new();
        let mut fetch = Vec::new();
        let mut short = false;
        for w in wanted {
            if fetch.len() == at_most {
                break;
            }
            // As when counting: a file no ready peer may be a source of
            // waits (ADR 0047 §4.4, amended 2026-12-07), unless it's here.
            if !ready.is_empty() {
                let sourcing = self.sourcing(community, &w.blob, &free, &waited, now)?;
                if sourcing != Sourcing::Now && self.store.stored_size(&w.blob).await?.is_none() {
                    match sourcing {
                        Sourcing::Waiting => self.community_diag.file_waiting(),
                        _ => self.community_diag.no_source(),
                    }
                    continue;
                }
            }
            if !budget.take(community, w.size) {
                let need = w.size.saturating_sub(budget.free(community));
                let order = match &mut kept {
                    Some(k) => k,
                    None => kept.insert(self.db.turnover_order(community)?),
                };
                // The least lately used first, none used since this file
                // was wanted.
                let mut picked = 0;
                let mut room = 0;
                while room < need
                    && picked < order.len()
                    && order[picked].used_ms.unwrap_or(0) < w.since_ms
                {
                    room += order[picked].size;
                    picked += 1;
                }
                if room < need {
                    short = true;
                    self.community_diag.no_room();
                    self.record(|| {
                        Ok(CommunityDecision::NoRoom {
                            community: *community,
                            blob: w.blob,
                            at_ms: now,
                        })
                    });
                    continue;
                }
                for k in order.drain(..picked) {
                    if let Some(gone) = self.db.release_community_file(community, &k.blob)? {
                        freed.push(gone);
                    }
                    budget.give_back(community, k.size);
                    self.community_diag.turned_over(k.size);
                    self.record(|| {
                        Ok(CommunityDecision::TurnedOver {
                            community: *community,
                            blob: k.blob,
                            used_ms: k.used_ms,
                            at_ms: now,
                        })
                    });
                }
                if !budget.take(community, w.size) {
                    short = true;
                    continue;
                }
            }
            self.community_diag.distribution_picked(w.why);
            self.record(|| {
                Ok(CommunityDecision::Fetch {
                    community: *community,
                    blob: w.blob,
                    copies: 0,
                    newest_ms: None,
                    claimed: 0,
                    why: match w.why {
                        Why::New => FetchWhy::New,
                        Why::Opened => FetchWhy::Opened,
                        Why::Fill => FetchWhy::Fill,
                    },
                    at_ms: now,
                })
            });
            fetch.push(File {
                blob: w.blob,
                size: w.size,
                copies: 0,
            });
        }
        // Then a newcomer's first fill, in the room left.
        let left = at_most - fetch.len();
        let found = self
            .fill_picks(community, budget, left, (&ready, &free, &waited))
            .await?;
        fetch.extend(found);
        self.store.let_go(&freed).await;
        self.community_room.set_short(community, short);
        Ok(fetch)
    }
}
