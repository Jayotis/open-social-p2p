//! Part 1 of the measured run of standing (`docs/testing/p12-standing.md`,
//! "Part 1: a quiet community and a busy one"): two communities of 20
//! members, each on a node of its own, for 120 days.
//!
//! - **Philosophy**, quiet: 4 text posts a day of 200 bytes to 4 KiB, each
//!   by a member picked at random.
//! - **Film**, busy: the same, and 6 posts a day with a 2 MiB file.
//!
//! The posts are fixture notes, the only post kind built, and every node
//! takes a fixture note only from the founding record's members. So the
//! author is a founding member online picked at random: newcomers fetch and
//! serve what others wrote, and write nothing.
//!
//! Each is founded at day 0 with 14 founding members, by its first
//! (Alice), whose node makes the fixture founding; the others subscribe
//! through her node. 6 newcomers join, one each on days 10, 25, 40, 55, 70
//! and 85, at a random time of the day, through a member online picked at
//! random. Each member's community budget holds about 30 days of its
//! community's files. Each day, 10% of each community's members picked at
//! random go away for 6 to 48 hours. Every node online runs a round each 3
//! minutes of test clock, each in its own task.
//!
//! The harness posts on its schedule and does nothing else to make work:
//! what's credited comes of members' nodes fetching what they lack.
//! Day 0 starts at a UTC midnight, so the harness's days are the days work
//! is credited on.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use osp_node::{SimSettings, community::CommunityDiag, simnet::SimNet};
use osp_proto::{
    community::CommunityId,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::{
    DayLine, Happened, Lines, NodeInfo, RunDay, check_stream, is_member, read_lines, scope_of,
    write_events,
};
use crate::hosting::{
    DAY_MS, HOUR_MS, NETWORK_WAIT, Peer, ROUND_MS, call, clock_to, cpu_secs, dir_bytes, file_bytes,
    import, memory, quantile, show,
};
use crate::month::rng::Rng;

const ROUNDS_A_DAY: i64 = DAY_MS / ROUND_MS;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;
/// Each day, this share of each community's members goes away.
const AWAY_SHARE: f64 = 0.10;
/// Text of a post: 200 bytes to 4 KiB.
const TEXT_BYTES: (usize, usize) = (200, 4096);
/// Days of files a member's community budget holds.
const BUDGET_DAYS: u64 = 30;
/// Room in every budget for the records.
const RECORDS_MB: u64 = 40;

/// A community of the part, and its daily load.
#[derive(Debug, Clone, Copy)]
pub struct Load {
    pub name: &'static str,
    pub text_posts: usize,
    pub file_posts: usize,
}

pub const PHILOSOPHY: Load = Load {
    name: "Philosophy",
    text_posts: 4,
    file_posts: 0,
};
pub const FILM: Load = Load {
    name: "Film",
    text_posts: 4,
    file_posts: 6,
};

impl Load {
    /// A member's community budget: about 30 days of the files, and room
    /// for the records.
    fn quota_mb(&self, file_bytes: usize) -> u64 {
        let files = BUDGET_DAYS * self.file_posts as u64 * file_bytes as u64;
        files.div_ceil(1 << 20) + RECORDS_MB
    }

    fn name_of(&self, i: usize) -> String {
        if i == 0 {
            format!("{}-Alice", self.name)
        } else {
            format!("{}-{i:02}", self.name)
        }
    }
}

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    /// Founding members of each community, Alice among them.
    pub founders: usize,
    /// The day each newcomer joins, in each community.
    pub newcomer_days: Vec<i64>,
    pub file_bytes: usize,
}

impl Settings {
    /// The part as written: 120 days, 14 founders, 6 newcomers, 2 MiB
    /// files.
    pub fn new(dir: PathBuf, seed: u64) -> Self {
        Self {
            dir,
            seed,
            days: 120,
            founders: 14,
            newcomer_days: vec![10, 25, 40, 55, 70, 85],
            file_bytes: 2 << 20,
        }
    }
}

/// The run's settings, as `meta.json` keeps them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub part: u32,
    pub seed: u64,
    pub days: i64,
    pub founders: usize,
    pub newcomer_days: Vec<i64>,
    pub file_bytes: usize,
    /// The test clock at day 0's start, a UTC midnight.
    pub t0_ms: i64,
    /// The commit the run was built from, if `OSP_COMMIT` said.
    pub commit: Option<String>,
    pub wall_secs: u64,
}

struct Member {
    peer: Peer,
    community: usize,
    info: NodeInfo,
    events: Lines,
    days: Lines,
    /// Back at this test time, while away.
    away_until: Option<i64>,
    today: DayLine,
    diag_at: CommunityDiag,
}

struct Community {
    load: Load,
    id: CommunityId,
    quota_mb: u64,
    members: Vec<usize>,
    /// Newcomers joined so far.
    newcomers: usize,
}

/// What the harness does at a round of the day.
#[derive(Debug, Clone, Copy)]
enum Act {
    Post { community: usize, file: bool },
    Join { community: usize },
}

struct World {
    members: Vec<Member>,
    communities: Vec<Community>,
    harness: Lines,
    homes: PathBuf,
    scratch: PathBuf,
    net: SimNet,
    settings: SimSettings,
    files: usize,
}

impl World {
    /// Starts member `i` of `community`'s node, with its logs.
    async fn start(
        &mut self,
        dir: &Path,
        load: Load,
        community: usize,
        i: usize,
        founder: bool,
        quota_mb: u64,
    ) -> Result<usize> {
        let name = load.name_of(i);
        let peer = Peer::start(
            &self.homes,
            &self.net,
            &name,
            quota_mb,
            self.settings.clone(),
        )
        .await
        .with_context(|| format!("starting {name}"))?;
        let nodes = dir.join("nodes").join(name.to_lowercase());
        let info = NodeInfo {
            name: name.clone(),
            community: load.name.into(),
            identity: peer.node.identity().to_string(),
            media: peer.media.to_string(),
            founder,
            joined_ms: osp_proto::clock::now_ms(),
        };
        self.members.push(Member {
            peer,
            community,
            info,
            events: Lines::create(&nodes.join("events.jsonl"))?,
            days: Lines::create(&nodes.join("days.jsonl"))?,
            away_until: None,
            today: DayLine::default(),
            diag_at: CommunityDiag::default(),
        });
        Ok(self.members.len() - 1)
    }

    fn log(&mut self, what: Happened) -> Result<()> {
        self.harness.put(&what)?;
        Ok(())
    }

    /// Members of `community` online whose subscription is active, only
    /// its founders if `founders`.
    fn active(&self, community: usize, founders: bool) -> Vec<usize> {
        let id = self.communities[community].id;
        self.communities[community]
            .members
            .iter()
            .copied()
            .filter(|&m| {
                let m = &self.members[m];
                m.peer.online()
                    && (m.info.founder || !founders)
                    && m.peer.node.community_subscriptions().is_ok_and(|subs| {
                        subs.iter()
                            .any(|s| s.community == id && s.state == SubscriptionState::Active)
                    })
            })
            .collect()
    }

    /// A member online picked at random posts in `community`, with a new
    /// file if `file`.
    async fn post(
        &mut self,
        rng: &mut Rng,
        community: usize,
        file: bool,
        s: &Settings,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let text_bytes = TEXT_BYTES.0 + rng.below(TEXT_BYTES.1 - TEXT_BYTES.0 + 1);
        let c = &self.communities[community];
        let (id, cname) = (c.id, c.load.name.to_string());
        let authors = self.active(community, true);
        if authors.is_empty() {
            return self.log(Happened::NotPosted {
                node: String::new(),
                community: cname,
                why: "no founding member online".into(),
                at_ms: now,
            });
        }
        let m = authors[rng.below(authors.len())];
        let name = self.members[m].info.name.clone();
        let mut text = format!("{name}, post {} at {now}: ", self.files);
        while text.len() < text_bytes {
            text.push_str("lorem ipsum ");
        }
        text.truncate(text_bytes);
        let node = self.members[m].peer.node.clone();
        let mut media = Vec::new();
        let mut file_named = None;
        if file {
            let bytes = file_bytes(s.seed, self.files, s.file_bytes);
            let f = import(
                &node,
                &id,
                &self.scratch,
                &format!("f{}", self.files),
                &bytes,
            )
            .await?;
            file_named = Some((f.blob.to_string(), s.file_bytes));
            media.push(f);
        }
        self.files += 1;
        match node.post_community_note(&id, &text, media) {
            Ok(obj) => self.log(Happened::Posted {
                node: name,
                community: cname,
                id: obj.to_string(),
                text_bytes,
                file: file_named,
                at_ms: now,
            }),
            Err(e) => {
                warn!("{name} didn't post: {e:#}");
                self.log(Happened::NotPosted {
                    node: name,
                    community: cname,
                    why: format!("{e:#}"),
                    at_ms: now,
                })
            }
        }
    }

    /// The next newcomer of `community` joins, through a member online
    /// picked at random.
    async fn join(&mut self, rng: &mut Rng, dir: &Path, community: usize) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let contacts = self.active(community, false);
        let (load, id, quota) = {
            let c = &self.communities[community];
            (c.load, c.id, c.quota_mb)
        };
        let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
            bail!("no member of {} online to join through", load.name);
        };
        let i = self.communities[community].members.len();
        let m = self.start(dir, load, community, i, false, quota).await?;
        self.communities[community].members.push(m);
        self.communities[community].newcomers += 1;
        let via = self.members[contact].peer.media;
        if let Err(e) = self.members[m]
            .peer
            .node
            .subscribe_community(&id, Some(via))
            .await
        {
            warn!("{} didn't subscribe: {e:#}", self.members[m].info.name);
        }
        let what = Happened::Joined {
            node: self.members[m].info.name.clone(),
            community: load.name.into(),
            contact: self.members[contact].info.name.clone(),
            founder: false,
            at_ms: now,
        };
        self.log(what)
    }

    /// The day's absences: 10% of each community's members, picked at
    /// random among those online, go away for 6 to 48 hours.
    fn churn(&mut self, rng: &mut Rng) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for c in 0..self.communities.len() {
            let all = &self.communities[c].members;
            let going = (all.len() as f64 * AWAY_SHARE).round() as usize;
            let mut free: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&m| self.members[m].peer.online())
                .collect();
            rng.shuffle(&mut free);
            for m in free.into_iter().take(going) {
                let until_ms = now + (6 + rng.below(43) as i64) * HOUR_MS;
                self.members[m].peer.set_online(false);
                self.members[m].away_until = Some(until_ms);
                let node = self.members[m].info.name.clone();
                debug!(node, until_ms, "goes away");
                self.log(Happened::Away {
                    node,
                    until_ms,
                    at_ms: now,
                })?;
            }
        }
        Ok(())
    }

    /// Those due back come back.
    fn returns(&mut self) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for m in 0..self.members.len() {
            if self.members[m].away_until.is_some_and(|t| t <= now) {
                self.members[m].away_until = None;
                self.members[m].peer.set_online(true);
                let node = self.members[m].info.name.clone();
                self.log(Happened::Back { node, at_ms: now })?;
            }
        }
        Ok(())
    }

    /// One round on every node online, each in its own task.
    async fn round(&mut self) -> Result<()> {
        let tasks: Vec<_> = self
            .members
            .iter()
            .enumerate()
            .filter(|(_, m)| m.peer.online())
            .map(|(i, m)| {
                let node = m.peer.node.clone();
                tokio::spawn(async move {
                    let began = Instant::now();
                    let done = node.pull_communities().await;
                    (i, done, began.elapsed())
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
        Ok(())
    }

    /// Writes each node's events taken since the last time.
    fn take_events(&mut self) -> Result<()> {
        for m in &mut self.members {
            let events = m.peer.node.take_standing_events();
            let (n, bytes) = write_events(&mut m.events, &events)?;
            m.today.events += n;
            m.today.event_bytes += bytes;
            m.events.flush()?;
        }
        Ok(())
    }

    /// Each node's line for the end of `day`.
    fn end_day(&mut self, day: i64, day_start: i64) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for m in &mut self.members {
            let id = self.communities[m.community].id;
            let node = &m.peer.node;
            let (scope_records, scope_hash) = scope_of(node, &id)?;
            let diag = node.community_diag();
            let line = DayLine {
                day,
                at_ms: now,
                online: m.peer.online(),
                online_ms: m.peer.online_between(day_start, now),
                standing: node.community_standing_rows(&id)?,
                scope_records,
                scope_hash,
                diag: diag.since(&m.diag_at),
                disk_bytes: dir_bytes(&m.peer.home),
                ..std::mem::take(&mut m.today)
            };
            m.diag_at = diag;
            m.days.put(&line)?;
            m.days.flush()?;
        }
        self.harness.flush()
    }
}

/// The day's acts, each at a round of the day, in order.
fn schedule(rng: &mut Rng, day: i64, w: &World, s: &Settings) -> Vec<(i64, Act)> {
    let mut acts = Vec::new();
    for (c, community) in w.communities.iter().enumerate() {
        let load = community.load;
        for p in 0..load.text_posts + load.file_posts {
            let file = p >= load.text_posts;
            acts.push((
                rng.below(ROUNDS_A_DAY as usize) as i64,
                Act::Post { community: c, file },
            ));
        }
        for _ in s.newcomer_days.iter().filter(|&&d| d == day) {
            acts.push((
                rng.below(ROUNDS_A_DAY as usize) as i64,
                Act::Join { community: c },
            ));
        }
    }
    acts.sort_by_key(|(r, _)| *r);
    acts
}

pub async fn run(s: &Settings) -> Result<String> {
    let started = Instant::now();
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = (osp_proto::clock::now_ms() / DAY_MS + 1) * DAY_MS;
    clock_to(t0);
    let mut rng = Rng::new(s.seed);
    let scratch = s.dir.join("files");
    std::fs::create_dir_all(&scratch)?;
    let mut w = World {
        members: Vec::new(),
        communities: Vec::new(),
        harness: Lines::create(&s.dir.join("harness.jsonl"))?,
        homes: s.dir.join("homes"),
        scratch: scratch.clone(),
        net: SimNet::new(s.seed),
        settings: SimSettings {
            community_disk_floor: 0,
            record_standing_events: true,
            own_community_rounds: false,
            ..SimSettings::default()
        },
        files: 0,
    };
    let mut run_out = Lines::create(&s.dir.join("run.jsonl"))?;

    // Founding, at day 0's start.
    for load in [PHILOSOPHY, FILM] {
        let c = w.communities.len();
        let quota_mb = load.quota_mb(s.file_bytes);
        let mut founders = Vec::new();
        for i in 0..s.founders {
            founders.push(w.start(&s.dir, load, c, i, true, quota_mb).await?);
        }
        let alice = founders[0];
        let members = founders
            .iter()
            .map(|&m| w.members[m].peer.node.identity())
            .collect();
        let ClientResponse::Community { id } = call(
            &w.members[alice].peer.node,
            ClientRequest::CommunityFixture {
                name: load.name.into(),
                members,
            },
        )
        .await?
        else {
            bail!("{} wasn't founded", load.name);
        };
        let via = w.members[alice].peer.media;
        for &m in &founders[1..] {
            w.members[m]
                .peer
                .node
                .subscribe_community(&id, Some(via))
                .await
                .with_context(|| format!("{} subscribing", w.members[m].info.name))?;
        }
        let now = osp_proto::clock::now_ms();
        w.log(Happened::Founded {
            community: load.name.into(),
            id: id.to_string(),
            by: w.members[alice].info.name.clone(),
            founders: founders
                .iter()
                .map(|&m| w.members[m].info.name.clone())
                .collect(),
            at_ms: now,
        })?;
        for &m in &founders {
            let what = Happened::Joined {
                node: w.members[m].info.name.clone(),
                community: load.name.into(),
                contact: w.members[alice].info.name.clone(),
                founder: true,
                at_ms: now,
            };
            w.log(what)?;
        }
        w.communities.push(Community {
            load,
            id,
            quota_mb,
            members: founders,
            newcomers: 0,
        });
    }

    for day in 0..s.days {
        let day_began = Instant::now();
        let cpu_began = cpu_secs();
        let day_start = t0 + day * DAY_MS;
        clock_to(day_start);
        w.returns()?;
        w.churn(&mut rng)?;
        let acts = schedule(&mut rng, day, &w, s);
        let mut next = 0;
        for r in 0..ROUNDS_A_DAY {
            let at = day_start + r * ROUND_MS;
            clock_to(at);
            if r % ROUNDS_AN_HOUR == 0 && r > 0 {
                w.returns()?;
            }
            while let Some(&(due, act)) = acts.get(next) {
                if due > r {
                    break;
                }
                next += 1;
                match act {
                    Act::Post { community, file } => w.post(&mut rng, community, file, s).await?,
                    Act::Join { community } => w.join(&mut rng, &s.dir, community).await?,
                }
            }
            clock_to(at + ROUND_MS);
            w.round().await?;
            if (r + 1) % ROUNDS_AN_HOUR == 0 {
                w.take_events()?;
            }
        }
        w.end_day(day, day_start)?;
        let (peak, _) = memory();
        let rd = RunDay {
            day,
            wall_secs: day_began.elapsed().as_secs_f64(),
            cpu_secs: cpu_secs() - cpu_began,
            peak_memory: peak,
            nodes: w.members.len(),
            online: w.members.iter().filter(|m| m.peer.online()).count(),
        };
        run_out.put(&rd)?;
        run_out.flush()?;
        info!(
            day,
            nodes = rd.nodes,
            online = rd.online,
            secs = format!("{:.0}", rd.wall_secs),
            cpu = format!("{:.0}", rd.cpu_secs),
            "day done"
        );
    }

    // The end: every node shut down, its last events kept.
    let mut infos = Vec::new();
    for mut m in std::mem::take(&mut w.members) {
        let events = m.peer.shutdown_taking_events().await?;
        write_events(&mut m.events, &events)?;
        m.events.flush()?;
        w.harness.put(&Happened::Stopped {
            node: m.info.name.clone(),
            at_ms: osp_proto::clock::now_ms(),
        })?;
        infos.push(m.info);
    }
    w.harness.flush()?;
    std::fs::write(
        s.dir.join("nodes.json"),
        serde_json::to_string_pretty(&infos)?,
    )?;
    let meta = Meta {
        part: 1,
        seed: s.seed,
        days: s.days,
        founders: s.founders,
        newcomer_days: s.newcomer_days.clone(),
        file_bytes: s.file_bytes,
        t0_ms: t0,
        commit: std::env::var("OSP_COMMIT").ok(),
        wall_secs: started.elapsed().as_secs(),
    };
    std::fs::write(
        s.dir.join("meta.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;
    std::fs::remove_dir_all(&scratch).ok();
    table(&s.dir)
}

/// The part's report, from the files a run under `dir` wrote.
pub fn table(dir: &Path) -> Result<String> {
    let text = report(dir)?;
    std::fs::write(dir.join("report.md"), &text)?;
    Ok(text)
}

fn report(dir: &Path) -> Result<String> {
    let meta: Meta = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json"))?)?;
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("nodes.json"))?)?;
    let harness: Vec<Happened> = read_lines(&dir.join("harness.jsonl"))?;
    let run_days: Vec<RunDay> = read_lines(&dir.join("run.jsonl"))?;
    let node_dir = |n: &NodeInfo| dir.join("nodes").join(n.name.to_lowercase());
    let mut days: BTreeMap<String, Vec<DayLine>> = BTreeMap::new();
    for n in &nodes {
        days.insert(n.name.clone(), read_lines(&node_dir(n).join("days.jsonl"))?);
    }

    let mut out = String::new();
    let _ = writeln!(out, "# Part 1: a quiet community and a busy one\n");
    let _ = writeln!(
        out,
        "Seed {}, {} days, {} founders and newcomers on days {:?} in each community, files of {} bytes. Commit {}. {} s of wall time.\n",
        meta.seed,
        meta.days,
        meta.founders,
        meta.newcomer_days,
        meta.file_bytes,
        meta.commit
            .as_deref()
            .unwrap_or("not given (set `OSP_COMMIT`)"),
        meta.wall_secs
    );
    let _ = writeln!(
        out,
        "**Not judged yet.** This report checks the event streams and shows what the nodes derived. The marks are judged from the signed records and the events by the harness's own checks, which come next; until then nothing here passes or misses a mark.\n"
    );

    // The streams.
    let _ = writeln!(out, "## Event streams\n");
    let mut complete = 0;
    let mut broken = String::new();
    for n in &nodes {
        let s = check_stream(&node_dir(n).join("events.jsonl"))?;
        if s.complete() {
            complete += 1;
        } else {
            let _ = writeln!(
                broken,
                "- {}: {} sessions, {} events; {}",
                n.name,
                s.sessions,
                s.events,
                s.breaks
                    .iter()
                    .take(5)
                    .map(|(line, why)| format!("line {line}: {why}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
    }
    let _ = writeln!(
        out,
        "{complete} of {} nodes' streams are complete (numbered from 0 with no gap in each session, each session closed by `Stopped`). An incomplete stream never yields a passing integrity mark.\n",
        nodes.len()
    );
    out.push_str(&broken);

    // What happened.
    let _ = writeln!(out, "\n## What the harness did\n");
    let _ = writeln!(
        out,
        "| Community | Nodes | Newcomers | Posts | With a file | Not posted | Times away |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for load in [PHILOSOPHY, FILM] {
        let ours = |name: &str| {
            nodes
                .iter()
                .any(|n| n.name == name && n.community == load.name)
        };
        let (mut posts, mut files, mut not, mut away) = (0, 0, 0, 0);
        for h in &harness {
            match h {
                Happened::Posted {
                    community, file, ..
                } if community == load.name => {
                    posts += 1;
                    files += usize::from(file.is_some());
                }
                Happened::NotPosted { community, .. } if community == load.name => not += 1,
                Happened::Away { node, .. } if ours(node) => away += 1,
                _ => {}
            }
        }
        let theirs: Vec<&NodeInfo> = nodes.iter().filter(|n| n.community == load.name).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {posts} | {files} | {not} | {away} |",
            load.name,
            theirs.len(),
            theirs.iter().filter(|n| !n.founder).count(),
        );
    }

    // What the nodes derived: each member's own view, and agreement.
    let _ = writeln!(out, "\n## What the nodes derived (not a mark)\n");
    let _ = writeln!(
        out,
        "Each day's end: members a Reader or above at their own node, of those started; and how many different sets of membership-scope records the community's nodes online held.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Philosophy: Readers at own node | Philosophy: record sets | Film: Readers at own node | Film: record sets |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for day in 0..meta.days {
        let mut cells = Vec::new();
        for load in [PHILOSOPHY, FILM] {
            let (mut started, mut readers) = (0, 0);
            let mut sets = std::collections::BTreeSet::new();
            for n in nodes.iter().filter(|n| n.community == load.name) {
                let Some(line) = days[&n.name].iter().find(|l| l.day == day) else {
                    continue;
                };
                started += 1;
                if line.standing.get(&n.identity).is_some_and(|r| is_member(r)) {
                    readers += 1;
                }
                if line.online {
                    sets.insert(line.scope_hash.clone());
                }
            }
            cells.push(format!("{readers} of {started}"));
            cells.push(sets.len().to_string());
        }
        let _ = writeln!(out, "| {day} | {} |", cells.join(" | "));
    }

    // Size.
    let _ = writeln!(out, "\n## Size\n");
    let wall: f64 = run_days.iter().map(|d| d.wall_secs).sum();
    let mut per_day: Vec<f64> = run_days.iter().map(|d| d.wall_secs).collect();
    per_day.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "- Wall time a test day: median {} s, max {} s; {:.1} hours for {} days. Peak memory {:.2} GiB.",
        show(quantile(&per_day, 0.5)),
        show(per_day.last().copied()),
        wall / 3600.0,
        run_days.len(),
        run_days.iter().map(|d| d.peak_memory).max().unwrap_or(0) as f64 / (1u64 << 30) as f64
    );
    let lines: Vec<&DayLine> = days.values().flatten().collect();
    let mut events: Vec<f64> = lines.iter().map(|l| l.events as f64).collect();
    let mut bytes: Vec<f64> = lines
        .iter()
        .map(|l| l.event_bytes as f64 / 1024.0)
        .collect();
    let mut round_ms: Vec<f64> = lines
        .iter()
        .filter(|l| l.rounds > 0)
        .map(|l| l.round_ms as f64 / l.rounds as f64)
        .collect();
    events.sort_by(f64::total_cmp);
    bytes.sort_by(f64::total_cmp);
    round_ms.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "- The log a node a day: events median {}, max {}; KiB median {}, max {}.",
        show(quantile(&events, 0.5)),
        show(events.last().copied()),
        show(quantile(&bytes, 0.5)),
        show(bytes.last().copied())
    );
    let _ = writeln!(
        out,
        "- A node's round, mean wall ms a day: median {}, max {}; the longest round: {} ms. Nodes share one process, so wall time isn't one node's CPU.",
        show(quantile(&round_ms, 0.5)),
        show(round_ms.last().copied()),
        lines.iter().map(|l| l.round_ms_max).max().unwrap_or(0)
    );
    let last_disk: u64 = days
        .values()
        .filter_map(|d| d.last())
        .map(|l| l.disk_bytes)
        .sum();
    let _ = writeln!(
        out,
        "- Homes on disk at the end: {:.1} MiB together.",
        last_disk as f64 / (1 << 20) as f64
    );
    Ok(out)
}
