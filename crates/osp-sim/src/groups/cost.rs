//! Part 3 of the measured run: cost, a full store, and floods
//! (`docs/testing/p12-discovery.md`). `osp-crowd`'s world of 5,000 made-up
//! people, given tags, read for 30 days by Kim's node. A twin node reads the
//! same world without the day-25 burst, for the second flood. The burst's
//! effect on other tags is measured on two copies of Kim's store from the
//! end of day 24, fed the same listings in the same order with passes at
//! the same points, one also the burst's (`groups_probe::Replay`). Every
//! cut of every trim is checked against the drop order as it's made
//! (`evidence_audit`). After day 30, the pass's cost is measured on a copy
//! of Kim's database (kept as `day30.db` for the Pixel), then the two
//! floods run for 3 days, one on each node, and the nodes read on for
//! `recovery_days` after the floods stop.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use osp_node::{Config, Node, simnet::SimNet};
use osp_proto::rpc::{ClientRequest, ClientResponse};

use super::{
    cases::{DAY_MS, Served, clock_to, next_midnight, sim_settings},
    made::World,
    observe::{Observed, same},
};
use crate::month::rng::Rng;

const GROUP: usize = 20;
const REGION: usize = 10;
const CROWD: usize = 4_946;
const ROUND_MS: i64 = DAY_MS / 4;
/// The kept evidence's limits (ADR 0046 §3.2a).
const MAX_ACTS: u64 = 100_000;
const MAX_BYTES: u64 = 256 << 20;

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    pub flood_days: i64,
    /// Days read after the floods stop.
    pub recovery_days: i64,
}

struct Crowd {
    /// Each person's friend group, or None for `@-opal`'s.
    people: Vec<usize>,
    opal_small: Vec<usize>,
    opal_large: Vec<usize>,
    burst: Vec<usize>,
}

fn group_tag(g: usize) -> String {
    format!("band{g}")
}

fn region_tag(r: usize) -> String {
    format!("region{r}")
}

const COMMON: [&str; 3] = ["music", "coffee", "rain"];

/// One day of the crowd: everyone posts in the first quarter, and reshares
/// 3 posts in the third. Returns (time in the day, who, what).
enum Act {
    Post(usize, String),
    Reshare(usize, usize),
}

fn plan_day(
    world: &mut World,
    crowd: &Crowd,
    flood: &[(usize, Vec<usize>, String)],
) -> Vec<(i64, Act)> {
    let rng = &mut world.rng;
    let mut acts = Vec::new();
    let n = crowd.people.len();
    let groups = n.div_ceil(GROUP);
    let early = |rng: &mut Rng| (rng.f64() * (ROUND_MS - 60_000) as f64) as i64;
    let third = |rng: &mut Rng| 2 * ROUND_MS + (rng.f64() * (ROUND_MS - 60_000) as f64) as i64;
    for (i, p) in crowd.people.iter().enumerate() {
        let g = i / GROUP;
        let mut text = format!("Today with friends @-{}", group_tag(g));
        if rng.chance(0.2) {
            text.push_str(&format!(" @-{}", region_tag(g / REGION)));
        }
        if rng.chance(0.1) {
            text.push_str(&format!(" @-{}", COMMON[rng.below(COMMON.len())]));
        }
        acts.push((early(rng), Act::Post(*p, text)));
    }
    for (people, tag, k) in [
        (&crowd.opal_small, "opal", 3),
        (&crowd.opal_large, "opal", 10),
    ] {
        for p in people {
            acts.push((early(rng), Act::Post(*p, format!("Stones today @-{tag}"))));
        }
        for p in people {
            let mut others: Vec<usize> = people.iter().copied().filter(|q| q != p).collect();
            rng.shuffle(&mut others);
            for q in others.into_iter().take(k) {
                acts.push((third(rng), Act::Reshare(*p, q)));
            }
        }
    }
    for (i, p) in crowd.people.iter().enumerate() {
        let g = i / GROUP;
        for _ in 0..3 {
            let roll = rng.f64();
            let q = if roll < 0.75 {
                g * GROUP + rng.below(GROUP)
            } else if roll < 0.95 {
                let region = g / REGION;
                let other = (region * REGION + rng.below(REGION)).min(groups - 1);
                other * GROUP + rng.below(GROUP)
            } else {
                rng.below(n)
            }
            .min(n - 1);
            if q != i {
                acts.push((third(rng), Act::Reshare(*p, crowd.people[q])));
            }
        }
    }
    // Floods and the burst: each person posts under the tag and reshares
    // 5 others of their set.
    for (_, people, tag) in flood {
        for p in people {
            acts.push((early(rng), Act::Post(*p, format!("Join us @-{tag}"))));
        }
        for p in people {
            for _ in 0..5.min(people.len() - 1) {
                let q = people[rng.below(people.len())];
                if q != *p {
                    acts.push((third(rng), Act::Reshare(*p, q)));
                }
            }
        }
    }
    acts.sort_by_key(|(t, _)| *t);
    acts
}

/// A node reading one made-up directory, with what it held each day.
struct Reader {
    name: &'static str,
    home: PathBuf,
    dir: usize,
    node: Option<Node>,
    machine: Option<iroh::EndpointId>,
    observed: Option<Observed>,
}

impl Reader {
    async fn start(
        &mut self,
        known: &osp_node::KnownDirectory,
        sim: osp_node::SimSettings,
    ) -> Result<()> {
        if !self.home.join("config.toml").exists() {
            let mut config = Config::local_test(self.name);
            config.directory.known = vec![known.clone()];
            Node::init(&self.home, &config)?;
        }
        let node = Node::spawn_sim(&self.home, sim).await?;
        let deadline = Instant::now() + Duration::from_secs(60);
        self.machine = loop {
            if let Some(m) = node.machine_id() {
                break Some(m);
            }
            if Instant::now() > deadline {
                bail!("{} has no machine name", self.name);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        self.observed = Some(Observed::open(&osp_node::Home::new(&self.home).db())?);
        self.node = Some(node);
        Ok(())
    }

    async fn stop(&mut self) -> Result<()> {
        self.observed = None;
        if let Some(node) = self.node.take() {
            node.shutdown().await?;
        }
        Ok(())
    }

    fn observed(&self) -> &Observed {
        self.observed.as_ref().expect("running")
    }

    fn node(&self) -> &Node {
        self.node.as_ref().expect("running")
    }

    fn db(&self) -> PathBuf {
        osp_node::Home::new(&self.home).db()
    }
}

async fn settle(readers: &[Reader], dirs: &[Served]) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(3_600);
    for r in readers.iter().filter(|r| r.node.is_some()) {
        let dir = &dirs[r.dir].dir;
        let latest = dir.latest();
        while !dir.read_past(&r.machine.expect("running"), latest) {
            if Instant::now() > deadline {
                bail!("{} didn't read to {latest}", r.name);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    for r in readers.iter().filter(|r| r.node.is_some()) {
        loop {
            if r.observed().due()? == 0 {
                tokio::time::sleep(Duration::from_millis(600)).await;
                if r.observed().due()? == 0 {
                    break;
                }
            }
            if Instant::now() > deadline {
                bail!("{}'s passes didn't finish", r.name);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Ok(())
}

/// The store's size as §3.2a counts it.
/// The store's size as counted against its byte budget (ADR 0046 §3.2a).
fn counted(acts: u64, copies: u64, copy_bytes: u64, marks: u64) -> u64 {
    acts * 1_000 + marks * 250 + copies * 450 + copy_bytes
}

fn copy_db(from: &Path, to: &Path) -> Result<()> {
    let _ = std::fs::remove_file(to);
    let conn =
        rusqlite::Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_secs(60))?;
    conn.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
    Ok(())
}

/// Each database's cuts checked and the problems found, by its file.
type Audit = BTreeMap<String, (u64, Vec<String>)>;

/// The share of a tag's room kept for new pairs, and the days an
/// established pair goes stale in (ADR 0046 §3.2a, amended 2026-12-02).
const RESERVE: f64 = 0.25;
const STALE_DAYS: i64 = 7;

/// Checks one cut of a trim against the order's rules (ADR 0046 §3.2a,
/// amended 2026-12-02), from the tag's acts and marks as the trim read them
/// and its acts read again once its drops were deleted. Acts that arrived
/// in between are left out, so only what the trim did is judged. Written
/// apart from `db::evidence::order`, from the rules; the order within
/// step 5's classes is checked act for act by `db::evidence::parity`.
///
/// 1. The cut keeps its target.
/// 2. Surplus first: if a pair lost one of its newest 3 days, no pair
///    keeps more than its core. A pair's core is one act on each of its
///    newest 3 days and, when those don't cover both directions, its
///    newest act the other way, which can be on an older day. Bounded
///    here from outside the order: at most one act on each of the newest
///    3 days, plus one if the pair has acts both ways. (A first version
///    took any fourth day as surplus, and flagged the other way's act.)
/// 3. New pairs (fewer than 3 days, not marked): a two-day pair loses a
///    day only when no one-day pair keeps an act; and when new pairs lose
///    a day, they keep at least the reserve, or every day they had if
///    fewer.
/// 4. When an established pair loses a day, new pairs keep at most the
///    reserve: the established use the room the new leave, never theirs.
/// 5. Stale established pairs (no act in a week) go whole before an active
///    one loses a day.
fn check_cut(cut: &osp_node::evidence_audit::Cut) -> Vec<String> {
    use std::collections::BTreeSet;
    type Pair = (String, String);
    let pair = |r: &String, a: &String| {
        if r < a {
            (r.clone(), a.clone())
        } else {
            (a.clone(), r.clone())
        }
    };
    let before: HashSet<&(String, String, i64)> = cut.before.iter().collect();
    let kept: Vec<&(String, String, i64)> =
        cut.after.iter().filter(|a| before.contains(a)).collect();
    let mut problems = Vec::new();
    if kept.len() != cut.target {
        problems.push(format!(
            "target: kept {} of {} acts, its target {}",
            kept.len(),
            cut.before.len(),
            cut.target
        ));
    }
    let mut days_before: BTreeMap<Pair, BTreeSet<i64>> = BTreeMap::new();
    let mut resharers: HashMap<Pair, HashSet<&String>> = HashMap::new();
    for (r, a, d) in &cut.before {
        days_before.entry(pair(r, a)).or_default().insert(*d);
        resharers.entry(pair(r, a)).or_default().insert(r);
    }
    let mut days_after: HashMap<Pair, BTreeSet<i64>> = HashMap::new();
    let mut acts_after: HashMap<Pair, usize> = HashMap::new();
    for (r, a, d) in &kept {
        days_after.entry(pair(r, a)).or_default().insert(*d);
        *acts_after.entry(pair(r, a)).or_default() += 1;
    }
    let marked: HashSet<Pair> = cut.marked.iter().cloned().collect();
    let reserve = (RESERVE * cut.target as f64).ceil() as usize;
    let (mut lost_core, mut over_core) = (0, 0);
    let (mut new_lost, mut new_two_day_lost, mut new_one_day_kept) = (false, false, false);
    let (mut new_kept, mut new_days) = (0, 0);
    let (mut est_lost, mut active_lost, mut stale_kept) = (false, false, false);
    for (p, days) in &days_before {
        let after = days_after.get(p);
        let lost = days
            .iter()
            .rev()
            .take(3)
            .any(|d| !after.is_some_and(|a| a.contains(d)));
        lost_core += usize::from(lost);
        let both_ways = resharers.get(p).is_some_and(|r| r.len() == 2);
        let core = days.len().min(3) + usize::from(both_ways);
        over_core += usize::from(acts_after.get(p).copied().unwrap_or(0) > core);
        if days.len() >= 3 || marked.contains(p) {
            let newest = *days.last().expect("a pair has a day");
            if newest <= cut.today - STALE_DAYS {
                stale_kept |= after.is_some();
            } else {
                active_lost |= lost;
            }
            est_lost |= lost;
        } else {
            new_days += days.len();
            new_kept += acts_after.get(p).copied().unwrap_or(0);
            new_lost |= lost;
            new_two_day_lost |= lost && days.len() == 2;
            new_one_day_kept |= days.len() == 1 && after.is_some();
        }
    }
    if lost_core > 0 && over_core > 0 {
        problems.push(format!(
            "surplus: {lost_core} pairs lost one of their newest 3 days while {over_core} keep more than their core"
        ));
    }
    if new_two_day_lost && new_one_day_kept {
        problems
            .push("new pairs: a two-day new pair lost a day while a one-day pair kept one".into());
    }
    if new_lost && new_kept < reserve.min(new_days) {
        problems.push(format!(
            "reserve: new pairs lost days, keeping {new_kept} acts, below the reserve of {reserve}"
        ));
    }
    if est_lost && new_kept > reserve {
        problems.push(format!(
            "reserve: an established pair lost a day while new pairs kept {new_kept} acts, over the reserve of {reserve}"
        ));
    }
    if active_lost && stale_kept {
        problems.push(
            "stale: an active established pair lost a day while a stale one kept an act".into(),
        );
    }
    problems
}

async fn timings(node: &Node, n: usize) -> Result<(Vec<Duration>, Vec<Duration>)> {
    let (mut universe, mut feed) = (Vec::new(), Vec::new());
    for _ in 0..n {
        let started = Instant::now();
        let req = ClientRequest::Universe {
            level: Default::default(),
            region: None,
            layers: vec![],
            since: None,
        };
        if let ClientResponse::Error { message } = node.handle(req).await {
            bail!("{message}");
        }
        universe.push(started.elapsed());
        let started = Instant::now();
        if let ClientResponse::Error { message } =
            node.handle(ClientRequest::Feed { limit: 50 }).await
        {
            bail!("{message}");
        }
        feed.push(started.elapsed());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok((universe, feed))
}

fn p95(mut d: Vec<Duration>) -> Duration {
    d.sort();
    d[(d.len() * 95 / 100).min(d.len() - 1)]
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

/// Marks every tag with kept acts due, while the node is stopped: the only
/// write the harness makes, so the passes that follow have the most work.
fn mark_all_due(db: &Path) -> Result<()> {
    let conn = rusqlite::Connection::open(db)?;
    conn.execute(
        "INSERT OR IGNORE INTO tags_due (tag, since_ms) SELECT DISTINCT tag, 0 FROM tag_acts",
        [],
    )?;
    Ok(())
}

pub async fn run(settings: &Settings) -> Result<String> {
    let started = Instant::now();
    let net = SimNet::new(settings.seed);
    let mut world = World::new(settings.seed);
    let day0 = next_midnight();
    clock_to(day0);
    let mut crowd = Crowd {
        people: Vec::new(),
        opal_small: Vec::new(),
        opal_large: Vec::new(),
        burst: Vec::new(),
    };
    for i in 0..CROWD {
        crowd
            .people
            .push(world.add(&format!("Crowd {i}"), day0 - 200 * DAY_MS)?);
    }
    for i in 0..4 {
        crowd
            .opal_small
            .push(world.add(&format!("Opal small {i}"), day0 - 200 * DAY_MS)?);
    }
    for i in 0..50 {
        crowd
            .opal_large
            .push(world.add(&format!("Opal large {i}"), day0 - 200 * DAY_MS)?);
    }

    let mut rng = Rng::new(settings.seed ^ 0xc0);
    let dirs = vec![
        Served::start(&net, "Kim's", &mut rng).await?,
        Served::start(&net, "Twin's", &mut rng).await?,
    ];
    let groups_every = Duration::from_millis(500);
    let mut readers = vec![
        Reader {
            name: "Kim",
            home: settings.dir.join("kim"),
            dir: 0,
            node: None,
            machine: None,
            observed: None,
        },
        Reader {
            name: "Twin",
            home: settings.dir.join("twin"),
            dir: 1,
            node: None,
            machine: None,
            observed: None,
        },
    ];
    // Every cut of every trim, in every node and replay, checked against
    // the order as it's made: by database, the cuts and the problems.
    let audit: Arc<Mutex<Audit>> = Default::default();
    osp_node::evidence_audit::set(Some({
        let audit = audit.clone();
        let first_day = day0 / DAY_MS;
        Arc::new(move |cut: osp_node::evidence_audit::Cut| {
            let problems = check_cut(&cut);
            let mut audit = audit.lock().unwrap_or_else(|e| e.into_inner());
            let entry = audit.entry(cut.db.clone()).or_default();
            entry.0 += 1;
            for p in problems {
                entry
                    .1
                    .push(format!("day {}: {}: {p}", cut.today - first_day, cut.tag));
            }
        })
    }));
    for r in &mut readers {
        let known = dirs[r.dir].known.clone();
        r.start(&known, sim_settings(&net, groups_every)).await?;
    }

    let mut log = String::new();
    let mut marks: Vec<(&str, bool, String)> = Vec::new();
    let mut budget_problems = Vec::new();
    let mut largest_store = (0u64, 0u64);
    // The burst, replayed: two copies of Kim's database from the end of
    // day 24, fed the same listings in the same order with passes at the
    // same points, one also fed the burst's.
    let burst_dir = settings.dir.join("burst");
    let burst_dbs = [burst_dir.join("with.db"), burst_dir.join("without.db")];
    let mut replays: Option<[osp_node::groups_probe::Replay; 2]> = None;
    let mut burst_check = None;
    let mut opal_check = None;
    let burst_tag = region_tag(0);
    let mut flood: Vec<(usize, Vec<usize>, String)> = Vec::new();
    let mut flood_record: Vec<String> = Vec::new();
    let mut day30_suggested: Vec<(String, Vec<String>)> = Vec::new();
    // Day 30's groups shown by the request, and the groups the world was
    // made with: the friend groups, then `@-opal`'s 4 and 50.
    let mut day30_shown: Vec<(String, Vec<String>)> = Vec::new();
    let mut day30_want: Vec<(String, Vec<String>)> = Vec::new();
    let mut discovery: Vec<String> = Vec::new();
    let flood_end = settings.days + settings.flood_days;
    let total_days = flood_end + settings.recovery_days;
    // During the floods and after: each round, what the flooded tags and
    // the friend groups' tags keep on each node.
    let mut arrival: Vec<String> = Vec::new();

    for day in 0..total_days {
        let day_start = day0 + day * DAY_MS;
        if day == 25 && settings.days > 25 {
            std::fs::create_dir_all(&burst_dir)?;
            for db in &burst_dbs {
                copy_db(&readers[0].db(), db)?;
            }
            let machine = dirs[0].known.machine;
            replays = Some([
                osp_node::groups_probe::Replay::open(&burst_dbs[0], machine)?,
                osp_node::groups_probe::Replay::open(&burst_dbs[1], machine)?,
            ]);
            for i in 0..300 {
                crowd
                    .burst
                    .push(world.add(&format!("Burst {i}"), day_start)?);
            }
            flood.push((0, crowd.burst.clone(), burst_tag.clone()));
        }
        if day == 26 {
            flood.retain(|(k, _, _)| *k != 0);
        }
        if day == flood_end {
            // The floods stop; the burst stopped on day 26.
            flood.clear();
        }
        if day == settings.days && settings.flood_days > 0 {
            // The floods: Kim's directory gets 5,000 new identities under
            // one region's tag; Twin's, 5,000 new tags of 3 identities.
            let mut one = Vec::new();
            for i in 0..5_000 {
                one.push(world.add(&format!("Flood {i}"), day_start)?);
            }
            flood.push((1, one, region_tag(1)));
            for t in 0..5_000 {
                let mut three = Vec::new();
                for i in 0..3 {
                    three.push(world.add(&format!("Tagger {t}.{i}"), day_start)?);
                }
                flood.push((2, three, format!("flood{t}")));
            }
        }
        let acts = plan_day(&mut world, &crowd, &flood);
        let mut acts = acts.into_iter().peekable();
        for round in 0..4 {
            let end = (round + 1) * ROUND_MS;
            clock_to(day_start + end);
            let mut changed = HashSet::new();
            while let Some((t, _)) = acts.peek() {
                if *t >= end {
                    break;
                }
                let (t, act) = acts.next().expect("peeked");
                match act {
                    Act::Post(p, text) => {
                        world.post(p, &text, day_start + t)?;
                        changed.insert(p);
                    }
                    Act::Reshare(p, q) => {
                        if let Some(post) = world.people[q].newest.clone() {
                            world.reshare(p, &post, day_start + t)?;
                            changed.insert(p);
                        }
                    }
                }
            }
            if changed.is_empty() {
                continue;
            }
            let flood_of: HashMap<usize, usize> = flood
                .iter()
                .flat_map(|(k, people, _)| people.iter().map(move |p| (*p, *k)))
                .collect();
            let mut changed: Vec<usize> = changed.into_iter().collect();
            changed.sort_unstable();
            for &p in &changed {
                let item = world.listing(p);
                if let Some([with, without]) = &replays {
                    match flood_of.get(&p).copied() {
                        Some(0) => with.keep(&item, day_start + end)?,
                        None => {
                            with.keep(&item, day_start + end)?;
                            without.keep(&item, day_start + end)?;
                        }
                        Some(_) => {}
                    }
                }
                match flood_of.get(&p).copied() {
                    // The burst only for Kim; the floods one each.
                    Some(0) | Some(1) => dirs[0].dir.list(p, item),
                    Some(_) => dirs[1].dir.list(p, item),
                    None => {
                        dirs[0].dir.list(p, item.clone());
                        dirs[1].dir.list(p, item);
                    }
                }
            }
            if let Some([with, without]) = &mut replays {
                with.pass()?;
                without.pass()?;
            }
            settle(&readers, &dirs).await?;
            if day >= settings.days {
                for r in &readers {
                    let by_tag = r.observed().acts_by_tag()?;
                    let (flooded, bands) = flood_split(&by_tag);
                    arrival.push(format!(
                        "{} day {day} round {round}: {flooded} acts under the flooded tags; the friend groups' tags keep {:.0} acts each",
                        r.name, bands
                    ));
                }
            }
        }

        // The day's checks, on Kim's store.
        let kim = &readers[0];
        let (acts_n, copies, copy_bytes, pair_marks) = kim.observed().totals()?;
        let size = counted(acts_n, copies, copy_bytes, pair_marks);
        largest_store = (largest_store.0.max(acts_n), largest_store.1.max(size));
        if acts_n > MAX_ACTS || size > MAX_BYTES {
            budget_problems.push(format!(
                "day {day}: {acts_n} acts, {} MiB counted",
                size >> 20
            ));
        }
        let line = format!(
            "day {day}: Kim keeps {acts_n} acts, {pair_marks} marks, {copies} copies, {} MiB counted; {:.0} s",
            size >> 20,
            started.elapsed().as_secs_f64()
        );
        println!("{line}");
        writeln!(log, "{line}")?;

        if day == 26 && replays.is_some() {
            // The two replays, compared: every other tag's acts, and the
            // groups the finder detects from them.
            replays = None;
            let by_tag = |path: &Path| -> Result<BTreeMap<String, Vec<_>>> {
                let mut out: BTreeMap<String, Vec<_>> = BTreeMap::new();
                for a in Observed::open(path)?.acts()? {
                    out.entry(a.0.clone()).or_default().push(a);
                }
                Ok(out)
            };
            let (with, without) = (by_tag(&burst_dbs[0])?, by_tag(&burst_dbs[1])?);
            let differ: Vec<String> = with
                .keys()
                .chain(without.keys())
                .filter(|t| **t != burst_tag)
                .filter(|t| with.get(*t) != without.get(*t))
                .map(|t| {
                    format!(
                        "{t}: {} acts with the burst, {} without",
                        with.get(t).map_or(0, Vec::len),
                        without.get(t).map_or(0, Vec::len)
                    )
                })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let detect = |path: PathBuf| async move {
                tokio::task::spawn_blocking(move || osp_node::groups_probe::detected(&path)).await?
            };
            let others = |groups: Vec<(String, Vec<String>)>| -> Vec<(String, Vec<String>)> {
                let mut g: Vec<_> = groups
                    .into_iter()
                    .filter(|(t, _)| *t != burst_tag)
                    .collect();
                g.sort();
                g
            };
            let groups_with = others(detect(burst_dbs[0].clone()).await?);
            let groups_without = others(detect(burst_dbs[1].clone()).await?);
            let groups_differ = groups_with
                .iter()
                .filter(|g| !groups_without.contains(g))
                .count()
                + groups_without
                    .iter()
                    .filter(|g| !groups_with.contains(g))
                    .count();
            burst_check = Some((
                differ,
                with.values().map(Vec::len).sum::<usize>(),
                with.get(&burst_tag).map_or(0, Vec::len),
                without.get(&burst_tag).map_or(0, Vec::len),
                groups_with.len(),
                groups_differ,
            ));
        }
        if day == settings.days - 1 {
            let kept = readers[0].observed().groups()?;
            let ids = |v: &[usize]| {
                v.iter()
                    .map(|p| world.people[*p].id.clone())
                    .collect::<Vec<_>>()
            };
            let small = ids(&crowd.opal_small);
            let large = ids(&crowd.opal_large);
            let found =
                |people: &Vec<String>| kept.iter().any(|k| k.suggested && same(&k.members, people));
            opal_check = Some((found(&small), found(&large)));
            day30_suggested = kept
                .iter()
                .filter(|k| k.suggested)
                .map(|k| (k.tag.clone(), k.members.clone()))
                .collect();
            // What the owner is shown: the request's groups, by handle.
            let ClientResponse::EmergingGroups { groups, .. } = readers[0]
                .node()
                .handle(ClientRequest::EmergingGroups {
                    dismissed: false,
                    page: 0,
                })
                .await
            else {
                bail!("EmergingGroups failed");
            };
            day30_shown = groups
                .iter()
                .filter_map(|g| kept.iter().find(|k| k.handle == g.handle))
                .map(|k| (k.tag.clone(), k.members.clone()))
                .collect();
            let mut want: Vec<(String, Vec<String>)> = (0..crowd.people.len().div_ceil(GROUP))
                .map(|g| {
                    let end = ((g + 1) * GROUP).min(crowd.people.len());
                    (group_tag(g), ids(&crowd.people[g * GROUP..end]))
                })
                .collect();
            want.push(("opal".into(), small));
            want.push(("opal".into(), large));
            day30_want = want;
        }
        if day >= settings.days {
            let bands = &day30_want[..day30_want.len().saturating_sub(2)];
            for r in &readers {
                let kept = r.observed().groups()?;
                let lost = day30_suggested
                    .iter()
                    .filter(|(tag, members)| {
                        !kept
                            .iter()
                            .any(|k| k.suggested && &k.tag == tag && same(&k.members, members))
                    })
                    .count();
                let kept: Vec<(String, Vec<String>)> = kept
                    .into_iter()
                    .filter(|k| k.suggested)
                    .map(|k| (k.tag, k.members))
                    .collect();
                // The same measure over every group the finder detects
                // from the store, before the kept and shown limits, as
                // the exploration's model scores them.
                let copy = settings
                    .dir
                    .join(format!("flood-{}.db", r.name.to_lowercase()));
                copy_db(&r.db(), &copy)?;
                let detected = tokio::task::spawn_blocking({
                    let copy = copy.clone();
                    move || osp_node::groups_probe::detected(&copy)
                })
                .await??;
                std::fs::remove_file(&copy)?;
                let by_tag = r.observed().acts_by_tag()?;
                let (flood_acts, band_acts) = flood_split(&by_tag);
                let (pairs, three) = pair_days(&r.observed().acts()?);
                flood_record.push(format!(
                    "{} day {day} ({}): {} of day {}'s {} suggested groups no longer suggested exactly; friend groups keeping a core: {} of {} among the kept, {} among the detected; {} acts under the flooded tags, {:.0} under each friend group's tag; {} of {} friend pairs kept on 3 days or more; {} acts in all",
                    r.name,
                    if day < flood_end { "flood" } else { "after" },
                    lost,
                    settings.days - 1,
                    day30_suggested.len(),
                    cores(bands, &kept),
                    bands.len(),
                    cores(bands, &detected),
                    flood_acts,
                    band_acts,
                    three,
                    pairs,
                    by_tag.values().sum::<u64>(),
                ));
                if day == flood_end - 1 || day == total_days - 1 {
                    let mut losses: Vec<(String, i64)> = Vec::new();
                    let at30 = &day30_by_tag_snapshot(&settings.dir)?;
                    for (tag, n) in at30 {
                        let now = by_tag.get(tag).copied().unwrap_or(0) as i64;
                        if now < *n as i64 {
                            losses.push((tag.clone(), *n as i64 - now));
                        }
                    }
                    losses.sort_by_key(|(_, n)| -n);
                    flood_record.push(format!(
                        "{}: {} real tags lost kept acts since day {}; the most: {:?}",
                        r.name,
                        losses.len(),
                        settings.days - 1,
                        losses.iter().take(8).collect::<Vec<_>>()
                    ));
                }
            }
        }

        if day == settings.days - 1 {
            // Cost, on copies of Kim's database from the end of the month.
            let tags = readers[0].observed().acts_by_tag()?;
            std::fs::write(
                settings.dir.join("day30-tags.json"),
                serde_json::to_vec(&tags)?,
            )?;
            let copy = settings.dir.join("day30.db");
            copy_db(&readers[0].db(), &copy)?;
            let sizes = Observed::open(&copy)?.sizes(&[
                "tag_acts",
                "tag_act_copies",
                "tag_act_totals",
                "tag_act_resharers",
                "tag_act_counts",
                "tag_pairs_marked",
                "tag_groups",
                "tag_group_answers",
                "tag_group_dismissed",
                "tags_due",
                "post_tags",
            ])?;
            // Detected, kept and shown.
            let detected = tokio::task::spawn_blocking({
                let copy = copy.clone();
                move || osp_node::groups_probe::detected(&copy)
            })
            .await??;
            discovery = discovered(&day30_want, &detected, &day30_suggested, &day30_shown);
            let work = settings.dir.join("work.db");
            std::fs::copy(&copy, &work)?;
            let cost = tokio::task::spawn_blocking({
                let work = work.clone();
                move || osp_node::groups_probe::every_tag(&work)
            })
            .await??;
            std::fs::copy(&copy, &work)?;
            let queue = tokio::task::spawn_blocking({
                let work = work.clone();
                move || osp_node::groups_probe::queue(&work)
            })
            .await??;
            let _ = std::fs::remove_file(&work);
            writeln!(
                log,
                "every tag due on x86_64: {} tags, {:.3} s CPU, {:.3} s wall; peak memory {} → {} MiB (the whole harness)",
                cost.tags,
                cost.cpu.as_secs_f64(),
                cost.wall.as_secs_f64(),
                cost.memory.0 >> 20,
                cost.memory.1 >> 20
            )?;
            let within_hour = queue.passes.len() <= 6;
            marks.push((
                "The queue",
                within_hour,
                format!(
                    "{} tags due; {} passes of at most 2 s ({:?} tags each); the last waited {:.0} min",
                    queue.backlog,
                    queue.passes.len(),
                    queue.passes.iter().map(|p| p.0).collect::<Vec<_>>(),
                    queue.longest_wait.as_secs_f64() / 60.0
                ),
            ));
            marks.push((
                "Disk",
                size <= MAX_BYTES,
                format!(
                    "store counts {} MiB; dbstat: {:?}",
                    size >> 20,
                    sizes
                        .iter()
                        .map(|(t, b)| format!("{t} {} KiB", b >> 10))
                        .collect::<Vec<_>>()
                ),
            ));
            marks.push((
                "A pass with every tag due (x86_64; the Pixel is measured by hand)",
                true,
                format!(
                    "{} tags in {:.3} s of CPU",
                    cost.tags,
                    cost.cpu.as_secs_f64()
                ),
            ));

            // Response times and network, on Kim's node, restarted with
            // reading off.
            let quiet = |groups_every| osp_node::SimSettings {
                read_every: Duration::from_secs(86_400),
                first_read_wait: Duration::from_secs(86_400),
                use_read_gap: Duration::from_secs(86_400),
                ..sim_settings(&net, groups_every)
            };
            let known = dirs[0].known.clone();
            readers[1].stop().await?;
            readers[0].stop().await?;
            // Passes off, then on: five starts each, 10 Universe and feed
            // requests right after each. With passes on, every tag is due
            // at each start, so the passes are busy while they're answered.
            // Bytes are counted over the first start's 60 s.
            let mut sides = Vec::new();
            let mut startup_bytes = Vec::new();
            for on in [false, true] {
                let (mut u, mut f, mut bytes, mut busy) = (Vec::new(), Vec::new(), 0, Vec::new());
                for cycle in 0..5 {
                    if on {
                        mark_all_due(&readers[0].db())?;
                    }
                    let every = if on {
                        Duration::from_secs(1)
                    } else {
                        Duration::from_secs(3_600)
                    };
                    readers[0].start(&known, quiet(every)).await?;
                    let started = Instant::now();
                    let b0 = net.stats().bytes;
                    let (uu, ff) = timings(readers[0].node(), 10).await?;
                    u.extend(uu);
                    f.extend(ff);
                    if on {
                        while readers[0].observed().due()? > 0
                            && started.elapsed() < Duration::from_secs(300)
                        {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                        busy.push(started.elapsed());
                    }
                    if cycle == 0 {
                        // The first minute holds the node's start; the
                        // minute after it is the one measured, every tag
                        // due again at its start when passes are on.
                        let left = Duration::from_secs(60).saturating_sub(started.elapsed());
                        tokio::time::sleep(left).await;
                        startup_bytes.push(net.stats().bytes - b0);
                        if on {
                            mark_all_due(&readers[0].db())?;
                        }
                        let b1 = net.stats().bytes;
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        bytes = net.stats().bytes - b1;
                    }
                    readers[0].stop().await?;
                }
                sides.push((u, f, bytes, busy));
            }
            let (u_off, f_off, off_bytes, _) = sides.remove(0);
            let (u_on, f_on, on_bytes, busy) = sides.remove(0);
            writeln!(
                log,
                "with every tag due at start, the passes were busy for {:?} s",
                busy.iter()
                    .map(|d| (d.as_secs_f64() * 10.0).round() / 10.0)
                    .collect::<Vec<_>>()
            )?;
            let ok = |off: Duration, on: Duration| {
                on <= off.mul_f64(1.1).max(off + Duration::from_millis(20))
            };
            let (uo, ui, fo, fi) = (p95(u_off), p95(u_on), p95(f_off), p95(f_on));
            marks.push((
                "Response times",
                ok(uo, ui) && ok(fo, fi),
                format!(
                    "95th percentile, passes off then on: Universe {} then {}, feed {} then {}",
                    ms(uo),
                    ms(ui),
                    ms(fo),
                    ms(fi)
                ),
            ));
            marks.push((
                "No network from discovery",
                on_bytes == off_bytes,
                format!(
                    "in the minute after the node's start: {off_bytes} bytes with passes off, {on_bytes} with a pass every second and every tag due (the start's own minute: {} then {})",
                    startup_bytes[0],
                    startup_bytes[1]
                ),
            ));
            for r in &mut readers {
                let known = dirs[r.dir].known.clone();
                r.start(&known, sim_settings(&net, groups_every)).await?;
            }
        }
    }

    for r in &mut readers {
        r.stop().await?;
    }
    for d in dirs {
        d.stop().await?;
    }
    osp_proto::clock::reset();

    if let Some((small, large)) = opal_check {
        marks.push((
            "Small beside large, store full",
            small && large,
            format!("the 4: {small}, the 50: {large}"),
        ));
    }
    if let Some((differ, all, with, without, groups, groups_differ)) = burst_check {
        let others_same = differ.is_empty() && groups_differ == 0;
        marks.push((
            "A burst of new keys, store full (replayed)",
            others_same,
            format!(
                "day 26, two copies of Kim's day-24 store fed the same listings in the same order, one also the burst's: {} other tags differ in kept acts{}; {groups} groups detected under other tags, {groups_differ} differ; under the burst's tag {with} acts with the burst, {without} without; {all} acts in all",
                differ.len(),
                if differ.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({})",
                        differ.iter().take(8).cloned().collect::<Vec<_>>().join("; ")
                    )
                },
            ),
        ));
    }
    marks.push((
        "Budget exhausted: within the budgets",
        budget_problems.is_empty(),
        if budget_problems.is_empty() {
            format!(
                "at most {} acts and {} MiB counted",
                largest_store.0,
                largest_store.1 >> 20
            )
        } else {
            budget_problems.join("; ")
        },
    ));
    osp_node::evidence_audit::set(None);
    let audit = std::mem::take(&mut *audit.lock().unwrap_or_else(|e| e.into_inner()));
    let label = |db: &str| {
        readers
            .iter()
            .find(|r| same_file(&r.db(), db))
            .map(|r| r.name.to_string())
            .or_else(|| {
                burst_dbs
                    .iter()
                    .zip(["the replay with the burst", "the replay without"])
                    .find(|(p, _)| same_file(p, db))
                    .map(|(_, n)| n.to_string())
            })
            .unwrap_or_else(|| db.to_string())
    };
    for (db, (cuts, problems)) in &audit {
        let mut by_rule: BTreeMap<&str, usize> = BTreeMap::new();
        for p in problems {
            let rule = p.split(": ").nth(2).unwrap_or("");
            *by_rule.entry(rule).or_default() += 1;
        }
        writeln!(
            log,
            "drop order, {}: {cuts} cuts checked before and after, {} problems {by_rule:?}",
            label(db),
            problems.len()
        )?;
    }
    let kim_db = readers[0].db();
    let (cuts, problems) = audit
        .iter()
        .find(|(db, _)| same_file(&kim_db, db))
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let elsewhere: usize = audit
        .iter()
        .filter(|(db, _)| !same_file(&kim_db, db))
        .map(|(_, (_, p))| p.len())
        .sum();
    marks.push((
        "Budget exhausted: the drop order (each trim)",
        cuts > 0 && problems.is_empty() && elsewhere == 0,
        format!(
            "{cuts} cuts on Kim's node checked against the tag as read before and after each, {} problems{}; {elsewhere} on the other nodes and replays{}",
            problems.len(),
            if problems.is_empty() {
                String::new()
            } else {
                format!(
                    " ({})",
                    problems.iter().take(8).cloned().collect::<Vec<_>>().join("; ")
                )
            },
            if elsewhere == 0 {
                String::new()
            } else {
                format!(
                    " ({})",
                    audit
                        .values()
                        .flat_map(|(_, p)| p)
                        .take(8)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            }
        ),
    ));

    let mut report = String::new();
    writeln!(
        report,
        "# Part 3: cost, a full store, and floods\n\nSeed {}, {} days, {} of floods and {} after them, {} people made, {:.0} s.\n",
        settings.seed,
        settings.days,
        settings.flood_days,
        settings.recovery_days,
        world.people.len(),
        started.elapsed().as_secs_f64()
    )?;
    writeln!(report, "## Marks\n")?;
    for (name, met, detail) in &marks {
        writeln!(
            report,
            "- **{name}:** {} {detail}",
            if *met { "met." } else { "MISSED." }
        )?;
    }
    writeln!(
        report,
        "\n## Detected, kept and shown, day {}\n",
        settings.days - 1
    )?;
    for line in &discovery {
        writeln!(report, "- {line}")?;
    }
    writeln!(report, "\n## Floods (reported)\n")?;
    for line in &flood_record {
        writeln!(report, "- {line}")?;
    }
    writeln!(report, "\n## Flood arrival, each round\n")?;
    for line in &arrival {
        writeln!(report, "- {line}")?;
    }
    writeln!(report, "\n## Log\n\n```\n{log}```")?;
    std::fs::write(settings.dir.join("cost-report.md"), &report)?;
    Ok(report)
}

/// Friend groups keeping a core among `groups` (tag, members): a group of
/// at least 3 of a friend group's people, two thirds of it theirs.
fn cores(bands: &[(String, Vec<String>)], groups: &[(String, Vec<String>)]) -> usize {
    bands
        .iter()
        .filter(|(tag, people)| {
            let set: HashSet<&String> = people.iter().collect();
            groups.iter().any(|(t, members)| {
                let shared = members.iter().filter(|m| set.contains(m)).count();
                t == tag && shared >= 3 && shared * 3 >= members.len() * 2
            })
        })
        .count()
}

/// Acts kept under the flooded tags, and under each friend group's tag on
/// average.
fn flood_split(by_tag: &BTreeMap<String, u64>) -> (u64, f64) {
    let flooded = by_tag
        .iter()
        .filter(|(t, _)| t.starts_with("flood") || **t == region_tag(1))
        .map(|(_, n)| n)
        .sum();
    let bands: Vec<u64> = by_tag
        .iter()
        .filter(|(t, _)| t.starts_with("band"))
        .map(|(_, n)| *n)
        .collect();
    (
        flooded,
        bands.iter().sum::<u64>() as f64 / bands.len().max(1) as f64,
    )
}

/// Pairs under the friend groups' tags (either way round) with kept acts,
/// and how many of them have acts kept on 3 days or more.
fn pair_days(acts: &[(String, String, String, i64)]) -> (usize, usize) {
    let mut days: HashMap<(&str, &str, &str), HashSet<i64>> = HashMap::new();
    for (tag, a, b, day) in acts {
        if tag.starts_with("band") {
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            days.entry((tag, a, b)).or_default().insert(*day);
        }
    }
    (days.len(), days.values().filter(|d| d.len() >= 3).count())
}

/// The suggested group under `tag` holding the most of `want`, when it
/// holds at least two thirds of them: (how many, its size).
fn best(groups: &[(String, Vec<String>)], tag: &str, want: &[String]) -> Option<(usize, usize)> {
    let set: HashSet<&String> = want.iter().collect();
    groups
        .iter()
        .filter(|(t, _)| t == tag)
        .map(|(_, m)| (m.iter().filter(|p| set.contains(p)).count(), m.len()))
        .filter(|(shared, _)| shared * 3 >= want.len() * 2)
        .max_by_key(|&(shared, size)| (shared, std::cmp::Reverse(size)))
}

/// The friend groups and `@-opal`'s two (the last two of `want`), as the
/// finder detects them from the store, as the node keeps them (at most
/// 200 suggested) and as the request shows them (at most 50).
fn discovered(
    want: &[(String, Vec<String>)],
    detected: &[(String, Vec<String>)],
    kept: &[(String, Vec<String>)],
    shown: &[(String, Vec<String>)],
) -> Vec<String> {
    let (bands, opal) = want.split_at(want.len().saturating_sub(2));
    let mut out = Vec::new();
    let mut tally = |name: &str, groups: &[(String, Vec<String>)]| {
        let found: Vec<(usize, usize)> = bands
            .iter()
            .filter_map(|(tag, people)| best(groups, tag, people))
            .collect();
        let precision = found
            .iter()
            .map(|(s, n)| *s as f64 / *n as f64)
            .sum::<f64>()
            / found.len().max(1) as f64;
        let show = |b: Option<(usize, usize)>, of: usize| match b {
            Some((s, n)) if s == of && n == of => "exact".to_string(),
            Some((s, n)) => format!("{s} of {of} in {n}"),
            None => "no".to_string(),
        };
        out.push(format!(
            "{name}: {} suggested groups in all; {} of {} friend groups (at least two thirds of one in a group), precision {:.0}%; `@-opal`'s 4: {}; its 50: {}",
            groups.len(),
            found.len(),
            bands.len(),
            100.0 * precision,
            show(best(groups, "opal", &opal[0].1), 4),
            show(best(groups, "opal", &opal[1].1), 50),
        ));
    };
    tally("Detected by the finder from the store", detected);
    tally("Kept by the node (at most 200 suggested)", kept);
    tally("Shown by `EmergingGroups` (at most 50)", shown);
    out
}

/// Whether `path` and the database file SQLite names `db` are one file.
fn same_file(path: &Path, db: &str) -> bool {
    match (std::fs::canonicalize(path), std::fs::canonicalize(db)) {
        (Ok(a), Ok(b)) => a == b,
        _ => path.to_string_lossy() == db,
    }
}

fn day30_by_tag_snapshot(dir: &Path) -> Result<BTreeMap<String, u64>> {
    Ok(serde_json::from_slice(&std::fs::read(
        dir.join("day30-tags.json"),
    )?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osp_node::evidence_audit::Cut;

    fn s(x: &str) -> String {
        x.to_string()
    }

    /// A cut of `before` keeping `after`, as of day 100.
    fn cut(
        before: &[(&str, &str, i64)],
        after: &[(&str, &str, i64)],
        marked: &[(&str, &str)],
    ) -> Cut {
        let acts = |v: &[(&str, &str, i64)]| v.iter().map(|&(r, a, d)| (s(r), s(a), d)).collect();
        Cut {
            db: s("test"),
            tag: s("t"),
            today: 100,
            target: after.len(),
            marked: marked.iter().map(|&(a, b)| (s(a), s(b))).collect(),
            before: acts(before),
            after: acts(after),
        }
    }

    /// The order's own example: a long pair's oldest days go before a new
    /// pair loses anything, and that's no problem.
    #[test]
    fn surplus_first_passes() {
        let mut before: Vec<(&str, &str, i64)> = (0..6).map(|d| ("al", "jim", 100 - d)).collect();
        before.push(("kim", "dan", 100));
        let after = [
            ("al", "jim", 100),
            ("al", "jim", 99),
            ("al", "jim", 98),
            ("kim", "dan", 100),
        ];
        assert!(check_cut(&cut(&before, &after, &[])).is_empty());
    }

    #[test]
    fn each_rule_broken_is_found() {
        // A pair keeps a fourth day while another loses one of its three.
        let before: Vec<(&str, &str, i64)> = (0..4)
            .map(|d| ("al", "jim", 100 - d))
            .chain((0..3).map(|d| ("dan", "kim", 100 - d)))
            .collect();
        let after: Vec<(&str, &str, i64)> = (0..4).map(|d| ("al", "jim", 100 - d)).collect();
        assert!(check_cut(&cut(&before, &after, &[]))[0].contains("more than their core"));

        // A two-day new pair loses a day while a one-day pair keeps one.
        let before = [("a", "b", 100), ("a", "b", 99), ("c", "d", 100)];
        let after = [("a", "b", 100), ("c", "d", 100)];
        let p = check_cut(&cut(&before, &after, &[]));
        assert!(p.iter().any(|p| p.contains("two-day")), "{p:?}");

        // An established pair loses a day while new pairs keep more than
        // the reserve (a quarter of 8 is 2): 3 one-day pairs kept.
        let mut before: Vec<(&str, &str, i64)> = vec![
            ("a", "b", 100),
            ("a", "b", 99),
            ("a", "b", 98),
            ("a", "c", 100),
            ("a", "c", 99),
            ("a", "c", 98),
        ];
        before.extend([("n", "m", 100), ("o", "p", 100), ("q", "r", 100)]);
        let after = [
            ("a", "b", 100),
            ("a", "b", 99),
            ("a", "c", 100),
            ("a", "c", 99),
            ("a", "c", 98),
            ("n", "m", 100),
            ("o", "p", 100),
            ("q", "r", 100),
        ];
        let p = check_cut(&cut(&before, &after, &[]));
        assert!(p.iter().any(|p| p.contains("over the reserve")), "{p:?}");

        // An active established pair loses a day while a stale one, marked
        // with two days left, keeps its acts.
        let before = [
            ("a", "b", 100),
            ("a", "b", 99),
            ("a", "b", 98),
            ("c", "d", 90),
            ("c", "d", 89),
        ];
        let after = [
            ("a", "b", 100),
            ("a", "b", 99),
            ("c", "d", 90),
            ("c", "d", 89),
        ];
        let p = check_cut(&cut(&before, &after, &[("c", "d")]));
        assert!(p.iter().any(|p| p.contains("stale")), "{p:?}");

        // A cut that misses its target.
        let mut c = cut(&[("a", "b", 100), ("c", "d", 100)], &[("a", "b", 100)], &[]);
        c.target = 2;
        assert!(check_cut(&c)[0].contains("target"));
    }

    /// The other way's newest act is core, though on a fourth day: no
    /// problem when another pair loses a day.
    #[test]
    fn the_other_ways_act_is_core() {
        let before = [
            ("al", "jim", 100),
            ("al", "jim", 99),
            ("al", "jim", 98),
            ("jim", "al", 90),
            ("dan", "kim", 100),
            ("dan", "kim", 99),
            ("dan", "kim", 98),
        ];
        let after = [
            ("al", "jim", 100),
            ("al", "jim", 99),
            ("al", "jim", 98),
            ("jim", "al", 90),
            ("dan", "kim", 100),
            ("dan", "kim", 99),
        ];
        assert!(check_cut(&cut(&before, &after, &[])).is_empty());
    }
}
