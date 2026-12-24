//! The small world of ADR 0047's amendment of 2026-12-22 ("Validation, and
//! what it would cost", row 2): 30 real nodes on the simulated network for
//! 10 days of test clock, a round each 3 minutes as the node's own loop
//! makes them. It is run twice, on two builds of the node, and the two
//! runs are read side by side (`marks::compare`).
//!
//! **Gardeners** is founded at day 0 by Alice's node, and 16 founding
//! members subscribe: four through her node, and each of the others
//! through the node of a member who subscribed before them, four to a
//! node. A node takes 8 introductions a day, so 16 members who all named
//! Alice's would leave half of them known to nobody but her until day 1,
//! and the cases would begin in a community still finding itself. Alice
//! posts once as she founds it: a node introduces itself to a peer that
//! has just served it a record, so until somebody has posted, nobody is
//! introduced. Twelve of the 17 stay throughout and write its posts, 8 a
//! day of 200 bytes to 4 KiB, each by one of them picked at random. Every
//! node stays online from the moment it starts: a member who goes does so
//! by unsubscribing.
//!
//! The cases, each on nodes of its own, so that none touches another:
//!
//! | | Who | What happens |
//! | --- | --- | --- |
//! | **1a** | Tom | Subscribes through Zed's node, which never carried the community |
//! | **1b** | Tina | The same, naming a second node with it, a member's |
//! | **2a** | Uma | Subscribes through Ivan's node, which carries the community and has no peer |
//! | **2b** | Vera | The same through Iris's node. Three hours on, her owner adds a member's node as a contact |
//! | **3a** | Lee, Kim | Lee's node carries the community and has no peer, and Kim subscribes through it: a pair that know only each other |
//! | **3b** | Leo, Kay | The same pair. Three days on, Leo's owner adds a member's node as a contact, and Kay's node has only Leo's to hear of it from |
//! | **4a** | Quinn | A founding member who unsubscribes on day 2 and subscribes again on day 5 through Ida's node, which has no peer |
//! | **4b** | Rosa | The same through Igor's node, naming a member's node with it |
//! | **5** | Mike, Nina, Omar | Founding members who unsubscribe on day 3, and don't come back |
//!
//! Ivan's, Iris's, Lee's, Leo's, Ida's and Igor's nodes are given the
//! founding record by the harness and subscribe naming nobody, which is how
//! a node comes to carry a community with no peer while every node stays
//! online. Once the node that subscribed through one has introduced itself,
//! the two are a pair: cases 2 and 3 differ in who is measured and in which
//! of the two is given the second contact.
//!
//! The harness posts, subscribes, unsubscribes and adds contacts on this
//! plan, each as the owner's own request to their node, and does nothing
//! else: what a node tries, whom it asks and what it tells its owner are
//! its own. Everything judged is read from the files a run writes
//! (`super`).

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use osp_node::{
    SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityBody, CommunityId, CommunityRecord, FixtureFounding},
    rpc::ClientRequest,
};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::{
    Case, Counted, Did, Meta, NodeDay, NodeInfo, Objective, PostHeld, Role, Way, askers, marks,
    watch::Watcher,
};
use crate::hosting::{
    DAY_MS, HOUR_MS, NETWORK_WAIT, Peer, ROUND_MS, call, clock_to, cpu_secs, dir_bytes, memory,
};
use crate::month::rng::Rng;
use crate::standing::{Lines, RunDay, ScheduleLine, write_events};

const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;
const ROUNDS_A_DAY: i64 = DAY_MS / ROUND_MS;
/// A post's text, in bytes: stage 5.6's.
const TEXT_BYTES: (usize, usize) = (200, 4096);
/// Each node's community budget: the world has no files.
const QUOTA_MB: u64 = 64;
const COMMUNITY: &str = "Gardeners";

/// How many founding members subscribe through one node: under the 8
/// introductions a node takes in a day.
const FOUNDING_THROUGH_ONE: usize = 4;

/// The founding members who stay, Alice first. A smaller world takes the
/// first of them.
const STAYING: [&str; 12] = [
    "Alice", "Bob", "Carol", "Dave", "Erin", "Frank", "Grace", "Heidi", "Judy", "Ken", "Lena",
    "Nick",
];
/// The founding members who unsubscribe and subscribe again (case 4), and
/// the node each comes back through.
const RETURNING: [(&str, &str); 2] = [("Quinn", "Ida"), ("Rosa", "Igor")];
/// The founding members who unsubscribe for good (case 5).
const LEAVING: [&str; 3] = ["Mike", "Nina", "Omar"];
/// The nodes with no peer that each publish a note (the amendment of
/// 2026-12-23): no member's, so their identities are made before any node
/// starts and every node's settings name them posters.
pub const NOTE_WRITERS: [&str; 3] = ["Iris", "Igor", "Ida"];

/// When each thing happens, in hours from day 0's start, and how large the
/// community is. `Plan::default` is the world as the ADR sets it out; a
/// test of the harness shortens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Founding members: those who stay, the 2 who return and the 3 who
    /// leave.
    pub founding: usize,
    pub posts_a_day: i64,
    /// Case 1: Tom and Tina subscribe.
    pub refused_h: i64,
    /// Case 2: Ivan's and Iris's nodes start, and Uma and Vera subscribe.
    pub isolated_h: i64,
    /// How long after that Vera's owner adds a contact.
    pub second_after_h: i64,
    /// Case 3: Lee's and Leo's nodes start, and Kim and Kay subscribe.
    pub pair_h: i64,
    /// When Leo's owner adds a contact: over a day after the pair began,
    /// so each is a peer of long standing to the other.
    pub pair_contact_h: i64,
    /// Case 4: Quinn and Rosa unsubscribe, and subscribe again.
    pub away_h: (i64, i64),
    /// Case 5: Mike, Nina and Omar unsubscribe.
    pub leave_h: [i64; 3],
    /// Iris's, Igor's and Ida's nodes each publish one note (the
    /// amendment of 2026-12-23). None: the world as it ran on 2026-12-23,
    /// whose plans had no such hour.
    #[serde(default)]
    pub notes_h: Option<i64>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            founding: STAYING.len() + RETURNING.len() + LEAVING.len(),
            posts_a_day: 8,
            refused_h: 24 + 6,
            isolated_h: 24 + 9,
            second_after_h: 3,
            pair_h: 24 + 15,
            pair_contact_h: 4 * 24 + 12,
            away_h: (2 * 24 + 12, 5 * 24 + 12),
            leave_h: [3 * 24 + 3, 3 * 24 + 11, 3 * 24 + 19],
            // Day 8, an hour in.
            notes_h: Some(8 * 24 + 1),
        }
    }
}

impl Plan {
    /// How many founding members stay.
    pub fn staying(&self) -> usize {
        self.founding - RETURNING.len() - LEAVING.len()
    }

    /// The nodes the world comes to.
    pub fn nodes(&self) -> usize {
        // Zed; Tom, Tina; Ivan, Iris, Uma, Vera; Lee, Leo, Kim, Kay; Ida,
        // Igor.
        self.founding + 13
    }
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    pub plan: Plan,
    /// `SimSettings::take_askers` at every node: a node short of leads
    /// takes a node that asks it for names as a lead (ADR 0047, amended
    /// 2026-12-23). Always set by the run, never left to the build's
    /// default: off is the side without the rule.
    pub take_askers: bool,
}

impl Settings {
    /// The world as the ADR sets it out: 30 nodes for 10 days, with the
    /// asker rule on or off.
    pub fn new(dir: PathBuf, seed: u64, take_askers: bool) -> Self {
        Self {
            dir,
            seed,
            days: 10,
            plan: Plan::default(),
            take_askers,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Act {
    /// Alice's post as she founds the community.
    Welcome,
    Post,
    /// Case 1.
    Refused,
    /// Case 2.
    Isolated,
    /// A member's node given as a contact: Vera's (case 2b), or Leo's
    /// (case 3b).
    Second(&'static str),
    /// Case 3.
    Pair,
    Leave(&'static str),
    /// Case 4: both subscribe again.
    Return,
    /// The three notes.
    Notes,
}

struct Member {
    peer: Peer,
    info: NodeInfo,
    events: Lines,
    days: Lines,
    watch: Option<Watcher>,
    watch_path: PathBuf,
    /// The harness did something to it since its last reading.
    touched: bool,
    today: NodeDay,
}

struct World {
    dir: PathBuf,
    members: Vec<Member>,
    by_name: BTreeMap<String, usize>,
    id: Option<CommunityId>,
    founding: Option<SignedObject>,
    harness: Lines,
    schedule: Lines,
    net: SimNet,
    settings: SimSettings,
    plan: Plan,
    cases: Vec<Case>,
    /// Nodes with a new subscription's check open.
    checking: Vec<usize>,
    readings: u64,
    posts: usize,
    /// The words of the note writers' identities, by name.
    posters: BTreeMap<&'static str, String>,
    /// Every post and note, followed to every node.
    followed: Vec<(ObjectId, PostHeld)>,
    /// For each node, the posts whose records it doesn't hold yet.
    lacking: Vec<Vec<usize>>,
}

impl World {
    fn new(s: &Settings) -> Result<Self> {
        let mut posters = BTreeMap::new();
        let mut keys = Vec::new();
        for name in NOTE_WRITERS {
            let said = osp_node::backup::new_identity_words().join(" ");
            keys.push(osp_node::backup::identity_from_words(&said)?.public());
            posters.insert(name, said);
        }
        Ok(Self {
            dir: s.dir.clone(),
            members: Vec::new(),
            by_name: BTreeMap::new(),
            id: None,
            founding: None,
            harness: Lines::create(&s.dir.join("harness.jsonl"))?,
            schedule: Lines::create(&s.dir.join("schedule.jsonl"))?,
            net: SimNet::new(s.seed),
            settings: SimSettings {
                community_disk_floor: 0,
                record_standing_events: true,
                own_community_rounds: false,
                // Set for every node of the run, whatever the build's
                // default.
                take_askers: s.take_askers,
                fixture_posters: keys,
                ..SimSettings::default()
            },
            plan: s.plan.clone(),
            cases: Vec::new(),
            checking: Vec::new(),
            readings: 0,
            posts: 0,
            posters,
            followed: Vec::new(),
            lacking: Vec::new(),
        })
    }

    fn log(&mut self, what: Did) -> Result<()> {
        self.harness.put(&what)?;
        Ok(())
    }

    fn id(&self) -> Result<CommunityId> {
        self.id.context("the community isn't founded yet")
    }

    fn named(&self, name: &str) -> Result<usize> {
        self.by_name
            .get(name)
            .copied()
            .with_context(|| format!("no node of {name}'s"))
    }

    fn name(&self, m: usize) -> String {
        self.members[m].info.name.clone()
    }

    /// Starts `name`'s node.
    async fn start(&mut self, name: &str, role: Role) -> Result<usize> {
        let homes = self.dir.join("homes");
        let settings = self.settings.clone();
        let peer = match self.posters.get(name) {
            // A note writer's node, for the identity made for it.
            Some(words) => {
                let link = self.net.link(Link::default());
                Peer::start_as(&homes, &self.net, link, name, QUOTA_MB, words, settings).await
            }
            None => Peer::start(&homes, &self.net, name, QUOTA_MB, settings).await,
        }
        .with_context(|| format!("starting {name}"))?;
        let now = osp_proto::clock::now_ms();
        let nodes = self.dir.join("nodes").join(name.to_lowercase());
        let info = NodeInfo {
            name: name.into(),
            role,
            identity: peer.node.identity().to_string(),
            media: peer.media.to_string(),
            started_ms: now,
        };
        self.members.push(Member {
            peer,
            info,
            events: Lines::create(&nodes.join("events.jsonl"))?,
            days: Lines::create(&nodes.join("days.jsonl"))?,
            watch: None,
            watch_path: nodes.join("watch.jsonl"),
            touched: true,
            today: NodeDay::default(),
        });
        let m = self.members.len() - 1;
        // Every post so far is one it doesn't hold.
        self.lacking.push((0..self.followed.len()).collect());
        self.by_name.insert(name.into(), m);
        self.log(Did::Started {
            node: name.into(),
            role,
            at_ms: now,
        })?;
        Ok(m)
    }

    /// The harness gives `m`'s node the founding record, as its owner's:
    /// the node then carries the community with nobody to pull it from.
    fn hold_founding(&mut self, m: usize) -> Result<()> {
        let founding = self.founding.clone().context("no founding record yet")?;
        match self.members[m]
            .peer
            .node
            .receive_community(&founding, None)?
        {
            Received::Stored { .. } => {}
            other => bail!(
                "{}'s node didn't store the founding record: {other:?}",
                self.name(m)
            ),
        }
        self.members[m].touched = true;
        let what = Did::HeldFounding {
            node: self.name(m),
            at_ms: osp_proto::clock::now_ms(),
        };
        self.log(what)
    }

    /// `m`'s owner subscribes through `contacts`, in that order. The
    /// subscription's state as the node answered, if it did.
    async fn subscribe(&mut self, m: usize, contacts: &[usize]) -> Result<Option<String>> {
        let id = self.id()?;
        let now = osp_proto::clock::now_ms();
        let through: Vec<_> = contacts
            .iter()
            .map(|&c| self.members[c].peer.media)
            .collect();
        let names: Vec<String> = contacts.iter().map(|&c| self.name(c)).collect();
        let node = self.members[m].peer.node.clone();
        let held = node.community_record(&id.founding())?.is_some();
        let answer = node.subscribe_community_through(&id, &through).await;
        self.members[m].touched = true;
        match answer {
            Ok(sub) => {
                let state = serde_json::to_value(sub.state)?
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                if state == "checking" && !self.checking.contains(&m) {
                    self.checking.push(m);
                }
                self.log(Did::Subscribed {
                    node: self.name(m),
                    contacts: names,
                    state: state.clone(),
                    held_founding: held,
                    at_ms: now,
                })?;
                Ok(Some(state))
            }
            Err(e) => {
                self.not_done("subscribe", m, format!("{e:#}"))?;
                Ok(None)
            }
        }
    }

    /// `m`'s owner adds `contact`'s node as a contact.
    async fn give_contact(&mut self, m: usize, contact: usize) -> Result<bool> {
        let id = self.id()?;
        let now = osp_proto::clock::now_ms();
        let endpoint = self.members[contact].peer.media;
        let node = self.members[m].peer.node.clone();
        self.members[m].touched = true;
        let request = ClientRequest::CommunityContact {
            community: id,
            endpoint,
        };
        match call(&node, request).await {
            Ok(_) => {
                self.log(Did::ContactGiven {
                    node: self.name(m),
                    contact: self.name(contact),
                    at_ms: now,
                })?;
                Ok(true)
            }
            Err(e) => {
                self.not_done("add a contact", m, format!("{e:#}"))?;
                Ok(false)
            }
        }
    }

    /// `name`'s owner unsubscribes.
    async fn leave(&mut self, name: &str) -> Result<()> {
        let id = self.id()?;
        let m = self.named(name)?;
        let now = osp_proto::clock::now_ms();
        let node = self.members[m].peer.node.clone();
        self.members[m].touched = true;
        match call(&node, ClientRequest::CommunityUnsubscribe { community: id }).await {
            Ok(_) => self.log(Did::Left {
                node: name.into(),
                at_ms: now,
            }),
            Err(e) => self.not_done("unsubscribe", m, format!("{e:#}")),
        }
    }

    fn not_done(&mut self, what: &str, m: usize, why: String) -> Result<()> {
        warn!("{} couldn't {what}: {why}", self.name(m));
        let did = Did::NotDone {
            what: what.into(),
            node: self.name(m),
            why,
            at_ms: osp_proto::clock::now_ms(),
        };
        self.log(did)
    }

    /// A member's node to name as a second contact: one of those who stay,
    /// after Alice.
    fn a_member(&self, rng: &mut Rng) -> Result<usize> {
        let staying = self.plan.staying();
        self.named(STAYING[1 + rng.below(staying - 1)])
    }

    /// One of those who stay posts: Alice if `welcome`, or one picked at
    /// random.
    fn post(&mut self, rng: &mut Rng, welcome: bool) -> Result<()> {
        let id = self.id()?;
        let now = osp_proto::clock::now_ms();
        let text_bytes = TEXT_BYTES.0 + rng.below(TEXT_BYTES.1 - TEXT_BYTES.0 + 1);
        let name = if welcome {
            STAYING[0]
        } else {
            STAYING[rng.below(self.plan.staying())]
        };
        let m = self.named(name)?;
        let mut text = format!("{name}, post {} at {now}: ", self.posts);
        while text.len() < text_bytes {
            text.push_str("lorem ipsum ");
        }
        text.truncate(text_bytes);
        self.posts += 1;
        match self.members[m]
            .peer
            .node
            .post_community_note(&id, &text, Vec::new())
        {
            Ok(obj) => {
                self.follow(obj, m, now, false);
                self.log(Did::Posted {
                    node: name.into(),
                    id: obj.to_string(),
                    text_bytes,
                    at_ms: now,
                })
            }
            Err(e) => self.not_done("post", m, format!("{e:#}")),
        }
    }

    /// Iris's, Igor's and Ida's nodes each publish a note, as their
    /// owners'. No draw is taken for them: the world is the same up to
    /// here with the notes and without.
    fn notes(&mut self) -> Result<()> {
        let id = self.id()?;
        let now = osp_proto::clock::now_ms();
        for name in NOTE_WRITERS {
            let Ok(m) = self.named(name) else {
                warn!("{name}'s node hasn't started: no note");
                self.log(Did::NotDone {
                    what: "publish a note".into(),
                    node: name.into(),
                    why: "its node hasn't started".into(),
                    at_ms: now,
                })?;
                continue;
            };
            let mut text = format!("{name}'s note at {now}: ");
            while text.len() < TEXT_BYTES.0 {
                text.push_str("lorem ipsum ");
            }
            match self.members[m]
                .peer
                .node
                .post_community_note(&id, &text, Vec::new())
            {
                Ok(obj) => {
                    self.follow(obj, m, now, true);
                    self.log(Did::Noted {
                        node: name.into(),
                        id: obj.to_string(),
                        text_bytes: text.len(),
                        at_ms: now,
                    })?;
                }
                Err(e) => self.not_done("publish a note", m, format!("{e:#}"))?,
            }
        }
        Ok(())
    }

    /// A post to follow: every node started lacks its record, but its
    /// author's.
    fn follow(&mut self, id: ObjectId, author: usize, at_ms: i64, note: bool) {
        let i = self.followed.len();
        let name = self.name(author);
        let mut held_ms = BTreeMap::new();
        held_ms.insert(name.clone(), at_ms);
        self.followed.push((
            id,
            PostHeld {
                id: id.to_string(),
                node: name,
                at_ms,
                note,
                held_ms,
            },
        ));
        for (m, lacks) in self.lacking.iter_mut().enumerate() {
            if m != author {
                lacks.push(i);
            }
        }
    }

    /// A round's end: which of the records it lacked each node now holds.
    fn held(&mut self) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for (m, member) in self.members.iter().enumerate() {
            if self.lacking[m].is_empty() {
                continue;
            }
            let lacks = std::mem::take(&mut self.lacking[m]);
            let mut still = Vec::with_capacity(lacks.len());
            for i in lacks {
                let (id, post) = &mut self.followed[i];
                if member.peer.node.community_record(id)?.is_some() {
                    post.held_ms.insert(member.info.name.clone(), now);
                } else {
                    still.push(i);
                }
            }
            self.lacking[m] = still;
        }
        Ok(())
    }

    /// Case 1: Tom subscribes through Zed's node alone, and Tina through
    /// Zed's and a member's.
    async fn refused(&mut self, rng: &mut Rng) -> Result<()> {
        let zed = self.named("Zed")?;
        let second = self.a_member(rng)?;
        let now = osp_proto::clock::now_ms();
        let tom = self.start("Tom", Role::Newcomer).await?;
        let tina = self.start("Tina", Role::Newcomer).await?;
        self.subscribe(tom, &[zed]).await?;
        self.subscribe(tina, &[zed, second]).await?;
        self.cases.push(Case {
            id: "1a".into(),
            node: "Tom".into(),
            what: "One contact, which doesn't carry the community".into(),
            from_ms: now,
            first_contact: Some("Zed".into()),
            second_contact: None,
            way: Way::None,
            objective: Objective::Told,
        });
        self.cases.push(Case {
            id: "1b".into(),
            node: "Tina".into(),
            what: "The same contact, and a member's node named with it".into(),
            from_ms: now,
            first_contact: Some("Zed".into()),
            second_contact: Some((self.name(second), now)),
            way: Way::SecondContact,
            objective: Objective::Recover {
                hours: 24,
                from: Counted::Subscribed,
            },
        });
        Ok(())
    }

    /// Starts `name`'s node holding the founding record, subscribed and
    /// naming nobody: it carries the community and has no peer.
    async fn alone(&mut self, name: &str) -> Result<usize> {
        let m = self.start(name, Role::Alone).await?;
        self.hold_founding(m)?;
        self.subscribe(m, &[]).await?;
        Ok(m)
    }

    /// Case 2: Uma subscribes through Ivan's node and Vera through Iris's,
    /// each of which has no peer.
    async fn isolated(&mut self) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for (id, alone, newcomer) in [("2a", "Ivan", "Uma"), ("2b", "Iris", "Vera")] {
            let contact = self.alone(alone).await?;
            let m = self.start(newcomer, Role::Newcomer).await?;
            self.subscribe(m, &[contact]).await?;
            let second = id == "2b";
            self.cases.push(Case {
                id: id.into(),
                node: newcomer.into(),
                what: if second {
                    "One contact with no peer; a member's node added as a contact later".into()
                } else {
                    "One contact, which carries the community and has no peer".into()
                },
                from_ms: now,
                first_contact: Some(alone.into()),
                second_contact: None,
                way: if second {
                    Way::SecondContact
                } else {
                    Way::None
                },
                objective: if second {
                    Objective::Recover {
                        hours: 24,
                        from: Counted::ContactGiven,
                    }
                } else {
                    Objective::Told
                },
            });
            self.cases.push(Case {
                id: id.into(),
                node: alone.into(),
                what: if second {
                    format!("The contact itself: its way to others is {newcomer}'s node")
                } else {
                    "The contact itself, with no way to others".into()
                },
                from_ms: now,
                first_contact: None,
                second_contact: None,
                way: if second { Way::ThroughPeer } else { Way::None },
                objective: if second {
                    Objective::Reported
                } else {
                    Objective::Told
                },
            });
        }
        Ok(())
    }

    /// Case 3: Kim subscribes through Lee's node and Kay through Leo's,
    /// each of which has no peer.
    async fn pair(&mut self) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for (id, first, other) in [("3a", "Lee", "Kim"), ("3b", "Leo", "Kay")] {
            let contact = self.alone(first).await?;
            let m = self.start(other, Role::Newcomer).await?;
            self.subscribe(m, &[contact]).await?;
            let second = id == "3b";
            self.cases.push(Case {
                id: id.into(),
                node: first.into(),
                what: if second {
                    format!(
                        "One of a pair with {other}'s node; a member's node added as a contact \
                         later"
                    )
                } else {
                    format!("One of a pair with {other}'s node, which know only each other")
                },
                from_ms: now,
                first_contact: None,
                second_contact: None,
                way: if second {
                    Way::SecondContact
                } else {
                    Way::None
                },
                objective: if second {
                    Objective::Recover {
                        hours: 24,
                        from: Counted::ContactGiven,
                    }
                } else {
                    Objective::Told
                },
            });
            self.cases.push(Case {
                id: id.into(),
                node: other.into(),
                what: if second {
                    format!("The other of the pair: it hears of other nodes from {first}'s alone")
                } else {
                    format!("The other of the pair, subscribed through {first}'s node")
                },
                from_ms: now,
                first_contact: Some(first.into()),
                second_contact: None,
                way: if second { Way::ThroughPeer } else { Way::None },
                objective: if second {
                    // The pair's two days, counted as accepted on
                    // 2026-12-23: from the round in which the node that
                    // holds the contact reaches it.
                    Objective::Recover {
                        hours: 48,
                        from: Counted::PeerReached { node: first.into() },
                    }
                } else {
                    Objective::Told
                },
            });
        }
        Ok(())
    }

    /// A member's node is added as `name`'s contact: Vera's (case 2b) or
    /// Leo's (case 3b).
    async fn second(&mut self, rng: &mut Rng, name: &str) -> Result<()> {
        let m = self.named(name)?;
        let contact = self.a_member(rng)?;
        let now = osp_proto::clock::now_ms();
        if self.give_contact(m, contact).await? {
            let given = self.name(contact);
            for case in self.cases.iter_mut().filter(|c| c.node == name) {
                case.second_contact = Some((given.clone(), now));
            }
        }
        Ok(())
    }

    /// Case 4: Quinn subscribes again through Ida's node alone, and Rosa
    /// through Igor's and a member's.
    async fn back(&mut self, rng: &mut Rng) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let second = self.a_member(rng)?;
        for (i, (name, alone)) in RETURNING.into_iter().enumerate() {
            let m = self.named(name)?;
            let contact = self.alone(alone).await?;
            let with_second = i == 1;
            let through = if with_second {
                vec![contact, second]
            } else {
                vec![contact]
            };
            self.subscribe(m, &through).await?;
            let id = if with_second { "4b" } else { "4a" };
            self.cases.push(Case {
                id: id.into(),
                node: name.into(),
                what: if with_second {
                    "A member back through a node with no peer, a member's node named with it"
                        .into()
                } else {
                    "A member back through a node with no peer: the nodes it worked with before \
                     are its other way in"
                        .into()
                },
                from_ms: now,
                first_contact: Some(alone.into()),
                second_contact: with_second.then(|| (self.name(second), now)),
                way: if with_second {
                    Way::SecondContact
                } else {
                    Way::Partners
                },
                objective: Objective::Recover {
                    hours: 24,
                    from: Counted::Subscribed,
                },
            });
            self.cases.push(Case {
                id: id.into(),
                node: alone.into(),
                what: format!("The contact itself: its way to others is {name}'s node"),
                from_ms: now,
                first_contact: None,
                second_contact: None,
                way: Way::ThroughPeer,
                objective: Objective::Reported,
            });
        }
        Ok(())
    }

    /// Has each open check make the asks it has due, as the node's own
    /// scheduler does on a real clock: here the test clock moves 3 minutes
    /// in a moment, and the scheduler sleeps in real time.
    async fn run_checks(&mut self) -> Result<()> {
        let mut still = Vec::new();
        for m in std::mem::take(&mut self.checking) {
            let open = self.members[m].peer.node.run_checks().await?;
            self.members[m].touched = true;
            if open {
                still.push(m);
            }
        }
        self.checking = still;
        Ok(())
    }

    /// One reading of every node, or of those the harness touched since
    /// their last.
    fn read(&mut self, all: bool) -> Result<()> {
        let Some(id) = self.id else {
            return Ok(());
        };
        if !all && !self.members.iter().any(|m| m.touched) {
            return Ok(());
        }
        self.readings += 1;
        for m in &mut self.members {
            if !all && !m.touched {
                continue;
            }
            m.touched = false;
            if m.watch.is_none() {
                m.watch = Some(Watcher::open(&m.peer.home, &id, &m.watch_path)?);
            }
            if let Some(watch) = &mut m.watch {
                watch.read(self.readings, Some(&m.peer.node))?;
            }
        }
        Ok(())
    }

    /// One round on every node, each in its own task, due at `due` on the
    /// test clock.
    async fn round(&mut self, due: i64) -> Result<()> {
        let began_ms = osp_proto::clock::now_ms();
        let began = Instant::now();
        let tasks: Vec<_> = self
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let node = Arc::clone(&m.peer.node);
                tokio::spawn(async move {
                    let began = Instant::now();
                    let done = node.pull_communities().await;
                    (i, done.map(|_| ()), began.elapsed())
                })
            })
            .collect();
        for t in tasks {
            let (i, done, took) = t.await?;
            let m = &mut self.members[i];
            if let Err(e) = done {
                debug!("{}'s round: {e:#}", m.info.name);
            }
            let ms = took.as_millis() as u64;
            m.today.rounds += 1;
            m.today.round_ms += ms;
            m.today.round_ms_max = m.today.round_ms_max.max(ms);
            if took > Duration::from_secs(20) {
                warn!("{}'s round took {took:?}", m.info.name);
            }
        }
        self.schedule.put(&ScheduleLine {
            due_ms: due,
            began_ms,
            took_us: began.elapsed().as_micros() as u64,
        })?;
        Ok(())
    }

    fn take_events(&mut self) -> Result<()> {
        for m in &mut self.members {
            let events = m.peer.node.take_standing_events();
            let (n, bytes) = write_events(&mut m.events, &events)?;
            m.today.events += n;
            m.today.event_bytes += bytes;
            m.events.flush()?;
            if let Some(watch) = &mut m.watch {
                watch.flush()?;
            }
        }
        self.harness.flush()?;
        Ok(())
    }

    /// Each node's line for the day: its rounds, what its log cost, and
    /// what its rounds have counted since it started.
    fn end_day(&mut self, day: i64) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for m in &mut self.members {
            let mut line = std::mem::take(&mut m.today);
            line.day = day;
            line.at_ms = now;
            line.diag = serde_json::to_value(m.peer.node.community_diag())?;
            m.days.put(&line)?;
            m.days.flush()?;
        }
        Ok(())
    }

    async fn stop_all(&mut self) -> Result<Vec<NodeInfo>> {
        let mut infos = Vec::new();
        for mut m in std::mem::take(&mut self.members) {
            if let Some(watch) = &mut m.watch {
                watch.flush()?;
            }
            drop(m.watch.take());
            let events = m.peer.shutdown_taking_events().await?;
            write_events(&mut m.events, &events)?;
            m.events.flush()?;
            self.harness.put(&Did::Stopped {
                node: m.info.name.clone(),
                at_ms: osp_proto::clock::now_ms(),
            })?;
            infos.push(m.info);
        }
        self.harness.flush()?;
        self.schedule.flush()?;
        Ok(infos)
    }
}

/// What the plan has happen, by the round it's due before, in order.
fn schedule(plan: &Plan, days: i64) -> Vec<(i64, Act)> {
    let at = |hours: i64| hours * ROUNDS_AN_HOUR;
    let mut acts = vec![
        (0, Act::Welcome),
        (at(plan.refused_h), Act::Refused),
        (at(plan.isolated_h), Act::Isolated),
        (
            at(plan.isolated_h + plan.second_after_h),
            Act::Second("Vera"),
        ),
        (at(plan.pair_h), Act::Pair),
        (at(plan.pair_contact_h), Act::Second("Leo")),
        (at(plan.away_h.0), Act::Leave(RETURNING[0].0)),
        (at(plan.away_h.0), Act::Leave(RETURNING[1].0)),
        (at(plan.away_h.1), Act::Return),
    ];
    for (name, hours) in LEAVING.into_iter().zip(plan.leave_h) {
        acts.push((at(hours), Act::Leave(name)));
    }
    if let Some(hours) = plan.notes_h {
        acts.push((at(hours), Act::Notes));
    }
    // Posts evenly through each day, the first half a gap in.
    if plan.posts_a_day > 0 {
        let gap = ROUNDS_A_DAY / plan.posts_a_day;
        for day in 0..days {
            for p in 0..plan.posts_a_day {
                acts.push((day * ROUNDS_A_DAY + gap / 2 + p * gap, Act::Post));
            }
        }
    }
    acts.retain(|(round, _)| *round < days * ROUNDS_A_DAY);
    acts.sort_by_key(|(round, _)| *round);
    acts
}

/// Runs the world, and returns its report, which is also written under
/// `s.dir` with the files it's made from.
pub async fn run(s: &Settings) -> Result<String> {
    let p = &s.plan;
    ensure!(
        p.staying() >= 6 && p.staying() <= STAYING.len(),
        "the plan has {} founding members stay, and the world is built for 6 to {}",
        p.staying(),
        STAYING.len()
    );
    ensure!(
        p.away_h.0 < p.away_h.1 && p.pair_h < p.pair_contact_h && p.posts_a_day <= ROUNDS_A_DAY,
        "the plan has a member back before they leave, a contact given to a pair that hasn't \
         begun, or more posts a day than rounds"
    );
    let started = Instant::now();
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = (osp_proto::clock::now_ms() / DAY_MS + 1) * DAY_MS;
    clock_to(t0);
    let mut rng = Rng::new(s.seed);
    let mut w = World::new(s)?;
    let mut run_out = Lines::create(&s.dir.join("run.jsonl"))?;

    // Founding, at day 0's start: the harness signs the founding record
    // with a key that signs nothing else, so that work noted for that key
    // is the founding record's and no post's. Alice's node takes it as its
    // owner's, and the other founding members subscribe four to a node:
    // through hers, then through those who subscribed before them.
    let mut names: Vec<(&str, Role)> = STAYING[..p.staying()]
        .iter()
        .map(|&n| (n, Role::Staying))
        .collect();
    names.extend(RETURNING.iter().map(|&(n, _)| (n, Role::Returning)));
    names.extend(LEAVING.iter().map(|&n| (n, Role::Leaving)));
    let mut founders = Vec::new();
    for (name, role) in names {
        founders.push(w.start(name, role).await?);
    }
    let members: Vec<_> = founders
        .iter()
        .map(|&m| w.members[m].peer.node.identity())
        .collect();
    let key = SecretKey::generate();
    let founding = SignedObject::sign(
        &key,
        &Payload::Community(CommunityRecord {
            actor: key.public(),
            published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: COMMUNITY.into(),
                founders: vec![members[0]],
                members,
                rules: String::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        }),
    )?;
    let id = CommunityId::of_founding(founding.id());
    w.id = Some(id);
    w.founding = Some(founding.clone());
    let alice = founders[0];
    w.hold_founding(alice)?;
    w.log(Did::Founded {
        id: id.to_string(),
        signer: key.public().to_string(),
        record: founding,
        at_ms: osp_proto::clock::now_ms(),
    })?;
    w.subscribe(alice, &[]).await?;
    for (k, &m) in founders.iter().enumerate().skip(1) {
        w.subscribe(m, &[founders[(k - 1) / FOUNDING_THROUGH_ONE]])
            .await?;
    }
    // Zed's node, which never carries the community.
    w.start("Zed", Role::Stranger).await?;
    w.read(true)?;

    let acts = schedule(p, s.days);
    let mut next = 0;
    for day in 0..s.days {
        let day_began = Instant::now();
        let cpu_began = cpu_secs();
        for r in 0..ROUNDS_A_DAY {
            let round = day * ROUNDS_A_DAY + r;
            let at = t0 + round * ROUND_MS;
            clock_to(at);
            while let Some(&(due, act)) = acts.get(next) {
                if due > round {
                    break;
                }
                next += 1;
                match act {
                    Act::Welcome => w.post(&mut rng, true)?,
                    Act::Post => w.post(&mut rng, false)?,
                    Act::Refused => w.refused(&mut rng).await?,
                    Act::Isolated => w.isolated().await?,
                    Act::Second(name) => w.second(&mut rng, name).await?,
                    Act::Pair => w.pair().await?,
                    Act::Leave(name) => w.leave(name).await?,
                    Act::Return => w.back(&mut rng).await?,
                    Act::Notes => w.notes()?,
                }
            }
            w.run_checks().await?;
            // What the harness changed, before any round sees it: the next
            // reading is then of what the rounds did.
            w.read(false)?;
            clock_to(at + ROUND_MS);
            w.round(at + ROUND_MS).await?;
            w.read(true)?;
            w.held()?;
            if (r + 1) % ROUNDS_AN_HOUR == 0 {
                w.take_events()?;
            }
        }
        w.end_day(day)?;
        let (peak, _) = memory();
        let rd = RunDay {
            day,
            wall_secs: day_began.elapsed().as_secs_f64(),
            cpu_secs: cpu_secs() - cpu_began,
            peak_memory: peak,
            nodes: w.members.len(),
            online: w.members.len(),
        };
        run_out.put(&rd)?;
        run_out.flush()?;
        info!(
            day,
            nodes = rd.nodes,
            secs = format!("{:.0}", rd.wall_secs),
            cpu = format!("{:.0}", rd.cpu_secs),
            "day done"
        );
    }

    let anchors_built = w
        .members
        .iter()
        .any(|m| m.watch.as_ref().is_some_and(Watcher::keeps_anchors));
    let cases = std::mem::take(&mut w.cases);
    let readings = w.readings;
    let posts: Vec<PostHeld> = std::mem::take(&mut w.followed)
        .into_iter()
        .map(|(_, post)| post)
        .collect();
    write_json(&s.dir.join("posts.json"), &posts)?;
    let infos = w.stop_all().await?;
    drop(w);
    write_json(&s.dir.join("nodes.json"), &infos)?;
    write_json(&s.dir.join("cases.json"), &cases)?;
    let homes_bytes = dir_bytes(&s.dir.join("homes"));
    let meta = Meta {
        world: "small".into(),
        seed: s.seed,
        days: s.days,
        t0_ms: t0,
        plan: s.plan.clone(),
        commit: std::env::var("OSP_COMMIT").ok(),
        anchors_built,
        take_askers: Some(s.take_askers),
        posters: NOTE_WRITERS.iter().map(|n| n.to_string()).collect(),
        readings,
        wall_secs: started.elapsed().as_secs(),
        homes_bytes,
        logs_bytes: dir_bytes(&s.dir).saturating_sub(homes_bytes),
    };
    write_json(&s.dir.join("meta.json"), &meta)?;
    let (summary, mut report) = marks::report(&s.dir)?;
    write_json(&s.dir.join("summary.json"), &summary)?;
    // What the amendment of 2026-12-23 adds, from the same files.
    let (added, text) = askers::report(&s.dir, None)?;
    write_json(&s.dir.join("askers.json"), &added)?;
    report.push_str(&text);
    std::fs::write(s.dir.join("report.md"), &report)?;
    Ok(report)
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    std::fs::write(path, serde_json::to_string_pretty(value)?)
        .with_context(|| path.display().to_string())
}
