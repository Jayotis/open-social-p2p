//! Part 11's last measure (`docs/testing/p12-standing.md`, "Part 11:
//! cost"): the time to derive standing for a community of 1,000 members
//! from records alone. It's run apart from the measured worlds, on the
//! machine the time is wanted for.
//!
//! **The chain is generated, not lived.** [`chain`] signs a founding record
//! and 120 days of membership vouchers with keys of its own, by the rules
//! an honest node follows: a member's first vouchers come 3 days after they
//! join, each from a member who holds standing then; each issuer renews
//! every 20 days; and each voucher names its issuer's basis as a node would
//! (`owner_basis`): founding standing while it lasts, then the latest valid
//! voucher from each of the issuer's own issuers, the most recent first, up
//! to 8. No work is served and no node decides to vouch.
//!
//! **Two nodes read it**, through the node's own paths and nothing else.
//!
//! - **The keeper** takes each voucher in as its time comes, the test clock
//!   moved to it, as a node subscribed from the start would have, and walks
//!   and derives at each day's end. That gives the cost of keeping up, and
//!   a node that holds the chain.
//! - **The newcomer** subscribes at the end through the keeper and runs its
//!   own rounds until it recognizes every member the keeper does. That's
//!   deriving from records alone, as a node new to the community does it:
//!   it fetches the records, walks each voucher's basis back to the
//!   founding record a batch a round, and derives each identity's standing.
//!
//! The keeper's count of members is held against the chain's own: a member
//! the generator has with two valid vouchers at the end that the keeper
//! doesn't recognize, or the other way, is reported, not hidden.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use iroh::PublicKey;
use osp_node::{
    SimSettings,
    community::{Received, StandingEvent},
    simnet::SimNet,
};
use osp_proto::{
    ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityBody, CommunityId, CommunityRecord, FixtureFounding},
    rpc::SubscriptionState,
    standing::{
        IssuerBasis, MAX_BASIS, MIN_ISSUERS, MIN_WORK_DAYS, MembershipVoucher, POLICY,
        RENEW_AFTER_MS, VOUCHER_VALID_MS, founding_until,
    },
};

use super::{is_member, records_of};
use crate::{
    hosting::{DAY_MS, NETWORK_WAIT, Peer, ROUND_MS, clock_to},
    month::rng::Rng,
};

/// Room for the chain at either node: nothing here is about a full budget.
const QUOTA_MB: u64 = 4096;
/// The kind a voucher's record has.
const VOUCHER: &str = "membership_voucher";

/// What to generate.
#[derive(Debug, Clone)]
pub struct Plan {
    pub members: usize,
    /// Founding members among them.
    pub founding: usize,
    pub days: i64,
    /// The members whose nodes vouch for each member.
    pub issuers: usize,
    pub seed: u64,
    /// The newcomer's rounds, at most.
    pub max_rounds: usize,
}

impl Plan {
    /// The part as written: 1,000 members and 120 days. 20 of them found
    /// the community, as part 1's do, and each member has 8 issuers, the
    /// most a basis names.
    pub fn new(seed: u64) -> Self {
        Self {
            members: 1000,
            founding: 20,
            days: 120,
            issuers: MAX_BASIS,
            seed,
            max_rounds: 2000,
        }
    }
}

/// A generated community: its founding record and its vouchers.
pub struct Chain {
    pub community: CommunityId,
    pub founding: SignedObject,
    /// Each voucher with its time, the oldest first.
    pub vouchers: Vec<(i64, SignedObject)>,
    pub members: Vec<PublicKey>,
    /// The members' keys, in the same order: for a test that has them
    /// post.
    pub keys: Vec<SecretKey>,
    /// Whether each member holds standing at the end, by the generator's
    /// own count: two issuers' vouchers valid then.
    pub standing: Vec<bool>,
    /// The vouchers' signed bytes.
    pub bytes: u64,
}

/// A key from the generator, so a seed gives the same chain.
fn key(rng: &mut Rng) -> SecretKey {
    let mut bytes = [0u8; 32];
    for part in bytes.chunks_mut(8) {
        part.copy_from_slice(&rng.next_u64().to_be_bytes());
    }
    SecretKey::from_bytes(&bytes)
}

/// The day a member's first vouchers are signed: the founding members' on
/// the third day, the others' 3 days after they join, and they join evenly
/// over the first half of the days.
fn first_day(plan: &Plan, member: usize) -> i64 {
    let wait = MIN_WORK_DAYS as i64;
    if member < plan.founding {
        return wait;
    }
    let later = (plan.members - plan.founding).max(1) as i64;
    let joined = 1 + (member - plan.founding) as i64 * (plan.days / 2).max(1) / later;
    joined + wait
}

/// Why the issuer is a member at `t`, as its node would name it in a
/// voucher signed then: founding standing while it lasts, or the latest
/// voucher of each of its own issuers valid then and strictly earlier, the
/// most recent first, up to 8. `received` is what the issuer has been
/// given, oldest first: when, the voucher, and by whom.
fn basis(
    founding_until_ms: Option<i64>,
    received: &[(i64, ObjectId, usize)],
    t: i64,
) -> Option<IssuerBasis> {
    if founding_until_ms.is_some_and(|until| t < until) {
        return Some(IssuerBasis::Founding);
    }
    let mut counted: BTreeMap<usize, (i64, ObjectId)> = BTreeMap::new();
    for &(published, id, from) in received.iter().rev() {
        if published < t && published > t - VOUCHER_VALID_MS {
            counted.entry(from).or_insert((published, id));
        }
    }
    if counted.len() < MIN_ISSUERS {
        return None;
    }
    let mut latest: Vec<(i64, ObjectId)> = counted.into_values().collect();
    latest.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Some(IssuerBasis::Vouchers {
        vouchers: latest
            .into_iter()
            .take(MAX_BASIS)
            .map(|(_, id)| id)
            .collect(),
    })
}

/// Generates `plan`'s community, founded at `t0`.
pub fn chain(plan: &Plan, t0: i64) -> Result<Chain> {
    ensure!(
        plan.issuers >= MIN_ISSUERS && plan.founding > plan.issuers,
        "each member needs at least {MIN_ISSUERS} issuers, and there must be more founding members than a member has issuers, for them to vouch for each other"
    );
    ensure!(
        plan.members >= plan.founding && plan.days > MIN_WORK_DAYS as i64,
        "the founding members are among the members, and the first vouchers come on day {MIN_WORK_DAYS}"
    );
    let mut rng = Rng::new(plan.seed);
    let founder = key(&mut rng);
    let keys: Vec<SecretKey> = (0..plan.members).map(|_| key(&mut rng)).collect();
    let members: Vec<PublicKey> = keys.iter().map(SecretKey::public).collect();
    let founding = SignedObject::sign(
        &founder,
        &Payload::Community(CommunityRecord {
            actor: founder.public(),
            published: osp_proto::rfc3339_from_ms(t0 as u64),
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: "Derive".into(),
                founders: vec![members[0]],
                members: members[..plan.founding].to_vec(),
                rules: String::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        }),
    )?;
    let community = CommunityId::of_founding(founding.id());
    let until: Vec<Option<i64>> = (0..plan.members)
        .map(|m| (m < plan.founding).then(|| founding_until(&community, &members[m], t0)))
        .collect();
    let firsts: Vec<i64> = (0..plan.members).map(|m| first_day(plan, m)).collect();
    let renew_days = RENEW_AFTER_MS / DAY_MS;

    // What each member has been given, oldest first; and each member's
    // issuers, with the last voucher each signed for them.
    let mut received: Vec<Vec<(i64, ObjectId, usize)>> = vec![Vec::new(); plan.members];
    let mut issuers: Vec<Vec<(usize, Option<ObjectId>)>> = vec![Vec::new(); plan.members];
    let mut vouchers = Vec::new();
    let mut bytes = 0;
    for day in 0..plan.days {
        // Those whose first vouchers are due pick their issuers: founding
        // members among each other, the rest among everyone whose own
        // first vouchers are a day old or more.
        for subject in 0..plan.members {
            if firsts[subject] != day {
                continue;
            }
            let mut candidates: Vec<usize> = (0..plan.members)
                .filter(|&m| {
                    m != subject
                        && if subject < plan.founding {
                            m < plan.founding
                        } else {
                            firsts[m] < day
                        }
                })
                .collect();
            ensure!(
                candidates.len() >= plan.issuers,
                "member {subject} has {} members to vouch for it on day {day}, and needs {}",
                candidates.len(),
                plan.issuers
            );
            for _ in 0..plan.issuers {
                let picked = candidates.swap_remove(rng.below(candidates.len()));
                issuers[subject].push((picked, None));
            }
        }
        // The day's vouchers, a second apart so that no two share a time.
        let mut at = t0 + day * DAY_MS;
        for subject in 0..plan.members {
            if firsts[subject] > day || (day - firsts[subject]) % renew_days != 0 {
                continue;
            }
            for i in 0..issuers[subject].len() {
                let (issuer, renews) = issuers[subject][i];
                at += 1000;
                let issuer_basis =
                    basis(until[issuer], &received[issuer], at).with_context(|| {
                        format!("member {issuer} holds no standing on day {day} to vouch with")
                    })?;
                let voucher = SignedObject::sign(
                    &keys[issuer],
                    &Payload::Community(CommunityRecord {
                        actor: members[issuer],
                        published: osp_proto::rfc3339_from_ms(at as u64),
                        community: Some(community),
                        body: CommunityBody::MembershipVoucher(MembershipVoucher {
                            subject: members[subject],
                            renews,
                            issuer_basis,
                            policy: POLICY,
                        }),
                    }),
                )?;
                let id = voucher.id();
                issuers[subject][i].1 = Some(id);
                received[subject].push((at, id, issuer));
                bytes += voucher.payload_bytes().len() as u64;
                vouchers.push((at, voucher));
            }
        }
        ensure!(
            at < t0 + (day + 1) * DAY_MS,
            "day {day} has more vouchers than seconds"
        );
    }
    let end = t0 + plan.days * DAY_MS;
    let standing = (0..plan.members)
        .map(|m| basis(until[m], &received[m], end).is_some())
        .collect();
    Ok(Chain {
        community,
        founding,
        vouchers,
        members,
        keys,
        standing,
        bytes,
    })
}

/// Walks the node's undecided vouchers a batch at a time until none is
/// left. Returns the batches, and the time the node logged for them.
pub(super) fn walk_out(peer: &Peer, community: &CommunityId) -> Result<(usize, u64)> {
    let (mut batches, mut ms) = (0, 0);
    loop {
        peer.node.walk_community_vouchers(community)?;
        let mut more = false;
        for l in peer.node.take_standing_events() {
            if let StandingEvent::Walked {
                more: left,
                took_ms,
                ..
            } = l.event
            {
                batches += 1;
                ms += took_ms;
                more = left;
            }
        }
        if !more {
            return Ok((batches, ms));
        }
    }
}

/// How many of `members` the node's rows have as members now.
pub(super) fn recognized(
    peer: &Peer,
    community: &CommunityId,
    members: &[PublicKey],
) -> Result<Vec<bool>> {
    let rows = peer.node.community_standing_rows(community)?;
    Ok(members
        .iter()
        .map(|m| rows.get(&m.to_string()).is_some_and(|row| is_member(row)))
        .collect())
}

/// The vouchers a node holds, and their signed bytes.
fn held(peer: &Peer, community: &CommunityId) -> Result<(usize, u64)> {
    let records = records_of(&peer.node, community)?;
    Ok(records
        .kinds
        .get(VOUCHER)
        .map_or((0, 0), |h| (h.records, h.bytes)))
}

fn secs(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

/// What a run found, with its report.
pub struct Outcome {
    pub report: String,
    /// Vouchers the chain signed.
    pub vouchers: usize,
    /// Members with standing at the end, by the generator's own count.
    pub expected: usize,
    /// Members the keeper recognizes at the end.
    pub keeper: usize,
    /// Members whose standing at the keeper differs from the generator's.
    pub differ: usize,
    /// The rounds the newcomer took to recognize everyone the keeper
    /// does, if it got there.
    pub rounds: Option<usize>,
    /// Members the newcomer recognizes when it stops.
    pub newcomer: usize,
}

/// One of the newcomer's rounds, for the report.
struct Round {
    took: Duration,
    vouchers: usize,
    recognized: usize,
}

/// Generates `plan`'s chain, has a keeper node take it in day by day, then
/// a newcomer derive it from the keeper's records. Writes `report.md` into
/// `dir`.
pub async fn run(dir: &Path, plan: &Plan) -> Result<Outcome> {
    // Every member's last vouchers are less than 20 days old at the end,
    // and valid for 30: for 10 days on nobody's standing lapses, so the
    // newcomer is held against what the keeper had at the end.
    ensure!(
        plan.max_rounds as i64 * ROUND_MS < 10 * DAY_MS,
        "the newcomer's rounds must end within 10 days, before the first voucher lapses"
    );
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = (osp_proto::clock::now_ms() / DAY_MS + 1) * DAY_MS;
    clock_to(t0);
    let began = Instant::now();
    let chain = chain(plan, t0)?;
    let generated = began.elapsed();
    let id = chain.community;
    let homes = dir.join("homes");
    let net = SimNet::new(plan.seed);
    let settings = SimSettings {
        community_disk_floor: 0,
        record_standing_events: true,
        own_community_rounds: false,
        ..SimSettings::default()
    };

    // The keeper: subscribed from the start, it takes each voucher in as
    // its time comes, and walks and derives at each day's end.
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
    let (mut intake, mut walking, mut deriving) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let (mut batches, mut walk_ms) = (0, 0);
    let mut next = 0;
    for day in 0..plan.days {
        let day_end = t0 + (day + 1) * DAY_MS;
        while let Some((at, voucher)) = chain.vouchers.get(next).filter(|(at, _)| *at < day_end) {
            clock_to(*at);
            let began = Instant::now();
            let answer = keeper.node.receive_community(voucher, None)?;
            intake += began.elapsed();
            if !matches!(answer, Received::Stored { .. }) {
                bail!("the keeper didn't store voucher {next}, of day {day}: {answer:?}");
            }
            next += 1;
        }
        clock_to(day_end);
        let began = Instant::now();
        let (b, ms) = walk_out(&keeper, &id)?;
        walking += began.elapsed();
        batches += b;
        walk_ms += ms;
        let began = Instant::now();
        keeper.node.community_standing_now(&id, &chain.members[0])?;
        deriving += began.elapsed();
    }
    let end = t0 + plan.days * DAY_MS;
    let at_keeper = recognized(&keeper, &id, &chain.members)?;
    let members = at_keeper.iter().filter(|&&m| m).count();
    let expected = chain.standing.iter().filter(|&&m| m).count();
    let differ = at_keeper
        .iter()
        .zip(&chain.standing)
        .filter(|(a, b)| a != b)
        .count();
    let (keeper_vouchers, keeper_bytes) = held(&keeper, &id)?;

    // The newcomer: subscribes now, and runs rounds until it recognizes
    // everyone the keeper does, has no voucher left to walk and has caught
    // up. The keeper runs its rounds beside it, as a member's node does.
    let newcomer = Peer::start(&homes, &net, "Newcomer", QUOTA_MB, settings).await?;
    newcomer
        .node
        .subscribe_community(&id, Some(keeper.media))
        .await
        .context("the newcomer subscribing")?;
    let mut rounds: Vec<Round> = Vec::new();
    let (mut new_batches, mut new_walk_ms) = (0, 0u64);
    let mut done = None;
    for r in 0..plan.max_rounds {
        clock_to(end + (r as i64 + 1) * ROUND_MS);
        if let Err(e) = keeper.node.pull_communities().await {
            tracing::debug!("the keeper's round: {e:#}");
        }
        keeper.node.take_standing_events();
        let began = Instant::now();
        if let Err(e) = newcomer.node.pull_communities().await {
            tracing::debug!("the newcomer's round: {e:#}");
        }
        let took = began.elapsed();
        let mut more = false;
        for l in newcomer.node.take_standing_events() {
            if let StandingEvent::Walked {
                more: left,
                took_ms,
                ..
            } = l.event
            {
                new_batches += 1;
                new_walk_ms += took_ms;
                more = left;
            }
        }
        let now = recognized(&newcomer, &id, &chain.members)?;
        let same = now == at_keeper;
        let caught_up = newcomer.node.community_subscriptions()?.iter().any(|s| {
            s.community == id && s.state == SubscriptionState::Active && s.catch_up.is_none()
        });
        rounds.push(Round {
            took,
            vouchers: held(&newcomer, &id)?.0,
            recognized: now.iter().filter(|&&m| m).count(),
        });
        if same && !more && caught_up {
            done = Some(r + 1);
            break;
        }
    }
    let (new_vouchers, new_bytes) = held(&newcomer, &id)?;

    // The report.
    let mut out = String::new();
    let _ = writeln!(out, "# Part 11: deriving {} members\n", plan.members);
    let _ = writeln!(
        out,
        "A generated community of {} members, {} of them founding members, over {} days: each member's first vouchers 3 days after joining, from {} members who hold standing then, each renewed every 20 days. Seed {}. On {} with {} cores: **the part asks for the ODROID M1S, and this is the machine the tool ran on.** Nothing here is marked.\n",
        plan.members,
        plan.founding,
        plan.days,
        plan.issuers,
        plan.seed,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, usize::from)
    );
    let _ = writeln!(out, "## The chain\n");
    let _ = writeln!(
        out,
        "- Vouchers signed: {}, {} bytes signed, {:.0} bytes each. Generating and signing them took {}.",
        chain.vouchers.len(),
        chain.bytes,
        chain.bytes as f64 / chain.vouchers.len().max(1) as f64,
        secs(generated)
    );
    let _ = writeln!(
        out,
        "- Members with two issuers' vouchers valid at day {}'s end, by the generator's own count: {expected} of {}.\n",
        plan.days - 1,
        plan.members
    );
    let _ = writeln!(out, "## Keeping up: a node subscribed from the start\n");
    let _ = writeln!(
        out,
        "The keeper took each voucher in as its time came, through the node's checking path, and at each day's end walked every voucher not yet decided and derived standing.\n"
    );
    let _ = writeln!(
        out,
        "- Taking the vouchers in: {} in all, {:.2} ms each.",
        secs(intake),
        intake.as_secs_f64() * 1000.0 / chain.vouchers.len().max(1) as f64
    );
    let _ = writeln!(
        out,
        "- Walking them: {} in all, in {batches} batches of up to 256 records ({walk_ms} ms by the node's own log).",
        secs(walking)
    );
    let _ = writeln!(
        out,
        "- Deriving standing, once a day: {} in all, {:.1} ms a day.",
        secs(deriving),
        deriving.as_secs_f64() * 1000.0 / plan.days.max(1) as f64
    );
    let _ = writeln!(
        out,
        "- At the end it holds {keeper_vouchers} of the vouchers ({keeper_bytes} bytes signed) and recognizes {members} of the {} as members.",
        plan.members
    );
    if differ == 0 {
        let _ = writeln!(
            out,
            "- That's the generator's own count, member for member.\n"
        );
    } else {
        let _ = writeln!(
            out,
            "- **{differ} members' standing at the keeper differs from the generator's own count.** The chain or the node's derivation is off, and the times below are of a community that isn't the one meant.\n"
        );
    }
    let _ = writeln!(out, "## From records alone: a node new to the community\n");
    let _ = writeln!(
        out,
        "The newcomer subscribed at day {}'s start through the keeper and ran its own rounds: fetching the records, walking each voucher's basis back to the founding record, a batch of up to 256 records a round, and deriving each identity's standing.\n",
        plan.days
    );
    let total: Duration = rounds.iter().map(|r| r.took).sum();
    let longest = rounds.iter().map(|r| r.took).max().unwrap_or_default();
    match done {
        Some(n) => {
            let _ = writeln!(
                out,
                "- It recognized every member the keeper does, with nothing left to walk and caught up, after **{n} rounds**: {} of its node's time in all, the longest round {}.",
                secs(total),
                secs(longest)
            );
            let _ = writeln!(
                out,
                "- A node runs a round every 3 minutes, so that's {:.1} hours from subscribing, whatever the machine, unless its rounds take longer than that.",
                n as f64 * ROUND_MS as f64 / 3_600_000.0
            );
        }
        None => {
            let _ = writeln!(
                out,
                "- **It hadn't got there after {} rounds**, the most it was given: {} of its node's time, the longest round {}. It recognized {} of the keeper's {members}.",
                rounds.len(),
                secs(total),
                secs(longest),
                rounds.last().map_or(0, |r| r.recognized)
            );
        }
    }
    let _ = writeln!(
        out,
        "- Walks: {new_batches} batches, {new_walk_ms} ms by the node's own log."
    );
    let _ = writeln!(
        out,
        "- It holds {new_vouchers} vouchers ({new_bytes} bytes signed); the keeper holds {keeper_vouchers} of the {} signed. A node lets a voucher go 60 days after its date once no record it holds names it, and doesn't take one like that in.\n",
        chain.vouchers.len()
    );
    let _ = writeln!(
        out,
        "| After round | Vouchers held | Members recognized | The round took |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    // Every round of a short run; of a long one, about 20 evenly spaced
    // and the last.
    let step = rounds.len().div_ceil(20).max(1);
    for (i, r) in rounds.iter().enumerate() {
        if (i + 1).is_multiple_of(step) || i + 1 == rounds.len() {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                i + 1,
                r.vouchers,
                r.recognized,
                secs(r.took)
            );
        }
    }
    std::fs::write(dir.join("report.md"), &out)?;
    Ok(Outcome {
        report: out,
        vouchers: chain.vouchers.len(),
        expected,
        keeper: members,
        differ,
        rounds: done,
        newcomer: rounds.last().map_or(0, |r| r.recognized),
    })
}

#[cfg(test)]
mod tests {
    use osp_proto::standing::{VoucherFacts, admitted, valid_at};

    use super::*;

    const T0: i64 = 20_000 * DAY_MS;

    fn small() -> Plan {
        Plan {
            members: 40,
            founding: 6,
            days: 70,
            issuers: 3,
            seed: 11,
            max_rounds: 10,
        }
    }

    fn facts(chain: &Chain) -> Vec<VoucherFacts> {
        chain
            .vouchers
            .iter()
            .map(|(at, v)| {
                let Ok(Payload::Community(record)) = v.verify() else {
                    panic!("a voucher that doesn't verify");
                };
                let f = VoucherFacts::of(v.id(), &record).expect("a voucher");
                assert_eq!(f.published_ms, *at);
                f
            })
            .collect()
    }

    #[test]
    fn a_seed_gives_the_same_chain_and_everyone_holds_standing_at_the_end() {
        let (a, b) = (chain(&small(), T0).unwrap(), chain(&small(), T0).unwrap());
        assert_eq!(a.community, b.community);
        assert_eq!(
            a.vouchers.iter().map(|(_, v)| v.id()).collect::<Vec<_>>(),
            b.vouchers.iter().map(|(_, v)| v.id()).collect::<Vec<_>>()
        );
        assert_eq!(a.members.len(), 40);
        assert!(a.standing.iter().all(|&m| m), "{:?}", a.standing);
        // Oldest first, no two at one time.
        assert!(a.vouchers.windows(2).all(|w| w[0].0 < w[1].0));
        // The last member joins on day 34 and is vouched for on days 37
        // and 57, by 3 members each time. The founding members have theirs
        // on days 3, 23, 43 and 63.
        let f = facts(&a);
        let last = a.members[39];
        assert_eq!(f.iter().filter(|v| v.subject == last).count(), 6);
        let first = a.members[0];
        assert_eq!(f.iter().filter(|v| v.subject == first).count(), 12);
    }

    #[test]
    fn every_voucher_is_one_an_honest_node_could_have_signed() {
        let plan = small();
        let chain = chain(&plan, T0).unwrap();
        let f = facts(&chain);
        let by_id: BTreeMap<ObjectId, &VoucherFacts> = f.iter().map(|v| (v.id, v)).collect();
        // One voucher a period for each issuer and subject: none displaced.
        assert_eq!(admitted(&f).len(), f.len());
        for v in &f {
            assert_ne!(v.issuer, v.subject);
            match &v.basis {
                IssuerBasis::Founding => {
                    let m = chain.members.iter().position(|m| *m == v.issuer).unwrap();
                    assert!(m < plan.founding, "only a founding member names founding");
                    assert!(v.published_ms < founding_until(&chain.community, &v.issuer, T0));
                }
                IssuerBasis::Vouchers { vouchers } => {
                    assert!((MIN_ISSUERS..=MAX_BASIS).contains(&vouchers.len()));
                    let named: Vec<&&VoucherFacts> = vouchers.iter().map(|id| &by_id[id]).collect();
                    // Each is for the issuer, strictly earlier, valid then,
                    // and no issuer is named twice.
                    for n in &named {
                        assert_eq!(n.subject, v.issuer);
                        assert!(n.published_ms < v.published_ms);
                        assert!(valid_at(n.published_ms, v.published_ms));
                    }
                    let issuers: std::collections::BTreeSet<_> =
                        named.iter().map(|n| n.issuer).collect();
                    assert_eq!(issuers.len(), named.len());
                    // The most recent first.
                    assert!(
                        named
                            .windows(2)
                            .all(|w| w[0].published_ms > w[1].published_ms)
                    );
                }
            }
        }
        // A renewal comes 20 days after the voucher it renews, from the
        // same issuer for the same subject.
        let mut renewals = 0;
        for (_, signed) in &chain.vouchers {
            let Ok(Payload::Community(record)) = signed.verify() else {
                unreachable!();
            };
            let CommunityBody::MembershipVoucher(body) = &record.body else {
                unreachable!();
            };
            if let Some(before) = body.renews {
                renewals += 1;
                let (was, is) = (by_id[&before], by_id[&signed.id()]);
                assert_eq!((was.issuer, was.subject), (is.issuer, is.subject));
                let apart = is.published_ms - was.published_ms;
                assert!(
                    (apart - RENEW_AFTER_MS).abs() < DAY_MS,
                    "{} days apart",
                    apart / DAY_MS
                );
            }
        }
        assert!(renewals > 0);
    }

    #[test]
    fn a_plan_that_cant_be_generated_says_why() {
        let few = Plan {
            founding: 3,
            ..small()
        };
        assert!(
            chain(&few, T0)
                .err()
                .is_some_and(|e| e.to_string().contains("more founding members"))
        );
    }
}
