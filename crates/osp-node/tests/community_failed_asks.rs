//! Asks that fail (ADR 0047, amended 2026-12-10, stage 4 part F). A
//! troll posts files and pulls her node's network cable. Each subscriber
//! asks each source once for each file, then waits: 2 hours for a source's
//! first no for a file, 4 for its second, 8 for each after. The files that
//! failed wait behind the files of new posts not failed on, so the troll
//! doesn't delay other authors' posts; the files the owner opened come
//! first, failed or not; fresh word that someone holds a failed file puts
//! it back in its place; in every 4th round with failed files waiting, the
//! first place goes to the one tried longest ago; and once a newer post of
//! the author's comes, her node is asked again at once.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Failures, FetchWhy},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of `kb` KB no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str, kb: usize) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; kb << 10];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    node.post_community_note(id, name, vec![file]).unwrap();
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

fn failures(node: &Node) -> Failures {
    node.community_diag().failures
}

/// The files `node` picked to fetch since it was last asked, in order,
/// and of those the failed ones it picked again, with whether the guard
/// picked each.
fn picks(node: &Node) -> (Vec<BlobHash>, Vec<(BlobHash, bool)>) {
    let mut fetched = Vec::new();
    let mut failed = Vec::new();
    for d in node.take_community_decisions() {
        match d {
            CommunityDecision::Fetch { blob, why, .. } if why != FetchWhy::Fill => {
                fetched.push(blob);
            }
            CommunityDecision::FailedPicked { blob, guard, .. } => failed.push((blob, guard)),
            _ => {}
        }
    }
    (fetched, failed)
}

/// Alice's node founds Gardeners and posts file a. Bob's node, with room
/// for records only, subscribes through hers, and Kim's through Bob's: Kim's
/// node fetches a from Alice's, as her profile names it.
///
/// The troll: Alice's node posts files t1 to t6, Bob's node takes the
/// posts, and she pulls the cable. Kim's node asks Bob's and hers for each
/// file once, 2 files a round, and they fail: Bob's node doesn't hold them
/// and hers can't be reached. Then it asks neither for 2 hours.
///
/// Bob posts b once the 2 hours are over: it comes first, before the
/// failed files, whose sources each get a second ask and wait 4 hours; a
/// third waits 8. Bob's posts arriving every round don't starve the
/// failed files: every 4th round the first place goes to the one tried
/// longest ago. Bob's claim of another troll file lifts it back in its
/// place, and its author takes her turn before Bob (amended 2026-12-12).
///
/// Alice is back and posts n: her node's waits end at once, and Kim's node
/// fetches n and the troll's files from it, the one Kim opened first, the
/// rest once their own waits are over (ADR 0047, amended 2026-12-11). The
/// guard's pick brought nothing, so it waits on its own then, and a claim
/// doesn't end that wait: the files claimed and opened are two others.
#[tokio::test(flavor = "multi_thread")]
async fn failed_asks_wait_longer_each_time_and_failed_files_wait_behind() {
    osp_node::community::set_network_wait(Duration::from_secs(1));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(95);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity(), bob.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let a = post(&alice, &id, root, "a", 1024).await;
    let alices = media(&alice).await;
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&id, Some(alices)).await.unwrap();
    bob.pull_communities().await.unwrap();
    let kim = start(root, &net, "Kim").await;
    kim.subscribe_community(&id, Some(media(&bob).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "file a didn't come");
    picks(&kim);
    let f0 = failures(&kim);

    // The troll: six files, then the cable.
    let mut t = Vec::new();
    for n in 1..=6 {
        t.push(post(&alice, &id, root, &format!("t{n}"), 1024).await);
    }
    bob.pull_communities().await.unwrap();
    assert!(net.set_online(alices, false));
    for _ in 0..4 {
        kim.pull_communities().await.unwrap();
    }
    let f = failures(&kim);
    assert_eq!(f.files_failed, 6);
    // Her node out of reach, or a connection kept to it from file a's
    // fetch no longer answering.
    let away = |f: &Failures| f.new.unreachable + f.new.failed;
    assert_eq!(
        (f.new.not_held - f0.new.not_held, away(&f) - away(&f0)),
        (6, 6),
        "{f:?}"
    );
    assert_eq!(f.waits_first - f0.waits_first, 12);
    let (fetched, _) = picks(&kim);
    assert_eq!(fetched.len(), 6, "a file was asked for twice");
    // Nothing asked again within the 2 hours.
    kim.pull_communities().await.unwrap();
    osp_proto::clock::advance(HOUR);
    kim.pull_communities().await.unwrap();
    assert_eq!(failures(&kim).new, f.new);

    // The wait over, Bob posts b: it comes first, then a failed file.
    osp_proto::clock::advance(HOUR);
    let b = post(&bob, &id, root, "b", 16).await;
    kim.pull_communities().await.unwrap();
    assert!(
        held(&kim, &b.blob).await,
        "b waited behind the failed files"
    );
    let (fetched, failed) = picks(&kim);
    assert_eq!(fetched[0], b.blob);
    assert_eq!(failed.len(), 1);
    // The rest of the failed files get their second asks, and wait 4 hours.
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    let f = failures(&kim);
    assert_eq!(
        (f.new.not_held - f0.new.not_held, f.waits_second),
        (12, 12),
        "{f:?}"
    );
    assert_eq!(f.files_failed_again, 6);
    picks(&kim);
    osp_proto::clock::advance(3 * HOUR);
    kim.pull_communities().await.unwrap();
    assert_eq!(failures(&kim).new, f.new, "asked within 4 hours");
    osp_proto::clock::advance(HOUR);
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    let f = failures(&kim);
    assert_eq!(
        (f.new.not_held - f0.new.not_held, f.waits_longest),
        (18, 12),
        "{f:?}"
    );
    picks(&kim);

    // Their waits over, Bob posts two files a round, which take both
    // places, until the round with failed files waiting is a 4th: its
    // first place goes to the failed file tried longest ago.
    osp_proto::clock::advance(8 * HOUR);
    let before = failures(&kim);
    let (mut left, mut guarded) = (None, None);
    for r in 0..4 {
        let older = post(&bob, &id, root, &format!("s{r}0"), 16).await;
        post(&bob, &id, root, &format!("s{r}1"), 16).await;
        kim.pull_communities().await.unwrap();
        let (fetched, failed) = picks(&kim);
        if (before.rounds_waiting + r + 1).is_multiple_of(4) {
            assert!(
                matches!(failed[..], [(_, true)]),
                "round {r}: the guard didn't pick: {failed:?}"
            );
            assert_eq!(fetched.len(), 2);
            left = Some(older);
            guarded = Some(failed[0].0);
            break;
        }
        assert!(failed.is_empty(), "round {r}: a failed file took a place");
    }
    let f = failures(&kim);
    assert_eq!(
        (
            f.guard_rounds - before.guard_rounds,
            f.guard_picks - before.guard_picks
        ),
        (1, 1)
    );
    let left = left.expect("no guard round in 4");
    // Which one the guard picked depends on milliseconds. It brought
    // nothing, so that file waits on its own now: the claim and the
    // opening below are for two others.
    let guarded = guarded.unwrap();
    let others: Vec<_> = t.iter().filter(|f| f.blob != guarded).collect();
    let (opened, claimed) = (others[0], others[others.len() - 1]);

    // Fresh word: Bob's node claims one, which is back in its place among
    // the files not failed on, before the failed files. Its author's turn
    // comes before Bob's, whose file took the last turn (amended
    // 2026-12-12: authors in turn). His node doesn't hold it, so it fails
    // again.
    let bobs = media(&bob).await;
    kim.note_community_claim(&id, &claimed.blob, &bobs).unwrap();
    assert_eq!(failures(&kim).lifted_claim, 1);
    kim.pull_communities().await.unwrap();
    let (fetched, failed) = picks(&kim);
    assert_eq!(fetched, [claimed.blob, left.blob]);
    assert!(failed.is_empty(), "picked as failed: {failed:?}");
    assert!(!held(&kim, &claimed.blob).await);

    // Alice is back and posts n. Her node's waits end at once: Kim opens
    // another troll file, which comes first, then n, then the rest of the
    // troll's files, once their own waits are over.
    assert!(net.set_online(alices, true));
    let n = post(&alice, &id, root, "n", 1024).await;
    bob.pull_communities().await.unwrap();
    kim.open_community_file(&id, &opened.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(failures(&kim).ended_author_back >= 1);
    let (fetched, _) = picks(&kim);
    assert_eq!(fetched[..2], [opened.blob, n.blob]);
    assert!(
        held(&kim, &opened.blob).await,
        "the opened file didn't come"
    );
    assert!(held(&kim, &n.blob).await, "n didn't come");
    // Each fetch of theirs that brought nothing made them wait longer, up
    // to 8 hours, and her post is no evidence they exist (ADR 0047,
    // amended 2026-12-11: a file's own wait).
    osp_proto::clock::advance(8 * HOUR);
    for _ in 0..4 {
        kim.pull_communities().await.unwrap();
    }
    for f in &t {
        assert!(held(&kim, &f.blob).await, "a troll's file didn't come");
    }
    let f = failures(&kim);
    assert_eq!(f.recovered, 6);
    assert!(f.recovered_most_ms >= 13 * HOUR.as_millis() as u64, "{f:?}");
    osp_proto::clock::reset();
}
