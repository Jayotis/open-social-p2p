//! Ordinary distribution on the simulated network (ADR 0047, amended
//! 2026-12-10): Kim's node fetches the files of the last week's posts once,
//! and older ones when Kim opens them; when a wanted file doesn't fit, it
//! lets go at once of the copy used least lately. It counts nobody's
//! copies: the only `have` it asks is a newcomer's first fill's
//! (`community_first_fill`). Room goes in order (amended 2026-12-11):
//! records before copies, and files the owner opened before automatic
//! copies.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    BlobClass, Config, Node, SimSettings,
    community::{CommunityDecision, FetchWhy, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, PublicKey, SecretKey,
    SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
};

const MB: u64 = 1 << 20;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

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

/// `by`'s record, published at `published_ms`.
fn sign_at(
    by: &SecretKey,
    community: Option<CommunityId>,
    body: CommunityBody,
    published_ms: i64,
) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(published_ms as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; mb << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Alice's node founds Gardeners; she posts notes, each with a file.
struct Gardeners {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet) -> Self {
        Self::found_with(root, net, &[]).await
    }

    /// As `found`, with `others` members too.
    async fn found_with(root: &Path, net: &SimNet, others: &[PublicKey]) -> Self {
        let node = start(root, net, "Alice").await;
        let alice = SecretKey::generate();
        let founding = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: std::iter::once(alice.public())
                .chain(others.iter().copied())
                .collect(),
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let founded = sign_at(&alice, None, founding, osp_proto::clock::now_ms());
        let id = CommunityId::of_founding(founded.id());
        write(&node, &founded);
        node.subscribe_community(&id, None).await.unwrap();
        Self { alice, node, id }
    }

    /// A note with `name`, a file of `mb` megabytes, published now.
    async fn post(&self, root: &Path, name: &str, mb: usize) -> CommunityMedia {
        self.post_at(root, name, mb, osp_proto::clock::now_ms())
            .await
    }

    /// A note with `text` and no file, published now.
    fn say(&self, text: &str) -> SignedObject {
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        });
        let n = sign_at(&self.alice, Some(self.id), note, osp_proto::clock::now_ms());
        write(&self.node, &n);
        n
    }

    /// As `post`, published at `published_ms`.
    async fn post_at(
        &self,
        root: &Path,
        name: &str,
        mb: usize,
        published_ms: i64,
    ) -> CommunityMedia {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap();
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: name.into(),
            media: vec![file],
        });
        write(
            &self.node,
            &sign_at(&self.alice, Some(self.id), note, published_ms),
        );
        file
    }
}

fn fetched(decisions: &[CommunityDecision]) -> Vec<(BlobHash, FetchWhy)> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::Fetch { blob, why, .. } => Some((*blob, *why)),
            _ => None,
        })
        .collect()
}

fn turned_over(decisions: &[CommunityDecision]) -> Vec<BlobHash> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::TurnedOver {
                blob,
                for_record: false,
                ..
            } => Some(*blob),
            _ => None,
        })
        .collect()
}

/// The copies let go for records' room.
fn let_go_for_records(decisions: &[CommunityDecision]) -> Vec<BlobHash> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::TurnedOver {
                blob,
                for_record: true,
                ..
            } => Some(*blob),
            _ => None,
        })
        .collect()
}

/// Sets `node`'s community budget to what it holds of `community`, so
/// nothing is left.
async fn fill_budget(node: &Node, community: &CommunityId) {
    let s = node
        .community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .unwrap();
    node.set_community_quota(s.held_bytes + s.records_bytes)
        .await
        .unwrap();
}

/// Alice posted a note 10 days ago and one now. Kim's node, subscribing,
/// fetches the new note's file and not the old one's: its first fill asks
/// Alice's node, its only peer, which leaves the old file unknown, as 3
/// peers must be asked. Once Kim opens the old note, its file comes too.
/// The diagnostic keeps the two causes apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_subscriber_fetches_the_last_weeks_files_and_older_ones_once_opened() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(81);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let ten_days_ago = osp_proto::clock::now_ms() - 10 * DAY_MS;
    let old = gardeners.post_at(dir.path(), "old", 1, ten_days_ago).await;
    let new = gardeners.post(dir.path(), "new", 1).await;

    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(
        held(&kim, &new.blob).await,
        "the new note's file didn't come"
    );
    assert!(
        !held(&kim, &old.blob).await,
        "the old note's file came unasked"
    );
    let diag = kim.community_diag();
    assert_eq!(diag.haves.asked, 1, "Kim's node asked beyond its fill");
    assert_eq!((diag.fills.begun, diag.fills.asked), (1, 1));
    let d = diag.distribution;
    assert_eq!((d.new_picked, d.new_done, d.new_bytes), (1, 1, MB));
    assert_eq!(d.fill_picked, 0, "the fill took an unknown file for scarce");

    kim.open_community_file(&gardeners.id, &old.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &old.blob).await, "the opened file didn't come");
    let d = kim.community_diag().distribution;
    assert_eq!((d.opened_picked, d.opened_done, d.opened_bytes), (1, 1, MB));
    assert_eq!(
        fetched(&kim.take_community_decisions()),
        vec![(new.blob, FetchWhy::New), (old.blob, FetchWhy::Opened)]
    );
    // Alice's node isn't asked again within the hour.
    assert_eq!(kim.community_diag().haves.asked, 1);
}

/// Kim's share holds two 2 MB files, 1 and 2, fetched in that order. Bob
/// joins through Kim's node while Alice's is offline and opens file 1:
/// Kim's node sends it, so file 2 becomes the copy used least lately. When
/// Alice posts file 3, file 2 goes at once for it, with nobody asked. File
/// 2 doesn't come back by itself; once Kim opens it, it comes, and file 1,
/// used least lately now, goes for it. Bob's file 1, though he opened it,
/// is more than half his room for media, so it's an ordinary copy (ADR
/// 0047, amended 2026-12-12): it goes for the next new file.
#[tokio::test(flavor = "multi_thread")]
async fn turnover_lets_go_of_the_copy_used_least_lately() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(83);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let alices = media(&gardeners.node).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(5 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(dir.path(), "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");

    // Bob's share holds one file: the one he opened, which Kim's node
    // sends, as Alice's is offline.
    assert!(net.set_online(alices, false));
    let bob = start(dir.path(), &net, "Bob").await;
    bob.set_community_quota(3 * MB).await.unwrap();
    bob.open_community_file(&gardeners.id, &one.blob).unwrap();
    bob.subscribe_community(&gardeners.id, Some(media(&kim).await))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &one.blob).await, "Bob didn't get file 1");
    assert!(net.set_online(alices, true));

    let three = gardeners.post(dir.path(), "three", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &three.blob).await, "file 3 didn't come");
    assert!(held(&kim, &one.blob).await, "file 1, sent to Bob, went");
    assert!(
        !held(&kim, &two.blob).await,
        "file 2, used least lately, stayed"
    );

    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &two.blob).await, "file 2 came back unasked");
    kim.open_community_file(&gardeners.id, &two.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &two.blob).await, "the opened file 2 didn't come");
    assert!(held(&kim, &three.blob).await, "file 3 went for it");
    assert!(
        !held(&kim, &one.blob).await,
        "file 1, used least lately, stayed"
    );

    let decisions = kim.take_community_decisions();
    assert_eq!(turned_over(&decisions), vec![two.blob, one.blob]);
    assert_eq!(
        fetched(&decisions),
        vec![
            (one.blob, FetchWhy::New),
            (two.blob, FetchWhy::New),
            (three.blob, FetchWhy::New),
            (two.blob, FetchWhy::Opened),
        ]
    );
    let diag = kim.community_diag();
    let d = diag.distribution;
    assert_eq!(
        (d.turned_over, d.turned_over_bytes, d.no_room),
        (2, 4 * MB, 0)
    );
    assert_eq!(diag.haves.asked, 0, "Kim's node asked who holds what");

    // Bob's next round, once Kim's are done: the newest file takes his
    // opened one's room.
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &three.blob).await, "file 3 didn't come to Bob");
    assert!(
        !held(&bob, &one.blob).await,
        "file 1, more than half Bob's room, kept its place"
    );
}

/// Records come before copies (ADR 0047, amended 2026-12-11). Kim's
/// budget holds files 1 and 2 and her records, with nothing left. Alice
/// posts a note without a file. As built before, it was passed over and
/// Kim's community stayed behind, as only a wanted file let a copy go, and
/// a file is wanted only once its post has come. Now file 1, used least
/// lately, goes for it, and the note shows. Kim's own note, with the
/// budget full again, takes its room the same way: file 2 goes, and her
/// node never refuses her.
#[tokio::test(flavor = "multi_thread")]
async fn a_budget_full_of_copies_still_takes_new_posts_and_the_owners_own() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(85);
    let kim = start(dir.path(), &net, "Kim").await;
    let gardeners = Gardeners::found_with(dir.path(), &net, &[kim.identity()]).await;
    kim.set_community_quota(5 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(dir.path(), "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");

    fill_budget(&kim, &gardeners.id).await;
    let hello = gardeners.say("hello");
    kim.pull_communities().await.unwrap();
    assert!(
        kim.community_live(&gardeners.id)
            .unwrap()
            .contains(&hello.id()),
        "the note was passed over"
    );
    assert!(
        !held(&kim, &one.blob).await,
        "file 1, used least lately, stayed"
    );
    assert!(held(&kim, &two.blob).await, "file 2 went too");
    let d = kim.community_diag().distribution;
    assert_eq!(
        (d.for_records, d.for_records_bytes, d.records_passed_over),
        (1, 2 * MB, 0)
    );

    fill_budget(&kim, &gardeners.id).await;
    let own = kim
        .post_community_note(&gardeners.id, "Kim's", Vec::new())
        .expect("Kim's node refused her own note");
    assert!(kim.community_live(&gardeners.id).unwrap().contains(&own));
    assert!(!held(&kim, &two.blob).await, "file 2 stayed");
    let d = kim.community_diag().distribution;
    assert_eq!((d.for_records, d.own_refused), (2, 0));
    assert_eq!(
        let_go_for_records(&kim.take_community_decisions()),
        vec![one.blob, two.blob]
    );
}

/// A post made in two steps, as the measured worlds make theirs, into a
/// budget full of copies. Kim imports a file to post, then writes its
/// note. Her note takes its room from copies, the least lately used first,
/// and the file she just imported, never fetched and never opened, is the
/// least lately used of all. The note mustn't let go of the file it names:
/// its room comes from file 1.
///
/// The file "spare", posted the same way while there's room to spare, is
/// the control.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_taking_its_room_from_copies_keeps_the_file_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(89);
    let kim = start(dir.path(), &net, "Kim").await;
    let gardeners = Gardeners::found_with(dir.path(), &net, &[kim.identity()]).await;
    kim.set_community_quota(8 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");

    let spare = kim
        .import_community_file(&gardeners.id, &some_file(dir.path(), "spare", 1))
        .await
        .unwrap();
    kim.post_community_note(&gardeners.id, "with room", vec![spare])
        .expect("Kim's node refused her own note");
    assert_eq!(
        kim.blob_class(&spare.blob).unwrap(),
        Some(BlobClass::Own),
        "the control: a note written with room to spare"
    );
    kim.take_community_decisions();

    // No room left: the note's room comes from copies.
    let hers = kim
        .import_community_file(&gardeners.id, &some_file(dir.path(), "hers", 1))
        .await
        .unwrap();
    fill_budget(&kim, &gardeners.id).await;
    let own = kim
        .post_community_note(&gardeners.id, "with none", vec![hers])
        .expect("Kim's node refused her own note");
    assert!(kim.community_live(&gardeners.id).unwrap().contains(&own));
    let let_go = let_go_for_records(&kim.take_community_decisions());
    assert_eq!(
        (kim.blob_class(&hers.blob).unwrap(), let_go),
        (Some(BlobClass::Own), vec![one.blob]),
        "the note's room comes from file 1, the copy used least lately, and never from \
         the file it names (file 1 is {}, hers is {})",
        one.blob,
        hers.blob
    );
}

/// Room in order (ADR 0047, amended 2026-12-11): a file the owner opened
/// comes before copies fetched automatically, while the files she opened
/// fit in half her room for media (amended 2026-12-12); this one does.
/// Kim opened an old note's file, and two new posts' files came after it.
/// When a third new post's file needs room, the opened file is the copy
/// used least lately, but the automatic copy of file 1 goes instead.
#[tokio::test(flavor = "multi_thread")]
async fn an_automatic_copy_never_takes_the_room_of_an_opened_file_within_half() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(87);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let ten_days_ago = osp_proto::clock::now_ms() - 10 * DAY_MS;
    let old = gardeners.post_at(dir.path(), "old", 2, ten_days_ago).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(5 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    kim.open_community_file(&gardeners.id, &old.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &old.blob).await, "the opened file didn't come");
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");

    // A millisecond on: file 1 may have come in this one, and a copy used
    // since a file was posted never goes for it.
    let two = gardeners
        .post_at(dir.path(), "two", 2, osp_proto::clock::now_ms() + 1)
        .await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");
    assert!(held(&kim, &old.blob).await, "the opened file went");
    assert!(!held(&kim, &one.blob).await, "file 1 stayed");
    assert_eq!(turned_over(&kim.take_community_decisions()), vec![one.blob]);
}

/// What counts as use (ADR 0047, amended 2026-12-11): only the owner
/// opening a copy protects it from a file wanted before. Kim's budget
/// holds files 1 and 2, which came after file 3 was posted, an hour ago.
/// As built before, a copy used since a file was posted, as these came,
/// or sent to another node, kept its room from that file, so a file Kim's
/// node missed could never get room. Now file 1, used least lately, goes
/// for file 3, and the decision names the file it went for.
#[tokio::test(flavor = "multi_thread")]
async fn only_opening_protects_a_copy_from_a_file_wanted_before() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(89);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(5 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(dir.path(), "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");

    let an_hour_ago = osp_proto::clock::now_ms() - DAY_MS / 24;
    let three = gardeners.post_at(dir.path(), "three", 2, an_hour_ago).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &three.blob).await, "file 3 got no room");
    assert!(
        !held(&kim, &one.blob).await,
        "file 1, used least lately, stayed"
    );
    assert!(held(&kim, &two.blob).await, "file 2 went");

    let decisions = kim.take_community_decisions();
    let went: Vec<(BlobHash, Option<BlobHash>)> = decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::TurnedOver { blob, wanted, .. } => Some((*blob, *wanted)),
            _ => None,
        })
        .collect();
    assert_eq!(went, vec![(one.blob, Some(three.blob))]);
    assert_eq!(kim.community_diag().distribution.no_room, 0);
}

/// `start`, on a link that downloads at `down_bps`.
async fn start_slow(root: &Path, net: &SimNet, name: &str, down_bps: u64) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link {
            down_bps,
            ..Link::default()
        })),
        record_community_decisions: true,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// When copies go (ADR 0047, amended 2026-12-11): only as a file's
/// checked bytes come. Kim's budget holds files 1 and 2, full. Tom's post
/// names a file nobody holds, so every source says so. As built before,
/// file 1 went when the file was picked, before anything came; now a
/// fetch nobody sends lets nothing go, so a troll's files can't push out
/// good copies.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_nobody_sends_lets_nothing_go() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(91);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(5 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(dir.path(), "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");
    kim.take_community_decisions();

    let nowhere = CommunityMedia {
        blob: BlobHash::from_bytes([7; 32]),
        size: 2 * MB,
    };
    let note = CommunityBody::FixtureNote(FixtureNote {
        content: "a file nobody holds".into(),
        media: vec![nowhere],
    });
    write(
        &gardeners.node,
        &sign_at(
            &gardeners.alice,
            Some(gardeners.id),
            note,
            osp_proto::clock::now_ms(),
        ),
    );
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &nowhere.blob).await);
    assert!(held(&kim, &one.blob).await, "file 1 went for nothing");
    assert!(held(&kim, &two.blob).await, "file 2 went for nothing");
    let decisions = kim.take_community_decisions();
    assert!(
        fetched(&decisions).contains(&(nowhere.blob, FetchWhy::New)),
        "the file nobody holds wasn't tried"
    );
    assert_eq!(turned_over(&decisions), Vec::<BlobHash>::new());
    assert_eq!(kim.community_diag().distribution.turned_over, 0);
}

/// A fetch that stops frees no more room than what came needed (ADR
/// 0047, amended 2026-12-11). Kim's budget has nearly 2 MB free and holds
/// files 1 and 2. File 3, of 2 MB, needs file 1's room only for its last
/// few kilobytes. Kim's link is slow, and Alice's node goes away about a
/// second into it, long before that: nothing goes, though file 1 was
/// picked to. As built before, file 1 went when file 3 was picked. (With
/// Alice back, file 3 waits out her failed ask, part F's 2 hours; that a
/// copy goes as the last bytes come is the turnover tests' above.)
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_that_stops_frees_no_more_than_what_came_needed() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(93);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let alices = media(&gardeners.node).await;
    // 2 Mbit/s: file 3 would take about 8 seconds.
    let kim = start_slow(dir.path(), &net, "Kim", 2_000_000).await;
    kim.set_community_quota(6 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(dir.path(), "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");
    kim.take_community_decisions();

    let three = gardeners.post(dir.path(), "three", 2).await;
    let (pulled, ()) = tokio::join!(kim.pull_communities(), async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert!(net.set_online(alices, false));
    });
    pulled.unwrap();
    assert!(!held(&kim, &three.blob).await, "file 3 came whole");
    assert!(
        held(&kim, &one.blob).await,
        "file 1 went before its room was needed"
    );
    assert!(held(&kim, &two.blob).await, "file 2 went");
    let decisions = kim.take_community_decisions();
    assert!(
        fetched(&decisions).contains(&(three.blob, FetchWhy::New)),
        "file 3 wasn't picked"
    );
    assert_eq!(turned_over(&decisions), Vec::<BlobHash>::new());
}

/// Under the disk floor Kim's node fetches nothing for its communities
/// (the measured run's part 4, "disk pressure"): not a new post's file, not
/// the file of a post made while it's under the floor, not one Kim opens.
/// No fetch is even tried, so nothing is left waiting as failed. Records
/// still come. Back over the floor, all three files come within three
/// rounds, each for its own reason.
#[tokio::test(flavor = "multi_thread")]
async fn under_the_disk_floor_nothing_is_fetched_until_the_disk_is_back_over_it() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(94);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let ten_days_ago = osp_proto::clock::now_ms() - 10 * DAY_MS;
    let old = gardeners.post_at(dir.path(), "old", 1, ten_days_ago).await;
    let first = gardeners.post(dir.path(), "first", 1).await;

    // Kim's disk is under its floor from before she subscribes.
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_disk_floor(u64::MAX);
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    let second = gardeners.post(dir.path(), "second", 1).await;
    let said = gardeners.say("posted while Kim's disk is full");
    kim.open_community_file(&gardeners.id, &old.blob).unwrap();
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    for (name, file) in [("old", old), ("first", first), ("second", second)] {
        assert!(
            !held(&kim, &file.blob).await,
            "{name} came under the disk floor"
        );
    }
    let tried = fetched(&kim.take_community_decisions());
    assert!(
        tried.is_empty(),
        "a fetch was tried under the disk floor: {tried:?}"
    );
    let d = kim.community_diag().distribution;
    assert_eq!((d.new_picked, d.opened_picked, d.fill_picked), (0, 0, 0));
    assert!(
        kim.community_stored(&said.id()).unwrap(),
        "records stopped coming under the disk floor"
    );

    // Back over the floor: everything comes, and nothing waited as failed.
    kim.set_community_disk_floor(0);
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    for (name, file) in [("old", old), ("first", first), ("second", second)] {
        assert!(
            held(&kim, &file.blob).await,
            "{name} didn't come once the disk was back over its floor"
        );
    }
    let got = fetched(&kim.take_community_decisions());
    for wanted in [
        (old.blob, FetchWhy::Opened),
        (first.blob, FetchWhy::New),
        (second.blob, FetchWhy::New),
    ] {
        assert!(got.contains(&wanted), "{wanted:?} not in {got:?}");
    }
}
