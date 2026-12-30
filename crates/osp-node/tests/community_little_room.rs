//! A community's talk on a node with little room, on real nodes (ADR
//! 0049, 6.0d, "Room, clarified"), on the simulated network.
//!
//! The store's tests hold the rules of room one record at a time. These
//! have a node's own budget and its rounds apply them, where what the
//! budget counts and what the store does have to agree. Jo's node is
//! given room for a few replies, five times over:
//!
//! - **What went comes back when it fits, and not before.** Jo's node
//!   lets the members' oldest replies go for want of room. Left with
//!   room for most of one more, it fetches nothing in the rounds that
//!   follow: it used to list everything again and fetch what it had let
//!   go, every round. A new reply still comes, in the oldest's place.
//!   Given room for all of it, it fetches what went, once.
//! - **A room full of the owner's own replies.** They never go. With
//!   room for no more, Kim's replies are passed by without being
//!   fetched, round after round; with room for less than one, each is
//!   fetched once and no more. The community isn't marked behind for
//!   either, and Kim's replies come when Jo raises her budget.
//! - **What the owner answered stays, and nothing counts on its room.**
//!   Jo answers Kim's replies, and the room is full. Her answers never
//!   go, so Kim's replies above them don't either. Gail's note and
//!   Jimmy's replies, offered by three nodes, aren't fetched: the budget
//!   used to count Kim's replies as room, fetch the note, find none,
//!   mark the community behind, find "room again" the next round and
//!   start every list over, fetching all of it from every peer, every
//!   round. The community is behind, which is so. With room for half a
//!   reply, each new one is fetched once from each list and no more.
//!   With room for all of it, all of it comes: what was refused is
//!   counted once, not once for each peer that offered it.
//! - **A record with no room is tried again when there's more.** Gail's
//!   note is larger than everything that could go for it. It's fetched,
//!   refused, and the community is behind. Its lists start over once,
//!   since talk could give way, and it's refused again. After that
//!   nothing is fetched for it until there's a tenth of the room more
//!   than when it was last tried: it used to be fetched every round.
//!   Talk goes on meanwhile, and when Jo gives it room the note comes.
//!   A second note, which only Kim's node lists, is met rounds after the
//!   lists start over: the node remembers the room it tried with, where
//!   it used to start its lists over at every meeting.
//! - **Newcomers have their tenth, and no more than it at anyone's
//!   cost.** The room is full of members' talk when Ned and Nora, two
//!   newcomers, answer. A member's oldest reply goes for theirs while
//!   they hold less than a tenth of discussion's half, and both have
//!   something there. Past it no member's reply goes for a newcomer's,
//!   and no file's copy; and when a file or a member wants room,
//!   newcomers keep what they hold of their tenth.
//!
//! A round pulls from peers drawn at random; Jo's node knows Alice's
//! alone. The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::path::Path;

use discussion::{MINUTE, media, pass, sign, start, write};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, ObjectId, SecretKey,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse, SubscriptionState, ThreadReply},
};
use replies::*;

const KB: u64 = 1000;
/// What a node keeps for a reply it let go for room, counted in the same
/// room (ADR 0049, 6.0h, amended 2026-12-29).
const ENTRY: u64 = 160;

/// Room for everything these tests say, and to spare.
const PLENTY: u64 = 2000 * KB;

/// What a reply says to be nearly as long as one may be.
fn long(n: usize, name: &str) -> String {
    let text = format!(
        "{n:02} from {name}: {}",
        "and another thing about tomatoes ".repeat(118)
    );
    assert!(text.len() > 3_900 && text.len() <= 4_000);
    text
}

/// The replies of `said` that `node` holds under `post`, as their places
/// in `said`.
fn among(thread: &[ThreadReply], said: &[ObjectId]) -> Vec<usize> {
    (0..said.len())
        .filter(|n| thread.iter().any(|r| r.reply == said[*n]))
        .collect()
}

fn state(node: &Node, community: &CommunityId) -> SubscriptionState {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("subscribed")
        .state
}

/// Bytes of the records `node` keeps for `community`, talk among them.
fn records(node: &Node, community: &CommunityId) -> u64 {
    node.community_record_bytes(community).unwrap().0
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

/// The community is whole on `node`: subscribed, its thread placed,
/// within `room`, and nothing it can't do without was passed over.
async fn whole(node: &Node, community: CommunityId, post: ObjectId, room: u64, when: &str) {
    assert_eq!(state(node, &community), SubscriptionState::Active, "{when}");
    assert!(placed(node, community, post).await, "{when}");
    assert!(!node.community_behind(&community).unwrap(), "{when}");
    let all = records(node, &community);
    let files = node.community_subscriptions().unwrap()[0].held_bytes;
    assert!(all + files <= room, "{when}: {all} + {files} of {room}");
}

/// `rounds` of `node`, a minute apart: what they fetched.
async fn rounds(node: &Node, rounds: usize) -> usize {
    let mut fetched = 0;
    for _ in 0..rounds {
        pass(MINUTE);
        let pulled = node.pull_communities().await.unwrap();
        assert_eq!(pulled.failed, 0, "{pulled:?}");
        fetched += pulled.fetched;
    }
    fetched
}

/// Alice, Kim and Jimmy each say `each` long replies under `post`, a
/// second apart, and `jo`'s node hears them all. Gives the replies, what
/// one takes of a node's room, and what `jo`'s node holds for the
/// community beside them: its other records, and the three declarations
/// their replies stand on.
async fn members_say(
    members: &[&Node; 3],
    jo: &Node,
    community: CommunityId,
    post: ObjectId,
    each: usize,
) -> (Vec<ObjectId>, u64, u64) {
    let alice = members[0];
    let mut said = Vec::new();
    let mut first = 0;
    for n in 0..each {
        for (node, name) in members.iter().zip(["Alice", "Kim", "Jimmy"]) {
            said.push(reply(node, community, post, None, &long(n, name)).await);
            pass(1000);
        }
        hears(alice, community, &members[1..]).await;
        hears(jo, community, &[alice]).await;
        if n == 0 {
            first = records(jo, &community);
        }
    }
    let one = (records(jo, &community) - first) / (3 * (each as u64 - 1));
    (said, one, first - 3 * one)
}

/// What went comes back when it fits, and not before.
async fn what_went_comes_back_when_it_fits(dir: &Path) {
    let net = SimNet::new(671);
    let alice = start(dir, &net, "Alice").await;
    let kim = start(dir, &net, "Kim").await;
    let jimmy = start(dir, &net, "Jimmy").await;
    let jo = start(dir, &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;
    jo.set_community_quota(PLENTY).await.unwrap();
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;

    // Twelve replies, a second apart, and Jo's node has them all.
    let members = [&alice, &kim, &jimmy];
    let (mut said, one, beside) = members_say(&members, &jo, community, tomatoes, 4).await;
    let holds = async || among(&thread(&jo, community, tomatoes).await, &said);
    assert_eq!(holds().await.len(), 12);

    // Room for two of them and most of a third: the ten oldest go.
    let room = beside + 2 * one + one * 9 / 10;
    // A tenth of the room is less than what's free, which is all a round
    // asked before it listed discussion from further back again.
    assert!(room / 10 < one * 8 / 10, "{beside} and {one} a reply");
    jo.set_community_quota(room).await.unwrap();
    rounds(&jo, 1).await;
    assert_eq!(holds().await, [10, 11], "the newest two");
    whole(&jo, community, tomatoes, room, "with little room").await;

    // Rounds with nothing new fetch nothing: what went doesn't fit.
    let fetched = rounds(&jo, 5).await;
    assert_eq!(fetched, 0, "rounds with nothing new fetched {fetched}");
    assert_eq!(holds().await, [10, 11]);
    whole(
        &jo,
        community,
        tomatoes,
        room,
        "after rounds with nothing new",
    )
    .await;

    // Talk goes on: Kim's next reply comes, once, in the oldest's place.
    said.push(reply(&kim, community, tomatoes, None, &long(12, "Kim")).await);
    hears(&alice, community, &[&kim]).await;
    let holds = async || among(&thread(&jo, community, tomatoes).await, &said);
    let fetched = rounds(&jo, 3).await;
    assert_eq!(fetched, 1, "Kim's reply, once");
    assert_eq!(holds().await, [11, 12], "the newest two");
    whole(&jo, community, tomatoes, room, "after Kim's reply").await;

    // Room for all of it: what went comes back, once.
    jo.set_community_quota(PLENTY).await.unwrap();
    let fetched = rounds(&jo, 2).await;
    assert_eq!(holds().await.len(), 13, "everything said");
    assert_eq!(fetched, 11, "the eleven that went");
    assert_eq!(rounds(&jo, 3).await, 0, "and nothing after");
    whole(&jo, community, tomatoes, PLENTY, "with room again").await;

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
}

/// A room full of the owner's own replies.
async fn a_room_full_of_the_owners_own_replies(dir: &Path) {
    let net = SimNet::new(672);
    let alice = start(dir, &net, "Alice").await;
    let kim = start(dir, &net, "Kim").await;
    let jimmy = start(dir, &net, "Jimmy").await;
    let jo = start(dir, &net, "Jo").await;
    // Jo is a founding member: her replies are a member's.
    let (community, tomatoes) = open_thread_with(&alice, &kim, &jimmy, &[jo.identity()]).await;
    jo.set_community_quota(PLENTY).await.unwrap();
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;
    rounds(&jo, 1).await;
    let quiet = records(&jo, &community);

    // Jo says three things, and has room for those and 500 bytes more.
    let mut hers = Vec::new();
    for n in 0..3 {
        hers.push(reply(&jo, community, tomatoes, None, &long(n, "Jo")).await);
        pass(1000);
    }
    let one = (records(&jo, &community) - quiet) / 3;
    let room = records(&jo, &community) + 500;
    jo.set_community_quota(room).await.unwrap();
    rounds(&jo, 1).await;

    // Kim says three. No record is smaller than what Jo's node has free,
    // so they're passed by, and none is fetched: nothing here could go
    // for one.
    let mut kims = Vec::new();
    for n in 0..3 {
        kims.push(reply(&kim, community, tomatoes, None, &long(n, "Kim")).await);
        pass(1000);
    }
    hears(&alice, community, &[&kim]).await;
    let fetched = rounds(&jo, 5).await;
    let here = thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here, &hers), [0, 1, 2], "Jo's own");
    assert_eq!(among(&here, &kims), [0usize; 0], "no room for Kim's");
    assert_eq!(fetched, 0, "fetched with no room for any");
    whole(&jo, community, tomatoes, room, "full of her own").await;

    // Room for less than one more, and more than the smallest record: a
    // reply's size isn't known until it comes. Each is fetched once,
    // finds no room, and isn't fetched again.
    let room = room + one / 2;
    jo.set_community_quota(room).await.unwrap();
    let fetched = rounds(&jo, 5).await;
    let here = thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here, &hers), [0, 1, 2], "Jo's own");
    assert_eq!(among(&here, &kims), [0usize; 0], "no room for Kim's");
    assert!(fetched <= 3, "{fetched} fetched for three replies");
    whole(&jo, community, tomatoes, room, "with room for half a reply").await;

    // Jo raises her budget: Kim's replies come.
    jo.set_community_quota(PLENTY).await.unwrap();
    let fetched = rounds(&jo, 2).await;
    let here = thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here, &hers), [0, 1, 2], "Jo's own");
    assert_eq!(among(&here, &kims), [0, 1, 2], "Kim's came");
    // And her declaration, which the first of them waits for.
    assert_eq!(fetched, 4, "Kim's three");
    assert_eq!(rounds(&jo, 3).await, 0, "and nothing after");
    whole(&jo, community, tomatoes, PLENTY, "with room again").await;

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
}

/// `rounds` of `node`, a minute apart, each followed by a pull from each
/// of `peers`: what they fetched.
async fn listens(node: &Node, community: CommunityId, peers: &[&Node], rounds: usize) -> usize {
    let mut fetched = 0;
    for _ in 0..rounds {
        pass(MINUTE);
        let pulled = node.pull_communities().await.unwrap();
        assert_eq!(pulled.failed, 0, "{pulled:?}");
        fetched += pulled.fetched + hears(node, community, peers).await.fetched;
    }
    fetched
}

/// What the owner answered stays with her answers, and no record counts
/// on its room.
async fn what_the_owner_answered_stays(dir: &Path) {
    let net = SimNet::new(674);
    let alice = start(dir, &net, "Alice").await;
    let kim = start(dir, &net, "Kim").await;
    let jimmy = start(dir, &net, "Jimmy").await;
    let jo = start(dir, &net, "Jo").await;
    // Jo is a founding member, and so is Gail, whose key the test holds:
    // she writes a note, which is no part of discussion.
    let gail = SecretKey::generate();
    let (community, tomatoes) =
        open_thread_with(&alice, &kim, &jimmy, &[jo.identity(), gail.public()]).await;
    jo.set_community_quota(PLENTY).await.unwrap();
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;
    rounds(&jo, 1).await;

    // Kim says three things, and Jo answers each. Her answers never go,
    // so what they answer doesn't either: a reply is held with the one
    // it's under.
    let mut kims = Vec::new();
    for n in 0..3 {
        kims.push(reply(&kim, community, tomatoes, None, &long(n, "Kim")).await);
        pass(1000);
    }
    hears(&alice, community, &[&kim]).await;
    hears(&jo, community, &[&alice]).await;
    let before = records(&jo, &community);
    let mut hers = Vec::new();
    for (n, kims) in kims.iter().enumerate() {
        hers.push(reply(&jo, community, tomatoes, Some(*kims), &long(n, "Jo")).await);
        pass(1000);
    }
    let one = (records(&jo, &community) - before) / 3;
    let held = async || {
        let here = thread(&jo, community, tomatoes).await;
        (among(&here, &kims), among(&here, &hers))
    };
    assert_eq!(held().await, (vec![0, 1, 2], vec![0, 1, 2]));

    // Room for those and 500 bytes more: less than the smallest record.
    let room = records(&jo, &community) + 500;
    jo.set_community_quota(room).await.unwrap();
    rounds(&jo, 1).await;
    whole(&jo, community, tomatoes, room, "full of her answers").await;

    // Gail's note, and four replies of Jimmy's. Every node but Jo's has
    // them, and each offers them to hers.
    let note = discussion::note(&gail, community, &"a note ".repeat(300), discussion::now());
    write(&alice, &note);
    let mut jimmys = Vec::new();
    for n in 0..4 {
        jimmys.push(reply(&jimmy, community, tomatoes, None, &long(n, "Jimmy")).await);
        pass(1000);
    }
    hears(&alice, community, &[&jimmy]).await;
    hears(&kim, community, &[&alice]).await;
    hears(&jimmy, community, &[&alice]).await;
    let peers = [&alice, &kim, &jimmy];

    // Nothing Jo's node holds could go for either, so neither is fetched,
    // round after round: it used to count on the room of Kim's replies,
    // fetch the note, find no room, and start every list over.
    let fetched = listens(&jo, community, &peers, 5).await;
    assert_eq!(fetched, 0, "fetched with nothing that could go");
    assert_eq!(held().await, (vec![0, 1, 2], vec![0, 1, 2]));
    assert!(!discussion::stored(&jo, &note), "the note found room");
    let here = thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here, &jimmys), [0usize; 0], "Jimmy's found room");
    // The note is one of the community's other records: passed over, the
    // community is behind, and its owner is told it wants more room.
    assert!(jo.community_behind(&community).unwrap(), "not behind");
    assert_eq!(state(&jo, &community), SubscriptionState::Active);
    assert!(records(&jo, &community) <= room);

    // Room for half a reply more, and Jimmy says two more. A reply's
    // size isn't known until it comes: each of the two is fetched once
    // from each list that offers it, finds no room, and isn't fetched
    // again. The four passed by before aren't listed again, and the
    // note waits for a tenth of the room to be free.
    let room = room + one / 2;
    jo.set_community_quota(room).await.unwrap();
    for n in 4..6 {
        jimmys.push(reply(&jimmy, community, tomatoes, None, &long(n, "Jimmy")).await);
        pass(1000);
    }
    hears(&alice, community, &[&jimmy]).await;
    hears(&kim, community, &[&alice]).await;
    let fetched = listens(&jo, community, &peers, 5).await;
    assert!(
        (2..=2 * peers.len()).contains(&fetched),
        "{fetched} fetched for two replies on three lists"
    );
    let again = listens(&jo, community, &peers, 3).await;
    assert_eq!(again, 0, "fetched again with no more room");
    assert_eq!(held().await, (vec![0, 1, 2], vec![0, 1, 2]));
    let here = thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here, &jimmys), [0usize; 0], "Jimmy's found room");
    assert!(records(&jo, &community) <= room);

    // Room for the note and Jimmy's six, his declaration with them: all
    // of it comes, once. Three lists offered what was refused, and it's
    // counted once: this is less room than what the three counted
    // together, which a node used to wait for.
    let free = 6 * one + 5 * KB;
    assert!(free < 3 * 2 * one + 3 * 4 * KB, "{one} a reply");
    let room = records(&jo, &community) + free;
    assert!(room / 10 < free);
    jo.set_community_quota(room).await.unwrap();
    let fetched = listens(&jo, community, &peers, 3).await;
    assert!(discussion::stored(&jo, &note), "the note didn't come");
    let here = thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here, &jimmys), [0, 1, 2, 3, 4, 5], "Jimmy's came");
    assert_eq!(held().await, (vec![0, 1, 2], vec![0, 1, 2]));
    // The note, Jimmy's six and his declaration.
    assert_eq!(fetched, 8, "what was passed by, once");
    assert_eq!(listens(&jo, community, &peers, 3).await, 0);
    whole(&jo, community, tomatoes, room, "with room again").await;

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
}

/// A record larger than all that could go for it is tried once, and
/// again when there's more room.
async fn a_record_with_no_room_is_tried_again_when_theres_more(dir: &Path) {
    let net = SimNet::new(675);
    let alice = start(dir, &net, "Alice").await;
    let kim = start(dir, &net, "Kim").await;
    let jimmy = start(dir, &net, "Jimmy").await;
    let jo = start(dir, &net, "Jo").await;
    let gail = SecretKey::generate();
    let (community, tomatoes) = open_thread_with(&alice, &kim, &jimmy, &[gail.public()]).await;
    jo.set_community_quota(PLENTY).await.unwrap();
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;

    // Six replies by the members, and room for two of them and 500
    // bytes, with what the node keeps for each of the four that go, to
    // know them missing (ADR 0049, 6.0h, amended 2026-12-29): the newest
    // two stay, and they could go for another record.
    let members = [&alice, &kim, &jimmy];
    let (mut said, one, beside) = members_say(&members, &jo, community, tomatoes, 2).await;
    let room = beside + 2 * one + 500 + 4 * ENTRY;
    jo.set_community_quota(room).await.unwrap();
    rounds(&jo, 1).await;
    let holds = async |said: &[ObjectId]| among(&thread(&jo, community, tomatoes).await, said);
    assert_eq!(holds(&said).await, [4, 5]);
    whole(&jo, community, tomatoes, room, "with room for two").await;

    // Gail's note is larger than those two and what's free together, and
    // a tenth of the room is less than they are: "room again", by the
    // rule that starts a community's lists over.
    let note = discussion::note(
        &gail,
        community,
        &"a long note ".repeat(1000),
        discussion::now(),
    );
    let size = serde_json::to_string(&note).unwrap().len() as u64;
    assert!(
        size > 2 * one + 500 && room / 10 < 2 * one,
        "{size}, {one} a reply"
    );
    write(&alice, &note);

    // It's fetched, finds no room, and the community is behind. The
    // lists start over once, as there's room that wasn't tried, and it's
    // refused again. After that it isn't fetched: nothing has changed.
    // It used to be, every round.
    let fetched = rounds(&jo, 8).await;
    assert!(!discussion::stored(&jo, &note), "the note found room");
    assert!(jo.community_behind(&community).unwrap(), "not behind");
    assert!(fetched <= 2, "the note was fetched {fetched} times");
    assert_eq!(holds(&said).await, [4, 5], "a reply went for nothing");

    // Talk goes on in the same room: Kim's next reply comes in the
    // oldest's place, and the note isn't tried for that.
    said.push(reply(&kim, community, tomatoes, None, &long(2, "Kim")).await);
    hears(&alice, community, &[&kim]).await;
    let fetched = rounds(&jo, 4).await;
    assert_eq!(fetched, 1, "Kim's reply, once");
    assert_eq!(holds(&said).await, [5, 6]);
    assert!(jo.community_behind(&community).unwrap());

    // Jo gives it room for the note: it comes, the replies stay, and the
    // community isn't behind.
    let room = room + size + size / 4;
    jo.set_community_quota(room).await.unwrap();
    let fetched = rounds(&jo, 2).await;
    assert!(discussion::stored(&jo, &note), "the note didn't come");
    assert_eq!(fetched, 1, "the note, once");
    assert_eq!(holds(&said).await, [5, 6]);
    assert_eq!(rounds(&jo, 3).await, 0);
    whole(&jo, community, tomatoes, room, "with room for the note").await;

    // A second note, larger again than all that could go, which only
    // Kim's node lists; Jo's node pulls from Kim's every other round. It's
    // refused, and the lists start over in a round that doesn't meet it
    // again. That round used to end with the community not behind, the
    // node forgot it had tried, and each time it met the note it started
    // its lists over once more: the note was fetched at every meeting.
    let other = discussion::note(
        &gail,
        community,
        &"another long note ".repeat(860),
        discussion::now(),
    );
    let other_size = serde_json::to_string(&other).unwrap().len() as u64;
    let free = room - records(&jo, &community);
    assert!(
        other_size > 2 * one + free,
        "{other_size}, {one} a reply, {free} free"
    );
    write(&kim, &other);
    let mut fetched = 0;
    for _ in 0..4 {
        fetched += hears(&jo, community, &[&kim]).await.fetched;
        fetched += rounds(&jo, 2).await;
    }
    assert!(
        !discussion::stored(&jo, &other),
        "the second note found room"
    );
    assert!(fetched <= 2, "the second note was fetched {fetched} times");
    assert!(jo.community_behind(&community).unwrap(), "not behind");
    assert_eq!(holds(&said).await, [5, 6], "a reply went for nothing");

    // With room for it, the lists start over, and it comes the next time
    // Kim's node is pulled from, once. The round before that pull may
    // bring back replies that went, into room nothing else has asked for
    // yet; they give way to the note.
    let room = room + other_size + other_size / 4;
    jo.set_community_quota(room).await.unwrap();
    rounds(&jo, 1).await;
    let from_kim = hears(&jo, community, &[&kim]).await.fetched;
    assert!(
        discussion::stored(&jo, &other),
        "the second note didn't come"
    );
    assert_eq!(from_kim, 1, "the second note, once");
    rounds(&jo, 3).await;
    let more = hears(&jo, community, &[&kim]).await.fetched + rounds(&jo, 2).await;
    assert_eq!(more, 0, "fetched again with nothing new");
    assert!(!jo.community_behind(&community).unwrap());
    whole(&jo, community, tomatoes, room, "with room for both notes").await;

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
}

/// A file of `kb` thousand bytes that no other file shares.
fn some_file(dir: &Path, name: &str, kb: u64) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; (kb * KB) as usize];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    let (whole, holds) = node.community_file(blob).await.unwrap();
    whole && !holds.is_empty()
}

/// Newcomers have their tenth, and no more than it at anyone's cost.
async fn newcomers_have_their_tenth_and_no_more(dir: &Path) {
    let net = SimNet::new(673);
    let alice = start(dir, &net, "Alice").await;
    let kim = start(dir, &net, "Kim").await;
    let jimmy = start(dir, &net, "Jimmy").await;
    let jo = start(dir, &net, "Jo").await;
    let ned = start(dir, &net, "Ned").await;
    let nora = start(dir, &net, "Nora").await;
    // Gail is a founding member whose key the test holds: she posts the
    // note with a file.
    let gail = SecretKey::generate();
    let (community, tomatoes) = open_thread_with(&alice, &kim, &jimmy, &[gail.public()]).await;
    let alices = media(&alice).await;
    jo.set_community_quota(PLENTY).await.unwrap();
    for node in [&jo, &ned, &nora] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        hears(node, community, &[&alice, &alice]).await;
    }
    let quiet = records(&jo, &community);

    // Fifteen replies by the members, which Jo's node has.
    let members = [&alice, &kim, &jimmy];
    let (mut said, one, beside) = members_say(&members, &jo, community, tomatoes, 5).await;

    // Ned and Nora are newcomers: what they say is an emoji, four each.
    // Alice's node hears Ned's first alone, so the test knows what one
    // takes.
    let react = async |node: &Node, n: usize| -> ObjectId {
        let emoji = ["\u{1F331}", "\u{1F345}", "\u{1F525}", "\u{1F33B}"][n % 4];
        let said = reply(node, community, tomatoes, None, emoji).await;
        pass(1000);
        said
    };
    let (mut neds, mut noras) = (Vec::new(), Vec::new());
    neds.push(react(&ned, 0).await);
    hears(&alice, community, &[&ned]).await;
    let before = records(&alice, &community);
    for n in 1..4 {
        neds.push(react(&ned, n).await);
    }
    hears(&alice, community, &[&ned]).await;
    let small = (records(&alice, &community) - before) / 3;
    for n in 0..4 {
        noras.push(react(&nora, n).await);
    }
    hears(&alice, community, &[&nora]).await;

    // Room on Jo's node for eleven of the members' replies, with what
    // the node keeps for each of the four that go, and less than an
    // emoji more. Members borrow what nobody else wants: the files'
    // half, and the newcomers' tenth of discussion's, which holds two
    // emoji and not three.
    let room = beside + 11 * one + 4 * ENTRY + small / 3;
    let sure = (room - quiet) / 2 / 10;
    assert!(
        2 * small <= sure && sure < 3 * small,
        "{sure} sure, {small} each"
    );
    jo.set_community_quota(room).await.unwrap();
    let here = async || thread(&jo, community, tomatoes).await;
    assert_eq!(among(&here().await, &said), (4..15).collect::<Vec<_>>());
    whole(&jo, community, tomatoes, room, "full of members' talk").await;
    // What the newcomers' replies take of Jo's room.
    let newcomers = |here: &[ThreadReply]| -> u64 {
        small * here.iter().filter(|r| r.standing == "newcomer").count() as u64
    };

    // Jo's node hears Ned's and Nora's. The first is inside the
    // newcomers' tenth, which members borrowed: the members' oldest
    // reply goes for it. No other does: the rest have the room that one
    // left, and past their tenth a newcomer's takes only a newcomer's
    // place. Ned's came first and filled it. Nora's take the place of
    // his last, until she holds as much as he does; and each one's
    // declaration takes the place of their own last. Both have something
    // there.
    rounds(&jo, 2).await;
    let heard = here().await;
    assert_eq!(among(&heard, &said), (5..15).collect::<Vec<_>>());
    assert!(
        !among(&heard, &neds).is_empty() && !among(&heard, &noras).is_empty(),
        "Ned's {:?}, Nora's {:?}",
        among(&heard, &neds),
        among(&heard, &noras)
    );
    // What they hold past their tenth is in the room the member's reply
    // left.
    let theirs = newcomers(&heard);
    assert!(theirs <= sure + one, "{theirs} of {sure}");
    whole(&jo, community, tomatoes, room, "with the newcomers' tenth").await;
    // What found no room isn't fetched again.
    assert_eq!(rounds(&jo, 3).await, 0);

    // A file of two replies' size: the members' oldest go for it.
    // Newcomers keep what they hold of their tenth.
    let file = alice
        .import_community_file(&community, &some_file(dir, "one", 2 * one / KB))
        .await
        .unwrap();
    let note = CommunityBody::FixtureNote(FixtureNote {
        content: "one".into(),
        media: vec![file],
    });
    write(
        &alice,
        &sign(&gail, Some(community), note, discussion::now()),
    );
    rounds(&jo, 3).await;
    assert!(held(&jo, &file.blob).await, "the file didn't come");
    let with_file = here().await;
    let theirs = newcomers(&with_file);
    assert!(
        theirs <= sure && theirs + small > sure,
        "{theirs} of {sure}"
    );
    let kept = among(&with_file, &said);
    assert!(kept.len() < 10 && kept.len() >= 7, "{kept:?}");
    assert_eq!(kept, (15 - kept.len()..15).collect::<Vec<_>>());
    whole(&jo, community, tomatoes, room, "with a file").await;

    // Ned and Nora each say four more: more than is free. Past their
    // tenth no member's reply goes for one, and the file's copy stays:
    // each one's newest takes the place of their own.
    for n in 4..8 {
        neds.push(react(&ned, n).await);
        noras.push(react(&nora, n).await);
    }
    hears(&alice, community, &[&ned, &nora]).await;
    rounds(&jo, 3).await;
    assert!(held(&jo, &file.blob).await, "the file's copy went");
    let past = here().await;
    assert_eq!(among(&past, &said), kept, "a member's reply went");
    let theirs = newcomers(&past);
    assert!(theirs <= sure + one, "{theirs} of {sure}");
    let (his, hers) = (among(&past, &neds), among(&past, &noras));
    assert!(!his.is_empty() && !hers.is_empty(), "{his:?}, {hers:?}");
    assert!(his.len() + hers.len() < 16, "all they said found room");
    whole(&jo, community, tomatoes, room, "past the newcomers' tenth").await;
    assert_eq!(rounds(&jo, 3).await, 0);

    // The members want the room: Kim says two more. The members' oldest
    // go for them. Newcomers keep what they hold of their tenth, and the
    // file stays.
    for n in 5..7 {
        said.push(reply(&kim, community, tomatoes, None, &long(n, "Kim")).await);
        pass(1000);
    }
    hears(&alice, community, &[&kim]).await;
    rounds(&jo, 2).await;
    let last = here().await;
    let kept = among(&last, &said);
    assert_eq!(kept[kept.len() - 2..], [15, 16], "Kim's two came");
    assert_eq!(kept, (17 - kept.len()..17).collect::<Vec<_>>());
    let theirs = newcomers(&last);
    assert!(
        theirs <= sure && theirs + small > sure,
        "{theirs} of {sure}"
    );
    assert!(held(&jo, &file.blob).await, "the file's copy went");
    whole(&jo, community, tomatoes, room, "after Kim's replies").await;

    for node in [alice, kim, jimmy, jo, ned, nora] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn talk_keeps_to_a_little_room_and_comes_back_when_theres_more() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    for part in ["back", "own", "answered", "large", "tenth"] {
        std::fs::create_dir(dir.path().join(part)).unwrap();
    }
    what_went_comes_back_when_it_fits(&dir.path().join("back")).await;
    a_room_full_of_the_owners_own_replies(&dir.path().join("own")).await;
    what_the_owner_answered_stays(&dir.path().join("answered")).await;
    a_record_with_no_room_is_tried_again_when_theres_more(&dir.path().join("large")).await;
    newcomers_have_their_tenth_and_no_more(&dir.path().join("tenth")).await;
    osp_proto::clock::reset();
}
