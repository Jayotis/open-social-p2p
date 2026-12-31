//! A flood against a community's talk, at the size ADR 0049 names for its
//! fourth aim, on the simulated network with real nodes.
//!
//! Alice, Kim and Jimmy are Gardeners' founding members, and say a great
//! deal under Alice's post. Jo's node has room for all of it and a little
//! more. Then its one other peer, Mallory's, lists a discussion nobody
//! wrote by hand (`Flood`):
//!
//! - a chain of reactions 2,000 deep, of which it lists the deepest 300;
//! - one identity's 1,000 reactions under the post;
//! - 1,000 identities' reactions, 10 each, under Kim's first reply;
//! - 5,000 reactions under one reply, Kim's again.
//!
//! Every one is properly signed, by a newcomer with a declaration, and
//! dated today: the most the rules let anyone write without a voucher.
//! Mallory's peer is an endpoint the test runs. It lists them with their
//! true authors and dates, sends each with its text when asked, and
//! passes everything else on to Alice's node.
//!
//! What the test holds Jo's node to, round after round:
//!
//! - **A pull is bounded.** No more than 10 pages of lists and 10 of
//!   paths, whatever is on offer.
//! - **What waits is bounded.** The chain can't be taken from its deep
//!   end, so its records wait: never more than 200 for the community.
//! - **A day's limit holds.** No identity has more than 10 reactions of
//!   one day on Jo's node.
//! - **The community stays whole.** Its subscription is active, its
//!   placement confirmed, no pull fails.
//! - **Newcomers keep to their tenth once members want the room.** The
//!   members say more than Jo's node has room for. The flood's replies
//!   go first, down to a tenth of discussion's half, and only then the
//!   members' oldest.
//! - **The room is kept.** After every round of the flood no member's
//!   reply is away, the community's records are within its room, and it
//!   isn't marked behind: nothing essential was passed over.
//! - **The list ends.** Mallory's list is read to its end within the
//!   rounds given, and what Jo's node fetched is no more than twice what
//!   was on offer.
//!
//! And a scale test in the way of ADR 0052: the whole of it runs twice,
//! once with a tenth of the flood and once with all of it. When Mallory's
//! peer has gone quiet, a round with nothing new costs Jo's database the
//! same after either, statement by statement.
//!
//! # What it found
//!
//! Four things the rules of ADR 0049's 6.0d say don't happen, on a node
//! whose room is small and nearly full of members' talk: a member's
//! reply away for a few rounds, the community over its room while
//! records waited, the community marked behind, and a list that didn't
//! end. They were kept here as known exceptions until their causes were
//! corrected (ADR 0049, "Room, clarified"), and are the last two marks
//! above now, asserted as written.
//!
//! The clock is moved here, so this file holds one test. Beside it there is
//! a measurement, run on request and by itself: what a flood costs a node
//! whose room is gone.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/flood.rs"]
mod flood;
#[path = "support/replies.rs"]
mod replies;

use std::{
    collections::{BTreeMap, HashMap},
    sync::atomic::Ordering,
};

use discussion::{MINUTE, media, now, pass, start};
use flood::{Flood, Mallory};
use osp_node::{Node, StatementCost, simnet::SimNet};
use osp_proto::{
    CommunityId, ObjectId, PublicKey,
    community::thread_id,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};
use replies::*;

const KB: u64 = 1000;

/// What Jo's node has for its communities.
const ROOM: u64 = 800 * KB;

/// The rounds counted with nothing new.
const ROUNDS: u64 = 10;

/// The rounds the flood is given, five minutes apart.
const FLOOD_ROUNDS: usize = 20;

/// How a statement starts that debug builds run to check kept totals
/// against a whole read of their rows: not a round's own work
/// (`osp_sim::standing::scale::CHECK`).
const CHECK: &str = "/* check */";

impl Flood {
    /// The flood, a `tenth` of it or all: every reaction dated in the
    /// eight minutes from now, after everything the members said, 20
    /// milliseconds apart. Mallory's peer lists none of it until those
    /// have passed.
    ///
    /// `under` is the member's reply the crowd and the wide tree answer.
    fn drawn_later(community: CommunityId, post: ObjectId, under: ObjectId, tenth: bool) -> Flood {
        let scale = if tenth { 10 } else { 1 };
        let thread = thread_id(&community, &post);
        let mut flood = Flood::default();
        let start = now();
        let declared = start - 1000;
        let mut at = start;
        let mut tick = || {
            at += 20;
            at
        };

        // A chain 2,000 deep: each identity's ten under the last. The
        // list gives its deepest 300 and none of what they hang from.
        let from = flood.all.len();
        let mut above = None;
        for _ in 0..200 / scale {
            let who = flood.stranger(community, declared);
            for _ in 0..10 {
                above = Some(flood.reacts(&who, community, thread, above, tick()));
            }
        }
        flood.unlisted = from..flood.all.len() - 300 / scale;
        // One identity's 1,000, under the post.
        let one = flood.stranger(community, declared);
        flood.one = Some(one.key.public());
        for _ in 0..1_000 / scale {
            flood.reacts(&one, community, thread, None, tick());
        }
        // 1,000 identities' reactions, ten each.
        for _ in 0..1_000 / scale {
            let who = flood.stranger(community, declared);
            for _ in 0..10 {
                flood.reacts(&who, community, thread, Some(under), tick());
            }
        }
        // 5,000 under one reply.
        for _ in 0..500 / scale {
            let who = flood.stranger(community, declared);
            for _ in 0..10 {
                flood.reacts(&who, community, thread, Some(under), tick());
            }
        }
        assert!(at < now() + 8 * MINUTE);
        flood
    }
}

/// `people` identities' reactions from now on, ten each and 20 milliseconds
/// apart, all under `under`.
fn crowd(community: CommunityId, post: ObjectId, under: ObjectId, people: usize) -> Flood {
    let thread = thread_id(&community, &post);
    let mut flood = Flood::default();
    let mut at = now();
    let declared = at - 1000;
    for _ in 0..people {
        let who = flood.stranger(community, declared);
        for _ in 0..10 {
            at += 20;
            flood.reacts(&who, community, thread, Some(under), at);
        }
    }
    flood
}

/// Whether `node` shows `post`'s placement in `community` as confirmed.
async fn placed(node: &Node, community: CommunityId, post: ObjectId) -> bool {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements { placements, .. } => placements.iter().any(|p| p.confirmed),
        other => panic!("{other:?}"),
    }
}

fn state(node: &Node, community: &CommunityId) -> SubscriptionState {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("subscribed")
        .state
}

/// What Jo's node holds of the flood.
struct Kept {
    replies: usize,
    bytes: u64,
    /// The most reactions of one identity.
    most_of_one: usize,
    /// Those of the identity that signed 1,000.
    of_the_one: usize,
}

fn kept(jo: &Node, flood: &Flood) -> Kept {
    let mut by: HashMap<PublicKey, usize> = HashMap::new();
    let (mut replies, mut bytes) = (0, 0);
    for drop in &flood.all {
        if jo.community_stored(&drop.reply.id()).unwrap() {
            replies += 1;
            bytes += Flood::bytes(drop);
            *by.entry(drop.reply.signer()).or_default() += 1;
        }
    }
    Kept {
        replies,
        bytes,
        most_of_one: by.values().copied().max().unwrap_or(0),
        of_the_one: flood.one.and_then(|one| by.get(&one).copied()).unwrap_or(0),
    }
}

/// What a round with nothing new cost Jo's database, a statement at a
/// time, and what the flood came to on the way.
struct Outcome {
    statements: BTreeMap<String, StatementCost>,
    /// Steps a round over every statement, before the flood and after.
    before: u64,
    after: u64,
    offered: usize,
    pulls: usize,
    fetched: usize,
    most_waiting: u64,
    kept: usize,
}

/// `ROUNDS` rounds of Jo's node with nothing new, a minute apart: each
/// statement's cost, less what debug builds check.
async fn idle(jo: &Node) -> BTreeMap<String, StatementCost> {
    jo.count_statements(true).unwrap();
    for _ in 0..ROUNDS {
        pass(MINUTE);
        let pulled = jo.pull_communities().await.unwrap();
        assert_eq!(
            (pulled.failed, pulled.stored),
            (0, 0),
            "a round with nothing new: {pulled:?}"
        );
    }
    let taken = jo.take_statements();
    jo.count_statements(false).unwrap();
    // An author of posts is kept in one of two tables, by whether her
    // profile has come, and a round's upkeep runs the same statement
    // over each (`prune_community_authors`). Which she's in when the
    // rounds are counted isn't the flood's doing, and the cost of
    // finding a post of hers went from one statement to the other
    // between runs, 45 steps of it. The two are counted as one.
    let mut statements = BTreeMap::<String, StatementCost>::new();
    for (sql, cost) in taken {
        if sql.starts_with(CHECK) {
            continue;
        }
        let one = statements
            .entry(sql.replace("community_author_asks", "community_authors"))
            .or_default();
        one.runs += cost.runs;
        one.steps += cost.steps;
        one.scanned += cost.scanned;
    }
    statements
}

fn steps_a_round(statements: &BTreeMap<String, StatementCost>) -> u64 {
    statements.values().map(|c| c.steps).sum::<u64>() / ROUNDS
}

/// The whole of it, with a tenth of the flood or all (module docs).
async fn flooded(seed: u64, tenth: bool) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(seed);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;
    let alices = media(&alice).await;

    // Jo's node subscribes before anyone speaks, so what it holds now is
    // the community's records without talk.
    jo.set_community_quota(ROOM).await.unwrap();
    jo.subscribe_community(&community, Some(alices))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;
    assert!(placed(&jo, community, tomatoes).await);
    let quiet = jo.community_record_bytes(&community).unwrap().0;
    // A tenth of discussion's half: what newcomers are sure of.
    let newcomers_sure = (ROOM - quiet) / 2 / 10;

    // A hundred and twenty replies of nearly 4,000 bytes, a second apart:
    // well over discussion's half, in room no file wants.
    let filler = "and another thing about tomatoes ".repeat(118);
    let members = [(&alice, "Alice"), (&kim, "Kim"), (&jimmy, "Jimmy")];
    let mut said = Vec::new();
    let mut n = 0;
    let mut say_more = async |said: &mut Vec<ObjectId>, times: usize| {
        for _ in 0..times {
            for (node, name) in members {
                let text = format!("{n:03} from {name}: {filler}");
                said.push(reply(node, community, tomatoes, None, &text).await);
                pass(1000);
            }
            n += 1;
        }
        hears(&alice, community, &[&kim, &jimmy]).await;
    };
    say_more(&mut said, 40).await;
    let kims_first = said[1];
    hears(&jo, community, &[&alice]).await;
    let holds = async |said: &[ObjectId]| -> Vec<usize> {
        let thread = thread(&jo, community, tomatoes).await;
        (0..said.len())
            .filter(|n| {
                thread
                    .iter()
                    .any(|r| r.reply == said[*n] && r.text.is_some())
            })
            .collect()
    };
    assert_eq!(holds(&said).await.len(), 120, "all the members said");
    // How far over its room the community is, and whether it's marked
    // behind: neither, by the rules.
    let room = |when: &str| -> (u64, bool) {
        assert_eq!(state(&jo, &community), SubscriptionState::Active, "{when}");
        let bytes = jo.community_record_bytes(&community).unwrap().0;
        (
            bytes.saturating_sub(ROOM),
            jo.community_behind(&community).unwrap(),
        )
    };
    assert_eq!(room("before the flood"), (0, false));

    // Mallory's peer, which Jo's node comes to know as it knows Alice's,
    // listing nothing yet: ten rounds with nothing new.
    let flood = Flood::drawn_later(community, tomatoes, kims_first, tenth);
    let (_router, mallory) = Mallory::spawn(&net, alices, flood).await;
    let offered = mallory.offered();
    ok(
        &jo,
        ClientRequest::CommunityContact {
            community,
            endpoint: mallory.id(),
        },
    )
    .await;
    let before = idle(&jo).await;
    assert!(mallory.asked("ids") > 0, "its rounds pull from Mallory's");

    // The flood: rounds five minutes apart, until one is listed nothing.
    mallory.open.store(true, Ordering::SeqCst);
    let (mut rounds, mut fetched, mut most_waiting) = (0, 0, 0);
    let mut ended = false;
    while rounds < FLOOD_ROUNDS {
        let pulled = jo.pull_communities().await.unwrap();
        rounds += 1;
        fetched += pulled.fetched;
        let when = format!("round {rounds} of the flood");
        // A pull is bounded, whatever is on offer.
        let (lists, paths) = (mallory.asked("ids"), mallory.asked("path"));
        assert!(
            lists <= 10 && paths <= 10,
            "{when}: {lists} lists, {paths} paths"
        );
        assert_eq!(
            (pulled.failed, pulled.false_hints),
            (0, 0),
            "{when}: {pulled:?}"
        );
        // What waits is bounded.
        let waiting = discussion::rows(&jo, "community_pending");
        most_waiting = most_waiting.max(waiting);
        assert!(waiting <= 200, "{when}: {waiting} waiting");
        // A day's limit holds.
        let k = kept(&jo, &mallory.flood);
        assert!(k.most_of_one <= 10 && k.of_the_one <= 10, "{when}");
        // The community stays whole.
        assert!(placed(&jo, community, tomatoes).await, "{when}");
        // The room is kept: no member's reply away, nothing over the
        // room, nothing essential passed over.
        assert_eq!(holds(&said).await.len(), 120, "{when}: members' replies");
        assert_eq!(room(&when), (0, false), "{when}: over its room, behind");
        ended = pulled.listed == 0;
        if ended {
            break;
        }
        pass(5 * MINUTE);
    }
    let pulls = rounds;
    // The list ends, and nothing of it is fetched round after round.
    assert!(ended, "the list hadn't ended after {pulls} rounds");
    assert!(
        fetched <= 2 * offered,
        "{fetched} fetched of {offered} on offer"
    );
    // Every member's reply is there when the flood's rounds are over, and
    // the room is full of the flood: more of it than newcomers are sure of.
    assert_eq!(holds(&said).await.len(), 120);
    let k = kept(&jo, &mallory.flood);
    assert!(
        k.bytes > newcomers_sure,
        "the flood holds {} bytes; newcomers are sure of {newcomers_sure}",
        k.bytes
    );
    let kept_of_flood = k.replies;
    // Mallory's peer goes quiet.
    mallory.open.store(false, Ordering::SeqCst);

    // The members want the room: 60 more replies, more than it has. The
    // flood's go first, down to what newcomers are sure of; then the
    // members' oldest, for the members' newest.
    say_more(&mut said, 20).await;
    hears(&jo, community, &[&alice]).await;
    assert_eq!(room("after the members said more").0, 0);
    let here = holds(&said).await;
    let k = kept(&jo, &mallory.flood);
    // One reaction of slack: the last to fit.
    let one = Flood::bytes(&mallory.flood.all[0]);
    assert!(
        k.bytes <= newcomers_sure + one,
        "the flood holds {} bytes; newcomers are sure of {newcomers_sure}",
        k.bytes
    );
    assert!(
        here.len() < said.len(),
        "the room is full of the members' talk"
    );
    // Kim's first reply is no tip while the flood's are under it: it
    // stays, and the rest held are the members' newest.
    assert_eq!(here[0], 1, "Kim's first, which the flood answers");
    let newest: Vec<usize> = (said.len() + 1 - here.len()..said.len()).collect();
    assert_eq!(here[1..], newest, "the members' newest are the ones held");

    // What waited has waited out its 20 minutes; then rounds with
    // nothing new.
    pass(21 * MINUTE);
    jo.pull_communities().await.unwrap();
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    assert_eq!(discussion::rows(&jo, "community_pending"), 0);
    let after = idle(&jo).await;
    assert_eq!(room("at the end"), (0, false));

    Outcome {
        before: steps_a_round(&before),
        after: steps_a_round(&after),
        statements: after,
        offered,
        pulls,
        fetched,
        most_waiting,
        kept: kept_of_flood,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_at_full_size_is_bounded_and_costs_a_round_nothing_more() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    // Midday, so everything here is dated on one day.
    osp_proto::clock::to_next_midday();
    let small = flooded(661, true).await;
    osp_proto::clock::to_next_midday();
    let full = flooded(662, false).await;
    for (name, o) in [("a tenth", &small), ("all", &full)] {
        eprintln!(
            "{name}: {} offered in {} rounds, {} fetched, {} waiting at most, {} held when it \
             went quiet; steps a round with nothing new: {} before, {} after",
            o.offered, o.pulls, o.fetched, o.most_waiting, o.kept, o.before, o.after
        );
    }
    assert_eq!((small.offered, full.offered), (1_630, 16_300));
    // The chain can't be taken from its deep end at full size: its
    // records wait, and `flooded` held them to the bound.
    assert!(full.most_waiting > 100, "{} waited", full.most_waiting);

    // A round with nothing new costs the same after a tenth of the flood
    // and after all of it. A tenth more, and 40 steps a round: a statement
    // that looks one more row up isn't reading what the flood left.
    let grew: Vec<String> = full
        .statements
        .iter()
        .filter_map(|(sql, cost)| {
            let before = small.statements.get(sql).map_or(0, |c| c.steps) / ROUNDS;
            let after = cost.steps / ROUNDS;
            (after > before + before / 10 + 40)
                .then(|| format!("{before} -> {after} steps a round: {sql}"))
        })
        .collect();
    assert!(
        grew.is_empty(),
        "statements that cost more after the whole flood than after a tenth of it:\n{}",
        grew.join("\n")
    );
    assert!(
        full.after <= small.after + small.after / 10,
        "{} steps a round after a tenth of the flood, {} after all of it",
        small.after,
        full.after
    );
}

/// The formal round's first world missed its mark on rounds (2026-12-31):
/// nodes whose room was gone took up to 205 seconds over a flood that a
/// node with room took in 21. This is that flood on one node with nothing
/// beside it: a thousand identities' 10,000 reactions fill its room, and
/// then five hundred others' 5,000 come, and nearly each lets one of those
/// go. With `OSP_STATEMENTS`, which takes time of its own, it says what
/// the database spent its steps on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement: prints a table"]
async fn what_a_flood_costs_a_full_node() {
    /// Room for the crowd's reactions and little more.
    const FULL: u64 = 10_000 * KB;
    println!(
        "| Jo's room | Replies held before | The round took | Records it stored | Replies that \
         gave way |"
    );
    println!("|---|---:|---:|---:|---:|");
    for (name, quota) in [("room for all of it", 100_000 * KB), ("full", FULL)] {
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(20261231);
        let alice = start(dir.path(), &net, "Alice").await;
        let kim = start(dir.path(), &net, "Kim").await;
        let jimmy = start(dir.path(), &net, "Jimmy").await;
        let jo = start(dir.path(), &net, "Jo").await;
        let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;
        let alices = media(&alice).await;
        jo.set_community_quota(quota).await.unwrap();
        jo.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        let kims = reply(&kim, community, tomatoes, None, "Mine are red").await;
        hears(&alice, community, &[&kim]).await;
        hears(&jo, community, &[&alice, &alice]).await;
        let comes = async |people: usize| -> (f64, usize, u64) {
            let flood = crowd(community, tomatoes, kims, people);
            pass(people as i64 * 10 * 20 + MINUTE);
            let (_router, mallory) = Mallory::spawn(&net, alices, flood).await;
            mallory.opens();
            let contact = ClientRequest::CommunityContact {
                community,
                endpoint: mallory.id(),
            };
            ok(&jo, contact).await;
            // The round that brings most of it, and those that bring the
            // rest.
            let began = std::time::Instant::now();
            let first = jo.pull_communities().await.unwrap();
            let took = began.elapsed().as_secs_f64();
            let holds = discussion::rows(&jo, "community_replies");
            for _ in 0..FLOOD_ROUNDS {
                pass(5 * MINUTE);
                if jo.pull_communities().await.unwrap().stored == 0 {
                    break;
                }
            }
            (took, first.stored, holds)
        };
        comes(1_000).await;
        let had = discussion::rows(&jo, "community_replies");
        let counted = std::env::var_os("OSP_STATEMENTS").is_some();
        jo.count_statements(counted).unwrap();
        let (took, stored, holds) = comes(500).await;
        if counted {
            let all = jo.take_statements();
            let mut dear: Vec<_> = all.iter().filter(|(s, _)| !s.starts_with(CHECK)).collect();
            dear.sort_by_key(|(_, cost)| std::cmp::Reverse(cost.steps));
            for (sql, cost) in dear.into_iter().take(12) {
                let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
                let short: String = sql.chars().take(110).collect();
                eprintln!(
                    "  {:>11} steps in {:>6} runs: {short}",
                    cost.steps, cost.runs
                );
            }
        }
        // Its declarations come with them, one for each ten.
        let came = stored as u64 * 10 / 11;
        println!(
            "| {name} | {had} | {took:.1} s | {stored} | {} |",
            had + came - holds
        );
        for node in [alice, kim, jimmy, jo] {
            node.shutdown().await.unwrap();
        }
    }
}
