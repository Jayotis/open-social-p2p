//! A newcomer takes part at once, and in words once her node has worked,
//! with the author's node and every founder's node off (ADR 0049, aim 1;
//! decisions 34 and 35), on the simulated network with real nodes and no
//! voucher written by the test.
//!
//! Gardeners has two founders: Alice, who wrote "Tomatoes are in" and
//! placed it, and Faye. Jimmy and Bob are founding members and nothing
//! more. Kim subscribes through Jimmy's node: a newcomer.
//!
//! Then Alice's node goes off. Faye's never ran. Nobody who could
//! approve, close or remove anything is there, and nothing asks them.
//!
//! - **At once.** Kim's words are refused by her own node: emoji for
//!   now. Her emoji gets round: Jimmy's node takes it from hers, and
//!   Bob's from Jimmy's.
//! - **Work.** On three days Kim's node serves Jimmy's a record his
//!   lacked, a note by Gail that only Kim's node has. Jimmy's node asks
//!   whose work that was and credits Kim, each day.
//! - **A voucher.** After the third day Jimmy's node signs Kim a
//!   voucher by itself. No founder's node was on at any moment of it.
//! - **Words.** Kim's node hears of the voucher, and her next reply in
//!   words is signed and taken by Jimmy's node and Bob's.
//! - **None before.** Every node holds her emoji and that one reply in
//!   words, and nothing of hers in words from before the voucher.
//! - **Alice's node comes back** and reads the same thread.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`) where the order matters. It moves the clock a day at a
//! time, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::path::Path;

use discussion::{DAY, MINUTE, media, pass, sign, start};
use osp_node::{
    Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, Payload, PublicKey, SecretKey,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
};
use replies::*;

/// A node that ran before, started again from its home.
async fn again(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&root.join(name.to_lowercase()), sim)
        .await
        .unwrap()
}

/// Whom the membership vouchers `node` holds in `community` are for.
fn vouched(node: &Node, community: &CommunityId) -> Vec<PublicKey> {
    node.community_live(community)
        .unwrap()
        .into_iter()
        .filter_map(|id| {
            let obj = node.community_record(&id).unwrap()?;
            let Ok(Payload::Community(record)) = obj.verify() else {
                return None;
            };
            match record.body {
                CommunityBody::MembershipVoucher(v) => Some(v.subject),
                _ => None,
            }
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_reacts_at_once_and_writes_after_a_voucher_with_no_founder_online() {
    // It counts UTC days: run from a midday, so no midnight comes between
    // the days it moves to.
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(653);
    let alice = start(dir.path(), &net, "Alice").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let kim = start(dir.path(), &net, "Kim").await;
    // Faye is the other founder, with no node. Gail is a founding member
    // whose notes only Kim's node will have.
    let faye = SecretKey::generate();
    let gail = SecretKey::generate();
    let (a, j, b) = (alice.identity(), jimmy.identity(), bob.identity());
    let community = found_named(
        &alice,
        "Gardeners",
        vec![a, faye.public()],
        vec![a, faye.public(), j, b, gail.public()],
    )
    .await;

    // Alice's post is placed, and confirmed by Jimmy's and Bob's nodes.
    let tomatoes = post(&alice, "Tomatoes are in").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    let waits = alice.handle(place).await;
    assert!(
        matches!(waits, ClientResponse::PlacementWaits { .. }),
        "{waits:?}"
    );
    let alices = media(&alice).await;
    for node in [&jimmy, &bob] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        knows(&alice, community, node).await;
    }
    pulls(&[&jimmy, &bob, &alice, &jimmy, &alice, &bob, &alice, &jimmy]).await;
    knows(&bob, community, &jimmy).await;

    // Kim subscribes through Jimmy's node, and both of them know hers.
    kim.subscribe_community(&community, Some(media(&jimmy).await))
        .await
        .unwrap();
    hears(&kim, community, &[&jimmy, &jimmy]).await;
    knows(&jimmy, community, &kim).await;
    assert!(thread(&kim, community, tomatoes).await.is_empty());

    // Alice's node goes off. No founder's node is on from here.
    alice.shutdown().await.unwrap();
    for node in [&jimmy, &bob, &kim] {
        node.take_standing_events();
    }

    // At once: words are refused by her own node, and her emoji is taken
    // by Jimmy's node from hers and by Bob's from Jimmy's.
    refused(
        &kim,
        say(community, tomatoes, None, "Mine are still green"),
        "emoji for now",
    )
    .await;
    let seedling = reply(&kim, community, tomatoes, None, "🌱").await;
    hears(&jimmy, community, &[&kim]).await;
    hears(&bob, community, &[&jimmy]).await;
    let emoji = (
        seedling,
        None,
        "newcomer".to_string(),
        Some("🌱".to_string()),
    );
    for node in [&kim, &jimmy, &bob] {
        assert_eq!(lines(node, community, tomatoes).await, vec![emoji.clone()]);
    }

    // Work, on three days: a note by Gail that only Kim's node has, which
    // Jimmy's node lacks and takes from hers. Its round then asks whose
    // work that was and credits Kim.
    for day in 0..3 {
        assert_eq!(jimmy.community_vouch_now().unwrap(), 0, "day {day}");
        assert_eq!(vouched(&jimmy, &community), [], "day {day}");
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: format!("Day {day}: the beans are up"),
            media: Vec::new(),
        });
        let note = sign(&gail, Some(community), note, discussion::now());
        assert!(matches!(
            kim.receive_community(&note, None).unwrap(),
            Received::Stored { .. }
        ));
        hears(&jimmy, community, &[&kim]).await;
        pulls(&[&jimmy]).await;
        let days = jimmy
            .community_work_rows(&community, &kim.identity())
            .unwrap();
        assert_eq!(days.len(), day + 1, "day {day}: {days:?}");
        // Words stay closed until a voucher is hers.
        refused(
            &kim,
            say(community, tomatoes, None, "Mine are still green"),
            "emoji for now",
        )
        .await;
        if day < 2 {
            pass(DAY + MINUTE);
        }
    }

    // A voucher: Jimmy's node signs it by itself, on his founding
    // standing, for Kim alone. Its round may have done so already, at
    // its hour of the day; if not, its next turn does.
    jimmy.community_vouch_now().unwrap();
    assert_eq!(vouched(&jimmy, &community), [kim.identity()]);

    // Words. Jimmy's node passes the voucher on from its next round.
    // Kim's node hears of it, finds it good in its own round, and signs
    // her reply.
    pulls(&[&jimmy]).await;
    hears(&kim, community, &[&jimmy]).await;
    assert_eq!(vouched(&kim, &community), [kim.identity()]);
    pulls(&[&kim]).await;
    pass(1000);
    let green = reply(&kim, community, tomatoes, None, "Mine are still green").await;
    // Jimmy's node, which signed the voucher, takes the reply at once.
    // Bob's takes it with the voucher beside it, and shows it once its
    // own round has found the voucher good.
    hears(&jimmy, community, &[&kim]).await;
    hears(&bob, community, &[&jimmy]).await;
    pulls(&[&bob]).await;
    for node in [&kim, &jimmy, &bob] {
        let lines = lines(node, community, tomatoes).await;
        // Her emoji, and the one reply in words: nothing of hers in words
        // from before the voucher.
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0], emoji);
        assert_eq!(
            lines[1],
            (
                green,
                None,
                "vouched".to_string(),
                Some("Mine are still green".to_string())
            )
        );
    }

    // Alice's node comes back, hears from Bob's, and reads the same.
    let alice = again(dir.path(), &net, "Alice").await;
    hears(&alice, community, &[&bob]).await;
    pulls(&[&alice]).await;
    let hers = lines(&alice, community, tomatoes).await;
    assert_eq!(hers.len(), 2, "{hers:?}");
    assert_eq!(hers, lines(&bob, community, tomatoes).await);

    for node in [alice, jimmy, bob, kim] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
