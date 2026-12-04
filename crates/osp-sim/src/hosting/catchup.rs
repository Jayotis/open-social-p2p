//! Part 2 of the measured run (`docs/testing/p12-hosting.md`, "The
//! measured run: marks"): one node in 20 communities, all catching up at
//! once (ADR 0047 aim 3).
//!
//! Each community has 6 nodes that hold it whole, one of which founded it:
//! its records written and its files imported on each, so the world is
//! ready at once. One community has 2,000 files of 64 KiB and 5,000
//! records, 4 have 200 files and 400 records, and 15 have 10 to 20 files
//! and 20 to 50 records. The holders run no rounds: they serve, and
//! nothing else changes. Kim's node is given all 6 of each as contacts
//! and subscribes to all 20 at the start, with a budget a quarter of what
//! the 20 would take whole, which is what they want while Kim has
//! confirmed no copies yet. Kim also follows 5 authors, who each post a
//! post with an image at the start of every hour of test clock.
//!
//! The harness runs Kim's rounds, a round each 3 minutes of test clock,
//! and after each reads Kim's budget and turns. A followed post's arrival
//! is timed in wall time, from posting until its image is held on Kim's
//! node, as the node's own loops fetch it. 50 feed requests, one alongside
//! each of Kim's first 50 rounds, are timed the same way.
//!
//! The same world runs twice, on the same seed: first with Kim subscribing
//! to nothing, as the comparison, then with the 20 communities.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use osp_node::{
    Node, SimSettings,
    community::{CommunityDecision, CommunityShare},
    simnet::SimNet,
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, ObjectId,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::{
    HOUR_MS, MINUTE_MS, NETWORK_WAIT, Peer, ROUND_MS, add_contact, call, clock_to, file_bytes,
    import, pct, quantile, show, sign, write,
};
use crate::month::rng::Rng;

const FILE_BYTES: usize = 64 * 1024;
const HOLDERS: usize = 6;
const AUTHORS: usize = 5;
const FEED_REQUESTS: usize = 50;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;
/// Copies elsewhere a file needs before it isn't wanted.
const TARGET: usize = 3;
/// How long a followed post may take before it counts as never arriving.
const POST_WAIT: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(50);

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub hours: i64,
}

/// A community's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    Large,
    Medium,
    Small,
}

/// The 20 communities: files and records each.
fn sizes(rng: &mut Rng) -> Vec<(Size, usize, usize)> {
    let mut out = vec![(Size::Large, 2000, 5000)];
    out.extend(std::iter::repeat_n((Size::Medium, 200, 400), 4));
    for _ in 0..15 {
        let files = 10 + rng.below(11);
        let records = 20 + rng.below(31);
        out.push((Size::Small, files, records.max(files + 1)));
    }
    out
}

/// One community, as the harness built it.
struct Community {
    id: CommunityId,
    size: Size,
    records: Vec<ObjectId>,
    files: Vec<BlobHash>,
    holders: Vec<usize>,
}

/// One of Kim's rounds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Round {
    pub hour: i64,
    pub round: i64,
    pub wall_secs: f64,
    /// Communities over their share plus one file while releasing nothing,
    /// and over while releasing.
    pub over_share: Vec<(usize, u64, u64)>,
    pub over_share_releasing: usize,
    /// Bytes held for communities past the quota.
    pub over_quota: u64,
    /// Communities whose last turn was more than 2 rounds ago.
    pub missed_turns: Vec<usize>,
}

/// What one run (with or without the communities) saved.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Run {
    pub with_communities: bool,
    pub quota: u64,
    pub rounds: Vec<Round>,
    /// Seconds from posting until the image was held on Kim's node; None
    /// for a post that didn't arrive within `POST_WAIT`.
    pub posts: Vec<Option<f64>>,
    /// Seconds each feed request took.
    pub feeds: Vec<f64>,
    /// For each community: its size, whether it wanted less than an even
    /// share at the first round, the minutes to its first planned fetch,
    /// and the hours after subscribing until it held all its records and
    /// every file it should (None: not by the end).
    pub communities: Vec<CommunityResult>,
    pub wall_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommunityResult {
    pub size: Option<Size>,
    pub files: usize,
    pub records: usize,
    pub small_want: bool,
    pub want: u64,
    pub first_fetch_min: Option<f64>,
    pub complete_hour: Option<i64>,
    /// At 24 hours: records lacking, and files lacking with fewer than
    /// `TARGET` confirmed copies elsewhere.
    pub records_missing_24h: usize,
    pub files_missing_24h: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Saved {
    pub seed: u64,
    pub hours: i64,
    pub without: Run,
    pub with: Run,
}

pub async fn run(s: &Settings) -> Result<String> {
    let without = once(s, false).await?;
    let with = once(s, true).await?;
    let saved = Saved {
        seed: s.seed,
        hours: s.hours,
        without,
        with,
    };
    std::fs::write(s.dir.join("saved.json"), serde_json::to_string(&saved)?)?;
    let text = report(&saved);
    std::fs::write(s.dir.join("report.md"), &text)?;
    Ok(text)
}

/// The report again, from what a run under `dir` saved.
pub fn table(dir: &Path) -> Result<String> {
    let saved: Saved = serde_json::from_str(&std::fs::read_to_string(dir.join("saved.json"))?)?;
    let text = report(&saved);
    std::fs::write(dir.join("report.md"), &text)?;
    Ok(text)
}

async fn once(s: &Settings, with_communities: bool) -> Result<Run> {
    let started = Instant::now();
    let dir = s
        .dir
        .join(if with_communities { "with" } else { "without" });
    std::fs::create_dir_all(&dir)?;
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let net = SimNet::new(s.seed);
    let mut rng = Rng::new(s.seed);
    let settings = SimSettings {
        community_disk_floor: 0,
        record_community_decisions: true,
        own_community_rounds: false,
        ..SimSettings::default()
    };
    let homes = dir.join("homes");
    let scratch = dir.join("files");
    std::fs::create_dir_all(&scratch)?;

    // The communities and their holders.
    let mut holders: Vec<Peer> = Vec::new();
    let mut communities = Vec::new();
    for (c, (size, files, records)) in sizes(&mut rng).into_iter().enumerate() {
        let mut own = Vec::new();
        for h in 0..HOLDERS {
            let name = format!("C{c:02}-{h}");
            own.push(holders.len());
            holders.push(Peer::start(&homes, &net, &name, 1 << 16, settings.clone()).await?);
        }
        let nodes: Vec<&Node> = own.iter().map(|&n| &*holders[n].node).collect();
        let built = build(&nodes, c, size, files, records, s.seed, &scratch).await?;
        communities.push(Community {
            holders: own,
            ..built
        });
        info!(community = c, ?size, files, records, "built");
    }

    // Kim, and the authors Kim follows.
    let kim = Peer::start(&homes, &net, "Kim", 1 << 16, settings.clone()).await?;
    let mut authors = Vec::new();
    for a in 0..AUTHORS {
        let author =
            Peer::start(&homes, &net, &format!("Author-{a}"), 64, settings.clone()).await?;
        let ClientResponse::Ticket { ticket } = call(&author.node, ClientRequest::Invite).await?
        else {
            bail!("no ticket");
        };
        call(&kim.node, ClientRequest::Follow { ticket }).await?;
        authors.push(author);
    }

    // What the 20 would take whole; Kim's budget is a quarter of it.
    let mut whole = 0u64;
    for c in &communities {
        let (records, _) = holders[c.holders[0]].node.community_record_bytes(&c.id)?;
        whole += records + (c.files.len() * FILE_BYTES) as u64;
    }
    let quota = whole / 4;
    kim.node.set_community_quota(quota).await?;
    if with_communities {
        for c in &communities {
            let first = holders[c.holders[0]].media;
            kim.node.subscribe_community(&c.id, Some(first)).await?;
            for &h in &c.holders[1..] {
                add_contact(&kim.node, c.id, holders[h].media).await?;
            }
        }
    }
    let index: HashMap<CommunityId, usize> = communities
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, i))
        .collect();

    let t0 = osp_proto::clock::now_ms();
    let mut out = Run {
        with_communities,
        quota,
        communities: communities
            .iter()
            .map(|c| CommunityResult {
                size: Some(c.size),
                files: c.files.len(),
                records: c.records.len(),
                ..CommunityResult::default()
            })
            .collect(),
        ..Run::default()
    };
    let mut watchers = Vec::new();
    let mut last_turn: Vec<i64> = vec![-1; communities.len()];
    let mut turns_before: HashMap<CommunityId, u64> = HashMap::new();
    let mut round_no: i64 = 0;
    for hour in 0..s.hours {
        clock_to(t0 + hour * HOUR_MS);
        // Each author's post for the hour.
        for (a, author) in authors.iter().enumerate() {
            let image = make_image(&scratch, &format!("a{a}-h{hour}"), s.seed).await?;
            let ClientResponse::Posted { id } = call(
                &author.node,
                ClientRequest::Post {
                    content: format!("Author {a}, hour {hour}"),
                    attachments: vec![image],
                    uploads: vec![],
                    upload: None,
                },
            )
            .await?
            else {
                bail!("post failed");
            };
            let posted = Instant::now();
            let blob = image_of(&author.node, id).await?;
            let node = kim.node.clone();
            watchers.push(tokio::spawn(arrival(node, blob, posted)));
        }

        for r in 0..ROUNDS_AN_HOUR {
            clock_to(t0 + hour * HOUR_MS + (r + 1) * ROUND_MS);
            let feed = (out.feeds.len() < FEED_REQUESTS).then(|| {
                let node = kim.node.clone();
                tokio::spawn(async move {
                    let began = Instant::now();
                    let resp = node.handle(ClientRequest::Feed { limit: 50 }).await;
                    (began.elapsed().as_secs_f64(), resp)
                })
            });
            let began = Instant::now();
            if let Err(e) = kim.node.pull_communities().await {
                debug!("Kim's round: {e:#}");
            }
            let mut round = Round {
                hour,
                round: r,
                wall_secs: began.elapsed().as_secs_f64(),
                ..Round::default()
            };
            if let Some(feed) = feed {
                let (secs, resp) = feed.await?;
                if !matches!(resp, ClientResponse::Feed { .. }) {
                    warn!("a feed request failed: {resp:?}");
                }
                out.feeds.push(secs);
            }
            if with_communities {
                let (shares, quota_now) = kim.node.community_shares()?;
                check_shares(&mut round, &shares, quota_now, &index);
                if round_no == 0 {
                    let even = quota_now / communities.len() as u64;
                    for (c, share) in &shares {
                        if let Some(&i) = index.get(c) {
                            out.communities[i].want = share.want;
                            out.communities[i].small_want = share.want < even;
                        }
                    }
                }
                let turns = kim.node.community_turns();
                for (c, &i) in &index {
                    let now = turns.get(c).copied().unwrap_or(0);
                    if now > turns_before.get(c).copied().unwrap_or(0) {
                        last_turn[i] = round_no;
                    }
                    if round_no - last_turn[i] > 2 {
                        round.missed_turns.push(i);
                    }
                }
                turns_before = turns;
                for d in kim.node.take_community_decisions() {
                    if let CommunityDecision::Fetch {
                        community, at_ms, ..
                    } = d
                        && let Some(&i) = index.get(&community)
                    {
                        let min = (at_ms - t0) as f64 / MINUTE_MS as f64;
                        let first = &mut out.communities[i].first_fetch_min;
                        if first.is_none() {
                            *first = Some(min);
                        }
                    }
                }
            }
            out.rounds.push(round);
            round_no += 1;
        }

        // The hour's end: which communities hold what they should.
        if with_communities {
            for (i, c) in communities.iter().enumerate() {
                let (records, files) = missing(&kim.node, c)?;
                let result = &mut out.communities[i];
                if records == 0 && files == 0 && result.complete_hour.is_none() {
                    result.complete_hour = Some(hour + 1);
                }
                if hour == 23 {
                    result.records_missing_24h = records;
                    result.files_missing_24h = files;
                }
            }
        }
        let rounds = &out.rounds[out.rounds.len() - ROUNDS_AN_HOUR as usize..];
        info!(
            with_communities,
            hour,
            round_secs = format!(
                "{:.2}",
                rounds.iter().map(|r| r.wall_secs).sum::<f64>() / rounds.len() as f64
            ),
            "hour done"
        );
    }
    for w in watchers {
        out.posts.push(w.await?);
    }
    std::fs::remove_dir_all(&scratch).ok();
    // The second run starts in this process: nothing of this one may run on.
    for p in std::iter::once(kim).chain(authors).chain(holders) {
        p.shutdown().await?;
    }
    out.wall_secs = started.elapsed().as_secs();
    std::fs::remove_dir_all(&homes).ok();
    Ok(out)
}

/// Founds a community on `nodes[0]`'s key and writes it whole on every
/// node: the founding record, `files` files in as many notes, and notes
/// without files up to `records`.
async fn build(
    nodes: &[&Node],
    c: usize,
    size: Size,
    files: usize,
    records: usize,
    seed: u64,
    scratch: &Path,
) -> Result<Community> {
    let key = osp_proto::SecretKey::generate();
    let founding = sign(
        &key,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: format!("Community {c}"),
            members: vec![key.public()],
            rules: String::new(),
        }),
    )?;
    let id = CommunityId::of_founding(founding.id());
    for node in nodes {
        write(node, &founding)?;
        node.subscribe_community(&id, None).await?;
    }
    let mut ids = vec![founding.id()];
    let mut blobs = Vec::new();
    let file_seed = seed.wrapping_mul(31).wrapping_add(c as u64);
    for f in 0..files {
        let bytes = file_bytes(file_seed, f, FILE_BYTES);
        let mut media: Option<CommunityMedia> = None;
        for node in nodes {
            media = Some(import(node, &id, scratch, &format!("c{c}-f{f}"), &bytes).await?);
        }
        let media = media.context("no holders")?;
        blobs.push(media.blob);
        let note = note(&key, id, &format!("file {f}"), vec![media])?;
        ids.push(note.id());
        for node in nodes {
            write(node, &note)?;
        }
    }
    for n in files..records.saturating_sub(1) {
        let note = note(&key, id, &format!("note {n}"), vec![])?;
        ids.push(note.id());
        for node in nodes {
            write(node, &note)?;
        }
    }
    for (i, a) in nodes.iter().enumerate() {
        for (j, b) in nodes.iter().enumerate() {
            if i != j {
                add_contact(a, id, b.media_addr().await.context("no media")?.id).await?;
            }
        }
    }
    Ok(Community {
        id,
        size,
        records: ids,
        files: blobs,
        holders: Vec::new(),
    })
}

fn note(
    key: &osp_proto::SecretKey,
    community: CommunityId,
    text: &str,
    media: Vec<CommunityMedia>,
) -> Result<osp_proto::SignedObject> {
    sign(
        key,
        Some(community),
        CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media,
        }),
    )
}

/// After a round: communities past their share plus one file, and bytes
/// past the quota.
fn check_shares(
    round: &mut Round,
    shares: &HashMap<CommunityId, CommunityShare>,
    quota: u64,
    index: &HashMap<CommunityId, usize>,
) {
    let mut held = 0;
    for (c, s) in shares {
        held += s.held;
        let Some(&i) = index.get(c) else { continue };
        let allowed = s.share + FILE_BYTES as u64;
        if s.held > allowed {
            if s.releasing > 0 {
                round.over_share_releasing += 1;
            } else {
                round.over_share.push((i, s.held, s.share));
            }
        }
    }
    round.over_quota = held.saturating_sub(quota);
}

/// Records Kim's node lacks of `c`, and files it lacks with fewer than
/// `TARGET` confirmed copies elsewhere.
fn missing(kim: &Node, c: &Community) -> Result<(usize, usize)> {
    let mut records = 0;
    for id in &c.records {
        if !kim.community_stored(id)? {
            records += 1;
        }
    }
    let held: std::collections::HashSet<BlobHash> =
        kim.community_held(&c.id)?.into_iter().collect();
    let mut files = 0;
    for blob in &c.files {
        if !held.contains(blob) && kim.community_copies(&c.id, blob)? < TARGET {
            files += 1;
        }
    }
    Ok((records, files))
}

/// A small image no other shares, for an author's post.
async fn make_image(dir: &Path, name: &str, seed: u64) -> Result<PathBuf> {
    let raw = dir.join(format!("{name}.gray"));
    let mut rng = Rng::new(
        seed ^ name
            .bytes()
            .fold(0u64, |h, b| h.wrapping_mul(131) + b as u64),
    );
    let mut bytes = Vec::with_capacity(256 * 256);
    while bytes.len() < 256 * 256 {
        bytes.extend_from_slice(&rng.next_u64().to_le_bytes());
    }
    std::fs::write(&raw, &bytes)?;
    let out = dir.join(format!("{name}.png"));
    let status = tokio::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", "gray", "-s", "256x256", "-i"])
        .arg(&raw)
        .args(["-frames:v", "1"])
        .arg(&out)
        .status()
        .await
        .context("running ffmpeg")?;
    std::fs::remove_file(&raw).ok();
    if !status.success() {
        bail!("ffmpeg failed for {name}");
    }
    Ok(out)
}

/// The image `post` carries, as its author's node shows it.
async fn image_of(author: &Node, post: ObjectId) -> Result<BlobHash> {
    let ClientResponse::Item { item } = call(author, ClientRequest::Show { id: post }).await?
    else {
        bail!("can't show the post");
    };
    Ok(item
        .attachments
        .first()
        .context("post has no image")?
        .attachment
        .blob)
}

/// Seconds until `blob` is held on `node`, or None after `POST_WAIT`.
async fn arrival(node: Arc<Node>, blob: BlobHash, posted: Instant) -> Option<f64> {
    while posted.elapsed() < POST_WAIT {
        if matches!(node.blob_class(&blob), Ok(Some(_))) {
            return Some(posted.elapsed().as_secs_f64());
        }
        tokio::time::sleep(POLL).await;
    }
    None
}

fn sorted(v: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut v: Vec<f64> = v.collect();
    v.sort_by(f64::total_cmp);
    v
}

fn mark(ok: bool, cases: usize) -> &'static str {
    match (cases, ok) {
        (0, _) => "**inconclusive**: nothing to judge",
        (_, true) => "**met**",
        (_, false) => "**missed**",
    }
}

pub fn report(saved: &Saved) -> String {
    let mut out = String::new();
    let (with, without) = (&saved.with, &saved.without);
    let _ = writeln!(
        out,
        "# Part 2: one node in 20 communities, all catching up at once\n"
    );
    let _ = writeln!(
        out,
        "Seed {}, {} hours of test clock, the same world without and with the communities. Kim's budget {:.1} MiB, a quarter of what the 20 would take whole. Wall time: {} s without, {} s with.\n",
        saved.seed,
        saved.hours,
        with.quota as f64 / (1 << 20) as f64,
        without.wall_secs,
        with.wall_secs
    );

    // Small communities.
    let _ = writeln!(out, "## Small communities get what they ask\n");
    let _ = writeln!(
        out,
        "| Community | Size | Files | Records | Wanted (KiB) | Less than an even share | First fetch (min) | Complete after (h) | Records lacking at 24 h | Files lacking at 24 h |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let reached_24 = saved.hours >= 24;
    let at_24 = |n: usize| {
        if reached_24 {
            n.to_string()
        } else {
            "–".into()
        }
    };
    for (i, c) in with.communities.iter().enumerate() {
        let _ = writeln!(
            out,
            "| {i} | {:?} | {} | {} | {} | {} | {} | {} | {} | {} |",
            c.size.unwrap_or(Size::Small),
            c.files,
            c.records,
            c.want / 1024,
            if c.small_want { "yes" } else { "no" },
            show(c.first_fetch_min),
            c.complete_hour.map_or("–".into(), |h| h.to_string()),
            at_24(c.records_missing_24h),
            at_24(c.files_missing_24h)
        );
    }
    let small: Vec<&CommunityResult> = with.communities.iter().filter(|c| c.small_want).collect();
    let got = small
        .iter()
        .filter(|c| c.records_missing_24h == 0 && c.files_missing_24h == 0)
        .count();
    let _ = writeln!(
        out,
        "\n- Wanting less than an even share: {}; all their records and every file they should fetch within 24 hours: {} ({})",
        small.len(),
        got,
        if reached_24 {
            mark(got == small.len(), small.len())
        } else {
            "**inconclusive**: the run didn't reach 24 hours"
        }
    );

    // The share holds.
    let _ = writeln!(out, "\n## The share holds\n");
    let over: Vec<&Round> = with
        .rounds
        .iter()
        .filter(|r| !r.over_share.is_empty())
        .collect();
    let releasing: usize = with.rounds.iter().map(|r| r.over_share_releasing).sum();
    let over_quota = with.rounds.iter().filter(|r| r.over_quota > 0).count();
    let _ = writeln!(
        out,
        "- Rounds with a community past its share plus one file, releasing nothing: {} of {} ({}); past it while releasing (allowed): {}",
        over.len(),
        with.rounds.len(),
        mark(over.is_empty(), with.rounds.len()),
        releasing
    );
    for r in over.iter().take(10) {
        for (c, held, share) in &r.over_share {
            let _ = writeln!(
                out,
                "  - hour {} round {}: community {c} held {} KiB, share {} KiB",
                r.hour,
                r.round,
                held / 1024,
                share / 1024
            );
        }
    }
    let _ = writeln!(
        out,
        "- Rounds holding more than the budget: {} ({}). No community limits are set in this part",
        over_quota,
        mark(over_quota == 0, with.rounds.len())
    );

    // Turns.
    let missed: usize = with.rounds.iter().map(|r| r.missed_turns.len()).sum();
    let _ = writeln!(out, "\n## Turns\n");
    let _ = writeln!(
        out,
        "- Community-rounds with no turn in the last 2 rounds: {missed} ({})",
        mark(missed == 0, with.rounds.len())
    );

    // Fetch places.
    let _ = writeln!(out, "\n## Fetch places\n");
    let smalls: Vec<&CommunityResult> = with
        .communities
        .iter()
        .filter(|c| c.size == Some(Size::Small))
        .collect();
    let in_time = smalls
        .iter()
        .filter(|c| c.first_fetch_min.is_some_and(|m| m <= 30.0))
        .count();
    let _ = writeln!(
        out,
        "- Small communities whose first file started fetching within 30 minutes: {in_time} of {} ({})",
        smalls.len(),
        mark(in_time == smalls.len(), smalls.len())
    );

    // Ordinary work.
    let catch_up: Vec<f64> = sorted(
        with.rounds
            .iter()
            .filter(|r| r.hour < 24)
            .map(|r| r.wall_secs),
    );
    let one_round = quantile(&catch_up, 0.5).unwrap_or(0.0);
    let arrived = |r: &Run| sorted(r.posts.iter().flatten().copied());
    let (a_with, a_without) = (arrived(with), arrived(without));
    let lost = |r: &Run| r.posts.iter().filter(|p| p.is_none()).count();
    let _ = writeln!(out, "\n## Ordinary work isn't behind\n");
    let _ = writeln!(
        out,
        "A followed post counts from posting until its image is held on Kim's node, in wall time. One round is the median wall time of Kim's rounds on day 0 with the communities: {one_round:.2} s.\n"
    );
    let _ = writeln!(out, "| | Posts | Arrived | Median (s) | 95th (s) |");
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for (label, r, a) in [("Without", without, &a_without), ("With", with, &a_with)] {
        let _ = writeln!(
            out,
            "| {label} | {} | {} | {} | {} |",
            r.posts.len(),
            a.len(),
            show(quantile(a, 0.5)),
            show(quantile(a, 0.95))
        );
    }
    let p95 = |a: &[f64]| quantile(a, 0.95);
    match (p95(&a_with), p95(&a_without)) {
        (Some(w), Some(b)) => {
            let allowed = (b * 1.1).max(b + one_round);
            let ok = w <= allowed && lost(with) <= lost(without);
            let _ = writeln!(
                out,
                "\n- The 95th percentile with the communities, {w:.2} s, against {allowed:.2} s allowed (10% or one round over {b:.2} s); posts that never arrived: {} with, {} without ({})",
                lost(with),
                lost(without),
                mark(ok, a_with.len())
            );
        }
        _ => {
            let _ = writeln!(
                out,
                "\n- **inconclusive**: no posts arrived in one of the runs"
            );
        }
    }

    // Response times.
    let (f_with, f_without) = (
        sorted(with.feeds.iter().copied()),
        sorted(without.feeds.iter().copied()),
    );
    let _ = writeln!(out, "\n## Response times\n");
    let _ = writeln!(
        out,
        "{FEED_REQUESTS} feed requests, one alongside each of Kim's first {FEED_REQUESTS} rounds.\n"
    );
    let ms = |v: Option<f64>| v.map_or("–".into(), |v| format!("{:.1}", v * 1000.0));
    let _ = writeln!(
        out,
        "| | Requests | Median (ms) | 95th (ms) | Slowest (ms) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for (label, f) in [("Without", &f_without), ("With", &f_with)] {
        let _ = writeln!(
            out,
            "| {label} | {} | {} | {} | {} |",
            f.len(),
            ms(quantile(f, 0.5)),
            ms(quantile(f, 0.95)),
            ms(f.last().copied())
        );
    }
    if let (Some(w), Some(b)) = (p95(&f_with), p95(&f_without)) {
        let allowed = (b * 1.1).max(b + 0.020);
        let _ = writeln!(
            out,
            "\n- The 95th percentile with the communities, {:.1} ms, against {:.1} ms allowed (10% or 20 ms over {:.1} ms) ({})",
            w * 1000.0,
            allowed * 1000.0,
            b * 1000.0,
            mark(w <= allowed, f_with.len())
        );
    }

    // Cost.
    let _ = writeln!(out, "\n## Kim's rounds\n");
    let _ = writeln!(
        out,
        "| Hours | Rounds | Median wall (s) | 95th wall (s) | Slowest (s) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let mut by_block: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
    for r in &with.rounds {
        by_block.entry(r.hour / 6).or_default().push(r.wall_secs);
    }
    for (b, v) in by_block {
        let v = sorted(v.into_iter());
        let _ = writeln!(
            out,
            "| {}–{} | {} | {} | {} | {} |",
            b * 6,
            b * 6 + 6,
            v.len(),
            show(quantile(&v, 0.5)),
            show(quantile(&v, 0.95)),
            show(v.last().copied())
        );
    }
    let _ = writeln!(
        out,
        "\nFollowed posts that arrived with the communities: {} ({}).",
        a_with.len(),
        pct(a_with.len(), with.posts.len())
    );
    out
}
