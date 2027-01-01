//! A wanted file against a community's talk, on a real node (ADR 0049,
//! 6.0d), on the simulated network.
//!
//! Discussion and files share what a community has left after its
//! records, split at half. Each side uses more while the other doesn't
//! want the room. The store's tests hold the rule; this one has a file
//! want the room on a node, which no test did.
//!
//! Alice, Kim and Jimmy say a great deal under Alice's post. Jo's node
//! has room for all of it and little more, and no file is there to want
//! any: talk holds well over half.
//!
//! - **A file that doesn't fit takes talk's room, the oldest first.**
//!   Gail posts a note with a file. Jo's node lets its oldest replies go
//!   for it, as many as the file needs, and fetches the file.
//! - **Down to half, and no further.** A second file wants more than
//!   talk has above half. Talk goes down to half; the rest of the room
//!   comes from the first file's copy, which goes. A third file takes
//!   the second's place, and no reply goes for it.
//! - **Nothing else gives.** The community isn't paused or out of date,
//!   the thread's placement is where it was, and Jo's own reply is never
//!   the one that goes.
//! - **Talk goes on inside its half.** Kim's next reply is taken: the
//!   oldest reply goes for it, and the file stays.
//!
//! A round pulls from peers drawn at random; Jo's node knows Alice's
//! alone. The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::path::Path;

use discussion::{media, pass, sign, start, write};
use osp_node::{Node, community::CommunityDecision, simnet::SimNet};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, ObjectId, SecretKey,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};
use replies::*;

const KB: u64 = 1000;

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

/// Gail's note with a file of `kb` thousand bytes, written through
/// Alice's node, which holds the file from then on.
async fn posts_file(
    alice: &Node,
    gail: &SecretKey,
    community: CommunityId,
    dir: &Path,
    name: &str,
    kb: u64,
) -> BlobHash {
    let file = alice
        .import_community_file(&community, &some_file(dir, name, kb))
        .await
        .unwrap();
    let note = CommunityBody::FixtureNote(FixtureNote {
        content: name.into(),
        media: vec![file],
    });
    write(alice, &sign(gail, Some(community), note, discussion::now()));
    file.blob
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    let (whole, holds) = node.community_file(blob).await.unwrap();
    whole && !holds.is_empty()
}

/// The replies of `said` that `node` holds under `post`, as their places
/// in `said`.
async fn holds(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    said: &[ObjectId],
) -> Vec<usize> {
    let thread = thread(node, community, post).await;
    (0..said.len())
        .filter(|n| thread.iter().any(|r| r.reply == said[*n]))
        .collect()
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

/// Bytes of the records `node` keeps for `community`, talk among them.
fn records(node: &Node, community: &CommunityId) -> u64 {
    node.community_record_bytes(community).unwrap().0
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wanted_file_takes_talks_room_down_to_half_and_no_further() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(652);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = {
        let mut config = osp_node::Config::local_test("Jo");
        config.endpoints.enabled = true;
        let home = dir.path().join("jo");
        Node::init(&home, &config).unwrap();
        let sim = osp_node::SimSettings {
            network: Some(net.link(osp_node::simnet::Link::default())),
            record_community_decisions: true,
            ..osp_node::SimSettings::default()
        };
        Node::spawn_sim(&home, sim).await.unwrap()
    };
    // Gail is a founding member whose key the test holds: she posts the
    // notes with files.
    let gail = SecretKey::generate();
    let (community, tomatoes) = open_thread_with(&alice, &kim, &jimmy, &[gail.public()]).await;

    // Jo's node: 800,000 bytes for its communities. It subscribes before
    // anyone speaks, so what it holds now is the community's records
    // without talk.
    const ROOM: u64 = 800 * KB;
    jo.set_community_quota(ROOM).await.unwrap();
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;
    assert!(placed(&jo, community, tomatoes).await);
    let quiet = records(&jo, &community);
    // Discussion's side of the split: half of what's left after the
    // other records.
    let half = (ROOM - quiet) / 2;

    // A hundred and twenty replies of nearly 4,000 bytes, a second apart.
    let filler = "and another thing about tomatoes ".repeat(118);
    let mut said = Vec::new();
    for n in 0..40 {
        for (node, name) in [(&alice, "Alice"), (&kim, "Kim"), (&jimmy, "Jimmy")] {
            let text = format!("{n:02} from {name}: {filler}");
            assert!(text.len() > 3_900 && text.len() <= 4_000);
            said.push(reply(node, community, tomatoes, None, &text).await);
            pass(1000);
        }
    }
    hears(&alice, community, &[&kim, &jimmy]).await;
    hears(&jo, community, &[&alice, &alice]).await;
    let all: Vec<usize> = (0..120).collect();
    assert_eq!(holds(&jo, community, tomatoes, &said).await, all);
    // No file wants the room, so talk holds well over half.
    let talk = records(&jo, &community) - quiet;
    let one = talk / 120;
    assert!(talk > half + 30 * one && talk + quiet < ROOM, "{talk}");
    // Jo's own reply, the newest.
    let hers = reply(&jo, community, tomatoes, None, "🍅").await;
    jo.take_community_decisions();

    // What must hold after each file: the file is here, everything fits,
    // talk hasn't gone below its half, the newest talk and Jo's own are
    // kept, and nothing but replies and copies gave way.
    let check = async |file: &BlobHash, newest: ObjectId| -> (u64, Vec<usize>) {
        assert!(held(&jo, file).await, "the file didn't come");
        let all = records(&jo, &community);
        let files = jo.community_subscriptions().unwrap()[0].held_bytes;
        assert!(all + files <= ROOM, "{all} + {files}");
        let talk = all - quiet;
        assert!(talk + 2 * one > half, "talk went below its half: {talk}");
        let kept = holds(&jo, community, tomatoes, &said).await;
        let first = *kept.first().expect("some replies");
        assert_eq!(kept, (first..120).collect::<Vec<_>>(), "the oldest went");
        assert!(in_thread(&jo, community, tomatoes, newest).await);
        assert!(in_thread(&jo, community, tomatoes, hers).await);
        assert_eq!(state(&jo, &community), SubscriptionState::Active);
        assert!(!jo.community_behind(&community).unwrap());
        assert!(placed(&jo, community, tomatoes).await);
        (talk, kept)
    };
    let no_room = |jo: &Node| {
        jo.take_community_decisions()
            .into_iter()
            .filter(|d| matches!(d, CommunityDecision::NoRoom { .. }))
            .count()
    };

    // The first file needs nearly all that talk holds above its half.
    // Kim goes on talking meanwhile. Jo's node hears of the file in one
    // round and passes it over, once; its next round lets the oldest
    // replies go for it, down to half, takes Kim's new reply in the
    // oldest's place, and fetches the file.
    let one_file = posts_file(&alice, &gail, community, dir.path(), "one", 390).await;
    let more = reply(&kim, community, tomatoes, None, "And the first file is up.").await;
    hears(&alice, community, &[&kim]).await;
    pulls(&[&jo]).await;
    assert!(!held(&jo, &one_file).await);
    assert_eq!(no_room(&jo), 1);
    pulls(&[&jo]).await;
    let (after_one, kept_one) = check(&one_file, more).await;
    assert!(
        after_one <= half + 2 * one,
        "talk kept more than half: {after_one}"
    );
    assert!(kept_one.len() < 80, "{kept_one:?}");
    assert_eq!(no_room(&jo), 0);
    // The replies that went stay gone: the room they left is the file's.
    // Another round changes nothing, and Kim's next reply takes the
    // oldest reply's place, not the file's.
    pulls(&[&jo]).await;
    assert_eq!(check(&one_file, more).await, (after_one, kept_one.clone()));
    let more = reply(&kim, community, tomatoes, None, &format!("More: {filler}")).await;
    hears(&alice, community, &[&kim]).await;
    pulls(&[&jo]).await;
    let (still, kept) = check(&one_file, more).await;
    assert!(still <= half + 2 * one, "{still}");
    assert_eq!(kept.len() + 1, kept_one.len(), "one went for Kim's");
    assert_eq!(no_room(&jo), 0);

    // No further. A second, smaller file comes while talk is at its
    // half: no reply goes for it. It takes the first file's place, as a
    // new file takes the copy used least lately.
    let two_file = posts_file(&alice, &gail, community, dir.path(), "two", 100).await;
    pulls(&[&jo]).await;
    let (after_two, kept_two) = check(&two_file, more).await;
    assert_eq!(kept_two, kept, "talk gave way at its half");
    // The note's own record came, and nothing went.
    assert!(after_two > still && after_two < still + one, "{after_two}");
    assert!(!held(&jo, &one_file).await, "the first file stayed");

    // Now the files hold less than their half and none waits for the
    // room, so talk may use it: the horizon goes back, and the node
    // fetches the replies it let go, beside the file.
    pulls(&[&jo, &jo]).await;
    let (regrown, kept_more) = check(&two_file, more).await;
    assert!(regrown > half + 20 * one, "{regrown}");
    assert!(kept_more.len() > kept_two.len() + 20, "{kept_more:?}");
    assert_eq!(no_room(&jo), 0);

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
