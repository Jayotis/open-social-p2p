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

use discussion::{DAY, MINUTE, delete, media, now, sign, start, write};
use flood::{Drop, Flood, Hints, Mallory};
use iroh::{EndpointId, protocol::Router};
use osp_node::{
    Node,
    community::{CameAs, StandingEvent},
    simnet::SimNet,
};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, PublicKey, SecretKey,
    closing::ThreadClosure,
    community::{ThreadId, thread_id},
    rpc::ClientRequest,
};
use replies::*;

/// Gardeners on the nodes of three of its founding members, with Alice's
/// thread open in it, and Jo's node, which subscribes. Gail is a founder
/// and a founding member too, whose key the test holds.
struct Garden {
    net: SimNet,
    alice: Node,
    kim: Node,
    jimmy: Node,
    jo: Node,
    gail: SecretKey,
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
        let gail = SecretKey::generate();
        let hers = [gail.public()];
        let (community, tomatoes) = open_thread_by(&alice, &kim, &jimmy, &hers, &hers).await;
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
            community,
            tomatoes,
        }
    }

    fn thread(&self) -> ThreadId {
        thread_id(&self.community, &self.tomatoes)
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

    /// Mallory's peer, with `flood` in its list from now on.
    async fn mallory(&self, flood: Flood) -> (Router, Mallory) {
        let behind = media(&self.alice).await;
        let (router, mallory) = Mallory::spawn(&self.net, behind, flood).await;
        mallory.opens();
        (router, mallory)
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
    /// The peers whose lists are read again from their start, there being
    /// room.
    again: Vec<EndpointId>,
    /// The peers that sent something the node counts as bad data.
    bad: Vec<EndpointId>,
}

fn seen(node: &Node, flood: &Flood) -> Seen {
    let mut seen = Seen::default();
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
            _ => continue,
        };
        if !flood.place.contains_key(&id) {
            continue;
        }
        let one = seen.replies.entry(id).or_default();
        one.times += usize::from(sent);
        one.stored += usize::from(matches!(came_as, CameAs::Stored { .. }));
        one.refused += usize::from(matches!(came_as, CameAs::NoRoom { .. }));
    }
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
/// What does come again comes once from each list and is refused each
/// time. A list gives no size, so the node asks its store of the smallest
/// reply there is, and a reaction is a little larger than that: of an
/// identity just below those who hold the most, an older one that would
/// put it level with them is asked for.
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
    for came in of_flood.values().filter(|c| c.times > 1) {
        assert!(came.times <= 5, "once from each list: {came:?}");
        assert_eq!(came.refused, came.times - came.stored, "{came:?}");
    }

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
    let missing: Vec<ObjectId> = lacks(jo, &neds).iter().map(|d| d.reply.id()).collect();
    assert!(!missing.is_empty() && missing.len() < 10, "{missing:?}");

    // Someone takes back what Jo's node holds of theirs: it keeps the
    // records, and reads no list again.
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
/// reply that one of the flood signed it, before anything else. That
/// can't be checked without fetching it, and Jo's node passes it by. In
/// Mallory's list: it remembers nothing of it, and takes it from the next
/// peer that lists it.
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
    let first = &theirs.all[0];
    mallory.says_of(
        neds,
        Hints {
            author: Some(first.reply.signer()),
            published_ms: Some(first.published_ms - 1),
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
