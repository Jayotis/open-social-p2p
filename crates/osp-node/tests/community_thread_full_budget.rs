//! Looking for more of a thread on a node whose budget is full to the
//! byte (ADR 0049, 6.0d and 6.4, amended 2026-12-29, point 5), on the
//! simulated network with real nodes.
//!
//! A node remembers the peers whose list of an opened thread it read to
//! the end, 32 bytes each, counted in discussion's room. So one look can
//! want 96 bytes more than a full node has. They take their room as an
//! older reply of the thread would, before the look is over, and never
//! in place of a reply of the thread she looks in.
//!
//! Alice, Kim and Jimmy talk under Alice's tomatoes and under her beans,
//! and Gail posts a note with a file. Jan's node holds all of it, the
//! file too. She answers under the tomatoes, and lowers her budget to
//! exactly what her node holds. The talk is more than discussion's half.
//!
//! - **She looks for more under the tomatoes.** Three peers are asked,
//!   each list is read to its end, and each names only what her node
//!   holds. Her node is inside its budget right after, not at its next
//!   round, and the next rounds find nothing over.
//! - **What went for it** is the oldest reply under the beans, which she
//!   never opened, and her node says it's missing there. The thread she
//!   looks in is whole, her own reply and the copy of Gail's file stay,
//!   and the community isn't behind, out of date or paused.
//! - **The peers are remembered all the same.** Her next look asks the
//!   three this thread hasn't been read from, and none of the first.
//! - **What was taken is counted.** Kim says something new, and it finds
//!   its room inside the budget as any reply does.
//!
//! Then Gail posts six more files, Jan makes room for them, and her
//! budget is full to the byte again. Now the talk is less than its half.
//!
//! - **She looks, and three new peers are asked.** Her node is inside its
//!   budget right after. One copy went for the three, as one goes for a
//!   reply while discussion holds less than its half, and no reply did.
//! - **Three replies come in one pull,** and there isn't a byte free: one
//!   copy goes for them too. Its room is enough for all three, and each
//!   after the first finds it.
//!
//! Each peer is Alice's node behind an endpoint the test runs, which
//! passes everything on and notes what it was asked. The clock is moved
//! here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{Liar, Lie, media, now, pass, sign, start, write};
use iroh::{EndpointId, protocol::Router};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, ObjectId, SecretKey,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};
use replies::*;

/// Everything `node`'s community budget is charged for: records, talk,
/// what it keeps about talk, and copies of files.
async fn counted(node: &Node) -> u64 {
    match node.handle(ClientRequest::CommunityBudget).await {
        ClientResponse::CommunityBudget(info) => info.counted_bytes,
        other => panic!("{other:?}"),
    }
}

/// Gives `node` a budget of exactly what it holds now.
async fn fill(node: &Node) -> u64 {
    let full = counted(node).await;
    node.set_community_quota(full).await.unwrap();
    assert_eq!(counted(node).await, full, "not a byte is free");
    full
}

/// Gail posts a note with a file of `size` bytes through Alice's node.
async fn posts_file(
    alice: &Node,
    gail: &SecretKey,
    community: CommunityId,
    root: &std::path::Path,
    size: usize,
) -> BlobHash {
    let path = root.join(format!("{size} bytes of tomatoes"));
    std::fs::write(&path, vec![7u8; size]).unwrap();
    let file = alice
        .import_community_file(&community, &path)
        .await
        .unwrap();
    let blob = file.blob;
    let note = CommunityBody::FixtureNote(FixtureNote {
        content: "A trug of tomatoes".into(),
        media: vec![file],
    });
    write(alice, &sign(gail, Some(community), note, now()));
    blob
}

async fn has_file(node: &Node, blob: &BlobHash) -> bool {
    let (whole, holds) = node.community_file(blob).await.unwrap();
    whole && !holds.is_empty()
}

/// Those of `files` that `node` holds a copy of.
async fn copies(node: &Node, files: &[BlobHash]) -> usize {
    let mut held = 0;
    for file in files {
        held += usize::from(has_file(node, file).await);
    }
    held
}

/// Three more peers of `node`'s, each heard from once.
async fn meets_three(
    node: &Node,
    community: CommunityId,
    net: &SimNet,
    behind: EndpointId,
) -> Vec<(Router, Liar)> {
    let mut peers = Vec::new();
    for _ in 0..3 {
        let (router, peer) = Liar::spawn(net, behind, Lie::Watches).await;
        pass(1000);
        ok(
            node,
            ClientRequest::CommunityContact {
                community,
                endpoint: peer.id(),
            },
        )
        .await;
        node.pull_community_from(&community, peer.id())
            .await
            .unwrap();
        peers.push((router, peer));
    }
    peers
}

/// How often each of `peers` was asked for a thread.
fn asked(peers: &[(Router, Liar)]) -> Vec<usize> {
    peers.iter().map(|(_, p)| p.asked("thread").len()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_look_on_a_full_node_stays_inside_its_budget_and_takes_no_more_than_a_reply_would() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(650);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jan = start(dir.path(), &net, "Jan").await;
    // Gail is a founding member whose key the test holds.
    let gail = SecretKey::generate();
    let (community, tomatoes) = open_thread_with(&alice, &kim, &jimmy, &[gail.public()]).await;

    let beans = post(&alice, "Beans too").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: beans,
    };
    alice.handle(place).await;
    pulls(&[&kim, &jimmy, &alice, &kim, &alice, &jimmy, &alice, &kim]).await;

    // Replies of nearly 4,000 bytes, a second apart: three under the
    // beans, and then 24 under the tomatoes.
    let filler = "and another thing about vegetables ".repeat(112);
    let mut said = Vec::new();
    for n in 0..9 {
        let under = if n == 0 { beans } else { tomatoes };
        for (node, name) in [(&alice, "Alice"), (&kim, "Kim"), (&jimmy, "Jimmy")] {
            let text = format!("{n:02} from {name}: {filler}");
            said.push(reply(node, community, under, None, &text).await);
            pass(1000);
        }
    }
    hears(&alice, community, &[&kim, &jimmy]).await;
    let file = posts_file(&alice, &gail, community, dir.path(), 40_000).await;

    // Jan's node holds all of it, and her own reply.
    jan.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jan, community, &[&alice, &alice]).await;
    let hers = reply(&jan, community, tomatoes, None, "🍅").await;
    pulls(&[&jan, &jan]).await;
    let ids = async |post: ObjectId| -> Vec<ObjectId> {
        let held = thread(&jan, community, post).await;
        held.into_iter().map(|r| r.reply).collect()
    };
    assert!(has_file(&jan, &file).await, "the file came");
    assert_eq!(ids(beans).await, said[..3]);
    let whole: Vec<ObjectId> = said[3..].iter().copied().chain([hers]).collect();
    assert_eq!(ids(tomatoes).await, whole);
    let alices = media(&alice).await;
    let mut peers = meets_three(&jan, community, &net, alices).await;
    peers.extend(meets_three(&jan, community, &net, alices).await);

    let full = fill(&jan).await;
    assert!(
        (said.len() * filler.len()) as u64 > full / 2,
        "the talk is past its half: {full}"
    );
    assert!(has_file(&jan, &file).await);

    // She looks: three peers are asked, and none has anything new.
    let looked = look(&jan, community, tomatoes).await;
    assert_eq!((looked.replies, looked.not_kept), (0, 0), "{looked:?}");
    let first = asked(&peers);
    assert_eq!(first.iter().sum::<usize>(), 3, "{first:?}");
    let after = counted(&jan).await;
    assert!(
        after <= full,
        "over its budget by {} bytes after a look",
        after - full
    );
    assert_eq!(ids(tomatoes).await, whole);
    assert_eq!(ids(beans).await, said[1..3], "the oldest elsewhere went");
    assert_eq!(reading(&jan, community, beans).await.missing, 1);

    // Two rounds: nothing is over, so no copy goes.
    pulls(&[&jan, &jan]).await;
    assert!(
        has_file(&jan, &file).await,
        "a copy of a file went for a look"
    );
    assert!(counted(&jan).await <= full);

    // She looks again: the other three, none of the first.
    let looked = look(&jan, community, tomatoes).await;
    assert_eq!((looked.replies, looked.not_kept), (0, 0), "{looked:?}");
    assert_eq!(asked(&peers), vec![1; 6], "{first:?} before");
    assert!(counted(&jan).await <= full);

    // Kim says something, and it finds room as any reply does.
    let new = reply(&kim, community, tomatoes, None, &format!("New: {filler}")).await;
    hears(&alice, community, &[&kim]).await;
    hears(&jan, community, &[&alice]).await;
    assert!(in_thread(&jan, community, tomatoes, new).await);
    assert!(counted(&jan).await <= full);
    pulls(&[&jan]).await;
    assert!(counted(&jan).await <= full);
    assert!(has_file(&jan, &file).await);
    assert!(in_thread(&jan, community, tomatoes, hers).await);
    assert!(!jan.community_behind(&community).unwrap());
    let sub = jan
        .community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == community)
        .expect("subscribed");
    assert_eq!(sub.state, SubscriptionState::Active);
    assert!(sub.conditions.is_empty(), "{:?}", sub.conditions);

    // Room for six more files, which come, and then none again.
    let mut files = vec![file];
    for n in 0..6 {
        files.push(posts_file(&alice, &gail, community, dir.path(), 60_000 + n).await);
        pass(1000);
    }
    jan.set_community_quota(full + 400_000).await.unwrap();
    hears(&jan, community, &[&alice]).await;
    let mut rounds = 0;
    while copies(&jan, &files).await < 7 {
        assert!(rounds < 6, "{} of 7 files came", copies(&jan, &files).await);
        pulls(&[&jan]).await;
        rounds += 1;
    }
    let new_peers = meets_three(&jan, community, &net, alices).await;
    let full = fill(&jan).await;
    let talk = [ids(tomatoes).await, ids(beans).await];
    assert!(
        (talk.concat().len() * 5500) as u64 * 2 < full,
        "the talk is under its half: {full}"
    );

    // She looks: one copy goes for the three peers, and no reply.
    look(&jan, community, tomatoes).await;
    assert_eq!(asked(&new_peers), vec![1; 3]);
    assert!(counted(&jan).await <= full);
    assert_eq!([ids(tomatoes).await, ids(beans).await], talk);
    assert_eq!(copies(&jan, &files).await, 6, "one copy for the three");

    // Three replies in one pull, and again not a byte is free.
    let full = fill(&jan).await;
    let mut three = Vec::new();
    for n in 0..3 {
        let text = format!("Once more, {n}: {filler}");
        three.push(reply(&kim, community, tomatoes, None, &text).await);
        pass(1000);
    }
    hears(&alice, community, &[&kim]).await;
    hears(&jan, community, &[&alice]).await;
    let now_held = ids(tomatoes).await;
    assert!(three.iter().all(|r| now_held.contains(r)));
    assert_eq!(now_held.len(), talk[0].len() + 3);
    assert_eq!(ids(beans).await, talk[1]);
    assert!(counted(&jan).await <= full);
    assert_eq!(copies(&jan, &files).await, 5, "one copy for the three");
    pulls(&[&jan]).await;
    assert!(counted(&jan).await <= full);

    for node in [alice, kim, jimmy, jan] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
