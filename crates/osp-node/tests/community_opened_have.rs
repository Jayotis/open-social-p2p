//! Holders of the files the owner opened (ADR 0047, amended 2026-12-17).
//! When Kim opens a post's file her node lacks, and no peer but its
//! authors' nodes is known to hold it, her node asks some of its
//! established peers which of such files they hold, after the round's
//! pulls and before its fetches. It asks from the viewing endpoint for the
//! files she opened, never from its media endpoint, so the endpoint doesn't
//! tie the question to her node. A peer that says yes sends the file in
//! that round, and Alice's node isn't asked; with no yes, Alice's node
//! sends it, in that round too. The authors' nodes are never asked, and
//! each peer is asked at most once an hour, the turn the first fill's
//! questions take. Who sent each file Kim opened is counted as it comes.
//!
//! A file a node lets go stays in its store until the store's collector
//! runs, every 10 minutes, and till then a fetch takes it from there as it
//! is, without a question. So Kim's node's collector runs every quarter
//! second here, and the file it lets go is gone before she opens it again.
//! The other files her node never had. Most are posted while her node is
//! cut off, so it hears nothing of the copies Bob's and Dan's nodes fetch.
//! Back, her node gets the post as a pull would bring it, and Kim opens
//! the file before her node's next round. That round's recovery passes
//! over a file the owner opened, as it does one the node had before, so
//! only the questions about opened files ask about it.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDiag, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, ObjectId,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MINUTE: Duration = Duration::from_secs(60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    start_with(root, net, name, SimSettings::default()).await
}

async fn start_with(root: &Path, net: &SimNet, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..sim
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of 64 KiB no other file shares: the
/// note, and its file.
async fn post(
    node: &Node,
    id: &CommunityId,
    root: &Path,
    name: &str,
) -> (ObjectId, CommunityMedia) {
    let path = root.join(name);
    let mut bytes = vec![0; 64 << 10];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    let note = node.post_community_note(id, name, vec![file]).unwrap();
    (note, file)
}

/// Alice posts a note with a file named `name`, and Kim's node gets it as
/// a pull would bring it, without a round.
async fn post_seen(
    alice: &Node,
    kim: &Node,
    id: &CommunityId,
    root: &Path,
    name: &str,
) -> CommunityMedia {
    let (note, file) = post(alice, id, root, name).await;
    let obj = alice.community_record(&note).unwrap().unwrap();
    assert!(matches!(
        kim.receive_community(&obj, None).unwrap(),
        Received::Stored { .. }
    ));
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Waits until `node`'s collector has taken `blob` off its disk.
async fn gone_from_disk(node: &Node, blob: &BlobHash) {
    for _ in 0..300 {
        if !node.community_file(blob).await.unwrap().0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the collector didn't take the file off the disk");
}

/// Rounds of `node` until it holds every one of `files`, at most 4.
async fn fetch_all(node: &Node, files: &[&CommunityMedia]) {
    for _ in 0..4 {
        node.pull_communities().await.unwrap();
        let mut all = true;
        for f in files {
            all &= held(node, &f.blob).await;
        }
        if all {
            return;
        }
    }
    panic!("the files didn't all come");
}

/// Rounds an hour apart until every node has each other as a reachable
/// peer. The first posts a note without files each round, so each pull
/// brings a record and the nodes introduce themselves and ask for
/// referrals.
async fn mesh(id: &CommunityId, nodes: &[&Node]) {
    let mut all = Vec::new();
    for n in nodes {
        all.push(media(n).await);
    }
    for _ in 0..40 {
        nodes[0]
            .post_community_note(id, "hello", Vec::new())
            .unwrap();
        osp_proto::clock::advance(HOUR);
        for n in nodes {
            n.pull_communities().await.unwrap();
        }
        let mut full = true;
        for (i, n) in nodes.iter().enumerate() {
            let (reachable, _) = n.community_peers(id).unwrap();
            if all
                .iter()
                .enumerate()
                .any(|(j, e)| j != i && !reachable.contains(e))
            {
                full = false;
            }
        }
        if full {
            // The hour's turns and any busy delays start afresh.
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

/// What `node` counted since `before`.
fn since(node: &Node, before: &CommunityDiag) -> CommunityDiag {
    node.community_diag().since(before)
}

/// The `have` answers `node` sent since `before`.
fn haves(node: &Node, before: &osp_node::community::CommunityTraffic) -> u64 {
    node.community_traffic().since(before).haves
}

/// Alice posts a note with each file of `names` while Kim's node is cut
/// off, and Bob's and Dan's nodes fetch them, so hers hears nothing of
/// their copies. Back, her node gets the notes as a pull would bring them,
/// without a round.
async fn post_unheard<const N: usize>(
    net: &SimNet,
    [alice, bob, dan, kim]: [&Node; 4],
    id: &CommunityId,
    root: &Path,
    names: [&str; N],
) -> [CommunityMedia; N] {
    let kims = media(kim).await;
    assert!(net.set_online(kims, false));
    let mut notes = Vec::new();
    let mut files = Vec::new();
    for name in names {
        let (note, file) = post(alice, id, root, name).await;
        notes.push(note);
        files.push(file);
    }
    let all: Vec<&CommunityMedia> = files.iter().collect();
    fetch_all(bob, &all).await;
    fetch_all(dan, &all).await;
    assert!(net.set_online(kims, true));
    for note in &notes {
        let obj = alice.community_record(note).unwrap().unwrap();
        assert!(matches!(
            kim.receive_community(&obj, None).unwrap(),
            Received::Stored { .. }
        ));
    }
    files.try_into().unwrap()
}

/// Alice's, Bob's, Dan's and Kim's nodes are each other's peers, and
/// Kim's node knows no holder of the files below but Alice's node.
///
/// 1. Bob's and Dan's nodes hold a, and let c go. Kim opens a and c. Her
///    node asks Bob's or Dan's node about both: a is held, c isn't, so the
///    other is asked about c, which it lacks too. a comes from the one
///    that said yes, c from Alice's node, in the same round, and each is
///    counted by who sent it. Alice's node is asked nothing. Neither Bob's
///    nor Dan's node notes the question as Kim's node's, as they would an
///    established peer's question about a new post's file they lack.
/// 2. Within the hour Kim opens d, which both hold, and f, which Bob's
///    node announced to hers when it came to hold it. f has a known
///    holder, so nobody is asked about it, and Bob's node sends it. For d,
///    Bob's and Dan's turns for the hour are taken, so nobody is asked
///    either, and Alice's node sends it.
/// 3. An hour on, Kim opens e, which both hold: their turns are back, and
///    the first asked sends it.
/// 4. Bob's and Dan's nodes fetch g and announce it to Kim's. She opens it
///    25 hours later, when what her node keeps of an announcement, 24
///    hours, has run out. Her node runs no round meanwhile, so it doesn't
///    fetch g as a new post's file. It knows no holder of g but Alice's
///    node again: it asks, and a peer sends g.
/// 5. Kim opens h, which only Alice's node holds: both peers say no, and
///    Alice's node sends it. Her node lets h go, and the collector takes
///    it off the disk. Three hours on, when the peers' words have run out,
///    Bob's and Dan's nodes fetch h while hers is cut off. Kim opens h
///    again: her node asks, and a peer sends it.
#[tokio::test(flavor = "multi_thread")]
async fn kims_node_asks_its_peers_about_a_file_she_opened_before_its_authors_node() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(49);
    let alice = start(root, &net, "Alice").await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob").await;
    let dan = start(root, &net, "Dan").await;
    let kim = start_with(
        root,
        &net,
        "Kim",
        SimSettings {
            store_gc_every: Duration::from_millis(250),
            ..SimSettings::default()
        },
    )
    .await;
    let kims = media(&kim).await;
    for n in [&bob, &dan, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim]).await;
    let nodes = [&alice, &bob, &dan, &kim];
    // Kim's first fill asks no peer anything any more.
    assert!(kim.community_fill_ended(&id).unwrap().is_some());

    // 1. One yes: a from a peer, c from Alice's node.
    let [a, c] = post_unheard(&net, nodes, &id, root, ["a", "c"]).await;
    for n in [&bob, &dan] {
        n.drop_community_file(&id, &c.blob).await.unwrap();
        assert!(!held(n, &c.blob).await);
    }
    let k0 = kim.community_diag();
    let t0 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    let n0 = [&bob, &dan].map(|n| n.community_diag());
    kim.open_community_file(&id, &a.blob).unwrap();
    kim.open_community_file(&id, &c.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come");
    assert!(held(&kim, &c.blob).await, "c didn't come");
    let got = since(&kim, &k0);
    let n = got.announcements;
    assert_eq!(
        (
            n.opened_questions,
            n.opened_files_asked,
            n.opened_held,
            n.opened_not_held,
            n.opened_failed,
            n.opened_unasked
        ),
        (2, 3, 1, 2, 0, 0),
        "{n:?}"
    );
    assert_eq!(n.opened_out_of_time, 0, "{n:?}");
    assert_eq!(
        (
            got.selection.claimed.completed,
            got.selection.author.completed
        ),
        (1, 1),
        "{:?}",
        got.selection
    );
    // Counted as they came: c from its author's node, a from another.
    let d = got.distribution;
    assert_eq!(
        (d.opened_from_authors, d.opened_from_others),
        (1, 1),
        "{d:?}"
    );
    assert!(
        d.opened_author_bytes > 0 && d.opened_other_bytes > 0,
        "{d:?}"
    );
    assert_eq!(
        (
            haves(&alice, &t0[0]),
            haves(&bob, &t0[1]),
            haves(&dan, &t0[2])
        ),
        (0, 1, 1),
        "Alice's node was asked, or Bob's and Dan's weren't asked once each"
    );
    for (node, before) in [(&bob, &n0[0]), (&dan, &n0[1])] {
        assert_eq!(
            since(node, before).announcements.notes_kept,
            0,
            "a peer took the question as Kim's node's"
        );
    }

    // 2. Within the hour: nobody asked, f from Bob's node, which announced
    // it, and d from Alice's node.
    osp_proto::clock::advance(10 * MINUTE);
    let [d] = post_unheard(&net, nodes, &id, root, ["d"]).await;
    let f = post_seen(&alice, &kim, &id, root, "f").await;
    let k1 = kim.community_diag();
    fetch_all(&bob, &[&f]).await;
    let heard = since(&kim, &k1).announcements;
    assert!(
        heard.taken >= 1,
        "Bob's node didn't announce f to Kim's: {heard:?}"
    );
    let k1 = kim.community_diag();
    let t1 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    kim.open_community_file(&id, &d.blob).unwrap();
    kim.open_community_file(&id, &f.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &d.blob).await, "d didn't come");
    assert!(held(&kim, &f.blob).await, "f didn't come");
    let got = since(&kim, &k1);
    let n = got.announcements;
    assert_eq!(
        (n.opened_questions, n.opened_files_asked, n.opened_unasked),
        (0, 0, 1),
        "{n:?}"
    );
    let s = got.selection;
    assert_eq!(
        (
            s.author.completed,
            s.announced.completed,
            s.confirmed.completed + s.claimed.completed
        ),
        (1, 1, 0),
        "{s:?}"
    );
    let dist = got.distribution;
    assert_eq!(
        (dist.opened_from_authors, dist.opened_from_others),
        (1, 1),
        "{dist:?}"
    );
    assert_eq!(
        (
            haves(&alice, &t1[0]),
            haves(&bob, &t1[1]),
            haves(&dan, &t1[2])
        ),
        (0, 0, 0)
    );

    // 3. An hour on, e from a peer.
    osp_proto::clock::advance(HOUR);
    let [e] = post_unheard(&net, nodes, &id, root, ["e"]).await;
    let k2 = kim.community_diag();
    let t2 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    kim.open_community_file(&id, &e.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &e.blob).await, "e didn't come");
    let got = since(&kim, &k2);
    let n = got.announcements;
    assert_eq!(
        (n.opened_questions, n.opened_files_asked, n.opened_held),
        (1, 1, 1),
        "{n:?}"
    );
    assert_eq!(
        (
            got.selection.claimed.completed,
            got.selection.author.completed
        ),
        (1, 0),
        "{:?}",
        got.selection
    );
    assert_eq!(
        haves(&alice, &t2[0]) + haves(&bob, &t2[1]) + haves(&dan, &t2[2]),
        1
    );
    assert_eq!(haves(&alice, &t2[0]), 0, "Alice's node was asked");

    // 4. After the announcements of g ran out: asked, and g from a peer.
    osp_proto::clock::advance(HOUR);
    let g = post_seen(&alice, &kim, &id, root, "g").await;
    let k3 = kim.community_diag();
    fetch_all(&bob, &[&g]).await;
    fetch_all(&dan, &[&g]).await;
    let heard = since(&kim, &k3).announcements;
    assert!(
        heard.taken >= 1,
        "neither Bob's nor Dan's node announced g to Kim's: {heard:?}"
    );
    osp_proto::clock::advance(25 * HOUR);
    let k3 = kim.community_diag();
    let t3 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    kim.open_community_file(&id, &g.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &g.blob).await, "g didn't come");
    let got = since(&kim, &k3);
    let n = got.announcements;
    assert_eq!(
        (n.opened_questions, n.opened_files_asked, n.opened_held),
        (1, 1, 1),
        "{n:?}"
    );
    let s = got.selection;
    assert_eq!(
        (
            s.claimed.completed,
            s.announced.completed,
            s.author.completed
        ),
        (1, 0, 0),
        "{s:?}"
    );
    let dist = got.distribution;
    assert_eq!(
        (
            dist.opened_from_authors,
            dist.opened_from_others,
            dist.opened_author_bytes
        ),
        (0, 1, 0),
        "{dist:?}"
    );
    assert_eq!(haves(&alice, &t3[0]), 0, "Alice's node was asked");
    assert_eq!(
        haves(&alice, &t3[0]) + haves(&bob, &t3[1]) + haves(&dan, &t3[2]),
        1
    );

    // 5. h, held and let go, then opened again: asked, and h from a peer.
    osp_proto::clock::advance(HOUR);
    let h = post_seen(&alice, &kim, &id, root, "h").await;
    let k4 = kim.community_diag();
    kim.open_community_file(&id, &h.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &h.blob).await, "h didn't come");
    let got = since(&kim, &k4);
    assert_eq!(
        (
            got.announcements.opened_held,
            got.distribution.opened_from_authors
        ),
        (0, 1),
        "{got:?}"
    );
    kim.drop_community_file(&id, &h.blob).await.unwrap();
    assert!(!held(&kim, &h.blob).await);
    gone_from_disk(&kim, &h.blob).await;
    // A peer's word that it lacks a file holds for 2 hours.
    osp_proto::clock::advance(3 * HOUR);
    assert!(net.set_online(kims, false));
    fetch_all(&bob, &[&h]).await;
    fetch_all(&dan, &[&h]).await;
    assert!(net.set_online(kims, true));
    let k5 = kim.community_diag();
    let t5 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    kim.open_community_file(&id, &h.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &h.blob).await, "h didn't come again");
    let got = since(&kim, &k5);
    let n = got.announcements;
    assert_eq!(
        (n.opened_questions, n.opened_files_asked, n.opened_held),
        (1, 1, 1),
        "{n:?}"
    );
    assert_eq!(
        (
            got.selection.claimed.completed,
            got.selection.author.completed
        ),
        (1, 0),
        "{:?}",
        got.selection
    );
    let dist = got.distribution;
    assert_eq!(
        (dist.opened_from_authors, dist.opened_from_others),
        (0, 1),
        "{dist:?}"
    );
    assert_eq!(haves(&alice, &t5[0]), 0, "Alice's node was asked");
    assert_eq!(
        haves(&alice, &t5[0]) + haves(&bob, &t5[1]) + haves(&dan, &t5[2]),
        1
    );
    osp_proto::clock::reset();
}
