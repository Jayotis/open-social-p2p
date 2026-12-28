//! A flood against a community's talk, at the size ADR 0049 names for its
//! fourth aim, on the simulated network with real nodes.
//!
//! Alice, Kim and Jimmy are Gardeners' founding members, and say a great
//! deal under Alice's post. Jo's node has room for all of it and a little
//! more. Then its one other peer, Mallory's, lists a discussion nobody
//! wrote by hand (`Flood`):
//!
//! - a chain of reactions 2,000 deep, of which it lists the deepest 300;
//! - one identity's 1,000 reactions under the post;
//! - 1,000 identities' reactions, 10 each, under Kim's first reply;
//! - 5,000 reactions under one reply, Kim's again.
//!
//! Every one is properly signed, by a newcomer with a declaration, and
//! dated today: the most the rules let anyone write without a voucher.
//! Mallory's peer is an endpoint the test runs. It lists them with their
//! true authors and dates, sends each with its text when asked, and
//! passes everything else on to Alice's node.
//!
//! What the test holds Jo's node to, round after round:
//!
//! - **A pull is bounded.** No more than 10 pages of lists and 10 of
//!   paths, whatever is on offer.
//! - **What waits is bounded.** The chain can't be taken from its deep
//!   end, so its records wait: never more than 200 for the community.
//! - **A day's limit holds.** No identity has more than 10 reactions of
//!   one day on Jo's node.
//! - **The community stays whole.** Its subscription is active, its
//!   placement confirmed, no pull fails.
//! - **Newcomers keep to their tenth once members want the room.** The
//!   members say more than Jo's node has room for. The flood's replies
//!   go first, down to a tenth of discussion's half, and only then the
//!   members' oldest.
//!
//! And a scale test in the way of ADR 0052: the whole of it runs twice,
//! once with a tenth of the flood and once with all of it. When Mallory's
//! peer has gone quiet, a round with nothing new costs Jo's database the
//! same after either, statement by statement.
//!
//! # What it found
//!
//! Four things the rules of ADR 0049's 6.0d say don't happen, on a node
//! whose room is small and nearly full of members' talk. They are kept
//! here as found (`KNOWN`), each held to what was seen so that none gets
//! worse unnoticed, and the test fails when one no longer shows, so that
//! it comes off the list. `docs/testing/p12-threads.md` has them in
//! words, with what would correct each.
//!
//! - **A member's reply is away.** While the flood's records wait, the
//!   community is over its room, and a round lets a member's oldest tip
//!   go to fit. It comes back from Alice's node when they stop waiting.
//! - **Over its room.** By a few thousand bytes while records wait.
//! - **Marked behind.** A newcomer's declaration that finds no room marks
//!   the community as having passed essential records over, and the next
//!   round starts every list again.
//! - **A list that doesn't end.** A reply with room for itself and none
//!   for its declaration waits its 20 minutes, the list waits with it,
//!   and everything after it is fetched again every round.
//!
//! The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use discussion::{MINUTE, media, now, pass, sign, start};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::{
    Node, StatementCost,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, PublicKey, SecretKey, SignedObject,
    community::{
        Beside, COMMUNITY_ALPN, CommunityRequest, CommunityResponse, HeldRecord,
        IntroductionOutcome, MAX_GET_PAGE_BYTES, MAX_IDS_PAGE, MAX_THREAD_PAGE, Participation,
        Scope, ThreadId, thread_id,
    },
    framing::{read_frame, write_frame},
    reply::{Reply, ReplyText, SALT_BYTES},
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};
use replies::*;

const KB: u64 = 1000;

/// What Jo's node has for its communities.
const ROOM: u64 = 800 * KB;

/// The rounds counted with nothing new.
const ROUNDS: u64 = 10;

/// The rounds the flood is given, five minutes apart.
const FLOOD_ROUNDS: usize = 20;

/// What the test found that the rules say doesn't happen (module docs),
/// in one run of the flood.
#[derive(Debug, Default, PartialEq)]
struct Misses {
    /// The most members' replies away from Jo's node after a round.
    members_away: usize,
    /// The most bytes its records were over its room.
    over_room: u64,
    /// The rounds that left the community marked behind.
    behind: usize,
    /// What the last round fetched, if the list hadn't ended by then.
    still_fetching: Option<usize>,
}

/// The most of each that is known and allowed for now.
const KNOWN: Misses = Misses {
    members_away: 1,
    over_room: 4 * KB,
    behind: FLOOD_ROUNDS / 2,
    still_fetching: Some(2 * MAX_IDS_PAGE),
};

/// How a statement starts that debug builds run to check kept totals
/// against a whole read of their rows: not a round's own work
/// (`osp_sim::standing::scale::CHECK`).
const CHECK: &str = "/* check */";

const REACTIONS: [&str; 6] = [
    "\u{1F331}",
    "\u{1F345}",
    "\u{1F525}",
    "\u{1F33B}",
    "\u{1F44D}",
    "\u{1F44B}",
];

/// One reaction of the flood.
struct Drop {
    reply: SignedObject,
    text: ReplyText,
    parent: Option<ObjectId>,
    published_ms: i64,
}

/// The discussion Mallory's peer holds, in the order it lists it, and
/// the declarations its replies name.
#[derive(Default)]
struct Flood {
    all: Vec<Drop>,
    place: HashMap<ObjectId, usize>,
    declarations: HashMap<ObjectId, SignedObject>,
    /// The places in `all` it holds and doesn't list: the chain, but for
    /// its deep end.
    unlisted: std::ops::Range<usize>,
    /// The identity that signs 1,000 by itself.
    one: Option<PublicKey>,
}

/// An identity nobody has heard of, with its declaration.
struct Stranger {
    key: SecretKey,
    declaration: ObjectId,
}

impl Flood {
    fn stranger(&mut self, community: CommunityId, at: i64) -> Stranger {
        let key = SecretKey::generate();
        let declared = sign(
            &key,
            Some(community),
            CommunityBody::Participation(Participation {}),
            at,
        );
        let declaration = declared.id();
        self.declarations.insert(declaration, declared);
        Stranger { key, declaration }
    }

    /// `by` reacts under `parent`, or under the post, at `at`.
    fn reacts(
        &mut self,
        by: &Stranger,
        community: CommunityId,
        thread: ThreadId,
        parent: Option<ObjectId>,
        at: i64,
    ) -> ObjectId {
        let n = self.all.len();
        let mut salt = [0; SALT_BYTES];
        salt[..8].copy_from_slice(&(n as u64).to_le_bytes());
        let text = ReplyText::new(salt, REACTIONS[n % REACTIONS.len()]);
        let body = CommunityBody::Reply(Reply {
            thread,
            parent,
            declaration: by.declaration,
            basis: None,
            text: text.hash().unwrap(),
        });
        let reply = sign(&by.key, Some(community), body, at);
        let id = reply.id();
        self.place.insert(id, n);
        self.all.push(Drop {
            reply,
            text,
            parent,
            published_ms: at,
        });
        id
    }

    /// The flood, a `tenth` of it or all: every reaction dated in the
    /// eight minutes from now, after everything the members said, 20
    /// milliseconds apart. Mallory's peer lists none of it until those
    /// have passed.
    ///
    /// `under` is the member's reply the crowd and the wide tree answer.
    fn drawn_later(community: CommunityId, post: ObjectId, under: ObjectId, tenth: bool) -> Flood {
        let scale = if tenth { 10 } else { 1 };
        let thread = thread_id(&community, &post);
        let mut flood = Flood::default();
        let start = now();
        let declared = start - 1000;
        let mut at = start;
        let mut tick = || {
            at += 20;
            at
        };

        // A chain 2,000 deep: each identity's ten under the last. The
        // list gives its deepest 300 and none of what they hang from.
        let from = flood.all.len();
        let mut above = None;
        for _ in 0..200 / scale {
            let who = flood.stranger(community, declared);
            for _ in 0..10 {
                above = Some(flood.reacts(&who, community, thread, above, tick()));
            }
        }
        flood.unlisted = from..flood.all.len() - 300 / scale;
        // One identity's 1,000, under the post.
        let one = flood.stranger(community, declared);
        flood.one = Some(one.key.public());
        for _ in 0..1_000 / scale {
            flood.reacts(&one, community, thread, None, tick());
        }
        // 1,000 identities' reactions, ten each.
        for _ in 0..1_000 / scale {
            let who = flood.stranger(community, declared);
            for _ in 0..10 {
                flood.reacts(&who, community, thread, Some(under), tick());
            }
        }
        // 5,000 under one reply.
        for _ in 0..500 / scale {
            let who = flood.stranger(community, declared);
            for _ in 0..10 {
                flood.reacts(&who, community, thread, Some(under), tick());
            }
        }
        assert!(at < now() + 8 * MINUTE);
        flood
    }

    /// What a node counts a held reply as: its record and its text.
    fn bytes(drop: &Drop) -> u64 {
        (serde_json::to_string(&drop.reply).unwrap().len() + drop.text.bytes()) as u64
    }
}

/// Mallory's peer: an endpoint in front of Alice's node (module docs).
/// Until it's opened it lists no discussion at all.
#[derive(Clone)]
struct Mallory {
    endpoint: Endpoint,
    backing: EndpointId,
    flood: Arc<Flood>,
    open: Arc<AtomicBool>,
    /// The kind of each request it was sent, since last taken.
    asked: Arc<Mutex<Vec<&'static str>>>,
}

impl Mallory {
    async fn spawn(net: &SimNet, backing: EndpointId, flood: Flood) -> (Router, Mallory) {
        let key = SecretKey::generate();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(net.link(Link::default()).transport(key.public()))
            .secret_key(key)
            .bind()
            .await
            .unwrap();
        let mallory = Mallory {
            endpoint: endpoint.clone(),
            backing,
            flood: Arc::new(flood),
            open: Arc::default(),
            asked: Arc::default(),
        };
        let router = Router::builder(endpoint)
            .accept(COMMUNITY_ALPN, mallory.clone())
            .spawn();
        (router, mallory)
    }

    fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// How many requests of `kind` it was sent since the last look at
    /// that kind.
    fn asked(&self, kind: &str) -> usize {
        let mut asked = self.asked.lock().unwrap();
        let before = asked.len();
        asked.retain(|k| *k != kind);
        before - asked.len()
    }

    fn entry(&self, n: usize) -> HeldRecord {
        let drop = &self.flood.all[n];
        HeldRecord {
            seq: n as u64 + 1,
            id: drop.reply.id(),
            kind: "reply".into(),
            author: Some(drop.reply.signer()),
            published_ms: Some(drop.published_ms),
            target: None,
        }
    }

    /// How many reactions it lists.
    fn offered(&self) -> usize {
        self.flood.all.len() - self.flood.unlisted.len()
    }

    /// Its discussion after `after`, a page of it.
    fn list(&self, after: u64) -> CommunityResponse {
        let flood = &self.flood;
        let all = match self.open.load(Ordering::SeqCst) {
            true => flood.all.len(),
            false => 0,
        };
        let mut rest = (after as usize..all).filter(|n| !flood.unlisted.contains(n));
        let records: Vec<HeldRecord> = rest
            .by_ref()
            .take(MAX_IDS_PAGE)
            .map(|n| self.entry(n))
            .collect();
        CommunityResponse::Ids {
            epoch: "flood".into(),
            records,
            more: rest.next().is_some(),
        }
    }

    /// The reactions above `record`, nearest first, a page of them.
    fn path(&self, record: &ObjectId) -> CommunityResponse {
        let flood = &self.flood;
        let mut records = Vec::new();
        let mut more = false;
        let mut at = flood.place.get(record).copied();
        while let Some(above) = at
            .and_then(|n| flood.all[n].parent)
            .and_then(|p| flood.place.get(&p).copied())
        {
            if records.len() == MAX_THREAD_PAGE {
                more = true;
                break;
            }
            records.push(self.entry(above));
            at = Some(above);
        }
        CommunityResponse::Ids {
            epoch: "flood".into(),
            records,
            more,
        }
    }

    /// Those of `ids` that are the flood's, each reply with its text
    /// beside it, up to a page's bytes; and the others as Alice's node
    /// answers for them.
    async fn get(&self, community: CommunityId, ids: &[ObjectId]) -> CommunityResponse {
        let flood = &self.flood;
        let (mut records, mut beside) = (Vec::new(), Vec::new());
        let mut others = Vec::new();
        let mut bytes = 0;
        for id in ids {
            let found = match (flood.place.get(id), flood.declarations.get(id)) {
                (Some(n), _) => {
                    let drop = &flood.all[*n];
                    Some((&drop.reply, Some(&drop.text)))
                }
                (None, Some(declared)) => Some((declared, None)),
                (None, None) => None,
            };
            let Some((record, text)) = found else {
                others.push(*id);
                continue;
            };
            if bytes > MAX_GET_PAGE_BYTES {
                continue;
            }
            bytes += serde_json::to_string(record).unwrap().len();
            records.push(record.clone());
            if let Some(text) = text {
                bytes += text.bytes();
                beside.push(Beside {
                    record: *id,
                    delete: None,
                    post: None,
                    text: Some(text.clone()),
                    withdrawal: None,
                });
            }
        }
        if !others.is_empty() {
            let req = CommunityRequest::Get {
                community,
                ids: others,
            };
            if let CommunityResponse::Records {
                records: theirs,
                beside: with,
            } = self.pass_on(&req).await
            {
                records.extend(theirs);
                beside.extend(with);
            }
        }
        CommunityResponse::Records { records, beside }
    }

    /// Alice's node's answer to `req`.
    async fn pass_on(&self, req: &CommunityRequest) -> CommunityResponse {
        let to = self.backing;
        let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
        let error = |message: &str| CommunityResponse::Error {
            message: message.into(),
        };
        let Ok(conn) = self.endpoint.connect(addr, COMMUNITY_ALPN).await else {
            return error("the node behind it couldn't be reached");
        };
        let answer = async {
            let (mut send, mut recv) = conn.open_bi().await.ok()?;
            write_frame(&mut send, req).await.ok()?;
            send.finish().ok()?;
            read_frame(&mut recv).await.ok()
        }
        .await;
        conn.close(0u32.into(), b"done");
        answer.unwrap_or_else(|| error("the node behind it didn't answer"))
    }
}

impl std::fmt::Debug for Mallory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mallory's peer")
    }
}

impl ProtocolHandler for Mallory {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let kind = match &req {
                CommunityRequest::Ids { .. } => "ids",
                CommunityRequest::Get { .. } => "get",
                CommunityRequest::Path { .. } => "path",
                _ => "other",
            };
            self.asked.lock().unwrap().push(kind);
            let answer = match &req {
                CommunityRequest::Ids {
                    scope: Scope::Discussion,
                    after,
                    epoch,
                    ..
                } => self.list(if epoch == "flood" { *after } else { 0 }),
                CommunityRequest::Path { record, .. } if self.flood.place.contains_key(record) => {
                    self.path(record)
                }
                CommunityRequest::Get { community, ids } => self.get(*community, ids).await,
                CommunityRequest::Ids { .. }
                | CommunityRequest::Path { .. }
                | CommunityRequest::Thread { .. } => self.pass_on(&req).await,
                // What a node asks from its own media endpoint: taken as
                // a peer, and it names nobody and holds no files.
                CommunityRequest::Introduce { .. } => CommunityResponse::Introduced {
                    outcome: Some(IntroductionOutcome::Accepted),
                },
                CommunityRequest::Peers { .. } => CommunityResponse::Peers { peers: Vec::new() },
                CommunityRequest::Have { .. } => CommunityResponse::Have { blobs: Vec::new() },
                CommunityRequest::Profiles { .. } => CommunityResponse::Profiles {
                    profiles: Vec::new(),
                },
                CommunityRequest::Announce { .. } => CommunityResponse::Announced,
                CommunityRequest::Deliver { .. } | CommunityRequest::Worker { .. } => {
                    CommunityResponse::Error {
                        message: "not asked for here".into(),
                    }
                }
            };
            let _ = write_frame(&mut send, &answer).await;
            let _ = send.finish();
        }
        Ok(())
    }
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

/// What Jo's node holds of the flood.
struct Kept {
    replies: usize,
    bytes: u64,
    /// The most reactions of one identity.
    most_of_one: usize,
    /// Those of the identity that signed 1,000.
    of_the_one: usize,
}

fn kept(jo: &Node, flood: &Flood) -> Kept {
    let mut by: HashMap<PublicKey, usize> = HashMap::new();
    let (mut replies, mut bytes) = (0, 0);
    for drop in &flood.all {
        if jo.community_stored(&drop.reply.id()).unwrap() {
            replies += 1;
            bytes += Flood::bytes(drop);
            *by.entry(drop.reply.signer()).or_default() += 1;
        }
    }
    Kept {
        replies,
        bytes,
        most_of_one: by.values().copied().max().unwrap_or(0),
        of_the_one: flood.one.and_then(|one| by.get(&one).copied()).unwrap_or(0),
    }
}

/// What a round with nothing new cost Jo's database, a statement at a
/// time, and what the flood came to on the way.
struct Outcome {
    statements: BTreeMap<String, StatementCost>,
    /// Steps a round over every statement, before the flood and after.
    before: u64,
    after: u64,
    offered: usize,
    pulls: usize,
    fetched: usize,
    most_waiting: u64,
    kept: usize,
    misses: Misses,
}

/// `ROUNDS` rounds of Jo's node with nothing new, a minute apart: each
/// statement's cost, less what debug builds check.
async fn idle(jo: &Node) -> BTreeMap<String, StatementCost> {
    jo.count_statements(true).unwrap();
    for _ in 0..ROUNDS {
        pass(MINUTE);
        let pulled = jo.pull_communities().await.unwrap();
        assert_eq!(
            (pulled.failed, pulled.stored),
            (0, 0),
            "a round with nothing new: {pulled:?}"
        );
    }
    let mut statements = jo.take_statements();
    jo.count_statements(false).unwrap();
    statements.retain(|sql, _| !sql.starts_with(CHECK));
    statements
}

fn steps_a_round(statements: &BTreeMap<String, StatementCost>) -> u64 {
    statements.values().map(|c| c.steps).sum::<u64>() / ROUNDS
}

/// The whole of it, with a tenth of the flood or all (module docs).
async fn flooded(seed: u64, tenth: bool) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(seed);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;
    let alices = media(&alice).await;

    // Jo's node subscribes before anyone speaks, so what it holds now is
    // the community's records without talk.
    jo.set_community_quota(ROOM).await.unwrap();
    jo.subscribe_community(&community, Some(alices))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;
    assert!(placed(&jo, community, tomatoes).await);
    let quiet = jo.community_record_bytes(&community).unwrap().0;
    // A tenth of discussion's half: what newcomers are sure of.
    let newcomers_sure = (ROOM - quiet) / 2 / 10;

    // A hundred and twenty replies of nearly 4,000 bytes, a second apart:
    // well over discussion's half, in room no file wants.
    let filler = "and another thing about tomatoes ".repeat(118);
    let members = [(&alice, "Alice"), (&kim, "Kim"), (&jimmy, "Jimmy")];
    let mut said = Vec::new();
    let mut n = 0;
    let mut say_more = async |said: &mut Vec<ObjectId>, times: usize| {
        for _ in 0..times {
            for (node, name) in members {
                let text = format!("{n:03} from {name}: {filler}");
                said.push(reply(node, community, tomatoes, None, &text).await);
                pass(1000);
            }
            n += 1;
        }
        hears(&alice, community, &[&kim, &jimmy]).await;
    };
    say_more(&mut said, 40).await;
    let kims_first = said[1];
    hears(&jo, community, &[&alice]).await;
    let holds = async |said: &[ObjectId]| -> Vec<usize> {
        let thread = thread(&jo, community, tomatoes).await;
        (0..said.len())
            .filter(|n| {
                thread
                    .iter()
                    .any(|r| r.reply == said[*n] && r.text.is_some())
            })
            .collect()
    };
    assert_eq!(holds(&said).await.len(), 120, "all the members said");
    // How far over its room the community is, and whether it's marked
    // behind: neither, by the rules.
    let room = |when: &str| -> (u64, bool) {
        assert_eq!(state(&jo, &community), SubscriptionState::Active, "{when}");
        let bytes = jo.community_record_bytes(&community).unwrap().0;
        (
            bytes.saturating_sub(ROOM),
            jo.community_behind(&community).unwrap(),
        )
    };
    assert_eq!(room("before the flood"), (0, false));

    // Mallory's peer, which Jo's node comes to know as it knows Alice's,
    // listing nothing yet: ten rounds with nothing new.
    let flood = Flood::drawn_later(community, tomatoes, kims_first, tenth);
    let (_router, mallory) = Mallory::spawn(&net, alices, flood).await;
    let offered = mallory.offered();
    ok(
        &jo,
        ClientRequest::CommunityContact {
            community,
            endpoint: mallory.id(),
        },
    )
    .await;
    let before = idle(&jo).await;
    assert!(mallory.asked("ids") > 0, "its rounds pull from Mallory's");

    // The flood: rounds five minutes apart, until one is listed nothing.
    mallory.open.store(true, Ordering::SeqCst);
    let mut misses = Misses::default();
    let (mut rounds, mut fetched, mut most_waiting) = (0, 0, 0);
    while rounds < FLOOD_ROUNDS {
        let pulled = jo.pull_communities().await.unwrap();
        rounds += 1;
        fetched += pulled.fetched;
        let when = format!("round {rounds} of the flood");
        // A pull is bounded, whatever is on offer.
        let (lists, paths) = (mallory.asked("ids"), mallory.asked("path"));
        assert!(
            lists <= 10 && paths <= 10,
            "{when}: {lists} lists, {paths} paths"
        );
        assert_eq!(
            (pulled.failed, pulled.false_hints),
            (0, 0),
            "{when}: {pulled:?}"
        );
        // What waits is bounded.
        let waiting = discussion::rows(&jo, "community_pending");
        most_waiting = most_waiting.max(waiting);
        assert!(waiting <= 200, "{when}: {waiting} waiting");
        // A day's limit holds.
        let k = kept(&jo, &mallory.flood);
        assert!(k.most_of_one <= 10 && k.of_the_one <= 10, "{when}");
        // The community stays whole.
        assert!(placed(&jo, community, tomatoes).await, "{when}");
        // The known misses, no worse than known.
        let away = 120 - holds(&said).await.len();
        let (over, behind) = room(&when);
        assert!(
            away <= KNOWN.members_away,
            "{when}: {away} members' replies away"
        );
        assert!(
            over <= KNOWN.over_room,
            "{when}: {over} bytes over its room"
        );
        misses.members_away = misses.members_away.max(away);
        misses.over_room = misses.over_room.max(over);
        misses.behind += usize::from(behind);
        misses.still_fetching = (pulled.listed > 0).then_some(pulled.fetched);
        if pulled.listed == 0 {
            break;
        }
        pass(5 * MINUTE);
    }
    let pulls = rounds;
    assert!(misses.behind <= KNOWN.behind, "{misses:?}");
    assert!(misses.still_fetching <= KNOWN.still_fetching, "{misses:?}");
    // Every member's reply is there when the flood's rounds are over, and
    // the room is full of the flood: more of it than newcomers are sure of.
    assert_eq!(holds(&said).await.len(), 120);
    let k = kept(&jo, &mallory.flood);
    assert!(
        k.bytes > newcomers_sure,
        "the flood holds {} bytes; newcomers are sure of {newcomers_sure}",
        k.bytes
    );
    let kept_of_flood = k.replies;
    // Mallory's peer goes quiet.
    mallory.open.store(false, Ordering::SeqCst);

    // The members want the room: 60 more replies, more than it has. The
    // flood's go first, down to what newcomers are sure of; then the
    // members' oldest, for the members' newest.
    say_more(&mut said, 20).await;
    hears(&jo, community, &[&alice]).await;
    assert_eq!(room("after the members said more").0, 0);
    let here = holds(&said).await;
    let k = kept(&jo, &mallory.flood);
    // One reaction of slack: the last to fit.
    let one = Flood::bytes(&mallory.flood.all[0]);
    assert!(
        k.bytes <= newcomers_sure + one,
        "the flood holds {} bytes; newcomers are sure of {newcomers_sure}",
        k.bytes
    );
    assert!(
        here.len() < said.len(),
        "the room is full of the members' talk"
    );
    // Kim's first reply is no tip while the flood's are under it: it
    // stays, and the rest held are the members' newest.
    assert_eq!(here[0], 1, "Kim's first, which the flood answers");
    let newest: Vec<usize> = (said.len() + 1 - here.len()..said.len()).collect();
    assert_eq!(here[1..], newest, "the members' newest are the ones held");

    // What waited has waited out its 20 minutes; then rounds with
    // nothing new.
    pass(21 * MINUTE);
    jo.pull_communities().await.unwrap();
    jo.pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    assert_eq!(discussion::rows(&jo, "community_pending"), 0);
    let after = idle(&jo).await;
    assert_eq!(room("at the end"), (0, false));

    Outcome {
        before: steps_a_round(&before),
        after: steps_a_round(&after),
        statements: after,
        offered,
        pulls,
        fetched,
        most_waiting,
        kept: kept_of_flood,
        misses,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_at_full_size_is_bounded_and_costs_a_round_nothing_more() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    // Midday, so everything here is dated on one day.
    osp_proto::clock::to_next_midday();
    let small = flooded(661, true).await;
    osp_proto::clock::to_next_midday();
    let full = flooded(662, false).await;
    for (name, o) in [("a tenth", &small), ("all", &full)] {
        eprintln!(
            "{name}: {} offered in {} rounds, {} fetched, {} waiting at most, {} held when it \
             went quiet; steps a round with nothing new: {} before, {} after; {:?}",
            o.offered, o.pulls, o.fetched, o.most_waiting, o.kept, o.before, o.after, o.misses
        );
    }
    assert_eq!((small.offered, full.offered), (1_630, 16_300));
    // The chain can't be taken from its deep end at full size: its
    // records wait, and `flooded` held them to the bound.
    assert!(full.most_waiting > 100, "{} waited", full.most_waiting);

    // The known misses still show, each where it was found. One that
    // doesn't comes off `KNOWN` and out of the module docs, and its mark
    // is asserted as written.
    let still = "no longer shows, so take it off the known misses";
    assert_eq!(
        (small.misses.members_away, full.misses.members_away),
        (0, 1),
        "a member's reply away with the whole flood: {still}"
    );
    assert!(
        small.misses.over_room > 0 && full.misses.over_room > 0,
        "over its room: {still}"
    );
    assert!(
        small.misses.behind > 0 && full.misses.behind == 0,
        "marked behind with a tenth of the flood: {still}"
    );
    assert!(
        small.misses.still_fetching.is_some() && full.misses.still_fetching.is_none(),
        "a tenth of the flood's list doesn't end: {still}"
    );

    // A round with nothing new costs the same after a tenth of the flood
    // and after all of it. A tenth more, and 40 steps a round: a statement
    // that looks one more row up isn't reading what the flood left.
    let grew: Vec<String> = full
        .statements
        .iter()
        .filter_map(|(sql, cost)| {
            let before = small.statements.get(sql).map_or(0, |c| c.steps) / ROUNDS;
            let after = cost.steps / ROUNDS;
            (after > before + before / 10 + 40)
                .then(|| format!("{before} -> {after} steps a round: {sql}"))
        })
        .collect();
    assert!(
        grew.is_empty(),
        "statements that cost more after the whole flood than after a tenth of it:\n{}",
        grew.join("\n")
    );
    assert!(
        full.after <= small.after + small.after / 10,
        "{} steps a round after a tenth of the flood, {} after all of it",
        small.after,
        full.after
    );
}
