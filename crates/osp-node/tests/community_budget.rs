//! One budget on the simulated network (ADR 0047 §4.5): a community's
//! records take their room with its files; ordinary records stop when they
//! fill it, essential ones still come within the reserve; removal, pausing
//! and catching up; former subscriptions' remains; the owner's cap on one
//! community.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey,
    SignedObject,
    community::{CommunityDelete, CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{
        CatchUp, ClientRequest, ClientResponse, CommunitySubscription, SubscriptionCondition,
        SubscriptionState,
    },
};

const MB: u64 = 1 << 20;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// A node on the simulated network, with announcing off.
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

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn note(
    by: &SecretKey,
    community: CommunityId,
    text: &str,
    media: &[CommunityMedia],
) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: media.to_vec(),
    });
    sign(by, Some(community), body)
}

fn delete(by: &SecretKey, community: CommunityId, target: &SignedObject) -> SignedObject {
    let body = CommunityBody::Delete(CommunityDelete {
        object: target.id(),
    });
    sign(by, Some(community), body)
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: u64) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; (mb as usize) << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn ok(node: &Node, req: ClientRequest) {
    let answer = node.handle(req).await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

fn subscription(node: &Node, community: &CommunityId) -> CommunitySubscription {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("not subscribed")
}

async fn problems(node: &Node) -> Vec<String> {
    match node.handle(ClientRequest::Status).await {
        ClientResponse::Status(status) => status.problems,
        other => panic!("{other:?}"),
    }
}

/// `community`'s live records on `node` but its own declarations, which
/// are never served: what it shows.
fn content(node: &Node, community: &CommunityId) -> Vec<ObjectId> {
    node.community_live(community)
        .unwrap()
        .into_iter()
        .filter(|id| {
            let obj = node.community_record(id).unwrap().unwrap();
            let Ok(Payload::Community(r)) = obj.stored_payload() else {
                return false;
            };
            !matches!(
                r.body,
                CommunityBody::Participation(_) | CommunityBody::Withdrawal(_)
            )
        })
        .collect()
}

fn sorted(mut ids: Vec<ObjectId>) -> Vec<ObjectId> {
    ids.sort();
    ids
}

async fn holds(node: &Node, blob: &BlobHash) -> Vec<CommunityId> {
    node.community_file(blob).await.unwrap().1
}

/// Founds a community named `name` by `alice` on `node`, which subscribes
/// to it.
async fn found_on(node: &Node, alice: &SecretKey, name: &str) -> CommunityId {
    let founded = sign(
        alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: vec![alice.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    write(node, &founded);
    node.subscribe_community(&id, None).await.unwrap();
    id
}

/// A community founded by `alice` on her node, which subscribes to it.
struct Community {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Community {
    async fn found(node: Node, alice: SecretKey, name: &str) -> Self {
        let id = found_on(&node, &alice, name).await;
        Self { alice, node, id }
    }

    fn post(&self, text: &str) -> SignedObject {
        let n = note(&self.alice, self.id, text, &[]);
        write(&self.node, &n);
        n
    }

    fn take_back(&self, target: &SignedObject) -> SignedObject {
        let d = delete(&self.alice, self.id, target);
        write(&self.node, &d);
        d
    }

    async fn file(&self, root: &Path, name: &str, mb: u64) -> CommunityMedia {
        self.node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap()
    }

    fn live(&self) -> Vec<ObjectId> {
        content(&self.node, &self.id)
    }
}

/// Kim's records fill her 60 KB share: ordinary records stop coming and
/// her records stay within it. Deletes still come, taking room from
/// ordinary records within the reserve, a fifth of the share. Once the
/// reserve is all essential records, nothing more comes, she's told, and
/// nothing goes over.
#[tokio::test(flavor = "multi_thread")]
async fn records_filling_a_share_leave_room_only_for_essential_ones() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(81);
    let gardeners = Community::found(
        start(dir.path(), &net, "Alice").await,
        SecretKey::generate(),
        "Gardeners",
    )
    .await;
    let notes: Vec<SignedObject> = (0..300)
        .map(|i| gardeners.post(&format!("Note {i}")))
        .collect();
    let kim = start(dir.path(), &net, "Kim").await;
    let quota = 60_000;
    kim.set_community_quota(quota).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    let (all, _) = kim.community_record_bytes(&gardeners.id).unwrap();
    assert!(all <= quota, "{all} bytes of records past {quota}");
    let held: Vec<&SignedObject> = notes
        .iter()
        .filter(|n| kim.community_stored(&n.id()).unwrap())
        .collect();
    assert!(held.len() > 20 && held.len() < 300, "{}", held.len());

    // Ten deletes, half of notes Kim holds: all come.
    let lacked: Vec<&SignedObject> = notes
        .iter()
        .filter(|n| !kim.community_stored(&n.id()).unwrap())
        .collect();
    let deletes: Vec<SignedObject> = held[..5]
        .iter()
        .chain(&lacked[..5])
        .map(|n| gardeners.take_back(n))
        .collect();
    kim.pull_communities().await.unwrap();
    for d in &deletes {
        assert!(
            kim.community_stored(&d.id()).unwrap(),
            "a delete didn't come"
        );
    }
    let live = kim.community_live(&gardeners.id).unwrap();
    for n in &held[..5] {
        assert!(!live.contains(&n.id()));
    }
    let (all, _) = kim.community_record_bytes(&gardeners.id).unwrap();
    assert!(all <= quota, "{all}");

    // Thirty more fill the reserve: some don't come, and Kim is told.
    let more: Vec<SignedObject> = lacked[5..35]
        .iter()
        .map(|n| gardeners.take_back(n))
        .collect();
    kim.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    let (all, essential) = kim.community_record_bytes(&gardeners.id).unwrap();
    assert!(all <= quota, "{all}");
    assert!(essential <= quota / 5 + 2_000, "{essential}");
    assert!(
        more.iter().any(|d| !kim.community_stored(&d.id()).unwrap()),
        "every delete came past the reserve"
    );
    let shown = subscription(&kim, &gardeners.id);
    assert!(
        shown
            .problems
            .iter()
            .any(|p| p.contains("needs more room than its share to stay up to date")),
        "{shown:?}"
    );
    assert!(
        shown.conditions.contains(&SubscriptionCondition::OutOfDate),
        "{shown:?}"
    );
    let told = problems(&kim).await;
    assert!(
        told.iter().any(|p| p.contains("to stay up to date")),
        "{told:?}"
    );
    // Out of date: nothing shows, as nothing is known to be current.
    assert_eq!(shown.catch_up, Some(CatchUp::OutOfDate));
    assert!(kim.community_live(&gardeners.id).unwrap().is_empty());

    // With room, the deletes that didn't fit come, and it's current again.
    kim.set_community_quota(10 * MB).await.unwrap();
    kim.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    for d in &more {
        assert!(
            kim.community_stored(&d.id()).unwrap(),
            "a delete didn't come"
        );
    }
    let shown = subscription(&kim, &gardeners.id);
    assert_eq!(shown.catch_up, None, "{shown:?}");
    assert!(shown.problems.is_empty(), "{shown:?}");
    assert!(shown.conditions.is_empty(), "{shown:?}");
    assert_eq!(
        sorted(content(&kim, &gardeners.id)),
        sorted(gardeners.live())
    );
}

/// Kim lowers her budget: her deleted targets go first, then her oldest
/// notes, the deletes kept, and with no new epoch (ADR 0049, 6.0f). Raised
/// again, her pulls bring back exactly the notes that went.
#[tokio::test(flavor = "multi_thread")]
async fn a_lowered_budget_removes_records_and_a_raised_one_brings_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(82);
    let gardeners = Community::found(
        start(dir.path(), &net, "Alice").await,
        SecretKey::generate(),
        "Gardeners",
    )
    .await;
    let notes: Vec<SignedObject> = (0..40)
        .map(|i| gardeners.post(&format!("Note {i}")))
        .collect();
    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    let deletes: Vec<SignedObject> = notes[30..35]
        .iter()
        .map(|n| gardeners.take_back(n))
        .collect();
    kim.pull_communities().await.unwrap();
    let live = content(&kim, &gardeners.id);
    assert_eq!(live, gardeners.live());
    let (all, _) = kim.community_record_bytes(&gardeners.id).unwrap();

    // Just under: one deleted target goes, nothing shown changes.
    let epoch = kim.community_epoch().unwrap();
    kim.set_community_quota(all - 1).await.unwrap();
    assert_eq!(kim.community_epoch().unwrap(), epoch);
    assert_eq!(content(&kim, &gardeners.id), live);
    let targets = notes[30..35]
        .iter()
        .filter(|n| kim.community_stored(&n.id()).unwrap())
        .count();
    assert_eq!(targets, 4);

    // Half: the targets, then the oldest notes.
    kim.set_community_quota(all / 2).await.unwrap();
    let (now, _) = kim.community_record_bytes(&gardeners.id).unwrap();
    assert!(now <= all / 2, "{now}");
    let kept: Vec<bool> = notes
        .iter()
        .map(|n| kim.community_stored(&n.id()).unwrap())
        .collect();
    let first = kept.iter().position(|k| *k).expect("every note went");
    assert!(first > 0, "the oldest note stayed");
    assert!(kept[first..30].iter().all(|k| *k), "{kept:?}");
    assert!(kept[30..35].iter().all(|k| !*k), "a deleted target stayed");
    for d in &deletes {
        assert!(kim.community_stored(&d.id()).unwrap(), "a delete went");
    }

    // Back in Kim's own order of arrival, the notes that went last.
    kim.set_community_quota(100 * MB).await.unwrap();
    let pulled = kim.pull_communities().await.unwrap();
    assert_eq!(pulled.stored, first, "{pulled:?}");
    assert_eq!(
        sorted(content(&kim, &gardeners.id)),
        sorted(gardeners.live())
    );
}

/// Kim's budget falls below her essential records: Gardeners is paused,
/// all but its founding record removed, and she's told. Below even that,
/// the founding record goes too. With room again and resumed, it shows
/// nothing until it has caught up, then all of Alice's, and nothing she
/// deleted.
#[tokio::test(flavor = "multi_thread")]
async fn essential_records_that_dont_fit_pause_the_community_until_it_catches_up() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(83);
    let gardeners = Community::found(
        start(dir.path(), &net, "Alice").await,
        SecretKey::generate(),
        "Gardeners",
    )
    .await;
    let notes: Vec<SignedObject> = (0..10)
        .map(|i| gardeners.post(&format!("Note {i}")))
        .collect();
    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    for n in &notes[..3] {
        gardeners.take_back(n);
    }
    kim.pull_communities().await.unwrap();
    let (_, essential) = kim.community_record_bytes(&gardeners.id).unwrap();
    let epoch = kim.community_epoch().unwrap();

    kim.set_community_quota(essential - 1).await.unwrap();
    let shown = subscription(&kim, &gardeners.id);
    assert_eq!(shown.state, SubscriptionState::Paused);
    // A pause for room removes the records and picks no new epoch (ADR
    // 0049, 6.0f).
    assert_eq!(kim.community_epoch().unwrap(), epoch);
    assert!(
        shown
            .problems
            .iter()
            .any(|p| p.contains("paused: its records need more room than its share")),
        "{shown:?}"
    );
    assert!(
        shown
            .conditions
            .contains(&SubscriptionCondition::RecordsNeedRoom),
        "{shown:?}"
    );
    let (all, _) = kim.community_record_bytes(&gardeners.id).unwrap();
    assert!(all < essential && all > 0, "{all}");
    assert!(
        kim.community_record(&gardeners.id.founding())
            .unwrap()
            .is_some()
    );

    // Resumed with room: nothing shows until it has caught up.
    kim.set_community_quota(100 * MB).await.unwrap();
    ok(
        &kim,
        ClientRequest::CommunityResume {
            community: gardeners.id,
        },
    )
    .await;
    let shown = subscription(&kim, &gardeners.id);
    assert_eq!(shown.state, SubscriptionState::Active);
    assert_eq!(shown.catch_up, Some(CatchUp::Synchronizing));
    assert!(kim.community_live(&gardeners.id).unwrap().is_empty());
    kim.pull_communities().await.unwrap();
    assert_eq!(subscription(&kim, &gardeners.id).catch_up, None);
    assert_eq!(content(&kim, &gardeners.id), gardeners.live());

    // Below the founding record: it goes too, and comes back on resuming.
    let (all, _) = kim.community_record_bytes(&gardeners.id).unwrap();
    kim.set_community_quota(all.min(100) / 2).await.unwrap();
    assert_eq!(kim.community_record_bytes(&gardeners.id).unwrap().0, 0);
    kim.set_community_quota(100 * MB).await.unwrap();
    ok(
        &kim,
        ClientRequest::CommunityResume {
            community: gardeners.id,
        },
    )
    .await;
    assert_eq!(
        subscription(&kim, &gardeners.id).state,
        SubscriptionState::Checking
    );
    // Its peer is asked for the founding record apart from the pull round
    // (ADR 0047, amended 2026-12-22, part 3, item 9): a round alone leaves
    // it being checked.
    kim.run_checks().await.unwrap();
    kim.pull_communities().await.unwrap();
    let shown = subscription(&kim, &gardeners.id);
    assert_eq!(
        (shown.state, shown.catch_up),
        (SubscriptionState::Active, None)
    );
    let live = content(&kim, &gardeners.id);
    assert_eq!(live, gardeners.live());
    for n in &notes[..3] {
        assert!(!live.contains(&n.id()));
    }
}

/// Kim subscribes again to a community whose remains she kept: it catches
/// up from Bob's node with Alice's offline, and shows as unavailable while
/// neither answers.
#[tokio::test(flavor = "multi_thread")]
async fn catching_up_needs_one_peer_and_says_when_none_answers() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(84);
    let gardeners = Community::found(
        start(dir.path(), &net, "Alice").await,
        SecretKey::generate(),
        "Gardeners",
    )
    .await;
    for i in 0..5 {
        gardeners.post(&format!("Note {i}"));
    }
    let alices = media(&gardeners.node).await;
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    let bobs = media(&bob).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    let unsubscribe = || ClientRequest::CommunityUnsubscribe {
        community: gardeners.id,
    };
    ok(&kim, unsubscribe()).await;
    assert_eq!(kim.former_communities().unwrap(), [gardeners.id]);

    // Alice's node offline; Bob's is enough.
    net.set_online(alices, false);
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    assert_eq!(
        subscription(&kim, &gardeners.id).catch_up,
        Some(CatchUp::Synchronizing)
    );
    ok(
        &kim,
        ClientRequest::CommunityContact {
            community: gardeners.id,
            endpoint: bobs,
        },
    )
    .await;
    kim.pull_communities().await.unwrap();
    assert_eq!(subscription(&kim, &gardeners.id).catch_up, None);
    assert_eq!(content(&kim, &gardeners.id), gardeners.live());

    // No contact at all, though her remains are here. Until 2026-12-23
    // that left the community unavailable. A node with no peer and no lead
    // is short of leads at once, and tries the nodes it worked with (ADR
    // 0047, amended 2026-12-22, part 4): Alice's doesn't answer, and
    // Bob's serves.
    ok(&kim, unsubscribe()).await;
    kim.subscribe_community(&gardeners.id, None).await.unwrap();
    assert!(kim.community_live(&gardeners.id).unwrap().is_empty());
    kim.pull_communities().await.unwrap();
    assert_eq!(subscription(&kim, &gardeners.id).catch_up, None);
    assert_eq!(content(&kim, &gardeners.id), gardeners.live());

    // Both offline: unavailable, and caught up once Bob's is back.
    ok(&kim, unsubscribe()).await;
    net.set_online(bobs, false);
    kim.subscribe_community(&gardeners.id, Some(bobs))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert_eq!(
        subscription(&kim, &gardeners.id).catch_up,
        Some(CatchUp::Unavailable)
    );
    assert!(kim.community_live(&gardeners.id).unwrap().is_empty());
    // Bob's node is back, and Kim names it again, as its first try failed.
    net.set_online(bobs, true);
    ok(
        &kim,
        ClientRequest::CommunityContact {
            community: gardeners.id,
            endpoint: bobs,
        },
    )
    .await;
    kim.pull_communities().await.unwrap();
    assert_eq!(subscription(&kim, &gardeners.id).catch_up, None);
    assert_eq!(content(&kim, &gardeners.id), gardeners.live());
}

/// Birds wants little, Gardeners more than the budget: Birds gets all it
/// wants. File F is in both, on disk once and counted in each share. Kim's
/// cap of 1 MB on Gardeners lets its hold on F go at once; Birds keeps F.
#[tokio::test(flavor = "multi_thread")]
async fn shares_by_need_count_holds_and_a_cap_on_one_community_holds() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(85);
    let alice = SecretKey::generate();
    let alices_node = start(dir.path(), &net, "Alice").await;
    let gardeners = Community::found(alices_node, alice.clone(), "Gardeners").await;
    let f = gardeners.file(dir.path(), "f", 1).await;
    let g = gardeners.file(dir.path(), "g", 3).await;
    write(&gardeners.node, &note(&alice, gardeners.id, "F", &[f]));
    write(&gardeners.node, &note(&alice, gardeners.id, "G", &[g]));
    let birds = found_on(&gardeners.node, &alice, "Birds").await;
    write(&gardeners.node, &note(&alice, birds, "F too", &[f]));

    let alices = media(&gardeners.node).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(3 * MB).await.unwrap();
    for c in [gardeners.id, birds] {
        kim.subscribe_community(&c, Some(alices)).await.unwrap();
    }
    kim.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    let mut on = holds(&kim, &f.blob).await;
    on.sort();
    let mut both = vec![gardeners.id, birds];
    both.sort();
    assert_eq!(on, both, "F isn't held for both");
    assert!(holds(&kim, &g.blob).await.is_empty());
    let b = subscription(&kim, &birds);
    let gs = subscription(&kim, &gardeners.id);
    assert_eq!((b.held_bytes, gs.held_bytes), (MB, MB));
    assert!(b.share_bytes >= b.records_bytes + MB, "{b:?}");
    assert!(gs.share_bytes + b.share_bytes <= 3 * MB, "{gs:?} {b:?}");
    assert!(
        gs.problems
            .iter()
            .any(|p| p.contains("wants more room than its share")),
        "{gs:?}"
    );
    assert!(
        gs.conditions.contains(&SubscriptionCondition::WantsRoom),
        "{gs:?}"
    );

    kim.set_community_limit(&gardeners.id, Some(1))
        .await
        .unwrap();
    assert_eq!(holds(&kim, &f.blob).await, [birds]);
    let gs = subscription(&kim, &gardeners.id);
    assert_eq!(gs.state, SubscriptionState::Active);
    assert_eq!(gs.limit_mb, Some(1));
    assert!(gs.share_bytes <= MB && gs.held_bytes == 0, "{gs:?}");
}

/// Twenty communities, each with a file: their fetches take turns, at
/// most 2 community files at once on the node, and all come.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_communities_fetch_at_most_two_files_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(86);
    let alice = SecretKey::generate();
    let alices_node = start(dir.path(), &net, "Alice").await;
    let mut communities = Vec::new();
    let mut files = Vec::new();
    for i in 0..20 {
        let id = found_on(&alices_node, &alice, &format!("Club {i}")).await;
        let file = alices_node
            .import_community_file(&id, &some_file(dir.path(), &format!("f{i}"), 1))
            .await
            .unwrap();
        write(&alices_node, &note(&alice, id, "a file", &[file]));
        communities.push(id);
        files.push(file);
    }
    let alices = media(&alices_node).await;
    let kim = start(dir.path(), &net, "Kim").await;
    for c in &communities {
        kim.subscribe_community(c, Some(alices)).await.unwrap();
    }
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    for f in &files {
        assert!(!holds(&kim, &f.blob).await.is_empty(), "a file didn't come");
    }
    let most = kim.most_community_fetches();
    assert!((1..=2).contains(&most), "{most} at once");
}

/// 1,000 subscriptions made and ended on Kim's node leave the remains of
/// at most 100, the newest, within her budget; ending one community again
/// and again leaves nothing that builds up; and none of it subscribes her.
#[tokio::test(flavor = "multi_thread")]
async fn a_thousand_subscriptions_leave_bounded_remains() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(87);
    let kim = start(dir.path(), &net, "Kim").await;
    let quota = 64 * 1024;
    kim.set_community_quota(quota).await.unwrap();
    let epoch = kim.community_epoch().unwrap();
    let mut made = Vec::new();
    for i in 0..1_000 {
        let ClientResponse::Community { id } = kim
            .handle(ClientRequest::CommunityFixture {
                name: format!("Club {i}"),
                members: vec![kim.identity()],
            })
            .await
        else {
            panic!("no community made");
        };
        ok(&kim, ClientRequest::CommunityUnsubscribe { community: id }).await;
        made.push(id);
    }
    let former = kim.former_communities().unwrap();
    assert!(
        !former.is_empty() && former.len() <= 100,
        "{}",
        former.len()
    );
    assert_eq!(former, made[made.len() - former.len()..]);
    let kept: u64 = former
        .iter()
        .map(|c| kim.community_record_bytes(c).unwrap().0)
        .sum();
    assert!(kept <= quota, "{kept}");
    assert_eq!(kim.community_record_bytes(&made[0]).unwrap().0, 0);
    assert!(kim.community_subscriptions().unwrap().is_empty());

    let last = *made.last().unwrap();
    let before = kim.community_record_bytes(&last).unwrap().0;
    for _ in 0..50 {
        kim.subscribe_community(&last, None).await.unwrap();
        ok(
            &kim,
            ClientRequest::CommunityUnsubscribe { community: last },
        )
        .await;
    }
    let after = kim.community_record_bytes(&last).unwrap().0;
    assert!(after <= before + 64, "{before} then {after}");
    assert!(kim.community_subscriptions().unwrap().is_empty());
    // Remains left, trimmed and pushed out by newer ones: none of it picked
    // a new epoch (ADR 0049, 6.0f).
    assert_eq!(kim.community_epoch().unwrap(), epoch);
}

/// A delete removed for room leaves a tombstone. Bob's node paused before
/// Alice deleted note 0, so it still has it. Kim's node, paused for room
/// with its founding record kept, catches up from Bob's alone: note 0 comes
/// and never shows.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_removed_for_room_keeps_its_target_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(88);
    let gardeners = Community::found(
        start(dir.path(), &net, "Alice").await,
        SecretKey::generate(),
        "Gardeners",
    )
    .await;
    let notes: Vec<SignedObject> = (0..5)
        .map(|i| gardeners.post(&format!("Note {i}")))
        .collect();
    let alices = media(&gardeners.node).await;
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    let pause = ClientRequest::CommunityPause {
        community: gardeners.id,
    };
    ok(&bob, pause).await;
    let gone = gardeners.take_back(&notes[0]);

    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(kim.community_stored(&gone.id()).unwrap());
    let (_, essential) = kim.community_record_bytes(&gardeners.id).unwrap();
    kim.set_community_quota(essential - 1).await.unwrap();
    assert_eq!(
        subscription(&kim, &gardeners.id).state,
        SubscriptionState::Paused
    );
    assert!(!kim.community_stored(&gone.id()).unwrap());

    let resume = |c| ClientRequest::CommunityResume { community: c };
    ok(&bob, resume(gardeners.id)).await;
    net.set_online(alices, false);
    kim.set_community_quota(10 * MB).await.unwrap();
    ok(&kim, resume(gardeners.id)).await;
    ok(
        &kim,
        ClientRequest::CommunityContact {
            community: gardeners.id,
            endpoint: media(&bob).await,
        },
    )
    .await;
    kim.pull_communities().await.unwrap();
    assert_eq!(subscription(&kim, &gardeners.id).catch_up, None);
    assert!(
        kim.community_stored(&notes[0].id()).unwrap(),
        "Bob's didn't come"
    );
    let shown = content(&kim, &gardeners.id);
    assert!(
        !shown.contains(&notes[0].id()),
        "a deleted note shows again"
    );
    assert_eq!(shown, gardeners.live());
}

/// Kim's budget is 0: she subscribes to three communities and none is made,
/// with nothing kept. With 20 KB, the first fills it; the second and third
/// each still get their share, taken from the first's records once each
/// founding record has checked out, and her records never go past 20 KB. A
/// record no community has room for isn't kept, even her own.
#[tokio::test(flavor = "multi_thread")]
async fn a_zero_or_full_budget_keeps_nothing_over_it() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(89);
    let alice = SecretKey::generate();
    let alices_node = start(dir.path(), &net, "Alice").await;
    let mut communities = Vec::new();
    for name in ["Gardeners", "Birds", "Fish"] {
        let id = found_on(&alices_node, &alice, name).await;
        for i in 0..60 {
            write(&alices_node, &note(&alice, id, &format!("{name} {i}"), &[]));
        }
        communities.push(id);
    }
    let alices = media(&alices_node).await;
    let kim = start(dir.path(), &net, "Kim").await;
    let total = |kim: &Node| -> u64 {
        communities
            .iter()
            .map(|c| kim.community_record_bytes(c).unwrap().0)
            .sum()
    };

    kim.set_community_quota(0).await.unwrap();
    for c in &communities {
        assert!(kim.subscribe_community(c, Some(alices)).await.is_err());
    }
    assert!(kim.community_subscriptions().unwrap().is_empty());
    assert_eq!(total(&kim), 0);

    let quota = 20_000;
    kim.set_community_quota(quota).await.unwrap();
    for (i, c) in communities.iter().enumerate() {
        kim.subscribe_community(c, Some(alices)).await.unwrap();
        assert!(total(&kim) <= quota, "{} after subscribing", total(&kim));
        kim.pull_communities().await.unwrap();
        kim.pull_communities().await.unwrap();
        assert!(total(&kim) <= quota, "{} after pulling", total(&kim));
        assert_eq!(kim.community_subscriptions().unwrap().len(), i + 1);
    }
    for c in &communities {
        let shown = subscription(&kim, c);
        assert_eq!(shown.state, SubscriptionState::Active, "{shown:?}");
        assert!(content(&kim, c).len() > 1, "{shown:?}");
    }

    // Her own: a test community of hers finds no room.
    let made = kim
        .handle(ClientRequest::CommunityFixture {
            name: "Kim's".into(),
            members: vec![kim.identity()],
        })
        .await;
    assert!(matches!(made, ClientResponse::Error { .. }), "{made:?}");
    assert!(total(&kim) <= quota);
}

/// Kim's records fill her share. A delete of one of her notes signed by
/// someone other than its author makes no room: it's refused, and nothing
/// of hers is removed.
#[tokio::test(flavor = "multi_thread")]
async fn a_forged_delete_removes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(90);
    let mallory = SecretKey::generate();
    let alice = SecretKey::generate();
    let alices_node = start(dir.path(), &net, "Alice").await;
    let founded = sign(
        &alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), mallory.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    write(&alices_node, &founded);
    alices_node.subscribe_community(&id, None).await.unwrap();
    let notes: Vec<SignedObject> = (0..100)
        .map(|i| {
            let n = note(&alice, id, &format!("Note {i}"), &[]);
            write(&alices_node, &n);
            n
        })
        .collect();
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(20_000).await.unwrap();
    kim.subscribe_community(&id, Some(media(&alices_node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    let held: Vec<&SignedObject> = notes
        .iter()
        .filter(|n| kim.community_stored(&n.id()).unwrap())
        .collect();
    let before = kim.community_record_bytes(&id).unwrap();
    let epoch = kim.community_epoch().unwrap();
    let forged = delete(&mallory, id, held[0]);
    let peer = media(&alices_node).await;
    assert!(kim.receive_community(&forged, Some(peer)).is_err());
    assert_eq!(kim.community_record_bytes(&id).unwrap(), before);
    assert_eq!(kim.community_epoch().unwrap(), epoch);
    for n in &held {
        assert!(kim.community_stored(&n.id()).unwrap());
    }
}

/// A record by `by` in `community` (or founding one), dated `days_ago`.
fn signed_days_ago(
    by: &SecretKey,
    community: Option<CommunityId>,
    body: CommunityBody,
    days_ago: i64,
) -> SignedObject {
    let at = osp_proto::clock::now_ms() - days_ago * osp_proto::standing::DAY_MS;
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(at as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

/// ADR 0048, "Keeping the chain", at a full budget. Gardeners was founded
/// 50 days ago by Alice and Bob. Their vouchers for Kim, from 47 and 46
/// days ago, have expired, and so has Kim's for Jimmy on them, from 40;
/// Alice's for Jimmy, from 25, is valid. All are essential. Kim's budget
/// drops just under her records: rather than pause the community, her node
/// removes the oldest expired voucher, Alice's for Kim, though Kim's names
/// it, stays within the budget, and tells her it keeps only recent
/// membership history.
#[tokio::test(flavor = "multi_thread")]
async fn at_a_full_budget_the_oldest_vouchers_go_and_the_owner_is_told() {
    use osp_proto::standing::{IssuerBasis, MembershipVoucher, POLICY};
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(83);
    let node = start(dir.path(), &net, "Kim").await;
    let (alice, bob, kim, jimmy) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let founded = signed_days_ago(
        &alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), bob.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
        50,
    );
    let c = CommunityId::of_founding(founded.id());
    let voucher = |by: &SecretKey, subject: &SecretKey, basis: &[&SignedObject], ago| {
        let issuer_basis = match basis {
            [] => IssuerBasis::Founding,
            _ => IssuerBasis::Vouchers {
                vouchers: basis.iter().map(|b| b.id()).collect(),
            },
        };
        let body = CommunityBody::MembershipVoucher(MembershipVoucher {
            subject: subject.public(),
            renews: None,
            issuer_basis,
            policy: POLICY,
        });
        signed_days_ago(by, Some(c), body, ago)
    };
    let a = voucher(&alice, &kim, &[], 47);
    let b = voucher(&bob, &kim, &[], 46);
    let k = voucher(&kim, &jimmy, &[&a, &b], 40);
    let j = voucher(&alice, &jimmy, &[], 25);
    write(&node, &founded);
    node.subscribe_community(&c, None).await.unwrap();
    for v in [&a, &b, &k, &j] {
        write(&node, v);
    }
    node.walk_community_vouchers(&c).unwrap();
    let (all, essential) = node.community_record_bytes(&c).unwrap();
    assert_eq!(all, essential, "every record is essential");
    let epoch = node.community_epoch().unwrap();

    node.set_community_quota(all - 1).await.unwrap();
    let (left, _) = node.community_record_bytes(&c).unwrap();
    assert!(left < all, "{left} of {all}");
    assert!(!node.community_stored(&a.id()).unwrap());
    // Trimming expired vouchers picks no new epoch (ADR 0049, 6.0f).
    assert_eq!(node.community_epoch().unwrap(), epoch);
    for v in [&b, &k, &j] {
        assert!(node.community_stored(&v.id()).unwrap());
    }
    let shown = subscription(&node, &c);
    assert_eq!(shown.state, SubscriptionState::Active, "{shown:?}");
    assert!(left <= shown.share_bytes, "{left} past {shown:?}");
    assert!(
        shown
            .problems
            .iter()
            .any(|p| p.contains("keeps only recent membership history")),
        "{shown:?}"
    );
    assert!(
        shown
            .conditions
            .contains(&SubscriptionCondition::RecentHistoryOnly),
        "{shown:?}"
    );
    let told = problems(&node).await;
    assert!(
        told.iter().any(|p| p.contains("recent membership history")),
        "{told:?}"
    );
}

/// A limit of 0 on one community means 0 (the measured run's part 6, "a
/// community's limit"). Kim's node carries Gardeners and Birds, which both
/// name file F. With Gardeners limited to 0, nothing of it is charged to
/// her node: no record, not its founding record or a delete's tombstone,
/// and no file. Only its subscription stays, paused, with the limit. Birds
/// is untouched and keeps F. A round brings nothing of Gardeners back. Once
/// she lifts the limit and resumes, Gardeners catches up, and the note
/// Alice took back doesn't show.
#[tokio::test(flavor = "multi_thread")]
async fn a_limit_of_zero_on_one_community_keeps_nothing_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(96);
    let alice = SecretKey::generate();
    let alices_node = start(dir.path(), &net, "Alice").await;
    let gardeners = Community::found(alices_node, alice.clone(), "Gardeners").await;
    let f = gardeners.file(dir.path(), "f", 1).await;
    let g = gardeners.file(dir.path(), "g", 1).await;
    write(&gardeners.node, &note(&alice, gardeners.id, "F", &[f]));
    write(&gardeners.node, &note(&alice, gardeners.id, "G", &[g]));
    let gone = gardeners.post("Taken back");
    let taken_back = gardeners.take_back(&gone);
    let birds = found_on(&gardeners.node, &alice, "Birds").await;
    write(&gardeners.node, &note(&alice, birds, "F too", &[f]));

    let alices = media(&gardeners.node).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(16 * MB).await.unwrap();
    for c in [gardeners.id, birds] {
        kim.subscribe_community(&c, Some(alices)).await.unwrap();
    }
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    let mut on = holds(&kim, &f.blob).await;
    on.sort();
    let mut both = vec![gardeners.id, birds];
    both.sort();
    assert_eq!(on, both, "F isn't held for both");
    assert_eq!(holds(&kim, &g.blob).await, [gardeners.id]);
    assert!(
        kim.community_stored(&taken_back.id()).unwrap(),
        "the delete didn't come"
    );
    let birds_shown = content(&kim, &birds);
    assert!(!birds_shown.is_empty(), "Birds didn't come");

    kim.set_community_limit(&gardeners.id, Some(0))
        .await
        .unwrap();
    for when in ["at once", "after a round"] {
        if when == "after a round" {
            kim.pull_communities().await.unwrap();
        }
        // Nothing of Gardeners is charged: no record, no tombstone, no file.
        assert_eq!(
            kim.community_record_bytes(&gardeners.id).unwrap(),
            (0, 0),
            "{when}"
        );
        assert!(
            kim.community_live(&gardeners.id).unwrap().is_empty(),
            "{when}"
        );
        assert!(!kim.community_stored(&taken_back.id()).unwrap(), "{when}");
        let tombstones = kim
            .community_table_rows()
            .unwrap()
            .into_iter()
            .find(|(table, _)| table == "community_tombstones")
            .map(|(_, rows)| rows);
        assert_eq!(tombstones, Some(0), "{when}");
        assert_eq!(holds(&kim, &f.blob).await, [birds], "{when}");
        assert!(holds(&kim, &g.blob).await.is_empty(), "{when}");
        // Only its subscription is kept, paused, with the limit.
        let gs = subscription(&kim, &gardeners.id);
        assert_eq!(gs.state, SubscriptionState::Paused, "{when}: {gs:?}");
        assert_eq!(gs.limit_mb, Some(0), "{when}: {gs:?}");
        assert_eq!(
            (gs.held_bytes, gs.records_bytes, gs.share_bytes),
            (0, 0, 0),
            "{when}: {gs:?}"
        );
        // Birds, beside it, is as it was.
        let b = subscription(&kim, &birds);
        assert_eq!(b.state, SubscriptionState::Active, "{when}: {b:?}");
        assert_eq!(b.held_bytes, MB, "{when}: {b:?}");
        assert_eq!(content(&kim, &birds), birds_shown, "{when}");
    }

    // She lifts the limit and resumes: Gardeners comes back.
    kim.set_community_limit(&gardeners.id, None).await.unwrap();
    ok(
        &kim,
        ClientRequest::CommunityResume {
            community: gardeners.id,
        },
    )
    .await;
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    let gs = subscription(&kim, &gardeners.id);
    assert_eq!(gs.state, SubscriptionState::Active, "{gs:?}");
    assert_eq!(gs.limit_mb, None, "{gs:?}");
    assert_eq!(gs.catch_up, None, "{gs:?}");
    let shown = content(&kim, &gardeners.id);
    assert!(!shown.contains(&gone.id()), "a deleted note shows again");
    assert_eq!(sorted(shown), sorted(gardeners.live()));
    assert_eq!(content(&kim, &birds), birds_shown);
}
