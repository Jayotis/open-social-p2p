//! What a round with nothing new costs a node's database, at two sizes of
//! history: the measure behind ADR 0052 ("A round with nothing new doesn't
//! read a community's history").
//!
//! A community is generated as part 11's is (`derive::chain`): its
//! members vouch for each other every 20 days, and its founding members
//! post a note with a file each day. One node, the keeper, takes it all in
//! as its time comes. A second subscribes at the end and catches up from
//! the keeper, so the keeper also answers a peer. Then both run rounds
//! with nothing new, and every statement either runs on its database is
//! counted in steps of SQLite's engine (`Node::count_statements`). The
//! count is the same on any machine for the same rows, so a test can
//! compare a short history with a long one and name the statement that
//! grew.

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context as _, Result, bail, ensure};
use osp_node::{SimSettings, StatementCost, community::Received, simnet::SimNet};
use osp_proto::{
    BlobHash, Payload, SignedObject,
    community::{CommunityBody, CommunityMedia, CommunityRecord, FixtureNote},
};

use super::derive::{self, Plan};
use crate::hosting::{DAY_MS, NETWORK_WAIT, Peer, clock_to};

/// Room for everything at either node: nothing here is about a full
/// budget.
const QUOTA_MB: u64 = 4096;
/// A post's files count as new for a week (`NEW_FOR` in the node), and a
/// node tries to fetch new files it lacks. The posts stop this long before
/// the end, so the rounds measured have nothing to fetch.
const QUIET_DAYS: i64 = 10;

/// How a statement starts that debug builds run to check kept totals and
/// sweeps against a whole read of their rows: not a round's own work.
pub const CHECK: &str = "/* check */";

/// The rounds both nodes run before any is counted, and the time between
/// rounds: 50 hours online.
const RUN_IN: usize = 300;
const STEP_MS: i64 = 10 * 60 * 1000;

/// A history to generate.
#[derive(Debug, Clone, Copy)]
pub struct History {
    pub members: usize,
    /// Founding members among them: the ones who post.
    pub founding: usize,
    pub days: i64,
    /// The members whose nodes vouch for each member.
    pub issuers: usize,
    pub seed: u64,
}

/// What the rounds with nothing new cost.
#[derive(Debug, Clone)]
pub struct Idle {
    /// Records the keeper held when the rounds began, and of them posts.
    pub records: usize,
    pub posts: usize,
    /// Records the other node held: the keeper's.
    pub caught_up: usize,
    /// The rounds counted.
    pub rounds: u64,
    /// The keeper's statements over those rounds, by their text: its own
    /// rounds, and its answers to the other node.
    pub keeper: BTreeMap<String, StatementCost>,
    /// The other node's: one that caught up from the keeper.
    pub other: BTreeMap<String, StatementCost>,
}

impl Idle {
    /// Steps of SQLite's engine a round, over every statement of `node`.
    pub fn steps_a_round(&self, node: &BTreeMap<String, StatementCost>) -> u64 {
        node.iter()
            .filter(|(sql, _)| !sql.starts_with(CHECK))
            .map(|(_, c)| c.steps)
            .sum::<u64>()
            / self.rounds.max(1)
    }
}

/// Generates `history`, has a keeper take it in day by day and a second
/// node catch up from it, then counts `rounds` rounds with nothing new at
/// both. `dir` is an empty directory for the nodes' homes.
pub async fn idle_rounds(dir: &Path, history: &History, rounds: u64) -> Result<Idle> {
    ensure!(
        history.days > QUIET_DAYS + 1,
        "the history must be longer than its {QUIET_DAYS} quiet days at the end"
    );
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = (osp_proto::clock::now_ms() / DAY_MS + 1) * DAY_MS;
    clock_to(t0);
    let plan = Plan {
        members: history.members,
        founding: history.founding,
        days: history.days,
        issuers: history.issuers,
        seed: history.seed,
        max_rounds: 0,
    };
    let chain = derive::chain(&plan, t0)?;
    let id = chain.community;
    let net = SimNet::new(history.seed);
    let settings = SimSettings {
        community_disk_floor: 0,
        own_community_rounds: false,
        ..SimSettings::default()
    };
    let homes = dir.join("homes");
    let keeper = Peer::start(&homes, &net, "Keeper", QUOTA_MB, settings.clone()).await?;
    match keeper.node.receive_community(&chain.founding, None)? {
        Received::Stored { .. } => {}
        other => bail!("the founding record wasn't stored: {other:?}"),
    }
    keeper
        .node
        .subscribe_community(&id, None)
        .await
        .context("the keeper subscribing")?;

    // Each day: the vouchers of the day, and a founding member's note
    // naming a file of its own, at noon. Nobody holds the files: once a
    // week old they are no longer new, and nothing asks for them.
    let (mut next, mut posts) = (0, 0usize);
    for day in 0..history.days {
        let day_end = t0 + (day + 1) * DAY_MS;
        let noon = t0 + day * DAY_MS + DAY_MS / 2;
        let mut posted = day >= history.days - QUIET_DAYS;
        loop {
            let voucher = chain.vouchers.get(next).filter(|(at, _)| *at < day_end);
            if !posted && voucher.is_none_or(|(at, _)| *at >= noon) {
                clock_to(noon);
                let author = &chain.keys[day as usize % history.founding];
                let file = blake3::hash(format!("scale file {day}").as_bytes());
                let note = SignedObject::sign(
                    author,
                    &Payload::Community(CommunityRecord {
                        actor: author.public(),
                        published: osp_proto::rfc3339_from_ms(noon as u64),
                        community: Some(id),
                        body: CommunityBody::FixtureNote(FixtureNote {
                            content: format!("Day {day}"),
                            media: vec![CommunityMedia {
                                blob: BlobHash::from_bytes(*file.as_bytes()),
                                size: 1 << 20,
                            }],
                        }),
                    }),
                )?;
                match keeper.node.receive_community(&note, None)? {
                    Received::Stored { .. } => posts += 1,
                    other => bail!("the keeper didn't store day {day}'s note: {other:?}"),
                }
                posted = true;
                continue;
            }
            let Some((at, voucher)) = voucher else {
                break;
            };
            clock_to(*at);
            match keeper.node.receive_community(voucher, None)? {
                Received::Stored { .. } => {}
                other => bail!("the keeper didn't store voucher {next}: {other:?}"),
            }
            next += 1;
        }
        clock_to(day_end);
        derive::walk_out(&keeper, &id)?;
        keeper.node.community_standing_now(&id, &chain.members[0])?;
    }
    let mut now = t0 + history.days * DAY_MS;
    let records = keeper.node.community_live(&id)?.len();

    // The second node subscribes through the keeper, and both run their
    // rounds: a fixed number, the same for any history, so the rounds
    // counted begin at the same moment after its end. Ten minutes apart,
    // the most a round adds to a node's online time, so the two days a
    // first fill may take are over (it reads every file of the community
    // while it lasts), and long enough for the second node to fetch the
    // chain, a generation a round.
    let other = Peer::start(&homes, &net, "Other", QUOTA_MB, settings).await?;
    other
        .node
        .subscribe_community(&id, Some(keeper.media))
        .await
        .context("the second node subscribing")?;
    let (mut had, mut same) = (0, 0);
    for _ in 0..RUN_IN {
        now += STEP_MS;
        clock_to(now);
        for peer in [&keeper, &other] {
            if let Err(e) = peer.node.pull_communities().await {
                tracing::debug!("{}'s round: {e:#}", peer.name);
            }
        }
        let has = other.node.community_live(&id)?.len();
        same = if has == had { same + 1 } else { 0 };
        had = has;
    }
    // It ends where the keeper is: the same records, nothing left to
    // walk, and the same members recognized. Rounds counted before that
    // would be a node catching up, not one with nothing new.
    let kept = keeper.node.community_live(&id)?.len();
    ensure!(
        same >= 100 && had == kept,
        "the second node holds {had} of the keeper's {kept} records after {RUN_IN} rounds, \
         the same for the last {same}"
    );
    for peer in [&keeper, &other] {
        let (batches, _) = derive::walk_out(peer, &id)?;
        ensure!(batches == 0, "{} still had vouchers to walk", peer.name);
    }
    let members = derive::recognized(&keeper, &id, &chain.members)?;
    ensure!(
        members.iter().all(|&m| m),
        "the keeper recognizes {} of the {} members",
        members.iter().filter(|&&m| m).count(),
        members.len()
    );
    ensure!(
        derive::recognized(&other, &id, &chain.members)? == members,
        "the second node doesn't recognize the members the keeper does"
    );
    let held = [
        keeper.node.community_live(&id)?.len(),
        other.node.community_live(&id)?.len(),
    ];
    for peer in [&keeper, &other] {
        peer.node.count_statements(true)?;
    }
    for _ in 0..rounds {
        now += STEP_MS;
        clock_to(now);
        for peer in [&keeper, &other] {
            peer.node
                .pull_communities()
                .await
                .with_context(|| format!("{}'s round with nothing new", peer.name))?;
        }
    }
    let idle = Idle {
        records,
        posts,
        caught_up: had,
        rounds,
        keeper: keeper.node.take_statements(),
        other: other.node.take_statements(),
    };
    for peer in [&keeper, &other] {
        peer.node.count_statements(false)?;
    }
    ensure!(
        held == [
            keeper.node.community_live(&id)?.len(),
            other.node.community_live(&id)?.len(),
        ],
        "records came or went during the rounds counted: they weren't rounds with nothing new"
    );
    other.shutdown().await?;
    keeper.shutdown().await?;
    Ok(idle)
}
