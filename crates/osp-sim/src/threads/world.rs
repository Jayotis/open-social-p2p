//! A world of community threads, run a round at a time
//! (`docs/testing/p12-threads.md`, "World A's two communities").
//!
//! Each community is founded on day 0 by a key of the harness's, whose
//! founding record names its founding members, its founders (Alice the
//! first) and its Writers; Alice's node takes it as the owner's and the
//! others subscribe through hers. Subscribers no record names join
//! later, each through a member online picked by the seed.
//!
//! **Everything an owner does is a request to her own node**, the one
//! the app sends: writing a post, sponsoring one, placing, answering,
//! reacting, taking a reply back, deleting a post, withdrawing it,
//! closing a thread, opening an older one, visiting. What a node refuses
//! is written down with its reason (`Did::NotDone`) and the world goes
//! on: the harness never signs a community record for an owner, and
//! never puts one into a node.
//!
//! **She answers what her own node shows her.** A reply's author is
//! picked by the seed among those online; the thread is one her node
//! shows as placed and open, and the reply answered one her node holds.
//!
//! **A day's schedule is drawn from the seed and the day alone**, so a
//! copy of the world that starts at a day takes the same acts at the
//! same rounds as the world did (`run_copy`). Who does each, and to
//! what, is drawn as it happens from what the nodes then show.
//!
//! Every node runs a round each 3 minutes of test clock, each in its own
//! task, and stays online from the time it joins. A restart is a round
//! of the node's own begun and cut where it stands, then the node
//! stopped in order and started again from its home, as stage 5.6's part
//! 9 does it.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use iroh::EndpointId;
use osp_node::{
    Node, SimSettings, StatementCost, StoredRecords, community::Received, simnet::SimNet,
};
use osp_proto::{
    CommunityBody, CommunityRecord, ObjectId, Payload, PublicKey, SecretKey, SignedObject,
    community::{CommunityId, FixtureFounding},
    rpc::{ClientRequest, ClientResponse, PostState, SubscriptionState},
};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::{
    Change, CopyOf, DAY_MS, Did, FILES, HOUR_MS, MINUTE_MS, Meta, NodeInfo, ROUND_MS, ROUNDS_A_DAY,
    ROUNDS_AN_HOUR, Role, Settings, Talk,
    hostile::{self, Flood, Mallory},
    marks::{self, BEFORE},
    seen::{self, CommunitySeen, DayLine, HourLine, HourSeen, Register},
};
use crate::{
    hosting::{
        NETWORK_WAIT, Peer, call, clock_to, copy_dir, cpu_secs, dir_bytes, file_bytes,
        homes_closed, memory,
    },
    month::rng::Rng,
    standing::{Lines, RunDay, ScheduleLine, write_events},
};

/// The names of a community's subscribers, in the order they join. Alice
/// is a founder and Kim says the most.
const NAMES: [&str; 30] = [
    "Alice", "Kim", "Jo", "Bob", "Jimmy", "Gail", "Faye", "Hal", "Ida", "Jan", "Kai", "Lou", "Max",
    "Nia", "Oto", "Pam", "Quin", "Rae", "Sol", "Tess", "Uma", "Vic", "Wes", "Xan", "Yul", "Zoe",
    "Abe", "Bea", "Cyd", "Dov",
];

const REACTIONS: [&str; 6] = [
    "\u{1F331}",
    "\u{1F345}",
    "\u{1F525}",
    "\u{1F33B}",
    "\u{1F44D}",
    "\u{1F44B}",
];

/// The round of a hostile day from which Mallory's nodes hold its flood:
/// 15 minutes in, more than the 10,000 reactions of the largest take at
/// 20 ms apart.
const FLOOD_ROUND: i64 = 5;
/// A restart cuts a round within this long of its start.
const CUT_WITHIN_US: usize = 3_000;
/// Of a community's text replies, the share Kim writes, in a hundred: one
/// member near her day's limit.
const KIM_IN_100: usize = 30;
/// How long an owner goes on asking her node to place a post it can't
/// place yet: a sponsorship has to reach it first.
const PLACE_FOR_MS: i64 = DAY_MS;
/// Threads placed within these days are answered.
const TALK_DAYS: i64 = 3;
/// A reply answers one of the thread's last so many.
const LAST_REPLIES: usize = 20;
/// A node of the world, running.
struct Live {
    peer: Peer,
    info: NodeInfo,
    /// Its community's place in the world's list. None: a visitor.
    community: Option<usize>,
    events: Lines,
    gone: Lines,
    hours: Lines,
    days: Lines,
    today: DayLine,
    /// Each thread's last line's hash (`seen::threads_of`).
    last: HashMap<ObjectId, String>,
    /// Its community's horizon after the last round, once one was read.
    horizon: Option<Option<i64>>,
    /// Whether its community was behind before its last round began.
    behind_before: bool,
    /// What each statement cost over the run's rounds, where they are
    /// counted.
    statements: BTreeMap<String, StatementCost>,
}

/// A post placed in a community, as the harness knows it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Thread {
    post: ObjectId,
    community: usize,
    /// Its author's node.
    author: usize,
    asked_ms: i64,
    /// Its placement's signed date, once the harness has seen it.
    signed_ms: Option<i64>,
    deleted: bool,
    withdrawn: bool,
    closed: bool,
}

/// Something due later.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Later {
    /// The owner asks her node to place the post, until it takes the
    /// request or `until_ms` passes.
    Place {
        thread: usize,
        again: bool,
        until_ms: i64,
    },
    /// The harness looks for the placement her node signed.
    Sign {
        thread: usize,
    },
    TakeBack {
        node: usize,
        thread: usize,
        reply: ObjectId,
    },
    Reopen {
        thread: usize,
    },
    /// The member a founder recognized looks for the offer and accepts
    /// it, each round until it's there or `until_ms` passes.
    Accept {
        node: usize,
        until_ms: i64,
    },
    /// Alice offers again: her node wasn't ready to (its own membership
    /// is settled a round or two after it starts).
    Recognize {
        community: usize,
        tries: u32,
    },
    /// A copy's founder comes back.
    Back {
        node: usize,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Com {
    name: String,
    id: CommunityId,
    /// Its subscribers' nodes, in the order they joined.
    members: Vec<usize>,
    /// Writers who resigned.
    resigned: Vec<usize>,
    /// The member a founder recognized as a Writer, once she accepted:
    /// the one who can resign (a Writer the founding record names holds
    /// no recognition to give up).
    #[serde(default)]
    recognized: Option<usize>,
}

/// What a copy needs to go on from where the world stood.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    communities: Vec<Com>,
    threads: Vec<Thread>,
    later: Vec<(i64, Later)>,
    /// Posts written and replies made so far: each text says its number.
    posts: usize,
    replies: usize,
    /// Nodes that left for good (a copy's).
    left: Vec<usize>,
    /// The room a copy set for a node's communities, in bytes: set again
    /// when the node restarts, which starts it with its settings' room.
    #[serde(default)]
    rooms: HashMap<usize, u64>,
}

/// What the harness does at a round of a day.
#[derive(Debug, Clone, Copy)]
enum Act {
    Join {
        community: usize,
        late: bool,
    },
    Place {
        community: usize,
        file: bool,
        sponsored: bool,
    },
    Reply {
        community: usize,
        crowd: bool,
    },
    React {
        community: usize,
        newcomer: usize,
    },
    DeletePost {
        community: usize,
    },
    Withdraw {
        community: usize,
    },
    Close {
        community: usize,
        reopen_day: Option<i64>,
    },
    Recognize {
        community: usize,
    },
    Resign {
        community: usize,
    },
    PlaceResigned {
        community: usize,
    },
    OpenOlder {
        node: usize,
    },
    Visit {
        visitor: usize,
        community: usize,
    },
    Restart,
    /// World D: one subscriber of all, drawn by the seed, says something:
    /// in words if she may write them, with a reaction if not.
    Say {
        community: usize,
        crowd: bool,
    },
    /// World D's control: the subscriber writes her one text note.
    Note {
        node: usize,
    },
    /// World C: every subscriber's node is given Mallory's nodes as
    /// contacts.
    Meet,
    /// World C: Mallory's nodes hold a day's flood from now.
    Flood {
        kind: hostile::Kind,
    },
}

/// World C's hostile part, running.
struct Hostiles {
    flood: Arc<std::sync::RwLock<Flood>>,
    nodes: Vec<(iroh::protocol::Router, Mallory)>,
    /// `mallory.jsonl` and `flood.jsonl`.
    asked: Lines,
    listed: Lines,
}

struct World {
    s: Settings,
    dir: PathBuf,
    t0: i64,
    net: SimNet,
    sim: SimSettings,
    nodes: Vec<Live>,
    state: State,
    harness: Lines,
    schedule: Lines,
    register: Register,
    scratch: PathBuf,
    /// World D's control: the nodes whose owner has written her note.
    noted: std::collections::HashSet<usize>,
    /// Rounds run so far, which Mallory's nodes count what they're asked
    /// by.
    rounds: Arc<std::sync::atomic::AtomicI64>,
    hostile: Option<Hostiles>,
}

fn now() -> i64 {
    osp_proto::clock::now_ms()
}

impl World {
    fn new(s: &Settings, dir: &Path, t0: i64, register: Register) -> Result<World> {
        let scratch = dir.join("files");
        std::fs::create_dir_all(&scratch)?;
        Ok(World {
            s: s.clone(),
            dir: dir.to_path_buf(),
            t0,
            net: SimNet::new(s.seed),
            sim: SimSettings {
                community_disk_floor: 0,
                record_standing_events: true,
                stored_records: Some(register.stored()),
                own_community_rounds: false,
                ..SimSettings::default()
            },
            nodes: Vec::new(),
            state: State::default(),
            harness: Lines::create(&dir.join("harness.jsonl"))?,
            schedule: Lines::create(&dir.join("schedule.jsonl"))?,
            register,
            scratch,
            noted: Default::default(),
            rounds: Arc::default(),
            hostile: None,
        })
    }

    /// World C: Mallory's nodes start, each in front of one of the first
    /// community's founding members' nodes, holding nothing yet.
    async fn hostile_start(&mut self) -> Result<()> {
        let Some(h) = self.s.hostile.clone() else {
            return Ok(());
        };
        let flood = Arc::new(std::sync::RwLock::new(Flood::default()));
        let mut nodes = Vec::new();
        let mut infos = Vec::new();
        for n in 0..h.nodes {
            let behind = self.state.communities[0].members[n % self.s.founding];
            let name = format!("Mallory-{}", n + 1);
            let (router, mallory) = Mallory::spawn(
                &self.net,
                &name,
                self.nodes[behind].peer.media,
                flood.clone(),
                self.rounds.clone(),
            )
            .await
            .with_context(|| format!("starting {name}"))?;
            infos.push(serde_json::json!({
                "name": name,
                "endpoint": mallory.id().to_string(),
                "behind": self.name(behind),
            }));
            nodes.push((router, mallory));
        }
        std::fs::write(
            self.dir.join("mallory.json"),
            serde_json::to_vec_pretty(&infos)?,
        )?;
        self.hostile = Some(Hostiles {
            flood,
            nodes,
            asked: Lines::create(&self.dir.join("mallory.jsonl"))?,
            listed: Lines::create(&self.dir.join("flood.jsonl"))?,
        });
        Ok(())
    }

    /// World C: every subscriber's node online is given each of
    /// Mallory's nodes as a contact of the community, by the request the
    /// app sends for any contact. Its node keeps it or not by its own
    /// rules.
    async fn meet(&mut self) -> Result<()> {
        let Some(h) = &self.hostile else {
            return Ok(());
        };
        let mallorys: Vec<(String, iroh::EndpointId)> = h
            .nodes
            .iter()
            .map(|(_, m)| (m.name.clone(), m.id()))
            .collect();
        let community = self.state.communities[0].id;
        for node in self.active(0) {
            for (mallory, endpoint) in &mallorys {
                let req = ClientRequest::CommunityContact {
                    community,
                    endpoint: *endpoint,
                };
                match call(&self.node(node), req).await {
                    Ok(_) => self.did(Did::Met {
                        node: self.name(node),
                        mallory: mallory.clone(),
                        at_ms: now(),
                    })?,
                    Err(e) => self.not_done(node, 0, "take a contact", format!("{e:#}"))?,
                }
            }
        }
        Ok(())
    }

    /// World C: Mallory's nodes hold a day's flood of `kind` from now, in
    /// the first community's newest thread that stands and under the
    /// first reply the node behind the first of them shows there.
    async fn flood(&mut self, kind: hostile::Kind) -> Result<()> {
        let Some(scale) = self.s.hostile.as_ref().map(|h| h.scale) else {
            return Ok(());
        };
        if self.hostile.is_none() {
            return Ok(());
        }
        let Some(thread) = self.thread_to_change(0, false) else {
            return self.not_done(0, 0, "flood", "no thread stands".into());
        };
        let post = self.state.threads[thread].post;
        let community = self.state.communities[0].id;
        let behind = self.state.communities[0].members[0];
        let mut under = None;
        if let ClientResponse::CommunityThread { replies, .. } = self
            .node(behind)
            .handle(ClientRequest::CommunityThread { community, post })
            .await
        {
            under = replies.first().map(|r| r.reply);
        }
        let day = (now() - self.t0).div_euclid(DAY_MS);
        let name = osp_proto::community::thread_id(&community, &post);
        let h = self.hostile.as_mut().expect("checked above");
        let added = h.flood.write().unwrap_or_else(|e| e.into_inner()).add(
            kind,
            scale,
            day,
            community,
            name,
            under,
            now(),
        );
        for rec in &added {
            h.listed.put(rec)?;
        }
        h.listed.flush()?;
        self.did(Did::Flooded {
            kind,
            day,
            community: self.cname(0),
            post: post.to_string(),
            under: under.map(|u| u.to_string()),
            records: added.len(),
            at_ms: now(),
        })
    }

    fn did(&mut self, what: Did) -> Result<()> {
        self.harness.put(&what)?;
        Ok(())
    }

    fn not_done(&mut self, node: usize, community: usize, what: &str, why: String) -> Result<()> {
        debug!("{} didn't {what}: {why}", self.nodes[node].info.name);
        let did = Did::NotDone {
            node: self.nodes[node].info.name.clone(),
            community: self.state.communities[community].name.clone(),
            what: what.into(),
            why,
            at_ms: now(),
        };
        self.did(did)
    }

    fn name(&self, node: usize) -> String {
        self.nodes[node].info.name.clone()
    }

    fn node(&self, node: usize) -> Arc<Node> {
        self.nodes[node].peer.node.clone()
    }

    fn cname(&self, community: usize) -> String {
        self.state.communities[community].name.clone()
    }

    /// The files a node of the run writes to.
    fn lines_of(dir: &Path, name: &str) -> Result<(Lines, Lines, Lines, Lines)> {
        let at = dir.join("nodes").join(name.to_lowercase());
        Ok((
            Lines::create(&at.join("events.jsonl"))?,
            Lines::create(&at.join("gone.jsonl"))?,
            Lines::create(&at.join("hours.jsonl"))?,
            Lines::create(&at.join("days.jsonl"))?,
        ))
    }

    fn add(&mut self, peer: Peer, community: Option<usize>, role: Role) -> Result<usize> {
        let info = NodeInfo {
            name: peer.name.clone(),
            community: community.map_or_else(String::new, |c| self.s.talks[c].name.clone()),
            identity: peer.node.identity().to_string(),
            media: peer.media.to_string(),
            endpoints: peer
                .node
                .endpoint_ids()
                .iter()
                .map(|e| e.to_string())
                .collect(),
            role,
            joined_ms: now(),
        };
        let (events, gone, hours, days) = Self::lines_of(&self.dir, &info.name)?;
        peer.node.count_statements(self.s.count_statements)?;
        self.nodes.push(Live {
            peer,
            info,
            community,
            events,
            gone,
            hours,
            days,
            today: DayLine::default(),
            last: HashMap::new(),
            horizon: None,
            behind_before: false,
            statements: BTreeMap::new(),
        });
        Ok(self.nodes.len() - 1)
    }

    async fn start(&mut self, name: &str, community: Option<usize>, role: Role) -> Result<usize> {
        let peer = Peer::start(
            &self.dir.join("homes"),
            &self.net,
            name,
            self.s.quota_mb,
            self.sim.clone(),
        )
        .await
        .with_context(|| format!("starting {name}"))?;
        self.add(peer, community, role)
    }

    /// Whether the node is online and hasn't left.
    fn here(&self, node: usize) -> bool {
        self.nodes[node].peer.online() && !self.state.left.contains(&node)
    }

    /// The subscribers of `community` online whose subscription is
    /// active.
    fn active(&self, community: usize) -> Vec<usize> {
        let id = self.state.communities[community].id;
        self.state.communities[community]
            .members
            .iter()
            .copied()
            .filter(|&m| {
                self.here(m)
                    && self.nodes[m]
                        .peer
                        .node
                        .community_subscriptions()
                        .is_ok_and(|subs| {
                            subs.iter()
                                .any(|s| s.community == id && s.state == SubscriptionState::Active)
                        })
            })
            .collect()
    }

    /// Founds `community`: its founding members' nodes start, the harness
    /// signs the founding record, Alice's node takes it and the others
    /// subscribe through hers.
    async fn found(&mut self, community: usize) -> Result<()> {
        let talk = self.s.talks[community].clone();
        let mut members = Vec::new();
        for i in 0..self.s.founding {
            let role = if i < self.s.founders {
                Role::Founder
            } else if i < self.s.founders + self.s.writers {
                Role::Writer
            } else {
                Role::Member
            };
            let name = format!("{}-{}", talk.name, NAMES[i % NAMES.len()]);
            members.push(self.start(&name, Some(community), role).await?);
        }
        let keys: Vec<PublicKey> = members
            .iter()
            .map(|&m| self.nodes[m].peer.node.identity())
            .collect();
        let key = SecretKey::generate();
        let founded = SignedObject::sign(
            &key,
            &Payload::Community(CommunityRecord {
                actor: key.public(),
                published: osp_proto::rfc3339_from_ms(now() as u64),
                community: None,
                body: CommunityBody::FixtureFounding(FixtureFounding {
                    name: talk.name.clone(),
                    members: keys.clone(),
                    rules: String::new(),
                    founders: keys[..self.s.founders].to_vec(),
                    writers: keys[self.s.founders..self.s.founders + self.s.writers].to_vec(),
                    restricted: Vec::new(),
                }),
            }),
        )?;
        let alice = self.node(members[0]);
        ensure!(
            matches!(
                alice.receive_community(&founded, None)?,
                Received::Stored { .. }
            ),
            "{}'s founding record wasn't stored",
            talk.name
        );
        let id = CommunityId::of_founding(founded.id());
        alice.subscribe_community(&id, None).await?;
        self.did(Did::Founded {
            community: talk.name.clone(),
            id: id.to_string(),
            at_ms: now(),
        })?;
        let via = self.nodes[members[0]].peer.media;
        for &m in &members[1..] {
            self.node(m).subscribe_community(&id, Some(via)).await?;
            self.did(Did::Joined {
                node: self.name(m),
                community: talk.name.clone(),
                contact: self.name(members[0]),
                at_ms: now(),
            })?;
        }
        self.state.communities.push(Com {
            name: talk.name,
            id,
            members,
            resigned: Vec::new(),
            recognized: None,
        });
        Ok(())
    }

    /// The next subscriber of `community` joins, through a member online
    /// picked at random: Ken, if `late`.
    async fn join(&mut self, rng: &mut Rng, community: usize, late: bool) -> Result<()> {
        let contacts = self.active(community);
        let (cname, id) = {
            let c = &self.state.communities[community];
            (c.name.clone(), c.id)
        };
        let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
            bail!("no member of {cname} online to join through");
        };
        let place = self.state.communities[community].members.len();
        let name = match late {
            true => format!("{cname}-Ken"),
            false => format!("{cname}-{}", NAMES[place % NAMES.len()]),
        };
        let m = self.start(&name, Some(community), Role::Newcomer).await?;
        self.state.communities[community].members.push(m);
        let via = self.nodes[contact].peer.media;
        if let Err(e) = self.node(m).subscribe_community(&id, Some(via)).await {
            warn!("{name} didn't subscribe: {e:#}");
        }
        self.did(Did::Joined {
            node: name,
            community: cname,
            contact: self.name(contact),
            at_ms: now(),
        })
    }

    /// Whether `node`'s owner may write words in `community` now: a
    /// founding member, or one her own node holds a valid voucher for.
    fn may_write(&self, node: usize, community: usize) -> bool {
        let n = &self.nodes[node];
        if n.info.role.founding() {
            return true;
        }
        let id = self.state.communities[community].id;
        n.peer
            .node
            .community_valid_vouchers(&id)
            .is_ok_and(|v| v.iter().any(|(_, subject)| *subject == n.info.identity))
    }

    /// `node`'s owner writes a post of `text_bytes`, with a file if
    /// `file`.
    async fn write_post(&mut self, node: usize, text_bytes: usize, file: bool) -> Result<ObjectId> {
        let n = self.state.posts;
        self.state.posts += 1;
        let mut text = format!("{}, post {n}: ", self.name(node));
        while text.len() < text_bytes {
            text.push_str("lorem ipsum ");
        }
        text.truncate(text_bytes);
        let mut attachments = Vec::new();
        if file {
            let path = self.scratch.join(format!("f{n}.ppm"));
            std::fs::write(&path, picture(self.s.seed, n, self.s.file_bytes))?;
            attachments.push(path);
        }
        let req = ClientRequest::Post {
            content: text,
            attachments,
            uploads: Vec::new(),
            upload: None,
        };
        let ClientResponse::Posted { id } = call(&self.node(node), req).await? else {
            bail!("{} wrote no post", self.name(node));
        };
        for path in std::fs::read_dir(&self.scratch)?.flatten() {
            std::fs::remove_file(path.path()).ok();
        }
        // What the node made of the picture, as the signed post names it:
        // the bytes the community's nodes will be asked to hold.
        let (mut file_bytes, mut blobs, mut previews) = (0, Vec::new(), Vec::new());
        if let ClientResponse::Item { item } =
            call(&self.node(node), ClientRequest::Show { id }).await?
        {
            // Whose they are goes by the post's author.
            ensure!(
                item.actor.to_string() == self.nodes[node].info.identity,
                "{}'s post is signed by somebody else",
                self.name(node)
            );
            for attached in &item.attachments {
                let file = &attached.attachment;
                file_bytes += file.size as usize;
                blobs.push(file.blob.to_string());
                if let Some(preview) = &file.thumbnail {
                    file_bytes += preview.size as usize;
                    previews.push(preview.blob.to_string());
                }
            }
        }
        self.did(Did::Wrote {
            node: self.name(node),
            post: id.to_string(),
            text_bytes,
            file_bytes,
            blobs,
            previews,
            at_ms: now(),
        })?;
        Ok(id)
    }

    /// A post is written and its author asks her node to place it: a
    /// Writer, or with `sponsored` a subscriber a Writer sponsors.
    /// `by`: this node's owner, whatever she is.
    async fn place(
        &mut self,
        rng: &mut Rng,
        community: usize,
        file: bool,
        sponsored: bool,
        by: Option<usize>,
    ) -> Result<()> {
        let c = self.state.communities[community].clone();
        let talk = self.s.talks[community].clone();
        let active = self.active(community);
        let writers: Vec<usize> = active
            .iter()
            .copied()
            .filter(|m| {
                (matches!(self.nodes[*m].info.role, Role::Writer) || c.recognized == Some(*m))
                    && !c.resigned.contains(m)
            })
            .collect();
        let founders: Vec<usize> = active
            .iter()
            .copied()
            .filter(|m| self.nodes[*m].info.role == Role::Founder)
            .collect();
        // Who places by herself: a Writer, or Alice, who is a founder. (The
        // plan's posts are Writers'; its copy with the founders' nodes off
        // needs a post of Alice's to delete, so she places among them.)
        let mut with_authority = writers.clone();
        with_authority.extend(founders.first().filter(|a| **a == c.members[0]));
        if with_authority.is_empty() {
            with_authority.clone_from(&founders);
        }
        let others: Vec<usize> = active
            .iter()
            .copied()
            .filter(|m| !writers.contains(m) && !founders.contains(m))
            .collect();
        let (author, sponsor) = match (by, sponsored && !others.is_empty()) {
            (Some(by), _) => (by, None),
            (None, true) if !with_authority.is_empty() => (
                others[rng.below(others.len())],
                Some(with_authority[rng.below(with_authority.len())]),
            ),
            (None, _) if !with_authority.is_empty() => {
                (with_authority[rng.below(with_authority.len())], None)
            }
            _ => {
                let did = Did::NotDone {
                    node: String::new(),
                    community: c.name.clone(),
                    what: "place a post".into(),
                    why: "no Writer or founder online".into(),
                    at_ms: now(),
                };
                return self.did(did);
            }
        };
        let text_bytes = talk.post_bytes.0 + rng.below(talk.post_bytes.1 - talk.post_bytes.0 + 1);
        let post = self.write_post(author, text_bytes, file).await?;
        if let Some(sponsor) = sponsor {
            let req = ClientRequest::CommunitySponsor {
                community: c.id,
                post,
                author: self.nodes[author].peer.node.identity(),
            };
            match call(&self.node(sponsor), req).await {
                Ok(ClientResponse::Sponsored { sponsorship }) => self.did(Did::Sponsored {
                    node: self.name(sponsor),
                    author: self.name(author),
                    community: c.name.clone(),
                    post: post.to_string(),
                    sponsorship: sponsorship.to_string(),
                    at_ms: now(),
                })?,
                Ok(other) => {
                    return self.not_done(sponsor, community, "sponsor", format!("{other:?}"));
                }
                Err(e) => return self.not_done(sponsor, community, "sponsor", format!("{e:#}")),
            }
        }
        self.state.threads.push(Thread {
            post,
            community,
            author,
            asked_ms: now(),
            signed_ms: None,
            deleted: false,
            withdrawn: false,
            closed: false,
        });
        let thread = self.state.threads.len() - 1;
        self.ask_to_place(thread, false, now() + PLACE_FOR_MS).await
    }

    /// The owner asks her node to place `thread`'s post. If it can't yet,
    /// she asks again each hour until `until_ms`.
    async fn ask_to_place(&mut self, thread: usize, again: bool, until_ms: i64) -> Result<()> {
        let t = self.state.threads[thread].clone();
        let id = self.state.communities[t.community].id;
        if !self.here(t.author) {
            return self.not_done(t.author, t.community, "place", "her node is away".into());
        }
        let req = ClientRequest::CommunityPlace {
            community: id,
            post: t.post,
        };
        // A Writer who resigned asks once: her node is to refuse, and
        // what it says is the record of it.
        let resigned = self.state.communities[t.community]
            .resigned
            .contains(&t.author);
        let (until_ms, what) = if resigned {
            (now(), "place after resigning")
        } else {
            (until_ms, "place")
        };
        // Before the call: a node that can sign at once dates its
        // placement inside it.
        let asked = now();
        match call(&self.node(t.author), req).await {
            Ok(ClientResponse::Placed { .. } | ClientResponse::PlacementWaits { .. }) => {
                self.state.threads[thread].asked_ms = asked;
                self.state.threads[thread].withdrawn = false;
                self.state.later.push((now(), Later::Sign { thread }));
                self.did(Did::AskedToPlace {
                    node: self.name(t.author),
                    community: self.cname(t.community),
                    post: t.post.to_string(),
                    again,
                    at_ms: now(),
                })
            }
            Ok(other) => self.not_done(t.author, t.community, what, format!("{other:?}")),
            Err(_) if now() + HOUR_MS <= until_ms => {
                self.state.later.push((
                    now() + HOUR_MS,
                    Later::Place {
                        thread,
                        again,
                        until_ms,
                    },
                ));
                Ok(())
            }
            Err(e) => self.not_done(t.author, t.community, what, format!("{e:#}")),
        }
    }

    /// Where `post` stands on `node`, and whether its thread is closed
    /// there.
    async fn stands(
        &self,
        node: usize,
        community: usize,
        post: ObjectId,
    ) -> (Option<PostState>, bool) {
        let req = ClientRequest::CommunityPlacements {
            community: self.state.communities[community].id,
            post,
        };
        match self.node(node).handle(req).await {
            ClientResponse::Placements { post, closed, .. } => (post, closed),
            _ => (None, false),
        }
    }

    /// A thread of `community` that `node` shows as placed and open, of
    /// those placed in the last days: the day's first if `crowd`.
    async fn thread_shown(
        &self,
        rng: &mut Rng,
        node: usize,
        community: usize,
        crowd: bool,
    ) -> Option<usize> {
        let since = now() - TALK_DAYS * DAY_MS;
        let today = now() - now().rem_euclid(DAY_MS);
        let recent: Vec<usize> = (0..self.state.threads.len())
            .filter(|&t| {
                let t = &self.state.threads[t];
                t.community == community
                    && !t.deleted
                    && !t.withdrawn
                    && t.signed_ms.is_some_and(|at| at >= since)
            })
            .collect();
        if crowd
            && let Some(&first) = recent.iter().find(|&&t| {
                self.state.threads[t]
                    .signed_ms
                    .is_some_and(|at| at >= today)
            })
            && self
                .stands(node, community, self.state.threads[first].post)
                .await
                == (Some(PostState::Shown), false)
        {
            return Some(first);
        }
        for _ in 0..4 {
            let &t = recent.get(rng.below(recent.len().max(1)))?;
            if self
                .stands(node, community, self.state.threads[t].post)
                .await
                == (Some(PostState::Shown), false)
            {
                return Some(t);
            }
        }
        None
    }

    /// `node`'s owner answers in a thread her node shows: in words of
    /// `text`'s length, or with a reaction if none.
    async fn reply(
        &mut self,
        rng: &mut Rng,
        node: usize,
        community: usize,
        crowd: bool,
        words: Option<usize>,
    ) -> Result<()> {
        let talk = self.s.talks[community].clone();
        let id = self.state.communities[community].id;
        let Some(thread) = self.thread_shown(rng, node, community, crowd).await else {
            return self.not_done(
                node,
                community,
                "reply",
                "her node shows no open thread".into(),
            );
        };
        let post = self.state.threads[thread].post;
        // The post itself, or one of the last replies her node holds.
        let mut parent = None;
        if rng.below(10) >= talk.to_post_in_10
            && let ClientResponse::CommunityThread { replies, .. } = self
                .node(node)
                .handle(ClientRequest::CommunityThread {
                    community: id,
                    post,
                })
                .await
            && !replies.is_empty()
        {
            let last = &replies[replies.len().saturating_sub(LAST_REPLIES)..];
            parent = Some(last[rng.below(last.len())].reply);
        }
        let n = self.state.replies;
        self.state.replies += 1;
        let text = match words {
            Some(bytes) => {
                let mut text = format!("{} says, {n}: ", self.name(node));
                while text.len() < bytes {
                    text.push_str("and another thing ");
                }
                text.truncate(bytes.max(1));
                text
            }
            None => REACTIONS[n % REACTIONS.len()].to_string(),
        };
        let text_bytes = text.len();
        let req = ClientRequest::CommunityReply {
            community: id,
            post,
            parent,
            text,
            named: false,
            salt: None,
        };
        let what = if words.is_some() { "reply" } else { "react" };
        match call(&self.node(node), req).await {
            Ok(ClientResponse::Replied { reply }) => {
                // In the register from the start: a reply taken back
                // within the day is in no node's list at its end.
                let author = self.node(node);
                self.register.of(&author, &reply)?;
                self.did(Did::Replied {
                    node: self.name(node),
                    community: talk.name.clone(),
                    post: post.to_string(),
                    parent: parent.map(|p| p.to_string()),
                    reply: reply.to_string(),
                    words: words.is_some(),
                    text_bytes,
                    at_ms: now(),
                })?;
                if rng.below(1000) < talk.taken_back_in_1000 {
                    let due = now() + MINUTE_MS + rng.below((DAY_MS - MINUTE_MS) as usize) as i64;
                    self.state.later.push((
                        due,
                        Later::TakeBack {
                            node,
                            thread,
                            reply,
                        },
                    ));
                }
                Ok(())
            }
            Ok(other) => self.not_done(node, community, what, format!("{other:?}")),
            Err(e) => self.not_done(node, community, what, format!("{e:#}")),
        }
    }

    /// A text reply's length, by the talk's least, most and median.
    fn reply_bytes(rng: &mut Rng, talk: &Talk) -> usize {
        let (least, most, median) = talk.reply_bytes;
        let u = rng.f64();
        let bytes = if u < 0.5 {
            least as f64 + (median - least) as f64 * (2.0 * u)
        } else {
            median as f64 + (most - median) as f64 * (2.0 * u - 1.0).powi(3)
        };
        bytes as usize
    }

    /// Someone who may write words answers in `community`: Kim often.
    async fn text_reply(&mut self, rng: &mut Rng, community: usize, crowd: bool) -> Result<()> {
        let talk = self.s.talks[community].clone();
        let writers: Vec<usize> = self
            .active(community)
            .into_iter()
            .filter(|&m| self.may_write(m, community))
            .collect();
        if writers.is_empty() {
            let did = Did::NotDone {
                node: String::new(),
                community: talk.name.clone(),
                what: "reply".into(),
                why: "nobody online may write words".into(),
                at_ms: now(),
            };
            return self.did(did);
        }
        let kim = self.state.communities[community].members.get(1).copied();
        let author = match kim.filter(|k| writers.contains(k)) {
            Some(kim) if rng.below(100) < KIM_IN_100 => kim,
            _ => writers[rng.below(writers.len())],
        };
        let bytes = Self::reply_bytes(rng, &talk);
        self.reply(rng, author, community, crowd, Some(bytes)).await
    }

    /// One of `community`'s subscribers online, any of them, says
    /// something: words if she may write them, a reaction if not.
    async fn say(&mut self, rng: &mut Rng, community: usize, crowd: bool) -> Result<()> {
        let active = self.active(community);
        if active.is_empty() {
            return Ok(());
        }
        let author = active[rng.below(active.len())];
        if self.may_write(author, community) {
            let bytes = Self::reply_bytes(rng, &self.s.talks[community].clone());
            self.reply(rng, author, community, crowd, Some(bytes)).await
        } else {
            self.reply(rng, author, community, false, None).await
        }
    }

    /// `node`'s owner writes one text note in her community, as stage
    /// 4.6's records are.
    fn note(&mut self, node: usize) -> Result<()> {
        let Some(community) = self.nodes[node].community else {
            return Ok(());
        };
        if !self.here(node) {
            return Ok(());
        }
        let id = self.state.communities[community].id;
        let text = format!("A note from {}.", self.name(node));
        match self.node(node).post_community_note(&id, &text, Vec::new()) {
            Ok(note) => {
                self.noted.insert(node);
                let author = self.node(node);
                self.register.of(&author, &note)?;
                self.did(Did::Noted {
                    node: self.name(node),
                    community: self.cname(community),
                    note: note.to_string(),
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(node, community, "write a note", format!("{e:#}")),
        }
    }

    /// The `newcomer`th subscriber of `community` no founding record
    /// names reacts, if she has joined.
    async fn react(&mut self, rng: &mut Rng, community: usize, newcomer: usize) -> Result<()> {
        let Some(&node) = self.state.communities[community]
            .members
            .get(self.s.founding + newcomer)
        else {
            return Ok(());
        };
        if !self.active(community).contains(&node) {
            return Ok(());
        }
        self.reply(rng, node, community, false, None).await
    }

    /// A thread of `community` to delete, withdraw or close: placed and
    /// standing, its author's node online, the newest first among those
    /// at least a day old, or the newest of all.
    fn thread_to_change(&self, community: usize, by_author: bool) -> Option<usize> {
        let old = now() - DAY_MS;
        let standing: Vec<usize> = (0..self.state.threads.len())
            .filter(|&t| {
                let t = &self.state.threads[t];
                t.community == community
                    && !t.deleted
                    && !t.withdrawn
                    && !t.closed
                    && t.signed_ms.is_some()
                    && (!by_author || self.here(t.author))
            })
            .collect();
        standing
            .iter()
            .rev()
            .find(|&&t| self.state.threads[t].signed_ms.is_some_and(|at| at <= old))
            .or(standing.last())
            .copied()
    }

    async fn delete_post(&mut self, community: usize) -> Result<()> {
        let Some(thread) = self.thread_to_change(community, true) else {
            return Ok(());
        };
        let t = self.state.threads[thread].clone();
        match call(&self.node(t.author), ClientRequest::Delete { id: t.post }).await {
            Ok(_) => {
                self.state.threads[thread].deleted = true;
                self.did(Did::DeletedPost {
                    node: self.name(t.author),
                    post: t.post.to_string(),
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(t.author, community, "delete a post", format!("{e:#}")),
        }
    }

    async fn withdraw(&mut self, community: usize) -> Result<()> {
        let Some(thread) = self.thread_to_change(community, true) else {
            return Ok(());
        };
        let t = self.state.threads[thread].clone();
        let req = ClientRequest::CommunityWithdraw {
            community: self.state.communities[community].id,
            post: t.post,
        };
        match call(&self.node(t.author), req).await {
            Ok(_) => {
                self.state.threads[thread].withdrawn = true;
                self.state.later.push((
                    now() + 2 * DAY_MS,
                    Later::Place {
                        thread,
                        again: true,
                        until_ms: now() + 2 * DAY_MS + PLACE_FOR_MS,
                    },
                ));
                self.did(Did::Withdrew {
                    node: self.name(t.author),
                    community: self.cname(community),
                    post: t.post.to_string(),
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(t.author, community, "withdraw", format!("{e:#}")),
        }
    }

    /// Alice closes a thread, to reopen it on `reopen_day` if any.
    async fn close(&mut self, community: usize, reopen_day: Option<i64>) -> Result<()> {
        let alice = self.state.communities[community].members[0];
        let Some(thread) = self.thread_to_change(community, false) else {
            return Ok(());
        };
        if !self.here(alice) {
            return self.not_done(alice, community, "close", "her node is away".into());
        }
        let post = self.state.threads[thread].post;
        let req = ClientRequest::CommunityThreadClose {
            community: self.state.communities[community].id,
            post,
        };
        match call(&self.node(alice), req).await {
            Ok(_) => {
                self.state.threads[thread].closed = true;
                if let Some(day) = reopen_day {
                    let due = self.t0 + day * DAY_MS + now().rem_euclid(DAY_MS);
                    self.state.later.push((due, Later::Reopen { thread }));
                }
                self.did(Did::Closed {
                    node: self.name(alice),
                    community: self.cname(community),
                    post: post.to_string(),
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(alice, community, "close", format!("{e:#}")),
        }
    }

    async fn reopen(&mut self, thread: usize) -> Result<()> {
        let t = self.state.threads[thread].clone();
        let alice = self.state.communities[t.community].members[0];
        if !self.here(alice) {
            return self.not_done(alice, t.community, "reopen", "her node is away".into());
        }
        let req = ClientRequest::CommunityThreadReopen {
            community: self.state.communities[t.community].id,
            post: t.post,
        };
        match call(&self.node(alice), req).await {
            Ok(_) => {
                self.state.threads[thread].closed = false;
                self.did(Did::Reopened {
                    node: self.name(alice),
                    community: self.cname(t.community),
                    post: t.post.to_string(),
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(alice, t.community, "reopen", format!("{e:#}")),
        }
    }

    /// The community's last Writer places a post and resigns.
    async fn resign(&mut self, rng: &mut Rng, community: usize) -> Result<()> {
        let c = self.state.communities[community].clone();
        let Some(writer) = c.recognized.filter(|w| self.here(*w)) else {
            let alice = c.members[0];
            return self.not_done(
                alice,
                community,
                "resign",
                "no recognized Writer accepted".into(),
            );
        };
        self.place(rng, community, false, false, Some(writer))
            .await?;
        let req = ClientRequest::CommunityResignWriter { community: c.id };
        match call(&self.node(writer), req).await {
            Ok(_) => {
                self.state.communities[community].resigned.push(writer);
                self.did(Did::Resigned {
                    node: self.name(writer),
                    community: c.name,
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(writer, community, "resign", format!("{e:#}")),
        }
    }

    /// Alice recognizes a founding member who holds no office as a
    /// Writer: an offer, which that member's owner accepts once her node
    /// has it.
    async fn recognize(&mut self, community: usize, tries: u32) -> Result<()> {
        let c = self.state.communities[community].clone();
        let alice = c.members[0];
        let Some(&member) = c
            .members
            .iter()
            .rev()
            .find(|m| self.nodes[**m].info.role == Role::Member && self.here(**m))
        else {
            return self.not_done(
                alice,
                community,
                "recognize a Writer",
                "no member without office".into(),
            );
        };
        let req = ClientRequest::CommunityRecognizeWriter {
            community: c.id,
            subject: self.nodes[member].peer.node.identity(),
        };
        match call(&self.node(alice), req).await {
            Ok(_) => {
                self.state.later.push((
                    now() + ROUND_MS,
                    Later::Accept {
                        node: member,
                        until_ms: now() + DAY_MS,
                    },
                ));
                self.did(Did::Recognized {
                    node: self.name(alice),
                    subject: self.name(member),
                    community: c.name,
                    at_ms: now(),
                })
            }
            Err(_) if tries > 0 => {
                self.state.later.push((
                    now() + HOUR_MS,
                    Later::Recognize {
                        community,
                        tries: tries - 1,
                    },
                ));
                Ok(())
            }
            Err(e) => self.not_done(alice, community, "recognize a Writer", format!("{e:#}")),
        }
    }

    async fn accept(&mut self, node: usize, until_ms: i64) -> Result<()> {
        let Some(community) = self.nodes[node].community else {
            return Ok(());
        };
        let id = self.state.communities[community].id;
        let offers = match self
            .node(node)
            .handle(ClientRequest::CommunitySubscriptions)
            .await
        {
            ClientResponse::Subscriptions { subscriptions, .. } => subscriptions
                .into_iter()
                .find(|s| s.community == id)
                .and_then(|s| s.membership)
                .map(|m| m.offers)
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let Some(offer) = offers.first() else {
            if now() + ROUND_MS <= until_ms {
                self.state
                    .later
                    .push((now() + ROUND_MS, Later::Accept { node, until_ms }));
                return Ok(());
            }
            return self.not_done(
                node,
                community,
                "accept being a Writer",
                "no offer reached her node".into(),
            );
        };
        let req = ClientRequest::CommunityAcceptWriter {
            community: id,
            recognition: offer.recognition,
        };
        match call(&self.node(node), req).await {
            Ok(_) => {
                self.state.communities[community].recognized = Some(node);
                self.did(Did::AcceptedWriter {
                    node: self.name(node),
                    community: self.cname(community),
                    at_ms: now(),
                })
            }
            Err(e) => self.not_done(node, community, "accept being a Writer", format!("{e:#}")),
        }
    }

    /// The Writer who resigned asks her node to place another post.
    async fn place_resigned(&mut self, rng: &mut Rng, community: usize) -> Result<()> {
        match self.state.communities[community].resigned.first().copied() {
            Some(writer) if self.here(writer) => {
                self.place(rng, community, false, false, Some(writer)).await
            }
            _ => Ok(()),
        }
    }

    /// `node`'s owner opens a thread placed before her node's horizon.
    async fn open_older(&mut self, rng: &mut Rng, node: usize) -> Result<()> {
        let Some(community) = self.nodes[node].community else {
            return Ok(());
        };
        if !self.here(node) {
            return Ok(());
        }
        let before = now() - 30 * DAY_MS;
        let older: Vec<usize> = (0..self.state.threads.len())
            .filter(|&t| {
                let t = &self.state.threads[t];
                t.community == community
                    && !t.deleted
                    && !t.withdrawn
                    && t.signed_ms.is_some_and(|at| at < before)
            })
            .collect();
        let Some(&thread) = older.get(rng.below(older.len().max(1))) else {
            return Ok(());
        };
        let post = self.state.threads[thread].post;
        let req = ClientRequest::CommunityThreadOpen {
            community: self.state.communities[community].id,
            post,
        };
        match call(&self.node(node), req).await {
            Ok(ClientResponse::CommunityThreadOpened {
                stored,
                not_kept,
                replies,
                recovered,
                reading,
            }) => self.did(Did::OpenedOlder {
                node: self.name(node),
                community: self.cname(community),
                post: post.to_string(),
                stored,
                not_kept,
                part_unkept: false,
                replies,
                recovered,
                missing: reading.missing,
                uncertain: reading.earlier
                    || reading.members_uncertain
                    || reading.newcomers_uncertain,
                more: reading.more,
                at_ms: now(),
            }),
            Ok(other) => self.not_done(node, community, "open a thread", format!("{other:?}")),
            Err(e) => self.not_done(node, community, "open a thread", format!("{e:#}")),
        }
    }

    /// A visitor reads `community` from a node the seed picks and opens
    /// one thread there.
    async fn visit(&mut self, rng: &mut Rng, visitor: usize, community: usize) -> Result<()> {
        let Some(node) = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.info.role == Role::Visitor)
            .map(|(i, _)| i)
            .nth(visitor)
        else {
            return Ok(());
        };
        let active = self.active(community);
        let Some(&from) = active.get(rng.below(active.len().max(1))) else {
            return Ok(());
        };
        let id = self.state.communities[community].id;
        let endpoint = self.nodes[from].peer.media;
        let req = ClientRequest::CommunityVisit {
            community: id,
            from: endpoint,
        };
        let threads = match call(&self.node(node), req).await {
            Ok(ClientResponse::CommunityVisited { threads, .. }) => threads,
            Ok(other) => return self.not_done(node, community, "visit", format!("{other:?}")),
            Err(e) => return self.not_done(node, community, "visit", format!("{e:#}")),
        };
        let mut opened = None;
        let mut replies = 0;
        if !threads.is_empty() {
            let post = threads[rng.below(threads.len())].post;
            let req = ClientRequest::CommunityVisitThread {
                community: id,
                post,
                from: endpoint,
            };
            match call(&self.node(node), req).await {
                Ok(ClientResponse::CommunityVisitedThread { replies: read, .. }) => {
                    opened = Some(post.to_string());
                    replies = read.len();
                }
                Ok(other) => {
                    self.not_done(node, community, "visit a thread", format!("{other:?}"))?;
                }
                Err(e) => self.not_done(node, community, "visit a thread", format!("{e:#}"))?,
            }
        }
        self.did(Did::Visited {
            node: self.name(node),
            community: self.cname(community),
            from: self.name(from),
            threads: threads.len(),
            post: opened,
            replies,
            at_ms: now(),
        })
    }

    /// Takes what a node logged and what left its discussions since the
    /// last time, and writes both.
    fn take(n: &mut Live, last: Vec<osp_node::community::Logged>) -> Result<()> {
        let (count, bytes) = write_events(&mut n.events, &last)?;
        n.today.events += count;
        n.today.event_bytes += bytes;
        n.events.flush()?;
        n.gone.flush()?;
        Ok(())
    }

    fn take_gone(n: &mut Live) -> Result<()> {
        for gone in n.peer.node.take_discussion_gone()? {
            n.gone.put(&gone)?;
            n.today.gone += 1;
        }
        // And what its pulls received, which a restart would lose with
        // the node's other counters.
        n.today.received.add(&n.peer.node.take_pull_received());
        Ok(())
    }

    /// What the node's database did since it was last taken.
    fn take_work(n: &mut Live) {
        let (runs, steps) = n.today.database.get_or_insert_default();
        for (sql, cost) in n.peer.node.take_statements() {
            *runs += cost.runs;
            *steps += cost.steps;
            let all = n.statements.entry(sql).or_default();
            all.runs += cost.runs;
            all.steps += cost.steps;
            all.scanned += cost.scanned;
            all.micros += cost.micros;
            all.replanned += cost.replanned;
        }
    }

    /// Restarts a subscriber's node online picked at random: a round of
    /// its own is begun and cut where it stands, then the node stops in
    /// order and starts again from its home.
    async fn restart(&mut self, rng: &mut Rng) -> Result<()> {
        let online: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| self.nodes[i].community.is_some() && self.here(i))
            .collect();
        let Some(&i) = online.get(rng.below(online.len().max(1))) else {
            return Ok(());
        };
        let cut_after = Duration::from_micros(rng.below(CUT_WITHIN_US) as u64);
        let node = self.node(i);
        let round = tokio::spawn(async move { node.pull_communities().await.map(|_| ()) });
        tokio::time::sleep(cut_after).await;
        round.abort();
        // Cancelled, the task has let go of the node: only the harness
        // holds it now.
        let cut_round = round.await.is_err();
        let mut n = self.nodes.remove(i);
        Self::take_gone(&mut n)?;
        let (peer, last) = n
            .peer
            .restart(self.sim.clone())
            .await
            .with_context(|| format!("restarting {}", n.info.name))?;
        n.peer = peer;
        n.peer.node.count_statements(self.s.count_statements)?;
        if let Some(&bytes) = self.state.rooms.get(&i) {
            n.peer.node.set_community_quota(bytes).await?;
        }
        Self::take(&mut n, last)?;
        n.today.restarts += 1;
        let name = n.info.name.clone();
        // Back in its place: everything names nodes by it.
        self.nodes.insert(i, n);
        self.did(Did::Restarted {
            node: name,
            cut_round,
            at_ms: now(),
        })
    }

    /// The media endpoints of the nodes the harness has off now: away,
    /// or out of their community for good. A pull of one of them stops on
    /// a wait that ran out, and that isn't the machine falling behind.
    fn off(&self) -> HashSet<EndpointId> {
        self.nodes
            .iter()
            .filter(|n| !n.peer.online())
            .map(|n| n.peer.media)
            .collect()
    }

    /// One round on every node online, each in its own task, due at `due`
    /// on the test clock.
    async fn round(&mut self, due: i64) -> Result<()> {
        let began_ms = now();
        let began = Instant::now();
        self.rounds
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let off = self.off();
        if self.s.count_statements {
            // What the harness read since the last round isn't the
            // node's own.
            for n in &self.nodes {
                n.peer.node.take_statements();
            }
        }
        let tasks: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.peer.online())
            .map(|(i, n)| {
                let node = n.peer.node.clone();
                tokio::spawn(async move {
                    let began = Instant::now();
                    let done = node.pull_communities().await;
                    (i, done, began.elapsed())
                })
            })
            .collect();
        let mut finished = Vec::new();
        for t in tasks {
            finished.push(t.await?);
        }
        if self.s.count_statements {
            for n in &mut self.nodes {
                Self::take_work(n);
            }
        }
        self.schedule.put(&ScheduleLine {
            due_ms: due,
            began_ms,
            took_us: began.elapsed().as_micros() as u64,
        })?;
        for (i, done, took) in finished {
            let n = &mut self.nodes[i];
            match done {
                Ok(pulled) => n.today.pulled.add(&pulled, &off),
                Err(e) => debug!("{}'s round: {e:#}", n.info.name),
            }
            let ms = took.as_millis() as u64;
            n.today.rounds += 1;
            n.today.round_ms += ms;
            n.today.round_ms_max = n.today.round_ms_max.max(ms);
            if took > Duration::from_secs(20) {
                warn!("{}'s round took {took:?}", n.info.name);
            }
            if let Ok((all, most)) = n.peer.node.community_pending_stands() {
                let m = &mut n.today.pending_most;
                *m = (m.0.max(all), m.1.max(most));
            }
            if let Some(c) = n.community
                && let (Some(stands), _, _) = n
                    .peer
                    .node
                    .community_discussion_stands(&self.state.communities[c].id)?
            {
                // No horizon lists from the start: the earliest there is.
                let date = |h: Option<i64>| h.unwrap_or(i64::MIN);
                if let Some(before) = n.horizon {
                    match date(stands).cmp(&date(before)) {
                        std::cmp::Ordering::Greater => n.today.horizon_on += 1,
                        std::cmp::Ordering::Less => n.today.horizon_back += 1,
                        std::cmp::Ordering::Equal => {}
                    }
                }
                n.horizon = Some(stands);
            }
        }
        if let Some(h) = &mut self.hostile {
            for (_, mallory) in &h.nodes {
                for asked in mallory.take_asked() {
                    h.asked.put(&asked)?;
                }
            }
        }
        Ok(())
    }

    /// What is due now, done.
    async fn later(&mut self, rng: &mut Rng) -> Result<()> {
        let due: Vec<Later> = {
            let at = now();
            let (due, rest) = std::mem::take(&mut self.state.later)
                .into_iter()
                .partition(|(when, _)| *when <= at);
            self.state.later = rest;
            due.into_iter().map(|(_, what)| what).collect()
        };
        for what in due {
            match what {
                Later::Place {
                    thread,
                    again,
                    until_ms,
                } => self.ask_to_place(thread, again, until_ms).await?,
                Later::Sign { thread } => self.signed(thread).await?,
                Later::Accept { node, until_ms } => self.accept(node, until_ms).await?,
                Later::Recognize { community, tries } => self.recognize(community, tries).await?,
                Later::TakeBack {
                    node,
                    thread,
                    reply,
                } => {
                    let t = self.state.threads[thread].clone();
                    if !self.here(node) {
                        continue;
                    }
                    let req = ClientRequest::CommunityReplyDelete {
                        community: self.state.communities[t.community].id,
                        reply,
                    };
                    match call(&self.node(node), req).await {
                        Ok(_) => self.did(Did::TookBack {
                            node: self.name(node),
                            community: self.cname(t.community),
                            post: t.post.to_string(),
                            reply: reply.to_string(),
                            at_ms: now(),
                        })?,
                        Err(e) => {
                            self.not_done(node, t.community, "take back", format!("{e:#}"))?
                        }
                    }
                }
                Later::Reopen { thread } => self.reopen(thread).await?,
                Later::Back { node } => {
                    self.nodes[node].peer.set_online(true);
                    self.did(Did::Away {
                        node: self.name(node),
                        back: true,
                        at_ms: now(),
                    })?;
                }
            }
        }
        let _ = rng;
        Ok(())
    }

    /// Looks for the placement `thread`'s author's node signed, each hour
    /// until it's there or three days have passed.
    async fn signed(&mut self, thread: usize) -> Result<()> {
        let t = self.state.threads[thread].clone();
        let req = ClientRequest::CommunityPlacements {
            community: self.state.communities[t.community].id,
            post: t.post,
        };
        let newest = match self.node(t.author).handle(req).await {
            ClientResponse::Placements { placements, .. } => placements
                .into_iter()
                .rfind(|p| p.published_ms >= t.asked_ms),
            _ => None,
        };
        match newest {
            Some(p) => {
                // In the register from now: a post deleted before the
                // day's end leaves no placement to read then.
                let author = self.node(t.author);
                self.register.of(&author, &p.placement)?;
                self.state.threads[thread].signed_ms = Some(p.published_ms);
                self.did(Did::Signed {
                    node: self.name(t.author),
                    community: self.cname(t.community),
                    post: t.post.to_string(),
                    placement: p.placement.to_string(),
                    published_ms: p.published_ms,
                    at_ms: now(),
                })
            }
            None if now() < t.asked_ms + 3 * DAY_MS => {
                // Within the round it's signed in while that's soon, then
                // each hour.
                let wait = if now() < t.asked_ms + HOUR_MS {
                    ROUND_MS
                } else {
                    HOUR_MS
                };
                self.state
                    .later
                    .push((now() + wait, Later::Sign { thread }));
                Ok(())
            }
            None => self.not_done(
                t.author,
                t.community,
                "see her placement signed",
                "her node signed none in 3 days".into(),
            ),
        }
    }

    /// Before a round: whether each node's community is behind. A node
    /// that falls behind in a round's pulls tries the room it has at the
    /// start of its next round, so a line taken between the two finds it
    /// behind with room it hasn't tried.
    fn before_round(&mut self) -> Result<()> {
        for n in &mut self.nodes {
            if let Some(c) = n.community {
                n.behind_before = n
                    .peer
                    .node
                    .community_behind(&self.state.communities[c].id)?;
            }
        }
        Ok(())
    }

    /// Each hour: every node's events and what left its discussions, and
    /// its hour's line.
    fn hour(&mut self) -> Result<()> {
        let at = now();
        for n in &mut self.nodes {
            Self::take_gone(n)?;
            let events = n.peer.node.take_standing_events();
            Self::take(n, events)?;
            let mut line = HourLine {
                at_ms: at,
                online: n.peer.online(),
                pending: seen::rows(&n.peer.node, "community_pending"),
                communities: Vec::new(),
            };
            for sub in n.peer.node.community_subscriptions()? {
                let (peers, _) = n.peer.node.community_peers(&sub.community)?;
                let name = self
                    .state
                    .communities
                    .iter()
                    .find(|c| c.id == sub.community)
                    .map_or_else(|| sub.community.to_string(), |c| c.name.clone());
                let (horizon, own_bytes, gives_bytes) =
                    n.peer.node.community_discussion_stands(&sub.community)?;
                line.communities.push(HourSeen {
                    community: name,
                    peers: peers.iter().map(|p| p.to_string()).collect(),
                    behind: n.peer.node.community_behind(&sub.community)?,
                    active: sub.state == SubscriptionState::Active,
                    horizon_ms: horizon.flatten(),
                    records_bytes: n.peer.node.community_record_bytes(&sub.community)?.0,
                    discussion_bytes: n.peer.node.community_discussion_bytes(&sub.community)?,
                    own_bytes,
                    gives_bytes,
                    tried_bytes: n.peer.node.community_room_tried(&sub.community),
                    behind_before: Some(n.behind_before),
                    room_bytes: n.peer.node.community_room_bytes(&sub.community)?,
                });
            }
            n.hours.put(&line)?;
            n.hours.flush()?;
        }
        Ok(())
    }

    /// The day's line of every node: what it holds and shows.
    async fn end_day(&mut self, day: i64) -> Result<()> {
        self.day_line(day, false).await
    }

    /// Each node's line for `day`. `start`: a copy's first, of what each
    /// node held as it began.
    async fn day_line(&mut self, day: i64, start: bool) -> Result<()> {
        let at = now();
        for i in 0..self.nodes.len() {
            let node = self.node(i);
            let mut line = std::mem::take(&mut self.nodes[i].today);
            line.received.add(&node.take_pull_received());
            line.start = start;
            line.day = day;
            line.at_ms = at;
            line.online = self.nodes[i].peer.online();
            line.replies = seen::rows(&node, "community_replies");
            line.tombstones = seen::rows(&node, "community_reply_tombstones");
            line.pending = seen::rows(&node, "community_pending");
            // Two of those tables are the node's own settings, one row
            // each on every node, and say nothing of any community.
            line.community_rows = node
                .community_table_rows()?
                .iter()
                .filter(|(table, _)| table != "community_state" && table != "community_vouching")
                .map(|(_, n)| n)
                .sum();
            let visits = node.visit_cache()?;
            line.visits = (visits.communities, visits.records, visits.bytes);
            line.db_bytes = node.db_bytes(&[])?.0;
            line.home_bytes = dir_bytes(&self.nodes[i].peer.home);
            for sub in node.community_subscriptions()? {
                let Some(c) = self
                    .state
                    .communities
                    .iter()
                    .find(|c| c.id == sub.community)
                    .cloned()
                else {
                    continue;
                };
                let (records_bytes, essential_bytes) = node.community_record_bytes(&c.id)?;
                let mut vouched = BTreeMap::new();
                for (_, subject) in node.community_valid_vouchers(&c.id)? {
                    *vouched.entry(subject).or_insert(0) += 1;
                }
                let (threads, live, deletes_unplaced) =
                    seen::threads_of(&node, &c.id, &mut self.register, &mut self.nodes[i].last)
                        .await?;
                line.communities.push(CommunitySeen {
                    community: c.name,
                    state: format!("{:?}", sub.state).to_lowercase(),
                    problems: sub.problems.clone(),
                    behind: node.community_behind(&c.id)?,
                    records_bytes,
                    essential_bytes,
                    discussion_bytes: node.community_discussion_bytes(&c.id)?,
                    held_bytes: sub.held_bytes,
                    share_bytes: sub.share_bytes,
                    files: sub.files,
                    room_bytes: node.community_room_bytes(&c.id)?,
                    live,
                    deletes_unplaced,
                    vouched,
                    threads,
                });
            }
            self.nodes[i].days.put(&line)?;
            self.nodes[i].days.flush()?;
        }
        self.register.flush()?;
        self.harness.flush()?;
        self.schedule.flush()?;
        Ok(())
    }

    /// The acts of `day`, each with its round, drawn from the seed and
    /// the day alone.
    fn schedule_for(&self, rng: &mut Rng, day: i64) -> Vec<(i64, Act)> {
        let s = &self.s;
        let mut acts = Vec::new();
        // Acts of a day's first round.
        let mut first = Vec::new();
        let mut at =
            |rng: &mut Rng, act: Act| acts.push((rng.below(ROUNDS_A_DAY as usize) as i64, act));
        for (community, talk) in s.talks.iter().enumerate() {
            if day == 0 {
                for _ in 0..s.early {
                    at(
                        rng,
                        Act::Join {
                            community,
                            late: false,
                        },
                    );
                }
            }
            if s.newcomer_days.contains(&day) {
                at(
                    rng,
                    Act::Join {
                        community,
                        late: false,
                    },
                );
            }
            if s.late_day == Some(day) {
                at(
                    rng,
                    Act::Join {
                        community,
                        late: true,
                    },
                );
            }
            for n in 0..talk.posts {
                // Every fifth post is a sponsored subscriber's.
                at(
                    rng,
                    Act::Place {
                        community,
                        file: n < talk.posts_with_file,
                        sponsored: (day as usize * talk.posts + n) % 5 == 4,
                    },
                );
            }
            for _ in 0..talk.replies {
                let crowd = rng.below(1000) < talk.crowd_in_1000;
                at(rng, Act::Reply { community, crowd });
            }
            let newcomers = s.early + s.newcomer_days.len() + usize::from(s.late_day.is_some());
            for newcomer in 0..newcomers {
                for _ in 0..talk.reactions {
                    at(
                        rng,
                        Act::React {
                            community,
                            newcomer,
                        },
                    );
                }
            }
            if talk.delete_days.contains(&day) {
                at(rng, Act::DeletePost { community });
            }
            if talk.withdraw_days.contains(&day) {
                at(rng, Act::Withdraw { community });
            }
            for (close, reopen) in &talk.closings {
                if *close == day {
                    let act = Act::Close {
                        community,
                        reopen_day: *reopen,
                    };
                    // On the first day in its second half: before that
                    // no thread may stand yet.
                    if day == 0 {
                        let half = ROUNDS_A_DAY as usize / 2;
                        first.push(((half + rng.below(half)) as i64, act));
                    } else {
                        at(rng, act);
                    }
                }
            }
            // A founder recognizes a Writer the day before, in its
            // first round, for her to place as one and then resign.
            if s.resign_day.map(|d| (d - 1).max(0)) == Some(day) {
                first.push((0, Act::Recognize { community }));
            }
            // She resigns in the day's first half and asks her node to
            // place another post in its second, and again the day after.
            if s.resign_day == Some(day) {
                let half = ROUNDS_A_DAY as usize / 2;
                first.push((rng.below(half) as i64, Act::Resign { community }));
                first.push((
                    (half + rng.below(half)) as i64,
                    Act::PlaceResigned { community },
                ));
            }
            if s.resign_day == Some(day - 1) {
                at(rng, Act::PlaceResigned { community });
            }
            for visitor in 0..s.visitors {
                at(rng, Act::Visit { visitor, community });
            }
        }
        // Each owner opens an older thread one day a week, from the day
        // the plan gives.
        if s.open_older_from.is_some_and(|from| day >= from) {
            for node in 0..s.talks.len() * s.subscribers() {
                if node as i64 % 7 == day % 7 {
                    at(rng, Act::OpenOlder { node });
                }
            }
        }
        for _ in 0..s.restarts_a_day {
            at(rng, Act::Restart);
        }
        // World C: from its first hostile day every subscriber's node is
        // given Mallory's as a day starts, newcomers since included, and
        // a day's flood is held from its fourth round: its reactions are
        // dated in the minutes before, inside the day.
        if let Some(h) = &s.hostile {
            if h.days.iter().any(|(d, _)| *d <= day) {
                first.push((0, Act::Meet));
            }
            for (_, kind) in h.days.iter().filter(|(d, _)| *d == day) {
                first.push((FLOOD_ROUND, Act::Flood { kind: *kind }));
            }
        }
        first.append(&mut acts);
        // Stable: acts of one round stay in the order drawn.
        first.sort_by_key(|(round, _)| *round);
        first
    }

    async fn act(&mut self, rng: &mut Rng, act: Act) -> Result<()> {
        match act {
            Act::Join { community, late } => self.join(rng, community, late).await,
            Act::Place {
                community,
                file,
                sponsored,
            } => self.place(rng, community, file, sponsored, None).await,
            Act::Reply { community, crowd } => self.text_reply(rng, community, crowd).await,
            Act::React {
                community,
                newcomer,
            } => self.react(rng, community, newcomer).await,
            Act::DeletePost { community } => self.delete_post(community).await,
            Act::Withdraw { community } => self.withdraw(community).await,
            Act::Close {
                community,
                reopen_day,
            } => self.close(community, reopen_day).await,
            Act::Recognize { community } => self.recognize(community, 12).await,
            Act::Resign { community } => self.resign(rng, community).await,
            Act::PlaceResigned { community } => self.place_resigned(rng, community).await,
            Act::OpenOlder { node } => {
                // By its place among the subscribers' nodes.
                let subscriber = (0..self.nodes.len())
                    .filter(|&i| self.nodes[i].community.is_some())
                    .nth(node);
                match subscriber {
                    Some(node) => self.open_older(rng, node).await,
                    None => Ok(()),
                }
            }
            Act::Visit { visitor, community } => self.visit(rng, visitor, community).await,
            Act::Restart => self.restart(rng).await,
            Act::Say { community, crowd } => self.say(rng, community, crowd).await,
            Act::Note { node } => self.note(node),
            Act::Meet => self.meet().await,
            Act::Flood { kind } => self.flood(kind).await,
        }
    }

    async fn run_day(&mut self, day: i64, run_out: &mut Lines) -> Result<()> {
        let day_began = Instant::now();
        let cpu_began = cpu_secs();
        let day_start = self.t0 + day * DAY_MS;
        clock_to(day_start);
        let mut rng = Rng::new(self.s.seed ^ (day as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let acts = self.schedule_for(&mut rng, day);
        let mut next = 0;
        for r in 0..ROUNDS_A_DAY {
            let at = day_start + r * ROUND_MS;
            clock_to(at);
            while let Some(&(due, act)) = acts.get(next) {
                if due > r {
                    break;
                }
                next += 1;
                self.act(&mut rng, act)
                    .await
                    .with_context(|| format!("day {day}, round {r}: {act:?}"))?;
            }
            self.later(&mut rng)
                .await
                .with_context(|| format!("day {day}, round {r}: what was due later"))?;
            clock_to(at + ROUND_MS);
            self.before_round()?;
            self.round(at + ROUND_MS)
                .await
                .with_context(|| format!("day {day}, round {r}: the nodes' round"))?;
            if (r + 1) % ROUNDS_AN_HOUR == 0 {
                self.hour()
                    .with_context(|| format!("day {day}, round {r}: the hour's lines"))?;
            }
        }
        self.end_day(day)
            .await
            .with_context(|| format!("day {day}: the day's lines"))?;
        let (peak, _) = memory();
        let rd = RunDay {
            day,
            wall_secs: day_began.elapsed().as_secs_f64(),
            cpu_secs: cpu_secs() - cpu_began,
            peak_memory: peak,
            nodes: self.nodes.len(),
            online: self.nodes.iter().filter(|n| n.peer.online()).count(),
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
        Ok(())
    }

    fn infos(&self) -> Vec<NodeInfo> {
        self.nodes.iter().map(|n| n.info.clone()).collect()
    }

    /// Every node stops in order, its last events kept.
    async fn stop_all(&mut self) -> Result<Vec<(NodeInfo, Option<usize>, crate::hosting::Parked)>> {
        let mut parked = Vec::new();
        for mut n in std::mem::take(&mut self.nodes) {
            Self::take_gone(&mut n)?;
            let (park, last) = n.peer.park().await?;
            let (count, bytes) = write_events(&mut n.events, &last)?;
            n.today.events += count;
            n.today.event_bytes += bytes;
            n.events.flush()?;
            n.gone.flush()?;
            n.hours.flush()?;
            n.days.flush()?;
            if self.s.count_statements {
                let at = self.dir.join("nodes").join(n.info.name.to_lowercase());
                std::fs::write(
                    at.join("statements.json"),
                    serde_json::to_vec_pretty(&n.statements)?,
                )?;
            }
            self.harness.put(&Did::Stopped {
                node: n.info.name.clone(),
                at_ms: now(),
            })?;
            parked.push((n.info, n.community, park));
        }
        self.harness.flush()?;
        self.schedule.flush()?;
        self.register.flush()?;
        // The judge reads the homes whole: not before they're closed.
        homes_closed(&self.dir.join("homes")).await?;
        Ok(parked)
    }

    /// As `day` starts, the world is kept for copies: every node stops,
    /// the homes are copied with what the harness knows, and every node
    /// starts again from its own home.
    async fn keep(&mut self, day: i64) -> Result<()> {
        let kept = self.dir.join("kept").join(format!("day-{day}"));
        std::fs::create_dir_all(&kept)?;
        // The nodes' files are closed with them and opened again to
        // append: what they wrote so far stays.
        let mut lines = Vec::new();
        for n in &mut self.nodes {
            n.events.flush()?;
            n.gone.flush()?;
            n.hours.flush()?;
            n.days.flush()?;
        }
        let todays: Vec<_> = self
            .nodes
            .iter_mut()
            .map(|n| {
                (
                    std::mem::take(&mut n.today),
                    std::mem::take(&mut n.last),
                    std::mem::take(&mut n.statements),
                )
            })
            .collect();
        let mut live = Vec::new();
        for (i, mut n) in std::mem::take(&mut self.nodes).into_iter().enumerate() {
            Self::take_gone(&mut n)?;
            let (park, last) = n.peer.park().await?;
            write_events(&mut n.events, &last)?;
            n.events.flush()?;
            n.gone.flush()?;
            lines.push((n.events, n.gone, n.hours, n.days));
            live.push((n.info, n.community, park, i));
        }
        // A node's last tasks can hold its database a moment after its
        // shutdown returns: the homes are copied once every one is closed.
        let waited = homes_closed(&self.dir.join("homes")).await?;
        if !waited.is_zero() {
            info!("waited {waited:?} for the nodes' databases to close");
        }
        copy_dir(&self.dir.join("homes"), &kept.join("homes"))?;
        let infos: Vec<NodeInfo> = live.iter().map(|(info, ..)| info.clone()).collect();
        std::fs::write(kept.join("nodes.json"), serde_json::to_vec_pretty(&infos)?)?;
        std::fs::write(kept.join("state.json"), serde_json::to_vec(&self.state)?)?;
        self.register.flush()?;
        std::fs::copy(self.dir.join("records.jsonl"), kept.join("records.jsonl"))?;
        for (
            ((info, community, park, i), (events, gone, hours, days)),
            (today, last, statements),
        ) in live.into_iter().zip(lines).zip(todays)
        {
            let peer = park
                .start(self.sim.clone())
                .await
                .with_context(|| format!("starting {} again", info.name))?;
            peer.node.count_statements(self.s.count_statements)?;
            debug_assert_eq!(i, self.nodes.len());
            self.nodes.push(Live {
                peer,
                info,
                community,
                events,
                gone,
                hours,
                days,
                today,
                last,
                horizon: None,
                behind_before: false,
                statements,
            });
        }
        self.did(Did::Kept { day, at_ms: now() })
    }
}

fn write_meta(dir: &Path, meta: &Meta) -> Result<()> {
    std::fs::write(dir.join("meta.json"), serde_json::to_vec_pretty(meta)?)?;
    Ok(())
}

/// Runs the world `s` sets out and writes its files and its report, which
/// it returns.
pub async fn run(s: &Settings) -> Result<String> {
    ensure!(
        s.founders >= 1 && s.founders + s.writers <= s.founding,
        "a community has a founder, and its founders and Writers are founding members"
    );
    ensure!(
        s.subscribers() <= NAMES.len(),
        "a community has names for {} subscribers",
        NAMES.len()
    );
    ensure!(
        s.keep_days.iter().all(|d| (1..s.days).contains(d)),
        "the world is kept as a day starts, after day 0 and before the run's end"
    );
    let started = Instant::now();
    std::fs::create_dir_all(&s.dir)?;
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = (now() / DAY_MS + 1) * DAY_MS;
    clock_to(t0);
    let register = Register::create(&s.dir.join("records.jsonl"))?;
    let mut w = World::new(s, &s.dir, t0, register)?;
    let mut meta = Meta {
        settings: s.clone(),
        files: FILES,
        t0_ms: t0,
        copy: None,
        copy_from: None,
        commit: std::env::var("OSP_COMMIT").ok(),
        wall_secs: 0,
    };
    write_meta(&s.dir, &meta)?;
    let mut run_out = Lines::create(&s.dir.join("run.jsonl"))?;
    for community in 0..s.talks.len() {
        w.found(community)
            .await
            .with_context(|| format!("founding community {community}"))?;
    }
    for v in 0..s.visitors {
        w.start(&format!("Lee-{}", v + 1), None, Role::Visitor)
            .await
            .context("starting a visitor's node")?;
    }
    w.hostile_start()
        .await
        .context("starting Mallory's nodes")?;
    std::fs::write(
        s.dir.join("nodes.json"),
        serde_json::to_vec_pretty(&w.infos())?,
    )?;
    for day in 0..s.days {
        if s.keep_days.contains(&day) {
            clock_to(t0 + day * DAY_MS);
            w.keep(day)
                .await
                .with_context(|| format!("keeping the world as day {day} starts"))?;
        }
        w.run_day(day, &mut run_out).await?;
        std::fs::write(
            s.dir.join("nodes.json"),
            serde_json::to_vec_pretty(&w.infos())?,
        )?;
    }
    let parked = w.stop_all().await.context("stopping every node")?;
    if let Some(mut h) = w.hostile.take() {
        h.asked.flush()?;
        h.listed.flush()?;
        for (router, _) in h.nodes {
            router.shutdown().await.ok();
        }
    }
    let infos: Vec<NodeInfo> = parked.iter().map(|(info, ..)| info.clone()).collect();
    std::fs::write(s.dir.join("nodes.json"), serde_json::to_vec_pretty(&infos)?)?;
    meta.wall_secs = started.elapsed().as_secs();
    write_meta(&s.dir, &meta)?;
    let report = marks::report(&s.dir).context("judging the run")?;
    std::fs::write(s.dir.join("report.md"), &report)?;
    Ok(report)
}

/// Runs a copy of the world at `from`, as it was kept at `day`'s start,
/// for `days` days under `dir`, with `change`. The copy takes the acts
/// the world's schedule gives those days.
pub async fn run_copy(
    from: &Path,
    day: i64,
    change: Change,
    days: i64,
    dir: &Path,
) -> Result<String> {
    let started = Instant::now();
    let kept = from.join("kept").join(format!("day-{day}"));
    ensure!(
        kept.join("state.json").exists(),
        "{} wasn't kept at day {day}",
        from.display()
    );
    let from_meta: Meta = serde_json::from_slice(&std::fs::read(from.join("meta.json"))?)?;
    let mut s = Settings {
        dir: dir.to_path_buf(),
        keep_days: Vec::new(),
        ..from_meta.settings.clone()
    };
    s.days = day + days;
    std::fs::create_dir_all(dir)?;
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = from_meta.t0_ms;
    clock_to(t0 + day * DAY_MS);
    copy_dir(&kept.join("homes"), &dir.join("homes"))?;
    let register = Register::continued(&kept.join("records.jsonl"), &dir.join("records.jsonl"))?;
    let mut w = World::new(&s, dir, t0, register)?;
    w.state = serde_json::from_slice(&std::fs::read(kept.join("state.json"))?)?;
    let infos: Vec<NodeInfo> = serde_json::from_slice(&std::fs::read(kept.join("nodes.json"))?)?;
    for info in infos {
        let home = dir.join("homes").join(info.name.to_lowercase());
        let peer = Peer::open(home, &w.net, &info.name, w.sim.clone())
            .await
            .with_context(|| format!("starting the copy of {}", info.name))?;
        let community = w
            .state
            .communities
            .iter()
            .position(|c| c.name == info.community);
        let (events, gone, hours, days) = World::lines_of(dir, &info.name)?;
        peer.node.count_statements(s.count_statements)?;
        w.nodes.push(Live {
            peer,
            info,
            community,
            events,
            gone,
            hours,
            days,
            today: DayLine::default(),
            last: HashMap::new(),
            horizon: None,
            behind_before: false,
            statements: BTreeMap::new(),
        });
    }
    let mut meta = Meta {
        settings: s.clone(),
        files: FILES,
        t0_ms: t0,
        copy: Some(CopyOf {
            from_day: day,
            days,
            change,
        }),
        copy_from: Some(std::fs::canonicalize(from).unwrap_or_else(|_| from.to_path_buf())),
        commit: std::env::var("OSP_COMMIT").ok(),
        wall_secs: 0,
    };
    write_meta(dir, &meta)?;
    std::fs::write(
        dir.join("nodes.json"),
        serde_json::to_vec_pretty(&w.infos())?,
    )?;
    took_over(from, t0 + day * DAY_MS, dir)?;
    // What each node held as the copy began, before anything changes.
    w.day_line(day - 1, true).await?;
    let mut rng = Rng::new(s.seed ^ 0x636f_7079 ^ day as u64);
    w.change(&mut rng, change).await?;
    let mut run_out = Lines::create(&dir.join("run.jsonl"))?;
    for d in day..day + days {
        w.run_day(d, &mut run_out).await?;
    }
    let parked = w.stop_all().await?;
    let infos: Vec<NodeInfo> = parked.iter().map(|(info, ..)| info.clone()).collect();
    std::fs::write(dir.join("nodes.json"), serde_json::to_vec_pretty(&infos)?)?;
    meta.wall_secs = started.elapsed().as_secs();
    write_meta(dir, &meta)?;
    let report = marks::report(dir)?;
    std::fs::write(dir.join("report.md"), &report)?;
    Ok(report)
}

/// What a copy takes over of its world's earlier days, for its judge:
/// the replies their authors took back, the posts their authors deleted
/// and the Writers who resigned before `start_ms`, as the world's own
/// `harness.jsonl` has them (and what that world, a copy itself, took
/// over). Written as `before.jsonl`; the copy's `harness.jsonl` holds
/// its own days only, and without these a copy's report reads a reply
/// taken back before its day as one no node holds.
fn took_over(from: &Path, start_ms: i64, dir: &Path) -> Result<()> {
    let mut out = Lines::create(&dir.join(BEFORE))?;
    for file in [BEFORE, "harness.jsonl"] {
        let path = from.join(file);
        if !path.exists() {
            continue;
        }
        for did in crate::standing::read_lines::<Did>(&path)? {
            let at_ms = match &did {
                Did::TookBack { at_ms, .. }
                | Did::DeletedPost { at_ms, .. }
                | Did::Resigned { at_ms, .. } => *at_ms,
                _ => continue,
            };
            if at_ms < start_ms {
                out.put(&did)?;
            }
        }
    }
    out.flush()
}

/// What a round costs one node, by its phases, on the home a run left:
/// a measurement beside a run, not a part of one. `home` is a **copy** of
/// the node's home, since a node started there writes to it. The clock is
/// put at `at_ms`, the test time the home was left at, and moves a round
/// on for each round. No other node is on the network, so the node's
/// pulls find nobody: what is told is the work a round does on what the
/// node itself holds, which is the part that grew with the talk held in
/// the exploratory round. The first round after the start isn't counted.
pub async fn round_phases(home: &Path, at_ms: i64, rounds: usize) -> Result<String> {
    use std::fmt::Write as _;
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    clock_to(at_ms);
    let net = SimNet::new(1);
    let sim = SimSettings {
        community_disk_floor: 0,
        own_community_rounds: false,
        ..SimSettings::default()
    };
    let name = home
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let peer = Peer::open(home.to_path_buf(), &net, &name, sim)
        .await
        .with_context(|| format!("starting a node at {}", home.display()))?;
    let _ = peer.node.pull_communities().await;
    let before = peer.node.community_diag().phases;
    let began = Instant::now();
    for round in 1..=rounds {
        clock_to(at_ms + round as i64 * ROUND_MS);
        let _ = peer.node.pull_communities().await;
    }
    let wall = began.elapsed();
    let after = peer.node.community_diag().phases;
    // The same rounds again with SQLite counting each statement: apart
    // from the timed ones, since the counting itself costs time.
    peer.node.count_statements(true)?;
    for round in 1..=rounds {
        clock_to(at_ms + (rounds + round) as i64 * ROUND_MS);
        let _ = peer.node.pull_communities().await;
    }
    let mut statements: Vec<_> = peer.node.take_statements().into_iter().collect();
    peer.node.count_statements(false)?;
    statements.sort_by_key(|(_, cost)| std::cmp::Reverse(cost.micros));
    peer.shutdown().await?;
    osp_proto::clock::reset();
    let mut out = format!(
        "{name}: {rounds} rounds alone, {:.1} s\n\n| Phase | Times | Mean, ms | Longest, ms |\n| --- | --- | --- | --- |\n",
        wall.as_secs_f64()
    );
    let phases = [
        (
            "Expire: waiting records and files let go",
            before.expire,
            after.expire,
        ),
        ("Fit the room", before.fit_room, after.fit_room),
        (
            "Forget quiet peers, authors with no post",
            before.forget_quiet,
            after.forget_quiet,
        ),
        (
            "Pull from peers (nobody answers here)",
            before.pull_places,
            after.pull_places,
        ),
        (
            "Survey of copies",
            before.survey_copies,
            after.survey_copies,
        ),
        (
            "Standing: walks, standing, rejoining",
            before.standing,
            after.standing,
        ),
        (
            "Owner: vouches, withdrawals, the budget",
            before.owner,
            after.owner,
        ),
        ("Fetch files", before.fetch_files, after.fetch_files),
        ("Releases", before.releases, after.releases),
        ("The whole round", before.round, after.round),
    ];
    for (what, before, after) in phases {
        let times = after.count - before.count;
        let mean = (after.micros - before.micros) as f64 / times.max(1) as f64 / 1000.0;
        writeln!(
            out,
            "| {what} | {times} | {mean:.1} | {:.1} |",
            after.max_micros as f64 / 1000.0
        )?;
    }
    let all: u64 = statements.iter().map(|(_, cost)| cost.micros).sum();
    write!(
        out,
        "\nThe statements that took the most of SQLite's time, over {rounds} more rounds ({:.1} ms a round in all {} statements):\n\n| Statement | Runs a round | Mean, ms a round | Engine steps a round | Rows read without an index, a round |\n| --- | --- | --- | --- | --- |\n",
        all as f64 / rounds.max(1) as f64 / 1000.0,
        statements.len()
    )?;
    let per = rounds.max(1) as f64;
    for (sql, cost) in statements.iter().take(8) {
        let text: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = text.chars().take(150).collect();
        writeln!(
            out,
            "| `{}` | {:.1} | {:.2} | {:.0} | {:.0} |",
            text.replace('|', "\\|"),
            cost.runs as f64 / per,
            cost.micros as f64 / per / 1000.0,
            cost.steps as f64 / per,
            cost.scanned as f64 / per
        )?;
    }
    Ok(out)
}

/// How many of a community's nodes the copy that loses a fifth takes
/// out: a fifth, and the next whole node where that isn't one. World A's
/// communities have 24, and the plan has 5 of each go.
fn fifth_of(nodes: usize) -> usize {
    nodes.div_ceil(5)
}

impl World {
    /// What a copy changes, as it starts.
    async fn change(&mut self, rng: &mut Rng, change: Change) -> Result<()> {
        match change {
            Change::FoundersOff => {
                for community in 0..self.state.communities.len() {
                    self.carried_delete(community).await?;
                }
                let founders: Vec<usize> = (0..self.nodes.len())
                    .filter(|&i| self.nodes[i].info.role == Role::Founder)
                    .collect();
                for node in founders {
                    self.nodes[node].peer.set_online(false);
                    let back = now() + self.s.founders_off_hours * HOUR_MS;
                    self.state.later.push((back, Later::Back { node }));
                    self.did(Did::Away {
                        node: self.name(node),
                        back: false,
                        at_ms: now(),
                    })?;
                }
            }
            Change::FifthGone => {
                for community in 0..self.state.communities.len() {
                    let c = self.state.communities[community].clone();
                    let mut others: Vec<usize> = c
                        .members
                        .iter()
                        .copied()
                        .filter(|m| self.nodes[*m].info.role != Role::Founder)
                        .collect();
                    rng.shuffle(&mut others);
                    for &node in others.iter().take(fifth_of(c.members.len())) {
                        let req = ClientRequest::CommunityUnsubscribe { community: c.id };
                        if let Err(e) = call(&self.node(node), req).await {
                            self.not_done(node, community, "unsubscribe", format!("{e:#}"))?;
                        }
                        self.nodes[node].peer.set_online(false);
                        self.state.left.push(node);
                        self.did(Did::Left {
                            node: self.name(node),
                            community: c.name.clone(),
                            at_ms: now(),
                        })?;
                    }
                }
            }
            Change::LittleRoom => {
                for node in 0..self.nodes.len() {
                    let Some(community) = self.nodes[node].community else {
                        continue;
                    };
                    let id = self.state.communities[community].id;
                    let (all, _) = self.node(node).community_record_bytes(&id)?;
                    let talk = self.node(node).community_discussion_bytes(&id)?;
                    // The talk held is three times discussion's half,
                    // which is half of what the community has left after
                    // its other records: room for those and two thirds of
                    // the talk.
                    let bytes = all.saturating_sub(talk) + talk * 2 / 3;
                    self.node(node).set_community_quota(bytes).await?;
                    self.state.rooms.insert(node, bytes);
                    self.did(Did::Room {
                        node: self.name(node),
                        bytes,
                        at_ms: now(),
                    })?;
                }
                // One post's file is then wanted by every node.
                for community in 0..self.state.communities.len() {
                    self.place(rng, community, true, false, None).await?;
                }
            }
        }
        Ok(())
    }

    /// Before the founders' nodes go off: a subscriber no record names
    /// follows Alice outside the community, Alice deletes a post of hers
    /// from her profile, and the follower's node has her delete before
    /// Alice's node has a round in the community. It carries the delete
    /// there.
    async fn carried_delete(&mut self, community: usize) -> Result<()> {
        let c = self.state.communities[community].clone();
        let alice = c.members[0];
        let Some(&carrier) = c
            .members
            .iter()
            .find(|m| self.nodes[**m].info.role == Role::Newcomer && self.here(**m))
        else {
            return self.not_done(
                alice,
                community,
                "have a delete carried",
                "no newcomer online".into(),
            );
        };
        // A post of Alice's that stands; she writes and places none for
        // this, so there may be none.
        let Some(thread) = (0..self.state.threads.len()).rev().find(|&t| {
            let t = &self.state.threads[t];
            t.community == community
                && t.author == alice
                && !t.deleted
                && !t.withdrawn
                && t.signed_ms.is_some()
        }) else {
            return self.not_done(
                alice,
                community,
                "have a delete carried",
                "no post of hers stands".into(),
            );
        };
        let post = self.state.threads[thread].post;
        let ClientResponse::Ticket { ticket } =
            call(&self.node(alice), ClientRequest::Invite).await?
        else {
            bail!("no ticket from {}", self.name(alice));
        };
        call(&self.node(carrier), ClientRequest::Follow { ticket }).await?;
        call(&self.node(carrier), ClientRequest::Sync).await?;
        call(&self.node(alice), ClientRequest::Delete { id: post }).await?;
        call(&self.node(carrier), ClientRequest::Sync).await?;
        self.state.threads[thread].deleted = true;
        self.did(Did::DeletedPost {
            node: self.name(alice),
            post: post.to_string(),
            at_ms: now(),
        })
    }
}

/// A picture for post `index` of the run seeded `seed` that no other post
/// shares, which a node's image coding turns into a file of about `bytes`
/// bytes: noise, which that coding (WebP at quality 80) keeps at about 0.69
/// bytes a pixel, up to the 2048 pixels a side it allows. A post's file
/// has to be something a node can read as media (it runs ffmpeg on it, as
/// for a person's photo), so the worlds can't post arbitrary bytes.
pub fn picture(seed: u64, index: usize, bytes: usize) -> Vec<u8> {
    let side = ((bytes as f64 / 0.69).sqrt().round() as usize).clamp(16, 2048);
    let mut out = format!("P6\n{side} {side}\n255\n").into_bytes();
    out.extend(file_bytes(seed, index, side * side * 3));
    out
}

/// What world D lays over stage 4.6's world (`hosting::growth`).
#[derive(Debug, Clone)]
pub struct OverSettings {
    /// A directory for the talk's files, apart from the other world's.
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    /// False for the control: nobody replies, and each subscriber
    /// writes one text note, on the first day that starts with her
    /// there a member. A node refuses a note from anyone who isn't one.
    /// Both runs have the same text posts placed: as many, in the same
    /// rounds, of the same sizes.
    pub talk: bool,
    /// How many of the other world's nodes its founding record names,
    /// Alice the first.
    pub founding: usize,
    /// Where the other world's nodes hand over each record they store,
    /// from their start (`SimSettings::stored_records`): for this one's
    /// register.
    pub stored: Arc<StoredRecords>,
}

/// Text posts placed a day, in world D's run with talk for its replies
/// to answer and in its control the same, and replies a day for each
/// subscriber there: 300 for each 100.
const OVER_POSTS: usize = 4;
const OVER_REPLIES_EACH: usize = 3;

/// A community's talk on the nodes of another world (world D). The other
/// world starts the nodes, runs their rounds and stops them, and goes on
/// as it would without this: its files, its marks and its report are its
/// own. This asks the nodes for what a community's people do (a few text
/// posts placed a day, and replies and reactions from every subscriber)
/// and writes the files the worlds of threads are judged from.
pub struct Over {
    w: World,
    talk: bool,
    acts: Vec<(i64, Act)>,
    next: usize,
    rng: Rng,
    /// What the placed posts are drawn from, and nothing else: the run
    /// with talk and its control draw the same ones, whatever else
    /// either does.
    places: Rng,
    /// How many of the other world's files are written down (`filed`).
    filed: usize,
    meta: Meta,
    started: Instant,
}

impl Over {
    /// Begins where the other world's first hour does: day 0 starts now
    /// on the test clock. `community` is the one it founded, as `name`.
    pub fn new(s: &OverSettings, community: CommunityId, name: &str) -> Result<Over> {
        std::fs::create_dir_all(&s.dir)?;
        let t0 = now();
        let mut talk = Talk::film(s.days);
        talk.name = name.into();
        talk.posts = OVER_POSTS;
        talk.posts_with_file = 0;
        talk.replies = 0;
        talk.reactions = 0;
        talk.delete_days.clear();
        talk.withdraw_days.clear();
        talk.closings.clear();
        let settings = Settings {
            dir: s.dir.clone(),
            seed: s.seed,
            days: s.days,
            talks: vec![talk],
            founding: s.founding,
            founders: 1,
            writers: 0,
            early: 0,
            newcomer_days: Vec::new(),
            late_day: None,
            restarts_a_day: 0,
            visitors: 0,
            open_older_from: None,
            resign_day: None,
            founders_off_hours: 0,
            file_bytes: 0,
            quota_mb: 0,
            keep_days: Vec::new(),
            hostile: None,
            count_statements: false,
        };
        let register = Register::fed_by(&s.dir.join("records.jsonl"), s.stored.clone())?;
        let mut w = World::new(&settings, &s.dir, t0, register)?;
        w.state.communities.push(Com {
            name: name.into(),
            id: community,
            members: Vec::new(),
            resigned: Vec::new(),
            recognized: None,
        });
        let meta = Meta {
            settings,
            files: FILES,
            t0_ms: t0,
            copy: None,
            copy_from: None,
            commit: std::env::var("OSP_COMMIT").ok(),
            wall_secs: 0,
        };
        write_meta(&s.dir, &meta)?;
        Ok(Over {
            w,
            talk: s.talk,
            acts: Vec::new(),
            next: 0,
            rng: Rng::new(s.seed ^ 0x6f76_6572),
            places: Rng::new(s.seed ^ 0x706c_6163),
            filed: 0,
            meta,
            started: Instant::now(),
        })
    }

    /// How many of the other world's nodes this knows.
    pub fn len(&self) -> usize {
        self.w.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.w.nodes.is_empty()
    }

    /// The other world's next node, by a handle it lends
    /// (`Peer::lend`), in the order it numbers them: Alice the first.
    pub fn add(&mut self, peer: Peer, role: Role) -> Result<()> {
        let node = self.w.add(peer, Some(0), role)?;
        self.w.state.communities[0].members.push(node);
        std::fs::write(
            self.w.dir.join("nodes.json"),
            serde_json::to_vec_pretty(&self.w.infos())?,
        )?;
        Ok(())
    }

    /// The files the other world's authors have posted so far, all of them
    /// each time: each is written down once, with whose it is. The judge
    /// of credited work establishes a file by it, and knows by it a file
    /// that its own author served.
    pub fn files(&mut self, files: &[crate::hosting::growth::File]) -> Result<()> {
        for file in files.iter().skip(self.filed) {
            let node = self.w.name(file.author);
            self.w.did(Did::Filed {
                node,
                blob: file.blob.to_string(),
                at_ms: file.posted_ms,
            })?;
        }
        self.filed = self.filed.max(files.len());
        Ok(())
    }

    /// What is due at `round` of `day`, done: before the other world
    /// runs that round's pulls, with the clock at the round's start.
    pub async fn round(&mut self, day: i64, round: i64) -> Result<()> {
        self.w.before_round()?;
        if round == 0 {
            self.plan(day);
        }
        while let Some(&(due, act)) = self.acts.get(self.next) {
            if due > round {
                break;
            }
            self.next += 1;
            let rng = match act {
                Act::Place { .. } => &mut self.places,
                _ => &mut self.rng,
            };
            self.w.act(rng, act).await?;
        }
        self.w.later(&mut self.rng).await
    }

    /// The day's acts, drawn from the seed and the day.
    fn plan(&mut self, day: i64) {
        let mut rng = Rng::new(
            self.meta.settings.seed ^ (day as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        );
        let mut acts: Vec<(i64, Act)> = Vec::new();
        let mut at = |rng: &mut Rng, act: Act| {
            acts.push((rng.below(ROUNDS_A_DAY as usize) as i64, act));
        };
        // The day's text posts, placed: the first draws of the day in
        // both runs, so the control's are in the rounds the talk's are.
        let talk = &self.meta.settings.talks[0];
        for _ in 0..talk.posts {
            at(
                &mut rng,
                Act::Place {
                    community: 0,
                    file: false,
                    sponsored: false,
                },
            );
        }
        if self.talk {
            // Three a day for each subscriber there as the day starts.
            for _ in 0..OVER_REPLIES_EACH * self.w.nodes.len() {
                let crowd = rng.below(1000) < talk.crowd_in_1000;
                at(
                    &mut rng,
                    Act::Say {
                        community: 0,
                        crowd,
                    },
                );
            }
        } else {
            // Each subscriber's one note, on the first day that starts
            // with her there a member: her node refuses a note from
            // anyone else, and she tries again the next day.
            for node in 0..self.w.nodes.len() {
                let round = rng.below(ROUNDS_A_DAY as usize) as i64;
                if !self.w.noted.contains(&node) {
                    acts.push((round, Act::Note { node }));
                }
            }
        }
        acts.sort_by_key(|a| a.0);
        self.acts = acts;
        self.next = 0;
    }

    /// What a node's pull of this round did, as the other world ran it.
    pub fn pulled(
        &mut self,
        name: &str,
        done: &Result<osp_node::community::Pulled>,
        took: Duration,
    ) {
        let off = self.w.off();
        let Some(n) = self.w.nodes.iter_mut().find(|n| n.info.name == name) else {
            return;
        };
        if let Ok(pulled) = done {
            n.today.pulled.add(pulled, &off);
        }
        let ms = took.as_millis() as u64;
        n.today.rounds += 1;
        n.today.round_ms += ms;
        n.today.round_ms_max = n.today.round_ms_max.max(ms);
    }

    /// The hour's end: every node's events and its hour's line.
    pub fn hour(&mut self) -> Result<()> {
        self.w.hour()
    }

    /// The day's end: every node's line.
    pub async fn end_day(&mut self, day: i64) -> Result<()> {
        self.w.end_day(day).await
    }

    /// The run's end, before the other world stops its nodes: what each
    /// logged so far is written, and the handles lent go. The other world
    /// then stops each node and hands its last events to what this
    /// returns.
    pub fn end(mut self) -> Result<Ending> {
        for n in &mut self.w.nodes {
            World::take_gone(n)?;
            let events = n.peer.node.take_standing_events();
            World::take(n, events)?;
            n.hours.flush()?;
            n.days.flush()?;
        }
        self.w.register.flush()?;
        self.w.harness.flush()?;
        std::fs::write(
            self.w.dir.join("nodes.json"),
            serde_json::to_vec_pretty(&self.w.infos())?,
        )?;
        std::fs::remove_dir_all(&self.w.scratch).ok();
        self.meta.wall_secs = self.started.elapsed().as_secs();
        Ok(Ending {
            dir: self.w.dir.clone(),
            meta: self.meta,
            register: self.w.register,
            logs: self
                .w
                .nodes
                .into_iter()
                .map(|n| (n.info.name, n.events))
                .collect(),
        })
    }
}

/// World D's talk once its handles on the nodes are gone: the other
/// world stops each node and hands over the events it logged last.
pub struct Ending {
    dir: PathBuf,
    meta: Meta,
    /// Takes what a node stored between the last hour and its stop.
    register: Register,
    logs: Vec<(String, Lines)>,
}

impl Ending {
    /// The events `name`'s node logged as it stopped
    /// (`Peer::shutdown_taking_events`).
    pub fn last(&mut self, name: &str, events: &[osp_node::community::Logged]) -> Result<()> {
        if let Some((_, log)) = self.logs.iter_mut().find(|(n, _)| n == name) {
            write_events(log, events)?;
            log.flush()?;
        }
        Ok(())
    }

    /// The talk's report, written beside its files.
    pub fn report(mut self) -> Result<String> {
        self.register.flush()?;
        write_meta(&self.dir, &self.meta)?;
        drop(self.logs);
        let report = marks::report(&self.dir)?;
        std::fs::write(self.dir.join("report.md"), &report)?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::fifth_of;

    /// The plan's copy loses five of a community's 24 nodes: a fifth is
    /// 4.8, and four would be a sixth.
    #[test]
    fn a_fifth_of_a_community_is_the_next_whole_node() {
        assert_eq!(fifth_of(24), 5);
        assert_eq!(fifth_of(25), 5);
        assert_eq!(fifth_of(26), 6);
        assert_eq!(fifth_of(20), 4);
        assert_eq!(fifth_of(6), 2);
        assert_eq!(fifth_of(1), 1);
        assert_eq!(fifth_of(0), 0);
    }
}
