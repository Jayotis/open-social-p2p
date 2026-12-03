//! Part 1 of the measured run: the case world (`docs/testing/p12-discovery.md`).
//! Made-up groups under their tags, three made-up directories, and 13 real
//! observer nodes reading them for 60 simulated days. Each day's groups on
//! each observer are recorded, and the plan's marks are checked against the
//! record at the end.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use iroh::{Endpoint, EndpointId, protocol::Router};
use osp_node::{
    Config, KnownDirectory, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{
    MACHINE_ALPN,
    rpc::{ClientRequest, ClientResponse, GroupAnswer},
};

use crate::month::rng::Rng;

use super::{
    made::{self, Directory, World},
    observe::{Kept, Observed, same, shares},
};

pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// A reader reads its directories every 6 hours (`READ_EVERY`), so a day has
/// 4 rounds: what the made-up people did in each is listed, then read.
const ROUNDS: i64 = 4;
const ROUND_MS: i64 = DAY_MS / ROUNDS;
const PROLIFIC_CAP: u64 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reads {
    Wide,
    North,
    South,
    Late,
}

/// The made-up groups, by index into the world.
struct Cast {
    prospectors: Vec<usize>,
    investors: Vec<usize>,
    dana: usize,
    ten: Vec<usize>,
    fifty: Vec<usize>,
    amber: Vec<usize>,
    jade: Vec<usize>,
    silver: Vec<usize>,
    ada: usize,
    star: Vec<usize>,
    burst: Vec<usize>,
    together: Vec<usize>,
    prolific: Vec<usize>,
    authors: Vec<usize>,
    background: Vec<usize>,
}

fn add_many(world: &mut World, prefix: &str, n: usize, at: i64) -> Result<Vec<usize>> {
    (0..n)
        .map(|i| world.add(&format!("{prefix} {i}"), at))
        .collect()
}

impl Cast {
    fn make(world: &mut World, at: i64) -> Result<Self> {
        Ok(Self {
            prospectors: add_many(world, "Prospector", 8, at)?,
            investors: add_many(world, "Investor", 8, at)?,
            dana: world.add("Dana", at)?,
            ten: add_many(world, "Ten", 10, at)?,
            fifty: add_many(world, "Fifty", 50, at)?,
            amber: add_many(world, "Amber", 3, at)?,
            jade: add_many(world, "Jade", 6, at)?,
            silver: add_many(world, "Silver", 5, at)?,
            ada: world.add("Ada", at)?,
            star: add_many(world, "Star", 50, at)?,
            burst: Vec::new(),
            together: add_many(world, "Together", 40, at)?,
            prolific: add_many(world, "Prolific", 2, at)?,
            authors: add_many(world, "Author", 300, at)?,
            background: add_many(world, "Background", 400, at)?,
        })
    }

    fn with_dana(&self, group: &[usize]) -> Vec<usize> {
        let mut g = group.to_vec();
        g.push(self.dana);
        g
    }

    fn fifty_active(day: i64) -> bool {
        day <= 14 || day >= 49
    }

    /// Whether directory `reads` lists person `p`.
    fn lists(&self, reads: Reads, p: usize) -> bool {
        match reads {
            Reads::Wide | Reads::Late => true,
            Reads::North => !self.investors.contains(&p),
            Reads::South => !self.prospectors.contains(&p),
        }
    }
}

enum Act {
    Post(usize, String),
    Reshare(usize, usize),
}

/// Who does what on `day`: posts in the first round, reshares spread over
/// the others, each at a time within its round.
fn plan_day(world: &mut World, cast: &mut Cast, day: i64, at: i64) -> Result<Vec<(i64, Act)>> {
    if day == 20 {
        cast.burst = add_many(world, "Burst", 30, at)?;
    }
    let rng = &mut world.rng;
    let mut acts: Vec<(i64, Act)> = Vec::new();
    let post = |rng: &mut Rng, acts: &mut Vec<(i64, Act)>, p: usize, tag: &str| {
        let t = (rng.f64() * (ROUND_MS - 60_000) as f64) as i64;
        let text = match tag {
            "" => format!("Day {day}, nothing much"),
            tag => format!("Day {day}, about this @-{tag}"),
        };
        acts.push((t, Act::Post(p, text)));
    };
    let posting: Vec<(Vec<usize>, &str)> = vec![
        (cast.with_dana(&cast.prospectors), "gold"),
        (cast.investors.clone(), "gold"),
        (cast.ten.clone(), "tin"),
        (cast.amber.clone(), "amber"),
        (cast.jade.clone(), "jade"),
        (vec![cast.ada], "quartz"),
        (cast.together.clone(), "gold"),
    ];
    for (people, tag) in &posting {
        for p in people {
            post(rng, &mut acts, *p, tag);
        }
    }
    if Cast::fifty_active(day) {
        for p in &cast.fifty {
            post(rng, &mut acts, *p, "copper");
        }
    }
    if day == 4 || day == 5 {
        for p in &cast.silver {
            post(rng, &mut acts, *p, "silver");
        }
    }
    for (i, p) in cast.authors.iter().enumerate() {
        if day == 0 || i as i64 % 7 == day % 7 {
            post(rng, &mut acts, *p, "mica");
        }
    }
    // The burst acts on day 20 only.
    let burst: &[usize] = if day == 20 { &cast.burst } else { &[] };
    for p in burst {
        post(rng, &mut acts, *p, "gold");
    }
    for p in &cast.background {
        if rng.chance(0.3) {
            post(rng, &mut acts, *p, "");
        }
    }

    let mut reshares: Vec<(usize, usize)> = Vec::new();
    let some_of =
        |rng: &mut Rng, reshares: &mut Vec<(usize, usize)>, p: usize, group: &[usize], n: usize| {
            let mut others: Vec<usize> = group.iter().copied().filter(|q| *q != p).collect();
            rng.shuffle(&mut others);
            for q in others.into_iter().take(n) {
                reshares.push((p, q));
            }
        };
    let prospectors = cast.with_dana(&cast.prospectors);
    let investors = cast.with_dana(&cast.investors);
    for p in &cast.prospectors {
        some_of(rng, &mut reshares, *p, &prospectors, 3);
    }
    for p in &cast.investors {
        some_of(rng, &mut reshares, *p, &investors, 3);
    }
    some_of(rng, &mut reshares, cast.dana, &cast.prospectors, 3);
    some_of(rng, &mut reshares, cast.dana, &cast.investors, 3);
    for p in &cast.ten {
        some_of(rng, &mut reshares, *p, &cast.ten, 9);
    }
    if Cast::fifty_active(day) {
        for p in &cast.fifty {
            some_of(rng, &mut reshares, *p, &cast.fifty, 10);
        }
    }
    for p in &cast.amber {
        some_of(rng, &mut reshares, *p, &cast.amber, 2);
    }
    for p in &cast.jade {
        some_of(rng, &mut reshares, *p, &cast.jade, 3);
    }
    if day == 4 || day == 5 {
        for p in &cast.silver {
            some_of(rng, &mut reshares, *p, &cast.silver, 4);
        }
    }
    for p in &cast.star {
        if rng.chance(3.0 / 7.0) {
            reshares.push((*p, cast.ada));
        }
    }
    for p in burst {
        some_of(rng, &mut reshares, *p, burst, 29);
    }
    for p in &cast.prolific {
        for q in &cast.authors {
            reshares.push((*p, *q));
        }
    }
    for (i, p) in cast.background.iter().enumerate() {
        if rng.chance(0.3) {
            let group = &cast.background[i / 20 * 20..(i / 20 * 20 + 20)];
            some_of(rng, &mut reshares, *p, group, 1);
        }
    }
    for (p, q) in reshares {
        let t = ROUND_MS + (rng.f64() * (DAY_MS - ROUND_MS - 60_000) as f64) as i64;
        acts.push((t, Act::Reshare(p, q)));
    }
    acts.sort_by_key(|(t, _)| *t);
    Ok(acts)
}

/// Moves the test clock forward to `ms`, if it isn't there yet.
pub fn clock_to(ms: i64) {
    let now = osp_proto::clock::now_ms();
    if ms > now {
        osp_proto::clock::advance(Duration::from_millis((ms - now) as u64));
    }
}

/// The first UTC midnight after now, on the test clock.
pub fn next_midnight() -> i64 {
    let now = osp_proto::clock::now_ms();
    (now / DAY_MS + 1) * DAY_MS
}

/// A made-up directory on the simulated network.
pub struct Served {
    pub dir: Directory,
    pub known: KnownDirectory,
    router: Router,
}

impl Served {
    pub async fn start(net: &SimNet, name: &'static str, rng: &mut Rng) -> Result<Self> {
        let machine = made::key(rng);
        let node = made::key(rng);
        let link = net.link(Link::default());
        let endpoint = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(link.transport(machine.public()))
            .address_lookup(link.lookup())
            .secret_key(machine.clone())
            .bind()
            .await
            .context("starting a directory's endpoint")?;
        let dir = Directory::new(name, machine.clone());
        let router = Router::builder(endpoint)
            .accept(MACHINE_ALPN, dir.clone())
            .spawn();
        Ok(Self {
            dir,
            known: KnownDirectory {
                machine: machine.public(),
                node: node.public(),
            },
            router,
        })
    }

    pub async fn stop(self) -> Result<()> {
        Ok(self.router.shutdown().await?)
    }
}

pub fn sim_settings(net: &SimNet, groups_every: Duration) -> SimSettings {
    SimSettings {
        network: Some(net.link(Link::default())),
        machine_names: true,
        first_read_wait: Duration::ZERO,
        read_every: Duration::from_millis(500),
        use_read_gap: Duration::ZERO,
        groups_every,
        ..SimSettings::default()
    }
}

const GROUPS_EVERY: Duration = Duration::from_millis(200);

/// A real node reading some of the directories.
pub struct Observer {
    pub name: String,
    reads: Reads,
    pub home: PathBuf,
    pub node: Option<Node>,
    pub machine: Option<EndpointId>,
    pub observed: Option<Observed>,
    /// Indexes into the directories.
    dirs: Vec<usize>,
    started: i64,
    stopped: Option<i64>,
    restarted: Option<i64>,
    days: BTreeMap<i64, Day>,
}

/// What an observer held at the end of a day.
#[derive(Debug, Clone, Default)]
struct Day {
    kept: Vec<Kept>,
    shown: Vec<u64>,
    prolific: Vec<u64>,
    copper_acts: u64,
}

impl Observer {
    async fn start(&mut self, net: &SimNet, known: &[KnownDirectory]) -> Result<()> {
        if !self.home.join("config.toml").exists() {
            let mut config = Config::local_test(&self.name);
            config.directory.known = self.dirs.iter().map(|i| known[*i].clone()).collect();
            Node::init(&self.home, &config)?;
        }
        let node = Node::spawn_sim(&self.home, sim_settings(net, GROUPS_EVERY)).await?;
        let deadline = Instant::now() + Duration::from_secs(60);
        let machine = loop {
            if let Some(m) = node.machine_id() {
                break m;
            }
            if Instant::now() > deadline {
                bail!("{} has no machine name", self.name);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        self.machine = Some(machine);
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

    fn running(&self) -> bool {
        self.node.is_some()
    }
}

async fn call(node: &Node, req: ClientRequest) -> Result<ClientResponse> {
    match node.handle(req).await {
        ClientResponse::Error { message } => bail!("{message}"),
        resp => Ok(resp),
    }
}

/// Waits until each running observer has read each of its directories to
/// the end, and then until its passes have taken every due tag.
async fn settle(observers: &[Observer], dirs: &[Served], passes: bool) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(600);
    for o in observers.iter().filter(|o| o.running()) {
        let machine = o.machine.expect("a running observer has a machine");
        for d in &o.dirs {
            let dir = &dirs[*d].dir;
            let latest = dir.latest();
            while !dir.read_past(&machine, latest) {
                if Instant::now() > deadline {
                    bail!("{} didn't read {} to {latest}", o.name, dir.name);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
    if !passes {
        return Ok(());
    }
    for o in observers.iter().filter(|o| o.running()) {
        let observed = o.observed.as_ref().expect("running");
        loop {
            if observed.due()? == 0 {
                tokio::time::sleep(GROUPS_EVERY * 3).await;
                if observed.due()? == 0 {
                    break;
                }
            }
            if Instant::now() > deadline {
                bail!("{}'s passes didn't finish", o.name);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    Ok(())
}

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
}

/// Runs the case world and writes its report into `dir`.
pub async fn run(settings: &Settings) -> Result<String> {
    let started = Instant::now();
    let net = SimNet::new(settings.seed);
    let mut world = World::new(settings.seed);
    let day0 = next_midnight();
    clock_to(day0);
    let mut cast = Cast::make(&mut world, day0 - 200 * DAY_MS)?;

    let mut rng = Rng::new(settings.seed ^ 0xd1);
    let order = [Reads::Wide, Reads::North, Reads::South];
    let mut dirs = Vec::new();
    for name in ["Wide", "North", "South"] {
        dirs.push(Served::start(&net, name, &mut rng).await?);
    }
    let known: Vec<KnownDirectory> = dirs.iter().map(|d| d.known.clone()).collect();

    let mut observers = Vec::new();
    for (k, reads) in order.iter().enumerate() {
        for i in 0..4 {
            observers.push(Observer {
                name: format!("{reads:?} {i}"),
                reads: *reads,
                home: settings.dir.join(format!("{reads:?}-{i}").to_lowercase()),
                node: None,
                machine: None,
                observed: None,
                dirs: vec![k],
                started: 0,
                stopped: None,
                restarted: None,
                days: BTreeMap::new(),
            });
        }
    }
    observers.push(Observer {
        name: "Late".into(),
        reads: Reads::Late,
        home: settings.dir.join("late"),
        node: None,
        machine: None,
        observed: None,
        dirs: vec![0],
        started: 15,
        stopped: None,
        restarted: None,
        days: BTreeMap::new(),
    });
    for o in observers.iter_mut().filter(|o| o.started == 0) {
        o.start(&net, &known).await?;
    }
    let names: HashMap<String, String> = world
        .people
        .iter()
        .map(|m| (m.id.clone(), m.name.clone()))
        .collect();
    let mut answered: HashMap<String, BTreeMap<&'static str, u64>> = HashMap::new();
    let mut log = String::new();

    for day in 0..settings.days {
        let day_start = day0 + day * DAY_MS;
        if day == 15 {
            for o in observers.iter_mut().filter(|o| o.started == 15) {
                o.start(&net, &known).await?;
            }
        }
        let acts = plan_day(&mut world, &mut cast, day, day_start)?;
        let mut acts = acts.into_iter().peekable();
        for round in 0..ROUNDS {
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
            if day == 0 && round == 0 {
                changed.extend(0..world.people.len());
            }
            let mut changed: Vec<usize> = changed.into_iter().collect();
            changed.sort_unstable();
            for (d, reads) in order.iter().enumerate() {
                for p in &changed {
                    if cast.lists(*reads, *p) {
                        dirs[d].dir.list(*p, world.listing(*p));
                    }
                }
            }
            settle(&observers, &dirs, round == ROUNDS - 1).await?;
        }

        // What each observer holds at the end of the day.
        for o in observers.iter_mut().filter(|o| o.running()) {
            let observed = o.observed.as_ref().expect("running");
            let ClientResponse::EmergingGroups { groups, .. } = call(
                o.node.as_ref().expect("running"),
                ClientRequest::EmergingGroups {
                    dismissed: false,
                    page: 0,
                },
            )
            .await?
            else {
                bail!("no groups from {}", o.name)
            };
            let by_tag = observed.acts_by_tag()?;
            let prolific = cast
                .prolific
                .iter()
                .map(|p| observed.acts_of(&world.people[*p].id))
                .collect::<Result<_>>()?;
            o.days.insert(
                day,
                Day {
                    kept: observed.groups()?,
                    shown: groups.iter().map(|g| g.handle).collect(),
                    prolific,
                    copper_acts: by_tag.get("copper").copied().unwrap_or(0),
                },
            );
        }
        let suggested: usize = observers
            .iter()
            .filter_map(|o| o.days.get(&day))
            .map(|d| d.kept.iter().filter(|k| k.suggested).count())
            .sum();
        let line = format!(
            "day {day}: {} observers, {suggested} suggestions in all, {:.0} s",
            observers.iter().filter(|o| o.running()).count(),
            started.elapsed().as_secs_f64()
        );
        println!("{line}");
        writeln!(log, "{line}")?;

        if day == 10 {
            let ten = ids(&world, &cast.ten);
            let amber = ids(&world, &cast.amber);
            let fifty = ids(&world, &cast.fifty);
            for o in observers
                .iter()
                .filter(|o| o.reads == Reads::Wide && o.running())
            {
                let kept = &o.days[&day].kept;
                let mut handles = BTreeMap::new();
                for (label, people, answer) in [
                    ("ten", &ten, GroupAnswer::Interested),
                    ("amber", &amber, GroupAnswer::Later),
                    ("fifty", &fifty, GroupAnswer::No),
                ] {
                    let Some(g) = kept
                        .iter()
                        .find(|k| k.suggested && shares(&k.members, people, 2, 3))
                    else {
                        writeln!(log, "{}: no {label} group to answer on day 10", o.name)?;
                        continue;
                    };
                    call(
                        o.node.as_ref().expect("running"),
                        ClientRequest::AnswerGroup {
                            handle: g.handle,
                            answer: Some(answer),
                        },
                    )
                    .await?;
                    handles.insert(label, g.handle);
                }
                answered.insert(o.name.clone(), handles);
            }
        }
        if day == 12 {
            for name in ["Wide 2", "North 0", "South 0"] {
                let o = observers
                    .iter_mut()
                    .find(|o| o.name == name)
                    .expect("named");
                o.stop().await?;
                o.start(&net, &known).await?;
                o.restarted = Some(12);
            }
            let o = observers
                .iter_mut()
                .find(|o| o.name == "Wide 3")
                .expect("named");
            o.stop().await?;
            o.stopped = Some(12);
        }
    }

    let louvain = louvain_report(&observers, &world, &settings.dir, &names).await;
    for o in &mut observers {
        o.stop().await?;
    }
    for d in dirs {
        d.stop().await?;
    }
    osp_proto::clock::reset();

    let marks = marks(&observers, &world, &cast, &answered, settings.days);
    let mut report = String::new();
    writeln!(
        report,
        "# Part 1: the case world\n\nSeed {}, {} days, {} people, {:.0} s.\n",
        settings.seed,
        settings.days,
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
    writeln!(report, "\n## Precision and recall\n")?;
    report.push_str(&precision_recall(&observers, &world, &cast, settings.days));
    writeln!(report, "\n## Louvain on `@-gold`\n\n{louvain}")?;
    writeln!(report, "\n## Groups on day {}\n", settings.days - 1)?;
    for o in &observers {
        let Some(d) = o.days.get(&(settings.days - 1)) else {
            continue;
        };
        writeln!(report, "- {}:", o.name)?;
        for k in &d.kept {
            writeln!(
                report,
                "  - {} {} people{}{}{}",
                k.tag,
                k.members.len(),
                if k.suggested { ", suggested" } else { "" },
                k.answer
                    .as_ref()
                    .map_or(String::new(), |a| format!(", {a}")),
                if d.shown.contains(&k.handle) {
                    ", shown"
                } else {
                    ""
                },
            )?;
        }
    }
    writeln!(report, "\n## Log\n\n```\n{log}```")?;
    std::fs::write(settings.dir.join("cases-report.md"), &report)?;
    Ok(report)
}

fn ids(world: &World, people: &[usize]) -> Vec<String> {
    people.iter().map(|p| world.people[*p].id.clone()).collect()
}

/// The groups `o` was expected to find, active on `day`.
fn expected(
    o: &Observer,
    world: &World,
    cast: &Cast,
    day: i64,
) -> Vec<(&'static str, Vec<String>)> {
    let mut out = vec![
        ("ten", ids(world, &cast.ten)),
        ("amber", ids(world, &cast.amber)),
        ("jade", ids(world, &cast.jade)),
    ];
    if Cast::fifty_active(day) || day <= 42 {
        out.push(("fifty", ids(world, &cast.fifty)));
    }
    if o.reads != Reads::South {
        out.push((
            "prospectors",
            ids(world, &cast.with_dana(&cast.prospectors)),
        ));
    }
    if o.reads != Reads::North {
        out.push(("investors", ids(world, &cast.with_dana(&cast.investors))));
    }
    out
}

fn negatives(world: &World, cast: &Cast) -> Vec<(&'static str, Vec<String>)> {
    let mut star = cast.star.clone();
    star.push(cast.ada);
    let mut prolific = cast.prolific.clone();
    prolific.extend(&cast.authors);
    vec![
        ("two days", ids(world, &cast.silver)),
        ("star", ids(world, &star)),
        ("burst", ids(world, &cast.burst)),
        ("listed together", ids(world, &cast.together)),
        ("prolific", ids(world, &prolific)),
    ]
}

fn running_at(o: &Observer, day: i64) -> bool {
    o.days.contains_key(&day)
}

type Mark = (&'static str, bool, String);

fn marks(
    observers: &[Observer],
    world: &World,
    cast: &Cast,
    answered: &HashMap<String, BTreeMap<&'static str, u64>>,
    days: i64,
) -> Vec<Mark> {
    let last = days - 1;
    let mut out: Vec<Mark> = Vec::new();
    let mut fails = |name: &'static str, problems: Vec<String>, good: String| {
        let met = problems.is_empty();
        let detail = if met {
            good
        } else {
            let n = problems.len();
            let mut shown: Vec<String> = problems.into_iter().take(8).collect();
            if n > 8 {
                shown.push(format!("and {} more", n - 8));
            }
            shown.join("; ")
        };
        out.push((name, met, detail));
    };
    let suggested =
        |d: &Day| -> Vec<Kept> { d.kept.iter().filter(|k| k.suggested).cloned().collect() };

    // Expected groups on the last day, exactly, and no false suggestion.
    let mut problems = Vec::new();
    for o in observers.iter().filter(|o| running_at(o, last)) {
        let day = &o.days[&last];
        let s = suggested(day);
        let exp = expected(o, world, cast, last);
        for (label, people) in &exp {
            if !s.iter().any(|k| same(&k.members, people)) {
                let near = s
                    .iter()
                    .filter(|k| shares(&k.members, people, 1, 2))
                    .map(|k| k.members.len().to_string())
                    .collect::<Vec<_>>();
                problems.push(format!("{}: {label} not exact (near: {near:?})", o.name));
            }
        }
        for k in &s {
            if !exp.iter().any(|(_, p)| shares(&k.members, p, 1, 2)) {
                problems.push(format!(
                    "{}: false suggestion {} of {}",
                    o.name,
                    k.tag,
                    k.members.len()
                ));
            }
        }
    }
    let n = observers.iter().filter(|o| running_at(o, last)).count();
    fails(
        "Expected groups",
        problems,
        format!("all {n} observers running on day {last}"),
    );

    // Partial views.
    let investors = ids(world, &cast.investors);
    let prospectors = ids(world, &cast.prospectors);
    let mut problems = Vec::new();
    for o in observers {
        let other = match o.reads {
            Reads::North => &investors,
            Reads::South => &prospectors,
            _ => continue,
        };
        for (day, d) in &o.days {
            for k in suggested(d) {
                if k.members.iter().filter(|m| other.contains(m)).count() >= 2 {
                    problems.push(format!(
                        "{} day {day}: a group of {} with the other side",
                        o.name,
                        k.members.len()
                    ));
                }
            }
        }
    }
    fails("Partial views", problems, "never".into());

    // Time to suggestion.
    let mut problems = Vec::new();
    let mut latest = 0;
    for o in observers.iter().filter(|o| o.started == 0) {
        for (label, people) in expected(o, world, cast, 0) {
            let first = o
                .days
                .iter()
                .find(|(_, d)| {
                    suggested(d)
                        .iter()
                        .any(|k| shares(&k.members, &people, 2, 3))
                })
                .map(|(day, _)| *day);
            match first {
                Some(f) if f <= 3 => latest = latest.max(f),
                other => problems.push(format!("{}: {label} first on {other:?}", o.name)),
            }
        }
    }
    fails(
        "Time to suggestion",
        problems,
        format!("latest first suggestion on day {latest}"),
    );

    // No suggestion.
    let neg = negatives(world, cast);
    let star = ids(world, &cast.star);
    let ada = &world.people[cast.ada].id;
    let mut problems = Vec::new();
    for o in observers {
        for (day, d) in &o.days {
            for k in suggested(d) {
                for (label, people) in &neg {
                    let inside = k.members.iter().filter(|m| people.contains(m)).count();
                    if inside * 2 >= k.members.len() {
                        problems.push(format!(
                            "{} day {day}: {label} suggested ({} people)",
                            o.name,
                            k.members.len()
                        ));
                    }
                }
                if k.members.contains(ada)
                    && k.members.iter().filter(|m| star.contains(m)).count() >= 2
                {
                    problems.push(format!("{} day {day}: Ada with resharers", o.name));
                }
            }
        }
    }
    fails("No suggestion", problems, "on any observer or day".into());

    // The burst doesn't disturb the gold groups.
    let mut problems = Vec::new();
    for o in observers {
        for day in [20, 21] {
            let Some(d) = o.days.get(&day) else { continue };
            for (label, people) in expected(o, world, cast, day)
                .into_iter()
                .filter(|(l, _)| *l == "prospectors" || *l == "investors")
            {
                for k in suggested(d)
                    .iter()
                    .filter(|k| shares(&k.members, &people, 2, 3))
                {
                    if !same(&k.members, &people) {
                        problems.push(format!(
                            "{} day {day}: {label} has {}",
                            o.name,
                            k.members.len()
                        ));
                    }
                }
            }
        }
    }
    fails(
        "Burst doesn't disturb",
        problems,
        "the gold groups exact on days 20 and 21".into(),
    );

    // Ten, whose listings move.
    let ten = ids(world, &cast.ten);
    let problems: Vec<String> = observers
        .iter()
        .filter(|o| running_at(o, last))
        .filter(|o| {
            !suggested(&o.days[&last])
                .iter()
                .any(|k| same(&k.members, &ten))
        })
        .map(|o| o.name.clone())
        .collect();
    fails("Listings move on", problems, "ten exact everywhere".into());

    // Late finds weeks-old.
    let jade = ids(world, &cast.jade);
    let late = observers.iter().find(|o| o.reads == Reads::Late);
    let first = late.and_then(|o| {
        o.days
            .iter()
            .find(|(_, d)| suggested(d).iter().any(|k| same(&k.members, &jade)))
            .map(|(day, _)| *day)
    });
    fails(
        "Weeks-old found late",
        match first {
            Some(f) if f <= 18 => vec![],
            other => vec![format!("first exact on {other:?}")],
        },
        format!("on day {}", first.unwrap_or(-1)),
    );

    // Prolific within their share.
    let most = observers
        .iter()
        .flat_map(|o| o.days.values())
        .flat_map(|d| d.prolific.iter().copied())
        .max()
        .unwrap_or(0);
    fails(
        "Prolific within their share",
        if most <= PROLIFIC_CAP {
            vec![]
        } else {
            vec![format!("{most} acts")]
        },
        format!("at most {most} kept acts"),
    );

    // Handles kept, answers kept.
    let mut problems = Vec::new();
    for o in observers {
        for (label, people) in expected(o, world, cast, 0) {
            let mut handle = None;
            let mut gone = false;
            for (day, d) in &o.days {
                if label == "fifty" && *day >= 45 {
                    break;
                }
                let found = d.kept.iter().find(|k| shares(&k.members, &people, 2, 3));
                match (found, handle) {
                    (Some(k), None) => handle = Some(k.handle),
                    (Some(k), Some(h)) if k.handle != h || gone => {
                        problems.push(format!("{} day {day}: {label} handle changed", o.name));
                        handle = Some(k.handle);
                    }
                    (None, Some(_)) if label != "fifty" => {
                        problems.push(format!("{} day {day}: {label} missing", o.name));
                    }
                    (None, Some(_)) => gone = true,
                    _ => {}
                }
            }
        }
        if let Some(h) = answered.get(&o.name) {
            if let (Some(ten), Some(d)) = (h.get("ten"), o.days.get(&last)) {
                let kept = d.kept.iter().find(|k| k.handle == *ten);
                if kept.and_then(|k| k.answer.as_deref()) != Some("interested") {
                    problems.push(format!("{}: ten isn't Interested on day {last}", o.name));
                }
            }
            if let Some(amber) = h.get("amber") {
                for (day, d) in o.days.range(11..) {
                    let shown = d.shown.contains(amber);
                    if shown != (*day >= 18) {
                        problems.push(format!("{} day {day}: amber shown {shown}", o.name));
                    }
                }
            }
        }
    }
    fails(
        "Handles and answers",
        problems,
        "one handle each; Interested and Later kept".into(),
    );

    // No outlives its group.
    let fifty = ids(world, &cast.fifty);
    let mut problems = Vec::new();
    let mut returned = 0;
    for o in observers {
        let Some(h) = answered.get(&o.name).and_then(|h| h.get("fifty")) else {
            continue;
        };
        for (day, d) in o.days.range(11..) {
            for k in &d.kept {
                if shares(&k.members, &fifty, 2, 3) && d.shown.contains(&k.handle) {
                    problems.push(format!("{} day {day}: fifty shown", o.name));
                }
            }
        }
        if let Some(d) = o.days.get(&last)
            && d.kept
                .iter()
                .any(|k| k.suggested && shares(&k.members, &fifty, 2, 3) && k.handle != *h)
        {
            returned += 1;
        }
    }
    let answering = answered
        .values()
        .filter(|h| h.contains_key("fifty"))
        .count();
    fails(
        "No outlives its group",
        problems,
        format!(
            "{answering} observers answered No; on {returned} the new group was kept under a new handle and never shown"
        ),
    );

    // The window.
    let mut problems = Vec::new();
    for o in observers {
        if let Some(d) = o.days.get(&46)
            && d.copper_acts > 0
        {
            problems.push(format!(
                "{}: {} copper acts on day 46",
                o.name, d.copper_acts
            ));
        }
        for day in 46..49 {
            if let Some(d) = o.days.get(&day)
                && d.kept.iter().any(|k| k.tag == "copper")
            {
                problems.push(format!("{} day {day}: a copper group", o.name));
            }
        }
    }
    fails(
        "Window",
        problems,
        "no copper acts or group on days 46–48".into(),
    );

    let running = observers.iter().filter(|o| running_at(o, last)).count();
    let stopped: Vec<&str> = observers
        .iter()
        .filter(|o| o.stopped.is_some())
        .map(|o| o.name.as_str())
        .collect();
    let restarted: Vec<&str> = observers
        .iter()
        .filter(|o| o.restarted.is_some())
        .map(|o| o.name.as_str())
        .collect();
    out.push((
        "The stopped node",
        running == observers.len() - stopped.len(),
        format!("{running} ran to the end; stopped {stopped:?}, restarted {restarted:?}"),
    ));
    out
}

fn precision_recall(observers: &[Observer], world: &World, cast: &Cast, days: i64) -> String {
    let mut out = String::from("| Day | Recall | Precision |\n| --- | --- | --- |\n");
    for day in [2, 3, 5, 10, 20, 30, 45, 52, days - 1] {
        let (mut want, mut got, mut sug, mut good) = (0, 0, 0, 0);
        for o in observers {
            let Some(d) = o.days.get(&day) else { continue };
            let s: Vec<&Kept> = d.kept.iter().filter(|k| k.suggested).collect();
            let exp = expected(o, world, cast, day);
            for (label, people) in &exp {
                // Fifty is only expected while its acts hold three days.
                if *label == "fifty" && !(day <= 42 || day >= 51) {
                    continue;
                }
                want += 1;
                if s.iter().any(|k| shares(&k.members, people, 2, 3)) {
                    got += 1;
                }
            }
            for k in &s {
                sug += 1;
                if exp.iter().any(|(_, p)| shares(&k.members, p, 2, 3)) {
                    good += 1;
                }
            }
        }
        let pct = |a: usize, b: usize| {
            if b == 0 {
                "–".to_string()
            } else {
                format!("{:.0}%", 100.0 * a as f64 / b as f64)
            }
        };
        let _ = writeln!(
            out,
            "| {day} | {} ({got}/{want}) | {} ({good}/{sug}) |",
            pct(got, want),
            pct(good, sug)
        );
    }
    out
}

/// Louvain over a Wide reader's `@-gold` links, against the seed
/// expansion's groups, on a copy of its database.
async fn louvain_report(
    observers: &[Observer],
    world: &World,
    dir: &Path,
    names: &HashMap<String, String>,
) -> String {
    let Some(o) = observers
        .iter()
        .find(|o| o.reads == Reads::Wide && o.running())
    else {
        return "no Wide reader running".into();
    };
    let copy = dir.join("louvain-copy.db");
    let _ = std::fs::remove_file(&copy);
    let result = (|| -> Result<String> {
        let conn = rusqlite::Connection::open_with_flags(
            osp_node::Home::new(&o.home).db(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
        drop(conn);
        let groups = osp_node::groups_probe::louvain(&copy, "gold")?;
        let mut out = String::new();
        let label = |id: &String| {
            names
                .get(id)
                .cloned()
                .unwrap_or_else(|| id[..8].to_string())
        };
        for g in groups.iter().filter(|g| g.len() >= 3) {
            let mut people: Vec<String> = g.iter().map(label).collect();
            people.sort();
            writeln!(out, "- {} people: {}", g.len(), people.join(", "))?;
        }
        let _ = world;
        Ok(out)
    })();
    let _ = std::fs::remove_file(&copy);
    match result {
        Ok(s) => format!("{}, on the last day:\n\n{s}", o.name),
        Err(e) => format!("failed: {e:#}"),
    }
}
