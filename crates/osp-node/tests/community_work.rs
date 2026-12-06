//! Community work to a voucher on the simulated network (ADR 0048 §5.1 and
//! §5.2, parts 5.1b and 5.2c), with no fixture work: Kim's node serves
//! Alice's records it lacked on three days, Alice's node asks Kim's
//! endpoint whose work that was, credits Kim, and on the third day signs
//! her a voucher on its own.
//!
//! It moves the clock a day at a time, so it's a test file of its own.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
    work::day_of,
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

fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
        community: Some(community),
        body: CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        }),
    });
    SignedObject::sign(by, &payload).unwrap()
}

/// The membership vouchers `node` holds in `community`, by subject.
fn voucher_subjects(node: &Node, community: &CommunityId) -> Vec<osp_proto::PublicKey> {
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
async fn three_days_of_work_served_make_a_voucher_with_no_fixture_work() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(79);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    // Jimmy, a founding member, writes notes; only Kim's node has them.
    let jimmy = SecretKey::generate();
    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community made");
    };
    kim.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    // Alice's owner gives Kim's node as a contact: Alice's pulls from it.
    let added = alices_node
        .handle(ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: media(&kim).await,
        })
        .await;
    assert!(matches!(added, ClientResponse::Ok), "{added:?}");

    let mut days = Vec::new();
    for d in 0..3 {
        let today = day_of(osp_proto::clock::now_ms());
        days.push(today);
        // Nothing is due before the third day's work.
        assert_eq!(alices_node.community_vouch_now().unwrap(), 0, "day {d}");
        assert_eq!(voucher_subjects(&alices_node, &gardeners), [], "day {d}");
        let obj = note(&jimmy, gardeners, &format!("Day {d}: the beans are up"));
        assert!(matches!(
            kim.receive_community(&obj, None).unwrap(),
            Received::Stored { .. }
        ));
        alices_node.pull_communities().await.unwrap();
        assert_eq!(
            alices_node
                .community_work_rows(&gardeners, &kim.identity())
                .unwrap(),
            days.iter().map(|day| (*day, 1)).collect::<Vec<_>>(),
            "day {d}: Kim's endpoint served Jimmy's note, Alice's node lacked it"
        );
        if d < 2 {
            osp_proto::clock::advance(Duration::from_secs(24 * 60 * 60 + 60));
        }
    }
    // Three qualifying days: Alice's node vouches for Kim, on its founding
    // standing, and only for her. Its round may have done so already, at
    // its hour of the day; if not, its next turn does.
    alices_node.community_vouch_now().unwrap();
    assert_eq!(voucher_subjects(&alices_node, &gardeners), [kim.identity()]);
    // Once: nothing more is due.
    assert_eq!(alices_node.community_vouch_now().unwrap(), 0);
    let diag = alices_node.community_diag();
    assert_eq!(
        (diag.work.kept, diag.work.credited),
        (3, 3),
        "{:?}",
        diag.work
    );
    assert_eq!(
        diag.work.conflicts + diag.work.refused + diag.work.declined,
        0
    );
}
