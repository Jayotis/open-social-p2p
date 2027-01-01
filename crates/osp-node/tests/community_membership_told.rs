//! What an owner is told of their own membership, from earning it to what
//! came of leaving (ADR 0048 §5.7), on the simulated network, as an app
//! reads it. It moves the clock 91 days, so it's a test file of its own.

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

/// Where an owner stands in each community they subscribe to, and how each
/// they left stands, with how many nodes confirmed it.
type Stands = (
    Vec<(MembershipStatus, Option<MemberRole>)>,
    Vec<(LeavingState, u32)>,
);

async fn stands(node: &Node) -> Stands {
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
            leavings.iter().map(|l| (l.state, l.confirmed)).collect(),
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
            ActivityWhat::LeavingGivenUp {
                community_name,
                confirmed,
                ..
            } => Some(format!(
                "leaving {}, confirmed by {confirmed}",
                community_name?
            )),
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
/// longer says she's a member. A month on, her node has let go of both
/// vouchers, and the day it lapsed with them: she's told that it lapsed, and
/// no day. She leaves while the other nodes are off, publicly all the same,
/// and 30 days later she's told that nobody confirmed it: it couldn't be
/// delivered. Bob, who left two months before her, had his confirmed by one
/// node. That's fewer than 3, so his node stops after 30 days too, and he's
/// told that one did.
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

    // Bob leaves, and a round of his node sends it to one of the other two.
    ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    let going_out = |confirmed| (Vec::new(), vec![(LeavingState::Delivering, confirmed)]);
    assert_eq!(stands(&bob).await, going_out(0));
    bob.deliver_withdrawals_now().await.unwrap();
    assert_eq!(stands(&bob).await, going_out(1));
    assert!(told(&bob).await.is_empty(), "it's still going out");

    advance_days(31);
    let given_up = |confirmed| (Vec::new(), vec![(LeavingState::GaveUp, confirmed)]);
    bob.deliver_withdrawals_now().await.unwrap();
    assert_eq!(stands(&bob).await, given_up(1));
    assert_eq!(told(&bob).await, ["leaving Gardeners, confirmed by 1"]);
    kim.pull_communities().await.unwrap();
    let (now, _) = stands(&kim).await;
    assert!(
        matches!(now[..], [(MembershipStatus::Lapsed { at_ms: Some(_) }, role)] if role == reader),
        "{now:?}"
    );
    assert!(told(&kim).await.is_empty(), "it isn't so now");

    advance_days(30);
    kim.pull_communities().await.unwrap();
    let no_day = MembershipStatus::Lapsed { at_ms: None };
    assert_eq!(stands(&kim).await, (vec![(no_day, reader)], Vec::new()));
    assert!(told(&kim).await.is_empty());

    for node in [alices, media(&bob).await] {
        assert!(net.set_online(node, false));
    }
    ok(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
    assert_eq!(stands(&kim).await, going_out(0));
    assert!(told(&kim).await.is_empty());
    advance_days(30);
    kim.deliver_withdrawals_now().await.unwrap();
    assert_eq!(stands(&kim).await, given_up(0));
    assert_eq!(told(&kim).await, ["leaving Gardeners, confirmed by 0"]);

    for node in [alice, bob, kim] {
        node.shutdown().await.unwrap();
    }
}
