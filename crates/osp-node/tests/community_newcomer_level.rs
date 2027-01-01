//! A newcomer's reply that gave way isn't fetched again while the room is
//! as it was (ADR 0049, 6.0d and 6.0f, amended 2026-12-30), on real nodes
//! over the simulated network.
//!
//! Jo's node has room for a few hundred reactions, and Mallory floods a
//! thread with more than that under many identities. Who comes in and who
//! goes are decided by one order there: of whichever newcomer holds the
//! most, the oldest goes, and only for a reply that's newer or somebody
//! else's. The node asks its store by that order before it fetches what a
//! peer lists, so what went for the flood isn't fetched again from the
//! next list, and the next, for as long as nothing changes.
//!
//! Everything is counted from the node's own log of what came to it.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/flood.rs"]
mod flood;
#[path = "support/replies.rs"]
mod replies;

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use discussion::{DAY, MINUTE, delete, media, note, now, rows, sign, start, write};
use flood::{Drop, Flood, Hints, Mallory, Stranger, forged};
use iroh::{EndpointId, protocol::Router};
use osp_node::{
    Node, SimSettings,
    community::{AskedAs, CameAs, StandingEvent},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, PublicKey, SecretKey, SignedObject,
    closing::ThreadClosure,
    community::{CommunityDelete, Scope, ThreadId, thread_id},
    placement::{PlacementWithdrawal, Receipt},
    rpc::{ClientRequest, ClientResponse},
    sponsorship::{Sponsorship, WriterBasis},
    standing::{IssuerBasis, MembershipVoucher, POLICY},
};
use replies::*;

/// Gardeners on the nodes of three of its founding members, with Alice's
/// thread open in it, and Jo's node, which subscribes. Gail is a founder
/// and a founding member too, and Hal and Ida are founding members, whose
/// keys the test holds.
struct Garden {
    net: SimNet,
    alice: Node,
    kim: Node,
    jimmy: Node,
    jo: Node,
    gail: SecretKey,
    hal: SecretKey,
    ida: SecretKey,
    community: CommunityId,
    tomatoes: ObjectId,
}

/// About what a reaction takes of a node's room.
const REACTION: u64 = 900;

impl Garden {
    async fn planted(dir: &Path, seed: u64) -> Garden {
        let net = SimNet::new(seed);
        let alice = start(dir, &net, "Alice").await;
        let kim = start(dir, &net, "Kim").await;
        let jimmy = start(dir, &net, "Jimmy").await;
        let jo = start(dir, &net, "Jo").await;
        let [gail, hal, ida] = [0; 3].map(|_| SecretKey::generate());
        let founders = [gail.public()];
        let others = [&gail, &hal, &ida].map(|k| k.public());
        let (community, tomatoes) = open_thread_by(&alice, &kim, &jimmy, &founders, &others).await;
        jo.subscribe_community(&community, Some(media(&alice).await))
            .await
            .unwrap();
        hears(&jo, community, &[&alice, &alice]).await;
        Garden {
            net,
            alice,
            kim,
            jimmy,
            jo,
            gail,
            hal,
            ida,
            community,
            tomatoes,
        }
    }

    fn thread(&self) -> ThreadId {
        thread_id(&self.community, &self.tomatoes)
    }

    /// Alice's placement of her post.
    async fn placed(&self) -> ObjectId {
        let asked = ClientRequest::CommunityPlacements {
            community: self.community,
            post: self.tomatoes,
        };
        match self.alice.handle(asked).await {
            ClientResponse::Placements { placements, .. } => placements[0].placement,
            other => panic!("{other:?}"),
        }
    }

    /// Jo's node gets room for `replies` reactions beside what it holds,
    /// and a round to give it out in.
    async fn has_room_for(&self, replies: u64) {
        let beside = self.jo.community_record_bytes(&self.community).unwrap().0;
        let room = beside + replies * REACTION;
        self.jo.set_community_quota(room).await.unwrap();
        self.jo.pull_communities().await.unwrap();
        self.jo.take_standing_events();
    }

    /// Jo gives it room for `replies` more reactions than it holds now.
    async fn more_room(&self, replies: u64) {
        let held = self.jo.community_record_bytes(&self.community).unwrap().0;
        let room = held + replies * REACTION;
        self.jo.set_community_quota(room).await.unwrap();
    }

    /// Jo's node stops, and starts again.
    async fn jo_starts_again(mut self, dir: &Path) -> Garden {
        self.jo.shutdown().await.unwrap();
        let sim = SimSettings {
            network: Some(self.net.link(Link::default())),
            record_standing_events: true,
            ..SimSettings::default()
        };
        self.jo = Node::spawn_sim(&dir.join("jo"), sim).await.unwrap();
        self
    }

    /// Mallory's peer, with `flood` in its list from now on.
    async fn mallory(&self, flood: Flood) -> (Router, Mallory) {
        let behind = media(&self.alice).await;
        let (router, mallory) = Mallory::spawn(&self.net, behind, flood).await;
        mallory.opens();
        (router, mallory)
    }

    /// Gail and Hal vouch for `subject` at `at`.
    fn vouchers_for(&self, subject: &PublicKey, at: i64) -> [SignedObject; 2] {
        self.vouchers_by([&self.gail, &self.hal], subject, at)
    }

    /// Two who say they're founding members vouch for `subject` at `at`.
    fn vouchers_by(&self, by: [&SecretKey; 2], subject: &PublicKey, at: i64) -> [SignedObject; 2] {
        by.map(|by| {
            let voucher = MembershipVoucher {
                subject: *subject,
                renews: None,
                issuer_basis: IssuerBasis::Founding,
                policy: POLICY,
            };
            let body = CommunityBody::MembershipVoucher(voucher);
            sign(by, Some(self.community), body, at)
        })
    }

    /// The same, and Alice's node has it. The basis a reply of theirs
    /// stands on from then on.
    fn vouched_for(&self, subject: &PublicKey, at: i64) -> Option<IssuerBasis> {
        let vouchers = self.vouchers_for(subject, at).map(|voucher| {
            write(&self.alice, &voucher);
            voucher.id()
        });
        // It serves them once it has walked them itself.
        self.alice.walk_community_vouchers(&self.community).unwrap();
        Some(IssuerBasis::Vouchers {
            vouchers: vouchers.into(),
        })
    }

    /// Jo's rounds may pull from `peer` as well, from now on.
    async fn meets(&self, peer: EndpointId) {
        let contact = ClientRequest::CommunityContact {
            community: self.community,
            endpoint: peer,
        };
        ok(&self.jo, contact).await;
    }
}

/// `people` identities' reactions under the post, ten each, a second
/// apart in the last hour: the first of each, then the second, and so on.
fn crowd(garden: &Garden, people: usize) -> Flood {
    let mut flood = Flood::default();
    let from = now() - 60 * MINUTE;
    let who: Vec<_> = (0..people)
        .map(|_| flood.stranger(garden.community, from - 1000))
        .collect();
    let mut at = from;
    for _ in 0..10 {
        for by in &who {
            at += 1000;
            flood.reacts(by, garden.community, garden.thread(), None, at);
        }
    }
    flood
}

/// One reaction each by `people` identities, a second apart in the last
/// hour.
fn one_each(garden: &Garden, people: usize) -> Flood {
    let mut flood = Flood::default();
    let from = now() - 60 * MINUTE;
    for n in 0..people {
        let by = flood.stranger(garden.community, from - 1000);
        let at = from + 1000 * n as i64;
        flood.reacts(&by, garden.community, garden.thread(), None, at);
    }
    flood
}

/// Ned's ten replies, each under the one before, said before anything of
/// a [`crowd`]; and that crowd after them. Gives the chain from the top.
fn chain_and_crowd(garden: &Garden, people: usize) -> (Vec<ObjectId>, Flood) {
    let mut neds = Flood::default();
    let from = now() - 120 * MINUTE;
    let ned = neds.stranger(garden.community, from - 1000);
    let mut chain: Vec<ObjectId> = Vec::new();
    for n in 0..10 {
        let under = chain.last().copied();
        let at = from + n * 1000;
        chain.push(neds.reacts(&ned, garden.community, garden.thread(), under, at));
    }
    (chain, neds.and(&crowd(garden, people)))
}

/// One identity's reactions under the post, ten a day for `days` days up
/// to yesterday.
fn one_who_floods(garden: &Garden, days: i64) -> Flood {
    let mut flood = Flood::default();
    let from = now() - (days + 1) * DAY;
    let by = flood.stranger(garden.community, from - 1000);
    for day in 0..days {
        for n in 0..10 {
            let at = from + day * DAY + n * 1000;
            flood.reacts(&by, garden.community, garden.thread(), None, at);
        }
    }
    flood
}

/// What became of one reply on a node.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Came {
    /// How often a peer sent it.
    times: usize,
    /// How often it was stored, at once or after it waited.
    stored: usize,
    /// How often it found no room.
    refused: usize,
}

/// What a node's log says since it was last read.
#[derive(Debug, Default)]
struct Seen {
    /// What became of each of the flood's replies that came.
    replies: HashMap<ObjectId, Came>,
    /// Of the flood's, those passed by in a list without being fetched,
    /// each with why.
    passed: Vec<(ObjectId, String)>,
    /// Every record that was asked for as an entry of a peer's list.
    from_lists: HashSet<ObjectId>,
    /// The peers whose lists are read again from their start, there being
    /// room.
    again: Vec<EndpointId>,
    /// The peers that sent something the node counts as bad data.
    bad: Vec<EndpointId>,
}

fn seen(node: &Node, flood: &Flood) -> Seen {
    let mut seen = Seen::default();
    // What the node had in hand while it read a page: of each the log says
    // what became of it.
    let mut in_hand: HashSet<ObjectId> = HashSet::new();
    for line in node.take_standing_events() {
        let (id, came_as, sent) = match line.event {
            StandingEvent::Came {
                id, came_as, peer, ..
            } => {
                if let CameAs::Refused { .. } = came_as {
                    seen.bad.push(peer);
                }
                (id, came_as, true)
            }
            StandingEvent::Woke { id, came_as, .. }
            | StandingEvent::Retried { id, came_as, .. } => (id, came_as, false),
            StandingEvent::PassedBy { why, ids, .. } => {
                let ours = ids.iter().filter(|id| flood.place.contains_key(id));
                seen.passed.extend(ours.map(|id| (*id, why.to_string())));
                continue;
            }
            StandingEvent::ListAgain { peer, .. } => {
                seen.again.push(peer);
                continue;
            }
            StandingEvent::Asked {
                ids,
                asked_as: Some(AskedAs::List),
                ..
            } => {
                seen.from_lists.extend(ids);
                continue;
            }
            _ => continue,
        };
        if !flood.place.contains_key(&id) {
            continue;
        }
        match came_as {
            CameAs::InHand => _ = in_hand.insert(id),
            _ => _ = in_hand.remove(&id),
        }
        let one = seen.replies.entry(id).or_default();
        one.times += usize::from(sent);
        one.stored += usize::from(matches!(came_as, CameAs::Stored { .. }));
        one.refused += usize::from(matches!(came_as, CameAs::NoRoom { .. }));
    }
    assert_eq!(in_hand, HashSet::new(), "in hand, and nothing said after");
    seen
}

/// What became of each of `flood`'s replies on `node` since its log was
/// last read.
fn came(node: &Node, flood: &Flood) -> HashMap<ObjectId, Came> {
    seen(node, flood).replies
}

/// The bytes of `flood` that `node` holds of each who signed them, and
/// how many replies those are.
fn by_whom(node: &Node, flood: &Flood) -> HashMap<PublicKey, (u64, usize)> {
    let mut all: HashMap<PublicKey, (u64, usize)> = HashMap::new();
    for drop in &flood.all {
        if node.community_stored(&drop.reply.id()).unwrap() {
            let theirs = all.entry(drop.reply.signer()).or_default();
            *theirs = (theirs.0 + Flood::bytes(drop), theirs.1 + 1);
        }
    }
    all
}

/// Those of `flood`'s replies that `node` doesn't hold.
fn lacks<'a>(node: &Node, flood: &'a Flood) -> Vec<&'a Drop> {
    let held = |id: &ObjectId| node.community_stored(id).unwrap();
    flood.all.iter().filter(|d| !held(&d.reply.id())).collect()
}

/// How many of `flood`'s replies `node` holds.
fn holds(node: &Node, flood: &Flood) -> usize {
    let held = |id: &ObjectId| node.community_stored(id).unwrap();
    flood.all.iter().filter(|d| held(&d.reply.id())).count()
}

/// Sixty identities react ten times each, more than twice what Jo's node
/// has room for, and five peers list all of it: Alice's node, Kim's,
/// Jimmy's and Faye's, which hold it, and Mallory's.
///
/// Each list offers what the lists before it did. Jo's node stores no
/// reply twice, and once the five lists are read its rounds fetch
/// nothing. It used to fetch from each list everything it didn't hold at
/// that moment, put it in the place of the next of its author's, and find
/// that one in the list after.
///
/// Nor does it ask for one twice. A list gives no size, so the node asks
/// its store about a reply as large as the largest reaction. Asked about
/// the smallest there is, it fetched the older ones of an identity just
/// below those who hold the most, from each list, and refused them.
#[tokio::test(flavor = "multi_thread")]
async fn a_newcomers_reply_that_went_is_fetched_once_however_many_peers_list_it() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 911).await;
    let (community, jo) = (garden.community, &garden.jo);
    let faye = start(dir.path(), &garden.net, "Faye").await;
    faye.subscribe_community(&community, Some(media(&garden.alice).await))
        .await
        .unwrap();
    hears(&faye, community, &[&garden.alice, &garden.alice]).await;
    garden.has_room_for(250).await;
    let (_router, mallory) = garden.mallory(crowd(&garden, 60)).await;
    let flood = &mallory.flood;
    let honest = [&garden.alice, &garden.kim, &garden.jimmy, &faye];
    for node in honest {
        node.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        assert_eq!(holds(node, flood), 600, "{:?}", node.identity());
    }

    for node in honest {
        hears(jo, community, &[node]).await;
    }
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let here = holds(jo, flood);
    let of_flood = came(jo, flood);
    let times: usize = of_flood.values().map(|c| c.times).sum();
    let twice = of_flood.values().filter(|c| c.stored > 1).count();
    let again = of_flood.values().filter(|c| c.times > 1).count();
    eprintln!(
        "five lists of 600: {times} arrivals of {} replies; {again} came more than once, {twice} \
         were stored more than once; {here} held",
        of_flood.len(),
    );
    assert!(here > 150, "Jo's node has room for {here} of the flood");
    assert_eq!(twice, 0, "replies stored more than once");
    assert_eq!((times, again), (of_flood.len(), 0), "asked for once");

    // The lists are read: rounds fetch nothing.
    for node in honest {
        garden.meets(media(node).await).await;
    }
    garden.meets(mallory.id()).await;
    let mut later = 0;
    for _ in 0..5 {
        later += jo.pull_communities().await.unwrap().fetched;
    }
    assert_eq!(later, 0, "rounds with nothing new fetched {later}");
    assert_eq!(holds(jo, flood), here);
}

/// Quin has words of many lengths in Gardeners, on Gail's voucher alone,
/// and Jo's node has all of them: the most of any newcomer. Three of
/// Mallory's identities have ten reactions each. The node is full, Kim
/// writes, and what Quin said first goes for it, one after the other, until
/// he has less than any of hers. The last was a long one, so that's a good
/// deal less.
///
/// Three more peers list all of it. Nothing that went comes back: Jo's node
/// passes it by, or finds no place for it. By who holds how much the first
/// of them was short enough to have one, and came back in that of one of
/// Mallory's; and the next in the place of that one, and so on, from each
/// list again. By a look of the owner's it still does. What somebody says
/// next comes, and all of it does with room.
#[tokio::test(flavor = "multi_thread")]
async fn someones_words_that_went_dont_come_back_for_one_too_many_went() {
    his_words_go_and_dont_come_back(925, Then::Listed).await;
}

/// The same, and then there's room for one of them for a moment: 1,600 bytes
/// come free, and what Kim says next takes them. Those of his that are short
/// enough have the place again that they get by who holds how much. So by the
/// next list one comes, in that of one of Mallory's, and with it he has as
/// much as each of hers.
#[tokio::test(flavor = "multi_thread")]
async fn once_there_was_room_for_one_that_went_it_may_come_in_anothers_place() {
    his_words_go_and_dont_come_back(927, Then::Room).await;
}

/// The same where Quin's clock is five minutes ahead, so that his words go
/// before their own date, and Jo's node starts again before the three peers
/// list them. When the last of them went is on its disk, and they're dated
/// later. It knows each of them all the same, by the secret it has at every
/// start.
#[tokio::test(flavor = "multi_thread")]
async fn words_that_went_before_their_date_dont_come_back_after_a_start() {
    his_words_go_and_dont_come_back(926, Then::Starts).await;
}

/// What happens once Quin's words went.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    /// Three peers list them.
    Listed,
    /// They were dated ahead of everybody's clock, and Jo's node starts again
    /// first.
    Starts,
    /// Three peers list them, and then there's room for one for a moment.
    Room,
}

async fn his_words_go_and_dont_come_back(seed: u64, then: Then) {
    let dir = tempfile::tempdir().unwrap();
    let mut garden = Garden::planted(dir.path(), seed).await;
    let (community, thread) = (garden.community, garden.thread());
    let (quin, began) = (SecretKey::generate(), now());
    let [voucher, _] = garden.vouchers_for(&quin.public(), began);
    write(&garden.alice, &voucher);
    garden.alice.walk_community_vouchers(&community).unwrap();
    let basis = Some(IssuerBasis::Vouchers {
        vouchers: vec![voucher.id()],
    });
    let top = reply(&garden.kim, community, garden.tomatoes, None, "Ripe yet?").await;

    let mut flood = Flood::default();
    let quin = flood.person(quin, community, began);
    let words = |flood: &mut Flood, bytes: u64, at: i64| {
        let mut short = Flood::default();
        short.says(&quin, community, thread, None, basis.clone(), "a", at);
        let more = (bytes - Flood::bytes(&short.all[0])) as usize;
        let text = "a".repeat(1 + more);
        flood.says(&quin, community, thread, None, basis.clone(), &text, at)
    };
    let dated = match then {
        Then::Starts => began + 5 * MINUTE,
        _ => began,
    };
    // No newcomer says more than ten things a day.
    let first: Vec<ObjectId> = [1_337, 1_733, 1_584, 1_776, 1_483, 2_428]
        .into_iter()
        .zip(1..)
        .map(|(bytes, n)| words(&mut flood, bytes, dated + n))
        .collect();
    for (bytes, n) in [1_900, 1_873, 1_873, 1_873].into_iter().zip(10..) {
        words(&mut flood, bytes, dated + n);
    }
    let hers: Vec<Stranger> = (0..3).map(|_| flood.stranger(community, began)).collect();
    for n in 0..10 {
        for by in &hers {
            flood.reacts(by, community, thread, Some(top), now() + n);
        }
    }
    let (_router, mallory) = garden.mallory(flood.clone()).await;
    hears(&garden.alice, community, &[&garden.kim]).await;
    garden
        .alice
        .pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    garden.has_room_for(200).await;
    for node in [&garden.kim, &garden.jimmy, &garden.jo] {
        // What he says waits for the round that walks his voucher.
        hears(node, community, &[&garden.alice]).await;
        node.pull_communities().await.unwrap();
        assert_eq!(holds(node, &flood), 40);
    }
    let theirs = |jo: &Node, who: &Stranger| by_whom(jo, &flood)[&who.key.public()].0;
    let jo = &garden.jo;
    assert_eq!((theirs(jo, &quin), theirs(jo, &hers[0])), (17_860, 9_470));
    // Nothing is free from here on.
    let is_full = async |jo: &Node| {
        let held = jo.community_record_bytes(&community).unwrap().0;
        jo.set_community_quota(held).await.unwrap();
    };
    is_full(jo).await;

    let mut rows = 0;
    while theirs(jo, &quin) > theirs(jo, &hers[0]) {
        rows += 1;
        assert!(rows < 30, "{} bytes of Quin's", theirs(jo, &quin));
        let text = format!("Row {rows} is done");
        reply(&garden.kim, community, garden.tomatoes, None, &text).await;
        hears(&garden.alice, community, &[&garden.kim]).await;
        hears(jo, community, &[&garden.alice]).await;
    }
    assert!(first.iter().all(|id| !jo.community_stored(id).unwrap()));
    assert_eq!((theirs(jo, &quin), theirs(jo, &hers[2])), (7_519, 9_470));
    let went: HashSet<ObjectId> = first.into_iter().collect();
    if then == Then::Starts {
        assert!(now() < dated, "their date hasn't come yet");
        garden = garden.jo_starts_again(dir.path()).await;
    }
    let jo = &garden.jo;
    // What the long one left over isn't for any of them.
    is_full(jo).await;
    came(jo, &flood);

    for node in [&garden.kim, &garden.jimmy] {
        hears(jo, community, &[node]).await;
    }
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let again = came(jo, &flood);
    let of_his: Vec<&Came> = again
        .iter()
        .filter(|(id, _)| went.contains(id))
        .map(|(_, came)| came)
        .collect();
    let stored: usize = of_his.iter().map(|came| came.stored).sum();
    eprintln!(
        "of six that went, three lists brought {} and {stored} were stored",
        of_his.iter().map(|came| came.times).sum::<usize>(),
    );
    assert_eq!(stored, 0, "{of_his:?}");
    assert_eq!((theirs(jo, &quin), theirs(jo, &hers[1])), (7_519, 9_470));

    if then == Then::Room {
        let held = jo.community_record_bytes(&community).unwrap().0;
        jo.set_community_quota(held + 1_600).await.unwrap();
        reply(&garden.kim, community, garden.tomatoes, None, "Done").await;
        hears(&garden.alice, community, &[&garden.kim]).await;
        hears(jo, community, &[&garden.alice]).await;
        is_full(jo).await;
        assert_eq!(theirs(jo, &quin), 7_519, "it isn't his yet");
        // From a list that it hasn't read.
        let (_others, faye) = garden.mallory(flood.clone()).await;
        jo.pull_community_from(&community, faye.id()).await.unwrap();
        let here = |id: &&ObjectId| jo.community_stored(id).unwrap();
        assert_eq!(went.iter().filter(here).count(), 1);
        let more = theirs(jo, &quin) - 7_519;
        assert!((1_337..=1_600).contains(&more), "{more} bytes");
        return;
    }

    // Jo opens the thread and looks for more. What the owner asks for has
    // the place that it gets by who holds how much.
    while look(jo, community, garden.tomatoes).await.reading.more {}
    let looked = came(jo, &flood);
    let brought = looked.iter().filter(|(id, _)| went.contains(id));
    let stored: usize = brought.map(|(_, came)| came.stored).sum();
    assert!(stored > 0, "{looked:?}");
    let here = holds(jo, &flood);

    // What someone says next takes another's place as before.
    let mut next = Flood::default();
    let ned = next.stranger(community, began);
    let newest = next.reacts(&ned, community, thread, Some(top), now());
    let next = flood.clone().and(&next);
    let (_others, faye) = garden.mallory(next.clone()).await;
    jo.pull_community_from(&community, faye.id()).await.unwrap();
    assert!(jo.community_stored(&newest).unwrap());
    assert!(holds(jo, &flood) < here, "in another's");

    garden.more_room(100).await;
    for node in [&garden.alice, &garden.kim, &garden.jimmy] {
        garden.meets(media(node).await).await;
    }
    for _ in 0..6 {
        jo.pull_communities().await.unwrap();
    }
    assert_eq!(holds(jo, &next), 41, "with room all of it comes");
}

/// One identity reacts ten times a day for four weeks, and its peer
/// lists all of it, from the start again at every pull. After the first
/// reading a pull costs Jo's node the lines of the list and no fetch. It
/// used to cost a fetch, a store and a reply let go for each line, every
/// round for as long as the peer liked.
#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_lists_the_flood_again_every_round_costs_lines_and_no_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 912).await;
    let (community, jo) = (garden.community, &garden.jo);
    let (_router, mallory) = garden.mallory(one_who_floods(&garden, 28)).await;
    let flood = &mallory.flood;
    garden.has_room_for(120).await;
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let here = holds(jo, flood);
    assert!(here > 80 && here < 200, "{here} held");
    came(jo, flood);

    for round in 1..=5 {
        mallory.starts_over();
        let pulled = jo
            .pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        let of_flood = came(jo, flood);
        let stored: usize = of_flood.values().map(|c| c.stored).sum();
        eprintln!(
            "reading {round} of the same list: {} lines, {} fetched, {stored} stored again",
            pulled.listed, pulled.fetched
        );
        assert!(pulled.listed >= 280, "{pulled:?}");
        assert_eq!(pulled.fetched, 0, "reading {round}: {pulled:?}");
        assert_eq!(holds(jo, flood), here);
    }
}

/// Gail, a member, answers Ned, a newcomer, when she has said a hundred
/// things that day. Her answer comes to Jo's node before the last of
/// them, waits for what Ned said, and is then past her day's limit: it
/// isn't held, and nor is what was fetched for it. What Ned said used to
/// stay, under nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_answer_that_isnt_held_leaves_nothing_of_its_line() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 913).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    let mut flood = Flood::default();
    // From now on: she's a founding member since the community began.
    let from = now();
    let ned = flood.stranger(community, from);
    let gail = flood.person(garden.gail.clone(), community, from);
    // Held by Mallory's peer, and in no list of its.
    let neds = flood.reacts(&ned, community, thread, None, from);
    flood.unlisted = 0..1;
    let say = |flood: &mut Flood, under, n: i64| {
        let (text, at) = (format!("Row {n}"), from + n);
        let basis = Some(IssuerBasis::Founding);
        flood.says(&gail, community, thread, under, basis, &text, at)
    };
    // Sixty of hers and forty of a crowd are the list's first page; the
    // rest of hers and the answer the second.
    let hers: Vec<ObjectId> = (1..=60).map(|n| say(&mut flood, None, n)).collect();
    for _ in 0..4 {
        let who = flood.stranger(community, from);
        for n in 1..=10 {
            flood.reacts(&who, community, thread, None, from + n);
        }
    }
    let more: Vec<ObjectId> = (61..=100).map(|n| say(&mut flood, None, n)).collect();
    let answer = say(&mut flood, Some(neds), 101);
    let (_router, mallory) = garden.mallory(flood).await;

    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let held = |id: &ObjectId| jo.community_stored(id).unwrap();
    assert!(hers.iter().chain(&more).all(held), "a hundred of a day");
    assert!(!held(&answer), "the hundred and first");
    assert!(!held(&neds), "nor what was fetched for it");
}

/// The thread is full of the flood on Jo's node when Ned, whom nobody has
/// heard of, reacts for the first time. It's there with the next round:
/// his list entry is asked for, as others hold more than he would. Those
/// who held the most made room for it and for his declaration, one reply
/// each: no more of them than it took, where each leaves the entry a node
/// keeps of a reply that went.
#[tokio::test(flavor = "multi_thread")]
async fn a_newcomers_first_reply_still_comes_in_a_flood() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 914).await;
    let (community, jo) = (garden.community, &garden.jo);
    let ned = start(dir.path(), &garden.net, "Ned").await;
    ned.subscribe_community(&community, Some(media(&garden.alice).await))
        .await
        .unwrap();
    hears(&ned, community, &[&garden.alice, &garden.alice]).await;
    garden.has_room_for(100).await;
    let (_router, mallory) = garden.mallory(crowd(&garden, 30)).await;
    let flood = &mallory.flood;
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let before = by_whom(jo, flood);
    assert!(holds(jo, flood) < 150);

    let neds = reply(&ned, community, garden.tomatoes, None, "\u{1F955}").await;
    hears(&garden.alice, community, &[&ned]).await;
    let pulled = jo.pull_communities().await.unwrap();
    assert!(jo.community_stored(&neds).unwrap(), "{pulled:?}");

    let after = by_whom(jo, flood);
    let gave: Vec<&PublicKey> = before.keys().filter(|k| after[*k] != before[*k]).collect();
    eprintln!("{} of {} gave one reply each", gave.len(), before.len());
    assert!(!gave.is_empty() && gave.len() <= 3, "{gave:?}");
    let most = before.values().max().unwrap();
    for who in gave {
        assert_eq!(before[who], *most, "of those who held the most");
        assert_eq!(after[who].1, before[who].1 - 1, "one each");
    }
}

/// The flood that costs Mallory least: 600 identities that react once
/// each, more than Jo's node has room for, on three peers' lists. Once
/// everyone the node holds has one reply there, another of the kind finds
/// no room: with it and the declaration it brings its author would hold
/// more than anybody. The node knows that before it asks, and the second
/// list and the third cost it lines. It used to look at the reply alone,
/// fetch each with its declaration from every list, and refuse it. The
/// third finds room for a reply and not for a declaration with it, which
/// is no room for any of them.
///
/// That's the limit of the rule as it is: Ned, who has said nothing
/// before, isn't heard here either until somebody holds more, or there's
/// room.
#[tokio::test(flavor = "multi_thread")]
async fn once_everyone_holds_one_reply_a_new_identitys_first_costs_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 925).await;
    let (community, jo) = (garden.community, &garden.jo);
    garden.has_room_for(150).await;
    let flood = one_each(&garden, 600);
    let mut here = 0;
    for list in 1..=3 {
        let (_router, peer) = garden.mallory(flood.clone()).await;
        if list == 3 {
            garden.more_room(1).await;
            jo.pull_communities().await.unwrap();
        }
        let pulled = jo.pull_community_from(&community, peer.id()).await.unwrap();
        let came = seen(jo, &flood);
        let arrivals: usize = came.replies.values().map(|c| c.times).sum();
        eprintln!(
            "list {list}: {arrivals} came, {} passed by",
            came.passed.len()
        );
        assert!(came.passed.iter().all(|(_, why)| why == "past_level"));
        if list == 1 {
            here = holds(jo, &flood);
            assert!(here > 80 && arrivals < 250, "{here} held");
            continue;
        }
        assert_eq!(
            (arrivals, pulled.fetched),
            (0, 0),
            "list {list}: {pulled:?}"
        );
        assert_eq!(came.passed.len(), 600 - here);
        assert_eq!(holds(jo, &flood), here);
    }
}

/// Zoe has just become a member, and Jo's node, which is full of the
/// flood, hears of it with what she said and what Nora, a newcomer,
/// answered her. None of that can be stored before a round has walked the
/// vouchers she stands on. Both wait for it, in room made for them as for
/// newcomers' replies, and are there after it: each came once, and hers
/// is shown as a member's.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_new_member_says_and_an_answer_to_it_come_though_nothing_is_free() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 926).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    garden.has_room_for(100).await;
    let (_crowds, full) = garden.mallory(crowd(&garden, 30)).await;
    jo.pull_community_from(&community, full.id()).await.unwrap();
    assert!(!lacks(jo, &full.flood).is_empty());

    let from = now();
    let mut said = Flood::default();
    let zoe = said.stranger(community, from);
    let basis = garden.vouched_for(&zoe.key.public(), from);
    let hers = said.says(&zoe, community, thread, None, basis, "Mine too", from + 1);
    let nora = said.stranger(community, from);
    let noras = said.reacts(&nora, community, thread, Some(hers), from + 2);
    let (_faye, faye) = garden.mallory(said).await;
    seen(jo, &faye.flood);

    let pulled = jo.pull_community_from(&community, faye.id()).await.unwrap();
    // Hers is under the post and Nora's under hers, which is here: there's
    // no path to ask for.
    assert_eq!(pulled.path_pages, 0, "{pulled:?}");
    let here = |id: &ObjectId| jo.community_stored(id).unwrap();
    assert!(!here(&hers) && !here(&noras), "before the walk");
    assert_eq!(rows(jo, "community_pending"), 2);
    jo.pull_communities().await.unwrap();
    assert!(here(&hers) && here(&noras));
    let came = seen(jo, &faye.flood).replies;
    for id in [hers, noras] {
        assert_eq!(
            (came[&id].times, came[&id].stored),
            (1, 1),
            "{:?}",
            came[&id]
        );
    }
    let shown = lines(jo, community, garden.tomatoes).await;
    let stands = |id: &ObjectId| shown.iter().find(|line| line.0 == *id).unwrap().2.clone();
    assert_eq!(
        (stands(&hers), stands(&noras)),
        ("member".into(), "newcomer".into())
    );
}

/// Zoe has just become a member and answers a reply of Ned's that Jo's
/// node has no room for: he'd hold the most with it, and the only one of
/// his that could go is the one it's under. While the vouchers she stands
/// on aren't walked, hers lends his no room, and isn't let go for it
/// either. Once they are, the next pull asks for the path again, and both
/// are held.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_members_answer_waits_for_its_walk_though_what_its_under_has_no_room() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 929).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    let (chain, flood) = chain_and_crowd(&garden, 29);
    garden.has_room_for(100).await;
    let (_crowds, full) = garden.mallory(flood.clone()).await;
    jo.pull_community_from(&community, full.id()).await.unwrap();
    let here = |id: &ObjectId| jo.community_stored(id).unwrap();
    let top = chain.iter().take_while(|id| here(id)).count();
    assert!(top > 0 && top < 9, "{top} of Ned's");
    let neds = chain[top];

    let from = now();
    let mut said = flood;
    said.unlisted = 0..said.all.len();
    let zoe = said.stranger(community, from);
    let basis = garden.vouched_for(&zoe.key.public(), from);
    let hers = said.says(
        &zoe,
        community,
        thread,
        Some(neds),
        basis,
        "So did I",
        from + 1,
    );
    let (_faye, faye) = garden.mallory(said).await;
    jo.pull_community_from(&community, faye.id()).await.unwrap();
    assert!(!here(&neds) && !here(&hers));
    assert_eq!(rows(jo, "community_pending"), 1, "hers");

    jo.walk_community_vouchers(&community).unwrap();
    jo.pull_community_from(&community, faye.id()).await.unwrap();
    assert!(here(&neds) && here(&hers));
    let shown = lines(jo, community, garden.tomatoes).await;
    let stands = |id: &ObjectId| shown.iter().find(|line| line.0 == *id).unwrap().2.clone();
    assert_eq!(
        (stands(&neds), stands(&hers)),
        ("newcomer".into(), "member".into())
    );
}

/// Nora, a newcomer, answers the second of two things Ned said before all
/// that Jo's node holds, which is full of the flood. Two peers list her
/// answer. One of them names both above it, sends the first and not the
/// second: nothing is stored, nothing goes, and her answer is passed by
/// in its list. The other ends the connection when it's asked for the
/// path. It lists her answer again with the next pull, and then all three
/// are there.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_whose_path_doesnt_come_is_offered_again_and_takes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 928).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    garden.has_room_for(100).await;
    let theirs = crowd(&garden, 30);
    let (_crowds, full) = garden.mallory(theirs.clone()).await;
    jo.pull_community_from(&community, full.id()).await.unwrap();
    let before = by_whom(jo, &theirs);

    let mut said = Flood::default();
    let ned = said.stranger(community, now() - 90 * MINUTE);
    let first = said.reacts(&ned, community, thread, None, now() - 80 * MINUTE);
    let neds = said.reacts(&ned, community, thread, Some(first), now() - 79 * MINUTE);
    said.unlisted = 0..2;
    let nora = said.stranger(community, now() - MINUTE);
    let hers = said.reacts(&nora, community, thread, Some(neds), now() - 1000);
    let here = |id: &ObjectId| jo.community_stored(id).unwrap();

    let (_mallorys, mallory) = garden.mallory(said.clone()).await;
    mallory.withholds(neds);
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    assert!(!here(&hers) && !here(&first));
    assert_eq!(by_whom(jo, &theirs), before, "nothing went for them");
    assert_eq!(rows(jo, "community_pending"), 0);
    let sent = came(jo, &said);
    assert!(sent.len() == 2 && sent.contains_key(&hers) && sent.contains_key(&first));
    let pulled = jo
        .pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    assert_eq!((pulled.listed, pulled.fetched), (0, 0), "{pulled:?}");

    let (_fayes, faye) = garden.mallory(said.clone()).await;
    faye.ends_on("path");
    jo.pull_community_from(&community, faye.id())
        .await
        .unwrap_err();
    assert!(!here(&hers) && !here(&first));
    assert_eq!(by_whom(jo, &theirs), before);
    jo.pull_community_from(&community, faye.id()).await.unwrap();
    assert!([first, neds, hers].iter().all(here));
}

/// Gail, a member, answers the last of a thousand and more replies, each
/// under the one before, that are too old for Jo's node, which is full.
/// The path above her answer is longer than a pull reads of paths, so
/// nothing of it is fetched. Her answer waits, in room made for it as for
/// a newcomer's reply: it came once, and the next pull tries again with
/// pages of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_answer_whose_path_a_pull_cant_read_to_its_end_waits() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 927).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    let mut old = Flood::default();
    let from = now() - 40 * DAY;
    let mut under = None;
    for _ in 0..101 {
        let by = old.stranger(community, from);
        for n in 0..10 {
            under = Some(old.reacts(&by, community, thread, under, from + n));
        }
    }
    let gail = old.person(garden.gail.clone(), community, now());
    let basis = Some(IssuerBasis::Founding);
    let answer = old.says(&gail, community, thread, under, basis, "Still so", now());
    garden.has_room_for(100).await;
    jo.set_discussion_horizon(&community, Some(now() - DAY));
    let (_crowds, full) = garden.mallory(crowd(&garden, 30)).await;
    jo.pull_community_from(&community, full.id()).await.unwrap();
    let (_faye, faye) = garden.mallory(old).await;

    for round in 1..=2 {
        let pulled = jo.pull_community_from(&community, faye.id()).await.unwrap();
        assert_eq!(pulled.path_pages, 10, "round {round}: {pulled:?}");
        assert_eq!(rows(jo, "community_pending"), 1, "round {round}");
        let came = came(jo, &faye.flood);
        let expected = match round {
            1 => vec![answer],
            _ => Vec::new(),
        };
        assert_eq!(came.keys().copied().collect::<Vec<_>>(), expected);
    }
    assert!(!jo.community_stored(&answer).unwrap());
}

/// Two peers list three times what Jo's node has room for. While it has
/// no more, no list is read again. Then Jo gives it room for all of it:
/// it reads one of its peers' lists from the start each round, each of
/// them once, and every reply it had passed by or let go comes, one time
/// though both list it. After that its rounds fetch nothing.
#[tokio::test(flavor = "multi_thread")]
async fn when_room_is_given_one_list_is_read_again_and_what_was_passed_by_comes_once() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 915).await;
    let (community, jo) = (garden.community, &garden.jo);
    garden.has_room_for(100).await;
    let flood = crowd(&garden, 30);
    let (_mallorys, mallory) = garden.mallory(flood.clone()).await;
    let (_fayes, faye) = garden.mallory(flood.clone()).await;
    for peer in [&mallory, &faye] {
        garden.meets(peer.id()).await;
        jo.pull_community_from(&community, peer.id()).await.unwrap();
    }
    for _ in 0..4 {
        jo.pull_communities().await.unwrap();
    }
    assert_eq!(seen(jo, &flood).again, [], "there's no room");
    let lacking = lacks(jo, &flood).len();
    assert!(lacking > 150, "{lacking} lacking");

    garden.more_room(400).await;
    let mut again = Vec::new();
    let mut times: HashMap<ObjectId, usize> = HashMap::new();
    for round in 1..=8 {
        let pulled = jo.pull_communities().await.unwrap();
        let seen = seen(jo, &flood);
        eprintln!(
            "round {round}: {} list read again, {} fetched",
            seen.again.len(),
            pulled.fetched
        );
        assert!(seen.again.len() <= 1, "one list a round");
        again.extend(seen.again);
        for (id, came) in seen.replies {
            *times.entry(id).or_default() += came.times;
        }
    }
    assert_eq!(holds(jo, &flood), 300);
    assert_eq!(times.len(), lacking);
    assert!(times.values().all(|times| *times == 1), "each one time");
    let peers: HashSet<EndpointId> = again.iter().copied().collect();
    assert_eq!(peers.len(), again.len(), "each peer's once: {again:?}");
    assert!([&mallory, &faye].iter().all(|p| peers.contains(&p.id())));

    let mut later = 0;
    for _ in 0..3 {
        later += jo.pull_communities().await.unwrap().fetched;
        assert_eq!(seen(jo, &flood).again, [], "that turn is over");
    }
    assert_eq!(later, 0);
}

/// The same when room comes free. Ned said ten things before the flood,
/// and Jo's node kept the newest few. Gail, a founder, closes the thread
/// as of the moment before the flood, so all of that goes from every
/// node that hears. Jo's reads the lists again, one a round, and the
/// others Ned said come, one time each.
///
/// Not when a reply is only deleted: its record stays (6.0g), and frees
/// no room to speak of.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_that_is_closed_out_leaves_its_room_to_what_was_passed_by_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 916).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    let mut neds = Flood::default();
    let from = now() - 120 * MINUTE;
    let ned = neds.stranger(community, from);
    for n in 0..10 {
        neds.reacts(&ned, community, thread, None, from + n * 1000);
    }
    let flood = neds.clone().and(&crowd(&garden, 29));
    let (_router, mallory) = garden.mallory(flood.clone()).await;
    for node in [&garden.alice, &garden.kim] {
        node.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        assert_eq!(holds(node, &flood), 300);
    }
    garden.has_room_for(100).await;
    hears(jo, community, &[&garden.alice, &garden.kim]).await;
    let lacked = lacks(jo, &neds).len();
    assert!(lacked > 0 && lacked < 10, "{lacked}");

    // Someone takes back what Jo's node holds of theirs: it keeps the
    // records, and reads no list again. The deletes want room as well, and
    // another of Ned's may go for them.
    let first = flood.all[10].reply.signer();
    let taken_back = flood.all.iter().filter(|d| d.reply.signer() == first);
    for drop in taken_back {
        let gone = delete(&flood.keys[&first], community, &drop.reply);
        write(&garden.alice, &gone);
    }
    hears(jo, community, &[&garden.alice]).await;
    knows(jo, community, &garden.kim).await;
    for _ in 0..3 {
        jo.pull_communities().await.unwrap();
    }
    assert_eq!(seen(jo, &flood).again, [], "no room yet");
    let missing: Vec<ObjectId> = lacks(jo, &neds).iter().map(|d| d.reply.id()).collect();

    let closure = CommunityBody::ThreadClosure(ThreadClosure {
        thread,
        after: None,
    });
    let closed = sign(&garden.gail, Some(community), closure, from + 30 * MINUTE);
    write(&garden.alice, &closed);
    hears(&garden.kim, community, &[&garden.alice]).await;
    let mut again = HashSet::new();
    let mut times: HashMap<ObjectId, usize> = HashMap::new();
    for _ in 0..8 {
        jo.pull_communities().await.unwrap();
        let seen = seen(jo, &flood);
        assert!(seen.again.len() <= 1, "one list a round");
        for peer in seen.again {
            assert!(again.insert(peer), "each peer's once");
        }
        for (id, came) in seen.replies {
            *times.entry(id).or_default() += came.times;
        }
    }
    assert!(!again.is_empty());
    assert_eq!(holds(jo, &neds), 10);
    assert_eq!(holds(jo, &flood), 10, "nothing said after the closure");
    assert_eq!(times.len(), missing.len(), "{times:?}");
    assert!(missing.iter().all(|id| times[id] == 1), "{times:?}");
}

/// A reply Jo's node passed by is taken back by its author. The node
/// hears of the delete in Alice's list, holds no record of what it
/// deletes, and keeps a mark for it. Kim's node hasn't heard, and lists
/// the reply as if nothing had happened, under pressure and then with
/// room for everything: it's never fetched again. All the others come.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_of_a_reply_that_was_passed_by_leaves_a_tombstone_and_the_reply_isnt_fetched_after()
 {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 917).await;
    let (community, jo) = (garden.community, &garden.jo);
    let (_router, mallory) = garden.mallory(crowd(&garden, 30)).await;
    let flood = &mallory.flood;
    for node in [&garden.alice, &garden.kim] {
        node.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        assert_eq!(holds(node, flood), 300);
    }
    garden.has_room_for(100).await;
    hears(jo, community, &[&garden.alice]).await;
    let gone = lacks(jo, flood)[0].reply.clone();
    seen(jo, flood);

    let taken_back = delete(&flood.keys[&gone.signer()], community, &gone);
    write(&garden.alice, &taken_back);
    let heard = hears(jo, community, &[&garden.alice]).await;
    assert_eq!((heard.fetched, heard.tombstones), (1, 1), "{heard:?}");
    assert!(!jo.community_stored(&gone.id()).unwrap());

    hears(jo, community, &[&garden.kim]).await;
    let of_kims = seen(jo, flood);
    let why: Vec<&str> = of_kims
        .passed
        .iter()
        .filter(|(id, _)| *id == gone.id())
        .map(|(_, why)| why.as_str())
        .collect();
    assert_eq!(why, ["entombed"]);

    knows(jo, community, &garden.kim).await;
    garden.more_room(400).await;
    let mut fetched = HashSet::new();
    for _ in 0..8 {
        jo.pull_communities().await.unwrap();
        fetched.extend(seen(jo, flood).replies.into_keys());
    }
    assert_eq!(holds(jo, flood), 299);
    assert!(!fetched.contains(&gone.id()));
    assert!(!jo.community_stored(&gone.id()).unwrap());
}

/// Jo's node is full of the flood. Mallory's peer says of Ned's first
/// reply that whoever of the flood holds the most there signed it, before
/// anything else. That can't be checked without fetching it, and Jo's node
/// passes it by. In Mallory's list: it remembers nothing of it, and takes
/// it from the next peer that lists it.
#[tokio::test(flavor = "multi_thread")]
async fn a_false_hint_hides_a_reply_in_the_liars_list_only() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 918).await;
    let (community, jo) = (garden.community, &garden.jo);
    garden.has_room_for(100).await;
    let theirs = crowd(&garden, 30);
    let mut honest = Flood::default();
    let ned = honest.stranger(community, now() - MINUTE);
    let neds = honest.reacts(&ned, community, garden.thread(), None, now() - 1000);
    let (_crowds, full) = garden.mallory(theirs.clone()).await;
    jo.pull_community_from(&community, full.id()).await.unwrap();
    seen(jo, &full.flood);
    let (_mallorys, mallory) = garden.mallory(theirs.clone().and(&honest)).await;
    let (_fayes, faye) = garden.mallory(honest).await;
    let holds = by_whom(jo, &theirs).into_iter();
    let (most, _) = holds.max_by_key(|(_, holds)| *holds).unwrap();
    mallory.says_of(
        neds,
        Hints {
            author: Some(most),
            published_ms: Some(theirs.all[0].published_ms - 1),
        },
    );

    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let of_mallorys = seen(jo, &mallory.flood);
    assert!(of_mallorys.passed.contains(&(neds, "past_level".into())));
    assert!(!of_mallorys.replies.contains_key(&neds));
    assert!(!jo.community_stored(&neds).unwrap());

    jo.pull_community_from(&community, faye.id()).await.unwrap();
    assert!(jo.community_stored(&neds).unwrap());
    assert_eq!(came(jo, &mallory.flood)[&neds].times, 1);
}

/// Jo's node is full of the flood when Mallory's peer lists what Ned and
/// Nora say with no author and no date. While newcomers' talk is under
/// pressure Jo's node can't ask its store
/// about them, and passes both by in that list. Nothing is held against
/// the peer. Faye's peer lists Ned's with both, and it comes. Nobody else
/// lists Nora's: it comes from Mallory's once there's room, as any entry
/// without hints does then.
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_without_hints_is_passed_by_in_its_own_peers_list_only() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 919).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    garden.has_room_for(100).await;
    let mut honest = Flood::default();
    let ned = honest.stranger(community, now() - MINUTE);
    let neds = honest.reacts(&ned, community, thread, None, now() - 2000);
    let mut noras = Flood::default();
    let nora = noras.stranger(community, now() - MINUTE);
    let hers = noras.reacts(&nora, community, thread, None, now() - 1000);
    let theirs = crowd(&garden, 30);
    let (_crowds, full) = garden.mallory(theirs.clone()).await;
    jo.pull_community_from(&community, full.id()).await.unwrap();
    let all = theirs.and(&honest).and(&noras);
    let (_mallorys, mallory) = garden.mallory(all.clone()).await;
    let (_fayes, faye) = garden.mallory(honest).await;
    mallory.says_of(neds, Hints::default());
    mallory.says_of(hers, Hints::default());

    let pulled = jo
        .pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    let of_mallorys = seen(jo, &all);
    for reply in [neds, hers] {
        assert!(of_mallorys.passed.contains(&(reply, "no_hint".into())));
        assert!(!of_mallorys.replies.contains_key(&reply));
    }
    assert_eq!((pulled.false_hints, of_mallorys.bad), (0, vec![]));
    jo.pull_community_from(&community, faye.id()).await.unwrap();
    assert!(jo.community_stored(&neds).unwrap());
    assert!(!jo.community_stored(&hers).unwrap());

    garden.meets(mallory.id()).await;
    garden.more_room(400).await;
    for _ in 0..8 {
        jo.pull_communities().await.unwrap();
    }
    assert!(jo.community_stored(&hers).unwrap());
    let later = seen(jo, &all);
    assert_eq!(later.replies[&hers].times, 1);
    assert_eq!(later.bad, []);
}

/// Four peers, and what each of them lists nobody else has. One of them
/// answers nothing any more when Jo gives the community more room. Each
/// round reads one more peer's list again, never the same one twice, and
/// what only that peer has comes with it: the last one's in the last
/// round of the turn, and not before. The one that doesn't answer costs a
/// round, and the turn goes on.
#[tokio::test(flavor = "multi_thread")]
async fn recovery_reads_another_peers_list_each_attempt() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 920).await;
    let (community, jo) = (garden.community, &garden.jo);
    garden.has_room_for(120).await;
    let mut peers = Vec::new();
    for _ in 0..4 {
        let (router, peer) = garden.mallory(crowd(&garden, 8)).await;
        garden.meets(peer.id()).await;
        jo.pull_community_from(&community, peer.id()).await.unwrap();
        peers.push((router, peer));
    }
    // Rounds until each is one of the peers it pulls from.
    let mut rounds = 0;
    while !peers.iter().all(|(_, p)| {
        let (reachable, _) = jo.community_peers(&community).unwrap();
        reachable.contains(&p.id())
    }) {
        jo.pull_communities().await.unwrap();
        rounds += 1;
        assert!(rounds < 20, "all four in a few rounds");
    }
    let all = peers
        .iter()
        .fold(Flood::default(), |all, (_, p)| all.and(&p.flood));
    assert_eq!(seen(jo, &all).again, []);
    for (_, peer) in &peers {
        assert!(!lacks(jo, &peer.flood).is_empty());
    }

    let (silent, gone) = &peers[1];
    silent.shutdown().await.unwrap();
    garden.more_room(400).await;
    let mut read: Vec<EndpointId> = Vec::new();
    for round in 1..=10 {
        jo.pull_communities().await.unwrap();
        let seen = seen(jo, &all);
        assert!(seen.again.len() <= 1, "one list a round");
        let Some(peer) = seen.again.first() else {
            assert!(seen.replies.is_empty(), "nothing by itself");
            continue;
        };
        assert!(!read.contains(peer), "never the same one twice");
        read.push(*peer);
        let whose = peers.iter().find(|(_, p)| p.id() == *peer);
        eprintln!(
            "round {round}: {} of what {} lists came",
            seen.replies.len(),
            whose.map_or("a node of the garden".into(), |(_, p)| p
                .id()
                .fmt_short()
                .to_string()),
        );
        match whose {
            Some((_, p)) if p.id() != gone.id() => {
                assert!(lacks(jo, &p.flood).is_empty(), "all of what it lists");
                assert!(!seen.replies.is_empty());
                assert!(seen.replies.keys().all(|id| p.flood.place.contains_key(id)));
            }
            _ => assert!(seen.replies.is_empty()),
        }
    }
    for (_, peer) in &peers {
        assert!(read.contains(&peer.id()), "each had its turn");
    }
    assert!(!lacks(jo, &gone.flood).is_empty(), "nobody else has it");
}

/// Ned's replies are a chain, and Jo's node has room for the top of it.
/// With one more he'd hold the most of any newcomer, and the only one of
/// his that could go for it is the one it's under: so the next finds no
/// room, and what's under that one neither.
///
/// Kim, a member, answers the second that Jo's node lacks. Her answer is
/// held there with both above it, in room as a member's reply has it.
/// Each of them comes once from her node's list. They're shown as a
/// newcomer's, and what's below them stays away.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_answer_under_a_newcomers_reply_that_went_is_held_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 921).await;
    let (community, jo, kim) = (garden.community, &garden.jo, &garden.kim);
    let (chain, flood) = chain_and_crowd(&garden, 29);
    let (_router, mallory) = garden.mallory(flood.clone()).await;
    for node in [&garden.alice, kim] {
        node.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        assert_eq!(holds(node, &flood), 300);
    }
    garden.has_room_for(100).await;
    hears(jo, community, &[&garden.alice]).await;
    let here = |id: &ObjectId| jo.community_stored(id).unwrap();
    let top = chain.iter().take_while(|id| here(id)).count();
    assert!(top > 0 && top < 8, "{top} of Ned's");
    assert_eq!(chain.iter().filter(|id| here(id)).count(), top);

    let answered = chain[top + 1];
    let hers = reply(kim, community, garden.tomatoes, Some(answered), "Well said").await;
    seen(jo, &flood);
    hears(jo, community, &[kim]).await;
    let of_kims = seen(jo, &flood).replies;
    assert!(here(&hers), "Kim's answer");
    for id in &chain[top..top + 2] {
        assert!(here(id), "what it's under");
        let came = of_kims[id];
        assert_eq!((came.times, came.stored), (1, 1), "{came:?}");
    }
    assert!(chain[top + 2..].iter().all(|id| !here(id)));
    let shown = lines(jo, community, garden.tomatoes).await;
    let stands = |id: &ObjectId| shown.iter().find(|line| line.0 == *id).unwrap().2.clone();
    assert_eq!(stands(&answered), "newcomer");
    assert_eq!(stands(&hers), "member");

    let mut later = 0;
    for _ in 0..3 {
        later += jo.pull_communities().await.unwrap().fetched;
    }
    assert_eq!(later, 0);
    assert!(here(&hers) && here(&answered));
}

/// What was wrong with a record that a peer sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bad {
    /// The peer's list said what isn't so of it.
    NotAsListed,
    /// Nobody signed it.
    Forged,
}

/// What a peer sends is work of its once it's stored, and an answer with
/// a bad record in it is none (ADR 0048, 5.1b). That's so of a reply that
/// was in hand first.
///
/// Gail, a member, answers a newcomer's reply that Jo's node lacks.
/// Mallory's peer lists her answer and something of Olga's, which come
/// together. Gail's is stored with what it's under, and noted as that
/// peer's work. In the other two gardens Olga's is bad. Gail's is held all
/// the same, and nothing is noted.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_was_in_hand_is_work_unless_its_answer_had_a_bad_record() {
    for (n, bad) in [None, Some(Bad::NotAsListed), Some(Bad::Forged)]
        .into_iter()
        .enumerate()
    {
        let dir = tempfile::tempdir().unwrap();
        let garden = Garden::planted(dir.path(), 930 + n as u64).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        let crowd = crowd(&garden, 30);
        let (_router, first) = garden.mallory(crowd.clone()).await;
        garden.has_room_for(100).await;
        jo.pull_community_from(&community, first.id())
            .await
            .unwrap();

        // Gail answers one of the crowd's that Jo's node doesn't hold, and
        // which isn't listed by itself.
        let gone = lacks(jo, &crowd)[0];
        let answered = gone.reply.id();
        let mut flood = Flood::default();
        flood.place.insert(answered, 0);
        flood.all.push(gone.clone());
        flood.unlisted = 0..1;
        let declared = now() - 90 * MINUTE;
        let gail = flood.person(garden.gail.clone(), community, declared);
        let (under, basis) = (Some(answered), Some(IssuerBasis::Founding));
        let hers = flood.says(&gail, community, thread, under, basis, "Well said", now());
        let olga = flood.stranger(community, declared);
        let olgas = flood.reacts(&olga, community, thread, None, now());
        if bad == Some(Bad::Forged) {
            let gails = flood.all[1].reply.clone();
            flood.all[2].reply = forged(&flood.all[2].reply, &gails);
        }
        let said_at = flood.all[2].published_ms;
        let (_router, mallory) = garden.mallory(flood).await;
        if bad == Some(Bad::NotAsListed) {
            let nobody = Hints {
                author: Some(SecretKey::generate().public()),
                published_ms: Some(said_at),
            };
            mallory.says_of(olgas, nobody);
        }
        jo.take_standing_events();
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();

        let (mut came, mut noted) = (HashMap::new(), Vec::new());
        for line in jo.take_standing_events() {
            match line.event {
                StandingEvent::Came {
                    request,
                    id,
                    came_as,
                    ..
                } => _ = came.insert(id, (request, came_as)),
                StandingEvent::WorkNoted {
                    endpoint, authors, ..
                } => noted.push((endpoint, authors)),
                _ => {}
            }
        }
        let (with, came_as) = &came[&hers];
        assert_eq!(*came_as, CameAs::InHand);
        assert!(jo.community_stored(&hers).unwrap() && jo.community_stored(&answered).unwrap());
        let (request, came_as) = &came[&olgas];
        assert_eq!(request, with, "in one answer");
        assert_eq!(matches!(came_as, CameAs::Refused(_)), bad.is_some());
        match bad {
            Some(bad) => assert!(noted.is_empty(), "{bad:?}: {noted:?}"),
            None => assert_eq!(noted, [(mallory.id(), vec![garden.gail.public()])]),
        }
    }
}

/// The same of what comes for a reply that's in hand. Mallory's peer lists
/// what Gail said and what Zoe did, who is new as a member. Gail's
/// declaration, Zoe's, and the two vouchers Zoe's stands on come in one
/// answer. Gail's reply is held with hers, and that and, once a round has
/// walked them, the vouchers are noted as that peer's work. In the second
/// garden nobody signed what was sent as Gail's declaration. Her reply
/// isn't held for want of it, and the vouchers, which are good, are stored
/// and are no work.
#[tokio::test(flavor = "multi_thread")]
async fn vouchers_that_come_with_a_bad_declaration_are_no_work() {
    for lies in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let garden = Garden::planted(dir.path(), 933 + u64::from(lies)).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        garden.has_room_for(100).await;
        let (_crowds, full) = garden.mallory(crowd(&garden, 30)).await;
        jo.pull_community_from(&community, full.id()).await.unwrap();

        // Nobody lists the vouchers: that peer sends them when asked.
        let from = now();
        let mut flood = Flood::default();
        let gail = flood.person(garden.gail.clone(), community, from);
        let founding = Some(IssuerBasis::Founding);
        let gails = flood.says(&gail, community, thread, None, founding, "Hello", from + 1);
        let zoe = flood.stranger(community, from);
        let vouchers = garden.vouchers_for(&zoe.key.public(), from);
        let ids = vouchers.each_ref().map(|voucher| voucher.id());
        flood.declarations.extend(ids.into_iter().zip(vouchers));
        let basis = Some(IssuerBasis::Vouchers {
            vouchers: ids.into(),
        });
        flood.says(&zoe, community, thread, None, basis, "Mine too", from + 2);
        if lies {
            let other = flood.all[0].reply.clone();
            let declared = flood.declarations.get_mut(&gail.declaration).unwrap();
            *declared = forged(declared, &other);
        }
        let (_router, mallory) = garden.mallory(flood).await;
        jo.take_standing_events();
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        jo.pull_communities().await.unwrap();

        let (mut came, mut noted) = (HashMap::new(), HashSet::new());
        for line in jo.take_standing_events() {
            match line.event {
                StandingEvent::Came {
                    request,
                    id,
                    came_as,
                    ..
                } => _ = came.insert(id, (request, came_as)),
                StandingEvent::WorkNoted {
                    endpoint, authors, ..
                } => {
                    assert_eq!(endpoint, mallory.id());
                    noted.extend(authors);
                }
                _ => {}
            }
        }
        assert_eq!(came[&gails].1, CameAs::InHand);
        let (with, came_as) = &came[&gail.declaration];
        assert_eq!(matches!(came_as, CameAs::Refused(_)), lies, "{came_as:?}");
        for voucher in &ids {
            assert_eq!(came[voucher].0, *with, "in one answer");
            assert!(jo.community_stored(voucher).unwrap());
        }
        assert_eq!(jo.community_stored(&gails).unwrap(), !lies);
        let theirs = HashSet::from([garden.gail.public(), garden.hal.public()]);
        assert_eq!(noted, if lies { HashSet::new() } else { theirs });
    }
}

/// And of a path. Ned's reply is under Nora's, which is under Gail's, and
/// Olga's is under Gail's. Mallory's peer lists Ned's and Olga's, and the
/// other two come for Ned's in one answer. All are held, and Gail's is
/// noted as that peer's work. In the second garden Nora never signed what
/// was sent as hers. Ned's isn't held, nor is hers. Gail's is, for Olga's
/// sake, and is no work.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_reply_that_came_in_a_path_with_a_bad_one_is_no_work() {
    for lies in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let garden = Garden::planted(dir.path(), 935 + u64::from(lies)).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        garden.has_room_for(100).await;
        let (_crowds, full) = garden.mallory(crowd(&garden, 30)).await;
        jo.pull_community_from(&community, full.id()).await.unwrap();

        let from = now();
        let mut flood = Flood::default();
        let gail = flood.person(garden.gail.clone(), community, from);
        let [nora, ned, olga] = [0; 3].map(|_| flood.stranger(community, from));
        let founding = Some(IssuerBasis::Founding);
        let gails = flood.says(&gail, community, thread, None, founding, "Hello", from + 1);
        let noras = flood.reacts(&nora, community, thread, Some(gails), from + 2);
        flood.unlisted = 0..2;
        let neds = flood.reacts(&ned, community, thread, Some(noras), from + 3);
        let olgas = flood.reacts(&olga, community, thread, Some(gails), from + 4);
        if lies {
            let other = flood.all[0].reply.clone();
            flood.all[1].reply = forged(&flood.all[1].reply, &other);
        }
        let (_router, mallory) = garden.mallory(flood).await;
        jo.take_standing_events();
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();

        let (mut asked, mut noted) = (HashMap::new(), HashSet::new());
        for line in jo.take_standing_events() {
            match line.event {
                StandingEvent::Came { request, id, .. } => _ = asked.insert(id, request),
                StandingEvent::WorkNoted {
                    endpoint, authors, ..
                } => {
                    assert_eq!(endpoint, mallory.id());
                    noted.extend(authors);
                }
                _ => {}
            }
        }
        assert_eq!(asked[&gails], asked[&noras], "in one answer");
        let held = [gails, noras, neds, olgas].map(|id| jo.community_stored(&id).unwrap());
        assert_eq!(held, [true, !lies, !lies, true]);
        let hers = HashSet::from([garden.gail.public()]);
        assert_eq!(noted, if lies { HashSet::new() } else { hers });
    }
}

/// What a node's log says of what `peer` sent it, since it was last read.
#[derive(Debug, Default)]
struct Told {
    /// Each record as it came: the request it answers, and what became of
    /// it then.
    came: HashMap<ObjectId, (Option<u64>, CameAs)>,
    /// What became of those looked at again, the last time.
    then: HashMap<ObjectId, CameAs>,
    /// The work noted as that peer's: whose record each was.
    noted: Vec<PublicKey>,
}

fn told(node: &Node, peer: EndpointId) -> Told {
    let mut told = Told::default();
    for line in node.take_standing_events() {
        match line.event {
            StandingEvent::Came {
                request,
                id,
                came_as,
                peer: from,
                ..
            } if from == peer => _ = told.came.insert(id, (request, came_as)),
            StandingEvent::Woke {
                id, came_as, from, ..
            }
            | StandingEvent::Retried {
                id, came_as, from, ..
            } if from == Some(peer) => _ = told.then.insert(id, came_as),
            StandingEvent::WorkNoted {
                endpoint, authors, ..
            } if endpoint == peer => told.noted.extend(authors),
            _ => {}
        }
    }
    told
}

/// Whether `node` counts `peer` among those it worked with in `community`.
fn worked_with(node: &Node, community: &CommunityId, peer: EndpointId) -> bool {
    let known = node.community_worked_with(community).unwrap();
    known.contains(&peer)
}

/// Gardeners as planted, where Jo's node holds a crowd's talk and
/// something that Gail, a member, said before it. `free`: with room to
/// spare. Otherwise nothing is free. And Gail, with the declaration of
/// hers that's there.
async fn garden_that_heard_gail(dir: &Path, seed: u64, free: bool) -> (Garden, Stranger) {
    let garden = Garden::planted(dir, seed).await;
    let (community, thread) = (garden.community, garden.thread());
    let mut talk = crowd(&garden, 30);
    // From now on: she's a founding member since the community began.
    let gail = talk.person(garden.gail.clone(), community, now());
    let (basis, at) = (Some(IssuerBasis::Founding), now());
    let first = talk.says(&gail, community, thread, None, basis, "Morning", at);
    let (_router, peer) = garden.mallory(talk).await;
    garden.has_room_for(if free { 500 } else { 100 }).await;
    let jo = &garden.jo;
    jo.pull_community_from(&community, peer.id()).await.unwrap();
    assert!(jo.community_stored(&first).unwrap());
    assert_eq!(lacks(jo, &peer.flood).is_empty(), free);
    jo.take_standing_events();
    (garden, gail)
}

/// What a reply lacks when it comes, and what's wrong with a bad one once
/// that's here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lacking {
    /// The declaration it names. A bad one names somebody else's.
    Evidence,
    /// The reply it's under. A bad one is dated before that.
    Parent,
}

/// What Mallory's peer has for a garden that heard Gail: a reaction of
/// Olga's, something Gail says, and a second reaction of Olga's, which
/// comes in one answer with Gail's and lacks something. If it's `bad` that
/// shows once what it lacks is here. Gives Gail's and Olga's second.
fn one_answer(
    garden: &Garden,
    gail: &Stranger,
    lacking: Lacking,
    bad: bool,
) -> (Flood, ObjectId, ObjectId) {
    let (community, thread) = (garden.community, garden.thread());
    let from = now();
    let mut flood = Flood::default();
    let [mut olga, nora] = [0; 2].map(|_| flood.stranger(community, from));
    flood.reacts(&olga, community, thread, None, from + 1);
    let founding = Some(IssuerBasis::Founding);
    let hers = flood.says(gail, community, thread, None, founding, "Hello", from + 10);
    let second = match lacking {
        Lacking::Evidence => {
            olga.declaration = match bad {
                true => nora.declaration,
                false => {
                    flood
                        .person(olga.key.clone(), community, from + 5)
                        .declaration
                }
            };
            flood.reacts(&olga, community, thread, None, from + 20)
        }
        Lacking::Parent => {
            let at = if bad { from + 30 } else { from + 15 };
            let noras = flood.reacts(&nora, community, thread, None, at);
            flood.unlisted = 2..3;
            flood.reacts(&olga, community, thread, Some(noras), from + 20)
        }
    };
    (flood, hers, second)
}

/// An answer with any record refused is no work of the peer that sent it
/// (ADR 0048, 5.1b), however late that record is refused.
///
/// What Gail says is stored as it comes. What came with it lacks the
/// declaration it names, or the reply it's under, and is checked once that
/// has been fetched. In every other garden it's bad, and refused then:
/// Gail's is held all the same, and it's no work, for the days that make a
/// voucher or for the partner record.
async fn a_record_refused_once_what_it_lacked_is_here(seed: u64, free: bool) {
    let cases =
        [Lacking::Evidence, Lacking::Parent].map(|lacking| [(lacking, false), (lacking, true)]);
    for (n, (lacking, bad)) in cases.into_iter().flatten().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let (garden, gail) = garden_that_heard_gail(dir.path(), seed + n as u64, free).await;
        let (community, jo) = (garden.community, &garden.jo);
        let (flood, hers, olgas) = one_answer(&garden, &gail, lacking, bad);
        let (_router, mallory) = garden.mallory(flood).await;
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();

        let case = format!("{lacking:?}, bad: {bad}, room to wait in: {free}");
        let told = told(jo, mallory.id());
        let (with, came_as) = &told.came[&hers];
        assert_eq!(*came_as, CameAs::Stored { woke: 0 }, "{case}");
        let (request, came_as) = &told.came[&olgas];
        assert_eq!(request, with, "in one answer: {case}");
        let first = if free {
            CameAs::Waiting
        } else {
            CameAs::InHand
        };
        assert_eq!(*came_as, first, "{case}");
        let then = &told.then[&olgas];
        assert_eq!(matches!(then, CameAs::Refused(_)), bad, "{case}: {then:?}");
        assert!(jo.community_stored(&hers).unwrap(), "{case}");
        assert_eq!(jo.community_stored(&olgas).unwrap(), !bad, "{case}");
        let work = if bad {
            vec![]
        } else {
            vec![garden.gail.public()]
        };
        assert_eq!(told.noted, work, "{case}");
        let partner = worked_with(jo, &community, mallory.id());
        assert_eq!(partner, !bad, "{case}");
    }
}

/// With nothing free the one that lacks something is in hand meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_no_work_once_a_reply_of_it_in_hand_is_refused() {
    a_record_refused_once_what_it_lacked_is_here(940, false).await;
}

/// With room to spare it waits in the store.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_no_work_once_a_reply_of_it_that_waited_is_refused() {
    a_record_refused_once_what_it_lacked_is_here(945, true).await;
}

/// The same where that takes longer than the pull. Mallory's peer ends the
/// connection when it's asked for the path above Olga's reply, which waits.
/// Until it's decided, what Gail said is nobody's work yet. The next pull
/// brings the path. If Olga's is good, Gail's is noted then; if it's
/// refused, it never is.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_no_work_until_a_later_pull_decides_a_reply_of_it_that_waits() {
    for bad in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let seed = 950 + u64::from(bad);
        let (garden, gail) = garden_that_heard_gail(dir.path(), seed, true).await;
        let (community, jo) = (garden.community, &garden.jo);
        let (flood, hers, olgas) = one_answer(&garden, &gail, Lacking::Parent, bad);
        let (_router, mallory) = garden.mallory(flood).await;
        mallory.ends_on("path");
        let first = jo.pull_community_from(&community, mallory.id()).await;
        assert!(first.is_err(), "bad: {bad}");
        let before = told(jo, mallory.id());
        assert_eq!(before.came[&hers].0, before.came[&olgas].0, "in one answer");
        assert_eq!(before.came[&olgas].1, CameAs::Waiting);
        assert!(jo.community_stored(&hers).unwrap());
        assert_eq!(rows(jo, "community_pending"), 1);
        assert!(before.noted.is_empty(), "bad: {bad}, before it's decided");
        assert!(!worked_with(jo, &community, mallory.id()), "bad: {bad}");

        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        let after = told(jo, mallory.id());
        assert_eq!(rows(jo, "community_pending"), 0);
        assert_eq!(jo.community_stored(&olgas).unwrap(), !bad);
        let then = after.then.get(&olgas);
        assert_eq!(
            matches!(then, Some(CameAs::Refused(_))),
            bad,
            "the log says what became of it: {then:?}"
        );
        let work = if bad {
            vec![]
        } else {
            vec![garden.gail.public()]
        };
        assert_eq!(after.noted, work, "bad: {bad}");
        assert_eq!(worked_with(jo, &community, mallory.id()), !bad);
    }
}

/// And where a round decides it. Zoe names the vouchers that made her a
/// member, which are here and not walked yet, so what she says waits. In
/// the second garden Nora and Olga signed them, who are no members. The
/// round walks them, and Zoe's is stored or refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_no_work_until_a_round_decides_a_reply_of_it_that_waits() {
    for bad in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let seed = 952 + u64::from(bad);
        let (garden, gail) = garden_that_heard_gail(dir.path(), seed, true).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        let from = now();
        let mut flood = Flood::default();
        let [zoe, nora, olga] = [0; 3].map(|_| flood.stranger(community, from));
        flood.reacts(&zoe, community, thread, None, from + 1);
        let founding = Some(IssuerBasis::Founding);
        let hers = flood.says(&gail, community, thread, None, founding, "Hello", from + 10);
        let vouchers = match bad {
            false => garden.vouchers_for(&zoe.key.public(), from),
            true => garden.vouchers_by([&nora.key, &olga.key], &zoe.key.public(), from),
        };
        let vouchers = vouchers.map(|voucher| {
            write(jo, &voucher);
            voucher.id()
        });
        let basis = Some(IssuerBasis::Vouchers {
            vouchers: vouchers.into(),
        });
        let zoes = flood.says(&zoe, community, thread, None, basis, "Mine too", from + 20);
        let (_router, mallory) = garden.mallory(flood).await;
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        let before = told(jo, mallory.id());
        assert_eq!(before.came[&hers].0, before.came[&zoes].0, "in one answer");
        assert_eq!(before.came[&zoes].1, CameAs::Waiting);
        assert!(jo.community_stored(&hers).unwrap());
        assert!(before.noted.is_empty(), "bad: {bad}, before it's decided");
        assert!(!worked_with(jo, &community, mallory.id()), "bad: {bad}");

        jo.pull_communities().await.unwrap();
        let after = told(jo, mallory.id());
        assert_eq!(jo.community_stored(&zoes).unwrap(), !bad);
        let then = &after.then[&zoes];
        assert_eq!(matches!(then, CameAs::Refused(_)), bad, "{then:?}");
        let work = if bad {
            vec![]
        } else {
            vec![garden.gail.public()]
        };
        assert_eq!(after.noted, work, "bad: {bad}");
        assert_eq!(worked_with(jo, &community, mallory.id()), !bad);
    }
}

/// And where a round decides what it's under. Nothing is free, so Olga's
/// reply is in hand first, and then waits in the store with what's above
/// it: something Zoe says, whose vouchers aren't walked yet. Once they are,
/// Zoe's is stored. Olga's is with it, or is refused, being dated before it.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_no_work_until_a_round_decides_what_a_reply_of_it_is_under() {
    for bad in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let seed = 956 + u64::from(bad);
        let (garden, gail) = garden_that_heard_gail(dir.path(), seed, false).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        let from = now();
        let mut flood = Flood::default();
        let [zoe, olga] = [0; 2].map(|_| flood.stranger(community, from));
        flood.reacts(&olga, community, thread, None, from + 1);
        let founding = Some(IssuerBasis::Founding);
        let hers = flood.says(&gail, community, thread, None, founding, "Hello", from + 10);
        let vouchers = garden.vouchers_for(&zoe.key.public(), from).map(|voucher| {
            write(jo, &voucher);
            voucher.id()
        });
        let basis = Some(IssuerBasis::Vouchers {
            vouchers: vouchers.into(),
        });
        let at = if bad { from + 30 } else { from + 15 };
        let zoes = flood.says(&zoe, community, thread, None, basis, "Mine too", at);
        flood.unlisted = 2..3;
        let olgas = flood.reacts(&olga, community, thread, Some(zoes), from + 20);
        let (_router, mallory) = garden.mallory(flood).await;
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        let before = told(jo, mallory.id());
        assert_eq!(before.came[&hers].0, before.came[&olgas].0, "in one answer");
        assert_eq!(before.came[&olgas].1, CameAs::InHand);
        assert_eq!(before.then[&olgas], CameAs::Waiting);
        assert!(jo.community_stored(&hers).unwrap());
        assert_eq!(rows(jo, "community_pending"), 2);
        assert!(before.noted.is_empty(), "bad: {bad}, before it's decided");

        jo.pull_communities().await.unwrap();
        let after = told(jo, mallory.id());
        assert!(jo.community_stored(&zoes).unwrap());
        assert_eq!(jo.community_stored(&olgas).unwrap(), !bad);
        let then = &after.then[&olgas];
        assert_eq!(matches!(then, CameAs::Refused(_)), bad, "{then:?}");
        let work = if bad {
            vec![]
        } else {
            vec![garden.gail.public()]
        };
        assert_eq!(after.noted, work, "bad: {bad}");
        assert_eq!(worked_with(jo, &community, mallory.id()), !bad);
    }
}

/// And where a round walks a voucher of it. A voucher is stored before its
/// walk, and is work once that finds it valid. Zoe names two, which come in
/// one answer, and until the round it's nobody's work.
///
/// Hal and Gail are members, so in the first garden both vouchers are
/// valid. In the second Nora signed one, who is no member: it's refused, and
/// Hal's, which came with it, is no work either. In the third no member
/// signed one. The last is the second again, with something Gail says in an
/// answer of its own. That's work at once, whatever becomes of the vouchers.
#[tokio::test(flavor = "multi_thread")]
async fn a_voucher_is_no_work_until_a_round_finds_it_valid() {
    let gardens = [(0, false), (1, false), (2, false), (1, true)];
    for (n, (strangers, beside)) in gardens.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let (garden, gail) = garden_that_heard_gail(dir.path(), 990 + n as u64, true).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        let (gails, hals) = (garden.gail.public(), garden.hal.public());
        let from = now();
        let mut flood = Flood::default();
        let [zoe, nora, olga] = [0; 3].map(|_| flood.stranger(community, from));
        let by = match strangers {
            0 => [&garden.hal, &garden.gail],
            1 => [&garden.hal, &nora.key],
            _ => [&olga.key, &nora.key],
        };
        let vouchers = garden.vouchers_by(by, &zoe.key.public(), from);
        let ids = vouchers.each_ref().map(|voucher| voucher.id());
        flood.declarations.extend(ids.into_iter().zip(vouchers));
        let basis = Some(IssuerBasis::Vouchers {
            vouchers: ids.into(),
        });
        flood.says(&zoe, community, thread, None, basis, "Mine too", from + 1);
        let founding = Some(IssuerBasis::Founding);
        let hers = beside
            .then(|| flood.says(&gail, community, thread, None, founding, "Hello", from + 10));
        let (_router, mallory) = garden.mallory(flood).await;
        let peer = mallory.id();
        jo.pull_community_from(&community, peer).await.unwrap();
        let case = format!("{strangers} by no member, Gail's words beside them: {beside}");
        let before = told(jo, peer);
        for id in ids {
            assert_eq!(before.came[&id].1, CameAs::Stored { woke: 0 }, "{case}");
        }
        assert_eq!(before.came[&ids[0]].0, before.came[&ids[1]].0, "{case}");
        if let Some(hers) = hers {
            assert_ne!(before.came[&hers].0, before.came[&ids[0]].0, "{case}");
        }
        let hers = if beside { vec![gails] } else { vec![] };
        assert_eq!(before.noted, hers, "{case}, before the walk");
        assert_eq!(worked_with(jo, &community, peer), beside, "{case}");

        jo.pull_communities().await.unwrap();
        let mut after = told(jo, peer);
        let held = ids.map(|id| jo.community_stored(&id).unwrap());
        assert_eq!(held, [strangers < 2, strangers < 1], "{case}");
        let mut work = if strangers == 0 {
            vec![gails, hals]
        } else {
            vec![]
        };
        after.noted.sort();
        work.sort();
        assert_eq!(after.noted, work, "{case}");
        let partner = worked_with(jo, &community, peer);
        assert_eq!(partner, beside || strangers == 0, "{case}");

        // Once: another round finds nothing more to note.
        jo.pull_communities().await.unwrap();
        assert_eq!(told(jo, peer).noted, [], "{case}");
    }
}

/// A record that names the vouchers that made its signer a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// Zoe's receipt for Alice's placement.
    Receipt,
    /// Gail's sponsorship of a post. She's a founder, and names vouchers all
    /// the same.
    Sponsorship,
}

/// What Mallory's peer earns at Jo's node with a record that names two
/// vouchers, before a round walks those and after it: whose records are
/// noted as its work, and whether it's one the node has worked with.
///
/// The record comes in one answer with something Hal wrote. In the first
/// garden the vouchers are Hal's and Ida's, who are members, so its signer is
/// one too. In the second Nora signed one, who is nobody there. The round
/// finds that out. A receipt was the peer's to check, so what came with it
/// waited, and nothing of that answer is work. A sponsorship wasn't, so what
/// Hal wrote is work at once and stays that. The last is the second again,
/// with something else of Hal's in an answer of its own.
async fn what_it_earns(what: Naming, seed: u64) {
    let (mut found, mut due) = (Vec::new(), Vec::new());
    let gardens = [(false, false), (true, false), (true, true)];
    for (seed, (nobody, beside)) in (seed..).zip(gardens) {
        let dir = tempfile::tempdir().unwrap();
        let garden = Garden::planted(dir.path(), seed).await;
        let (community, jo, hal) = (garden.community, &garden.jo, &garden.hal);
        let from = now();
        let [zoe, nora] = [0; 2].map(|_| SecretKey::generate());
        let signer = match what {
            Naming::Receipt => &zoe,
            Naming::Sponsorship => &garden.gail,
        };
        let other = if nobody { &nora } else { &garden.ida };
        let vouchers = garden.vouchers_by([hal, other], &signer.public(), from);
        let member_basis = IssuerBasis::Vouchers {
            vouchers: vouchers.each_ref().map(|voucher| voucher.id()).into(),
        };
        let body = match what {
            Naming::Receipt => CommunityBody::Receipt(Receipt {
                placement: garden.placed().await,
                member_basis,
            }),
            Naming::Sponsorship => CommunityBody::Sponsorship(Sponsorship {
                post: ObjectId::of(b"what Zoe posted"),
                author: zoe.public(),
                writer_basis: WriterBasis::Founding,
                member_basis,
            }),
        };
        let record = sign(signer, Some(community), body, from + 1);
        let [beans, peas] = ["Beans", "Peas"].map(|text| note(hal, community, text, from));

        let mut flood = Flood::default();
        let membership = vouchers.iter().map(|v| (Scope::Membership, v.clone()));
        flood.others.extend(membership);
        for obj in [&record, &beans] {
            flood.others.push((Scope::Content, obj.clone()));
        }
        if beside {
            flood.others.push((Scope::Content, peas.clone()));
            flood.alone.push(peas.id());
        }
        let (_router, mallory) = garden.mallory(flood).await;
        let peer = mallory.id();
        jo.pull_community_from(&community, peer).await.unwrap();
        let before = told(jo, peer);
        for obj in vouchers.iter().chain([&record, &beans]) {
            assert_eq!(before.came[&obj.id()].1, CameAs::Stored { woke: 0 });
        }
        let answer = |obj: &SignedObject| before.came[&obj.id()].0;
        assert_eq!(answer(&record), answer(&beans));
        assert!(!beside || answer(&peas) != answer(&record));
        let worked = worked_with(jo, &community, peer);
        jo.pull_communities().await.unwrap();
        let mut after = told(jo, peer).noted;
        after.sort();
        let worked_since = worked_with(jo, &community, peer);
        found.push((before.noted, worked, after, worked_since));

        let waits = what == Naming::Receipt;
        let hals = |yes: bool| yes.then(|| hal.public());
        let at_once: Vec<_> = hals(!waits).into_iter().chain(hals(beside)).collect();
        // The two vouchers and the record, and what waited with it.
        let mut later = vec![hal.public(), other.public(), signer.public()];
        later.extend(hals(waits));
        later.sort();
        later.retain(|_| !nobody);
        let worked = !at_once.is_empty();
        due.push((at_once, worked, later, worked || !nobody));
        // Once: another round finds nothing more to note.
        jo.pull_communities().await.unwrap();
        assert_eq!(told(jo, peer).noted, []);
    }
    assert_eq!(found, due, "{what:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_is_no_work_until_a_round_finds_its_signer_a_member() {
    what_it_earns(Naming::Receipt, 940).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sponsorship_is_no_work_until_a_round_finds_its_signer_a_member() {
    what_it_earns(Naming::Sponsorship, 943).await;
}

/// Work in a community is of its own records. Jo's node carries Birds as well,
/// and Mallory's peer lists something of that community's among Gardeners'.
/// Gail wrote it, a member there. It's stored in Birds, and earns the peer
/// nothing in Gardeners.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_of_another_community_is_no_work_in_this_one() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 946).await;
    let (gardeners, jo) = (garden.community, &garden.jo);
    let gail = || vec![garden.gail.public()];
    let birds = found_named(&garden.alice, "Birds", gail(), gail()).await;
    jo.subscribe_community(&birds, Some(media(&garden.alice).await))
        .await
        .unwrap();
    hears(jo, birds, &[&garden.alice]).await;
    jo.take_standing_events();
    let theirs = note(&garden.gail, birds, "A robin", now());
    let mut flood = Flood::default();
    flood.others.push((Scope::Content, theirs.clone()));
    let (_router, mallory) = garden.mallory(flood).await;
    let peer = mallory.id();
    jo.pull_community_from(&gardeners, peer).await.unwrap();
    jo.pull_communities().await.unwrap();
    let told = told(jo, peer);
    assert_eq!(told.came[&theirs.id()].1, CameAs::Stored { woke: 0 });
    assert_eq!(told.noted, []);
    assert!(!worked_with(jo, &gardeners, peer));
}

/// The delete that comes beside what Gail said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WithIt {
    /// Hers, of it.
    Gails,
    /// Olga's, of it.
    Olgas,
    /// The same. The list names it too, so it comes by itself first.
    OlgasTwice,
    /// Gail's, of something else she said.
    OfAnother,
}

/// And of what comes beside a record. Mallory's peer sends what Gail said
/// with a delete, which a node looks at first. Gail is a member, so her own
/// is stored at once, and both are that peer's work. Olga's waits for what
/// it names, and is refused once that's here. One of something else is
/// refused as it comes. What Gail said is stored each time, and beside a
/// bad delete it's no work.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_with_somebody_elses_delete_beside_it_is_no_work() {
    use WithIt::*;
    for (n, which) in [Gails, Olgas, OlgasTwice, OfAnother]
        .into_iter()
        .enumerate()
    {
        let dir = tempfile::tempdir().unwrap();
        let (garden, gail) = garden_that_heard_gail(dir.path(), 960 + n as u64, true).await;
        let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
        let from = now();
        let mut flood = Flood::default();
        let olga = flood.stranger(community, from);
        let founding = Some(IssuerBasis::Founding);
        let hers = flood.says(&gail, community, thread, None, founding, "Hello", from + 10);
        let (by, of) = match which {
            Gails => (&gail, hers),
            Olgas | OlgasTwice => (&olga, hers),
            OfAnother => (&gail, garden.tomatoes),
        };
        let body = CommunityBody::Delete(CommunityDelete::own(of));
        let deleted = sign(&by.key, Some(community), body, from + 20);
        flood.deletes.insert(hers, deleted.clone());
        if which == OlgasTwice {
            flood.lists(&deleted, from + 20);
        }
        let (_router, mallory) = garden.mallory(flood).await;
        jo.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        let told = told(jo, mallory.id());
        let (request, came_as) = &told.came[&deleted.id()];
        assert_eq!(*request, told.came[&hers].0, "in one answer: {which:?}");
        let then = told.then.get(&deleted.id());
        let refused = |became: &CameAs| matches!(became, CameAs::Refused(_));
        match which {
            Gails => assert_eq!(*came_as, CameAs::Stored { woke: 0 }),
            Olgas => assert!(*came_as == CameAs::Waiting && refused(then.unwrap())),
            OlgasTwice => assert!(*came_as == CameAs::Had && refused(then.unwrap())),
            OfAnother => assert!(refused(came_as)),
        }
        let good = which == Gails;
        assert!(jo.community_stored(&hers).unwrap(), "{which:?}");
        assert_eq!(jo.community_stored(&deleted.id()).unwrap(), good);
        let work = if good {
            vec![garden.gail.public()]
        } else {
            vec![]
        };
        assert_eq!(told.noted, work, "{which:?}");
        assert_eq!(worked_with(jo, &community, mallory.id()), good, "{which:?}");
    }
}

/// The same of a placement. Faye's node is new, and Mallory's peer gives it
/// all that Alice's node has: Alice's placement and the receipts for it,
/// in one answer. In the second garden a withdrawal of the placement comes
/// beside it, which Gail signed. It waits for the placement, is refused
/// once that's stored, and none of the answer is work.
#[tokio::test(flavor = "multi_thread")]
async fn a_placement_with_somebody_elses_withdrawal_beside_it_is_no_work() {
    for bad in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let garden = Garden::planted(dir.path(), 958 + u64::from(bad)).await;
        let (community, placed) = (garden.community, garden.placed().await);
        let mut flood = Flood::default();
        let body = CommunityBody::PlacementWithdrawal(PlacementWithdrawal { placement: placed });
        let withdrawal = sign(&garden.gail, Some(community), body, now());
        if bad {
            flood.withdrawals.insert(placed, withdrawal.clone());
        }
        let (_router, mallory) = garden.mallory(flood).await;
        let faye = start(dir.path(), &garden.net, "Faye").await;
        faye.subscribe_community(&community, Some(mallory.id()))
            .await
            .unwrap();
        faye.take_standing_events();
        faye.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        let told = told(&faye, mallory.id());
        assert!(faye.community_stored(&placed).unwrap());
        assert!(!faye.community_stored(&withdrawal.id()).unwrap());
        let came = told.came.get(&withdrawal.id());
        assert_eq!(came.is_some(), bad);
        if let Some((request, came_as)) = came {
            assert_eq!(*request, told.came[&placed].0);
            assert_eq!(*came_as, CameAs::Waiting);
            let then = &told.then[&withdrawal.id()];
            assert!(matches!(then, CameAs::Refused(_)), "{then:?}");
        }
        let alices = told.noted.contains(&garden.alice.identity());
        assert_eq!(alices, !bad, "{:?}", told.noted);
    }
}

/// Two of the flood's replies that Jo's node doesn't hold are taken back,
/// and it hears of that: it keeps a mark for each, and no list's entry of
/// them is fetched. Nora, a newcomer, answered one of them, and Kim, a
/// member, the other. Each answer is held under the reply it names, which
/// comes with its delete and without its text. The marks go then, the
/// deletes being here; and Kim's node, which hasn't heard, still lists
/// the text, and it isn't taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_reply_is_fetched_as_a_parent_without_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 922).await;
    let (community, jo, thread) = (garden.community, &garden.jo, garden.thread());
    let (_router, mallory) = garden.mallory(crowd(&garden, 30)).await;
    let flood = &mallory.flood;
    for node in [&garden.alice, &garden.kim] {
        node.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        assert_eq!(holds(node, flood), 300);
    }
    garden.has_room_for(100).await;
    hears(jo, community, &[&garden.alice]).await;
    let gone: Vec<_> = lacks(jo, flood)[..2]
        .iter()
        .map(|d| d.reply.clone())
        .collect();
    let ids: Vec<ObjectId> = gone.iter().map(|reply| reply.id()).collect();
    seen(jo, flood);
    for reply in &gone {
        let taken_back = delete(&flood.keys[&reply.signer()], community, reply);
        write(&garden.alice, &taken_back);
    }
    let heard = hears(jo, community, &[&garden.alice]).await;
    assert_eq!((heard.fetched, heard.tombstones), (2, 2), "{heard:?}");
    assert_eq!(rows(jo, "community_reply_tombstones"), 2);

    let mut noras = Flood::default();
    let nora = noras.stranger(community, now() - MINUTE);
    let hers = noras.reacts(&nora, community, thread, Some(ids[0]), now());
    let (_noras, faye) = garden.mallory(noras).await;
    garden
        .alice
        .pull_community_from(&community, faye.id())
        .await
        .unwrap();
    let kims = reply(
        &garden.kim,
        community,
        garden.tomatoes,
        Some(ids[1]),
        "Well said",
    )
    .await;
    hears(&garden.alice, community, &[&garden.kim]).await;
    hears(jo, community, &[&garden.alice]).await;
    let came = seen(jo, flood);
    assert!(ids.iter().all(|id| !came.from_lists.contains(id)));
    let text = async |id: ObjectId| text_of(jo, community, garden.tomatoes, id).await;
    for (id, answer) in ids.iter().zip([hers, kims]) {
        let came = came.replies[id];
        assert_eq!((came.times, came.stored), (1, 1), "{came:?}");
        assert!(jo.community_stored(id).unwrap());
        assert_eq!(text(*id).await, None);
        assert!(text(answer).await.is_some(), "held under it");
    }
    assert_eq!(rows(jo, "community_reply_tombstones"), 0);

    hears(jo, community, &[&garden.kim]).await;
    let came = seen(jo, flood);
    for id in &ids {
        assert!(!came.from_lists.contains(id) && !came.replies.contains_key(id));
        assert_eq!(text(*id).await, None);
    }
}

/// Jo's node is full of the flood when Jo opens the thread. Looking for
/// more asks a peer for every reply of the thread the node lacks, which
/// its rounds pass by: the owner asked. What there's no room for is told
/// to Jo as found and not kept. The rounds after that fetch none of it.
#[tokio::test(flavor = "multi_thread")]
async fn an_opened_thread_is_read_whatever_the_level() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 923).await;
    let (community, jo) = (garden.community, &garden.jo);
    let (_router, mallory) = garden.mallory(crowd(&garden, 30)).await;
    let flood = &mallory.flood;
    garden
        .alice
        .pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    garden.has_room_for(100).await;
    hears(jo, community, &[&garden.alice]).await;
    let lacked: HashSet<ObjectId> = lacks(jo, flood).iter().map(|d| d.reply.id()).collect();
    seen(jo, flood);

    let (mut brought, mut not_kept, mut pages) = (0, 0, 0);
    loop {
        let looked = look(jo, community, garden.tomatoes).await;
        brought += looked.replies as usize;
        not_kept += looked.not_kept as usize;
        pages += 1;
        if !looked.reading.more {
            break;
        }
        assert!(pages < 10, "{looked:?}");
    }
    let came = seen(jo, flood);
    let stored: usize = came.replies.values().map(|c| c.stored).sum();
    eprintln!(
        "{pages} pages: {} of {} it lacked came, {brought} brought, {not_kept} not kept",
        came.replies.len(),
        lacked.len(),
    );
    assert!(lacked.iter().all(|id| came.replies.contains_key(id)));
    assert!(came.replies.values().all(|c| c.times == 1));
    assert_eq!(brought, stored);
    assert!(not_kept > 0 && not_kept + brought >= lacked.len());
    assert_eq!(came.from_lists, HashSet::new());

    let here = holds(jo, flood);
    let mut later = 0;
    for _ in 0..5 {
        later += jo.pull_communities().await.unwrap().fetched;
    }
    assert_eq!((later, holds(jo, flood)), (0, here));
}

/// What a list can't tell: what a reply is under. Ned's replies are a
/// chain, and Jo's node has room for the top of it. The next would only
/// fit in the place of the one it's under, and the node can't know that
/// before it has it. So the rest of the chain is asked for, once from
/// each of five lists, though each of them is under one that has just been
/// refused. None of it is stored, and once the lists are read the rounds
/// fetch nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_chain_that_went_from_its_tip_is_asked_for_at_most_once_from_each_list() {
    let dir = tempfile::tempdir().unwrap();
    let garden = Garden::planted(dir.path(), 924).await;
    let (community, jo) = (garden.community, &garden.jo);
    let faye = start(dir.path(), &garden.net, "Faye").await;
    faye.subscribe_community(&community, Some(media(&garden.alice).await))
        .await
        .unwrap();
    hears(&faye, community, &[&garden.alice, &garden.alice]).await;
    let (chain, flood) = chain_and_crowd(&garden, 29);
    let (_router, mallory) = garden.mallory(flood.clone()).await;
    let honest = [&garden.alice, &garden.kim, &garden.jimmy, &faye];
    for node in honest {
        node.pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        assert_eq!(holds(node, &flood), 300);
    }
    garden.has_room_for(100).await;
    let mut times: HashMap<ObjectId, usize> = HashMap::new();
    let mut stored: HashMap<ObjectId, usize> = HashMap::new();
    let mut tops = Vec::new();
    let lists = honest.len() + 1;
    for n in 0..lists {
        match honest.get(n) {
            Some(node) => hears(jo, community, &[node]).await,
            None => jo
                .pull_community_from(&community, mallory.id())
                .await
                .unwrap(),
        };
        let came = came(jo, &flood);
        for id in &chain {
            let one = came.get(id).copied().unwrap_or_default();
            assert!(one.times <= 1, "once from a list: {one:?}");
            *times.entry(*id).or_default() += one.times;
            *stored.entry(*id).or_default() += one.stored;
        }
        let here = |id: &&ObjectId| jo.community_stored(id).unwrap();
        tops.push(chain.iter().take_while(here).count());
        assert_eq!(chain.iter().filter(here).count(), tops[n], "from the top");
    }
    let all: usize = times.values().sum();
    eprintln!("{all} arrivals of ten over {lists} lists; held after each: {tops:?}");
    assert!(tops.iter().all(|top| *top > 0 && *top < 10));
    assert!(stored.values().all(|times| *times <= 1), "{stored:?}");

    for node in honest {
        garden.meets(media(node).await).await;
    }
    garden.meets(mallory.id()).await;
    let mut later = 0;
    for _ in 0..5 {
        later += jo.pull_communities().await.unwrap().fetched;
    }
    assert_eq!(later, 0);
}
