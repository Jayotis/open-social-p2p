//! What an owner is told of their own membership, from earning it to a
//! leaving that went nowhere (ADR 0048 §5.7), on the simulated network, as
//! an app reads it. It moves the clock 61 days, so it's a test file of its
//! own.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{
    clock::now_ms,
    rpc::{
        ActivityWhat, ClientRequest, ClientResponse, LeavingState, MemberRole, MembershipStatus,
    },
    standing::DAY_MS,
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

async fn ok(node: &Node, req: ClientRequest) {
    let resp = node.handle(req).await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

fn advance_days(days: i64) {
    osp_proto::clock::advance(Duration::from_millis((days * DAY_MS) as u64));
}

/// Where `node`'s owner stands in each community they subscribe to, and how
/// each they left stands.
async fn stands(
    node: &Node,
) -> (
    Vec<(MembershipStatus, Option<MemberRole>)>,
    Vec<LeavingState>,
) {
    match node.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions {
            subscriptions,
            leavings,
        } => (
            subscriptions
                .into_iter()
                .map(|s| s.membership.expect("the owner's own answer"))
                .map(|m| (m.status, m.role))
                .collect(),
            leavings.iter().map(|l| l.state).collect(),
        ),
        other => panic!("{other:?}"),
    }
}

/// What `node`'s owner reads of their membership in Activity, in an app
/// that shows communities, every entry unread. Whether a community arrives
/// isn't this test's to say.
async fn told(node: &Node) -> Vec<String> {
    let page = ClientRequest::Activity {
        before: None,
        limit: None,
        communities: true,
    };
    let ClientResponse::Activity {
        entries, unread, ..
    } = node.handle(page).await
    else {
        panic!("no Activity");
    };
    assert_eq!(unread as usize, entries.len(), "{entries:?}");
    entries
        .into_iter()
        .filter_map(|e| match e.what {
            ActivityWhat::MembershipEarned { community_name, .. } => {
                Some(format!("a member of {}", community_name?))
            }
            ActivityWhat::LeavingUndelivered { community_name, .. } => {
                Some(format!("leaving {} went nowhere", community_name?))
            }
            ActivityWhat::SubscriptionStopped { .. } => None,
            other => panic!("{other:?}"),
        })
        .collect()
}

/// Alice and Bob are Gardeners' founding members, and Kim subscribes. Once
/// her node has read the community's membership she's told she's never been
/// a member. Her node helps theirs on three days, both vouch for her, and
/// she's a Reader: her page says so, and her Activity, once. Nobody's node
/// needs hers for a month and her membership lapses, and her Activity no
/// longer says she's a member. She leaves while the other nodes are off,
/// and 30 days later she's told that it couldn't be delivered.
#[tokio::test(flavor = "multi_thread")]
async fn an_owner_is_told_of_a_membership_earned_lapsed_and_left() {
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(73);
    let alice = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let ClientResponse::Community { id: community } = alice
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alice.identity(), bob.identity()],
        })
        .await
    else {
        panic!("no community made");
    };
    let alices = media(&alice).await;
    for node in [&bob, &kim] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
    }
    assert_eq!(
        stands(&kim).await,
        (vec![(MembershipStatus::Never, None)], Vec::new())
    );
    assert!(told(&kim).await.is_empty());

    // Both vouch for Kim. Alice's node pulls Bob's voucher, and hers both.
    let contact = ClientRequest::CommunityContact {
        community,
        endpoint: media(&bob).await,
    };
    ok(&alice, contact).await;
    for issuer in [&alice, &bob] {
        for days_ago in [2, 1, 0] {
            let at = now_ms() - days_ago * DAY_MS;
            issuer
                .fixture_work(&community, &kim.identity(), at)
                .unwrap();
        }
        assert_eq!(issuer.community_vouch_now().unwrap(), 1);
        issuer.walk_community_vouchers(&community).unwrap();
    }
    alice.pull_communities().await.unwrap();
    let reader = Some(MemberRole::Reader);
    for _ in 0..2 {
        kim.pull_communities().await.unwrap();
        assert_eq!(
            stands(&kim).await,
            (vec![(MembershipStatus::Member, reader)], Vec::new())
        );
        assert_eq!(told(&kim).await, ["a member of Gardeners"], "once");
    }
    assert!(told(&alice).await.is_empty(), "a founding member");

    advance_days(31);
    kim.pull_communities().await.unwrap();
    let (now, _) = stands(&kim).await;
    assert!(
        matches!(now[..], [(MembershipStatus::Lapsed { .. }, role)] if role == reader),
        "{now:?}"
    );
    assert!(told(&kim).await.is_empty(), "it isn't so now");

    for node in [alices, media(&bob).await] {
        assert!(net.set_online(node, false));
    }
    ok(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
    assert_eq!(
        stands(&kim).await,
        (Vec::new(), vec![LeavingState::Delivering])
    );
    assert!(told(&kim).await.is_empty());
    advance_days(30);
    kim.deliver_withdrawals_now().await.unwrap();
    assert_eq!(stands(&kim).await, (Vec::new(), vec![LeavingState::GaveUp]));
    assert_eq!(told(&kim).await, ["leaving Gardeners went nowhere"]);

    for node in [alice, bob, kim] {
        node.shutdown().await.unwrap();
    }
}
