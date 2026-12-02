//! Part 2 of the measured run: Kim, her friends and kept evidence
//! (`docs/testing/p12-discovery.md`). Jimmy, Alice, Dan and Eve are real
//! nodes that post `@-pyrite` daily and reshare each other's posts; Kim
//! follows them, and a real directory lists them. A made-up directory lists
//! Fay, Gus and Hal, who reshare `@-pyrite` posts, each other's and the
//! four's. A second made-up directory serves the real one's page as it was
//! on day 3, unchanged, so Kim also reads an outdated listing. Each day's
//! step and its check follow the plan's table.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr};
use osp_node::{
    Config, KnownDirectory, Node, SimSettings,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    FollowTicket, MACHINE_ALPN, ObjectId, Payload, SOCIAL_ALPN, SignedObject,
    framing::{read_frame, write_frame},
    lists::{HideKind, HideList, SignedList, post_entry},
    machine::{ListingEntry, ListingItem, MachineRequest, MachineResponse},
    rpc::{BlockTarget, ClientRequest, ClientResponse, ProfileItemKind},
    social::{SocialRequest, SocialResponse},
};

use super::{
    cases::{DAY_MS, Served, clock_to, next_midnight},
    made::World,
    observe::{Kept, Observed, same},
};
use crate::month::rng::Rng;

const GROUPS_EVERY: Duration = Duration::from_millis(200);
const TAG: &str = "pyrite";

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
}

fn sim(net: &SimNet) -> SimSettings {
    SimSettings {
        network: Some(net.link(Link::default())),
        machine_names: true,
        first_read_wait: Duration::ZERO,
        read_every: Duration::from_millis(500),
        use_read_gap: Duration::ZERO,
        ask_listing_wait: Duration::ZERO,
        listed_read_every: Duration::from_millis(300),
        groups_every: GROUPS_EVERY,
        ..SimSettings::default()
    }
}

async fn call(node: &Node, req: ClientRequest) -> Result<ClientResponse> {
    match node.handle(req).await {
        ClientResponse::Error { message } => bail!("{message}"),
        resp => Ok(resp),
    }
}

async fn identity(node: &Node) -> Result<String> {
    let ClientResponse::Ticket { ticket } = call(node, ClientRequest::Invite).await? else {
        bail!("no ticket")
    };
    Ok(ticket.parse::<FollowTicket>()?.actor.to_string())
}

async fn follow(follower: &Node, followed: &Node) -> Result<()> {
    let ClientResponse::Ticket { ticket } = call(followed, ClientRequest::Invite).await? else {
        bail!("no ticket")
    };
    call(follower, ClientRequest::Follow { ticket }).await?;
    Ok(())
}

fn sim_addr(id: EndpointId) -> EndpointAddr {
    EndpointAddr::from_parts(id, [TransportAddr::Custom(simnet::addr(id))])
}

async fn stranger(net: &SimNet, rng: &mut Rng) -> Result<Endpoint> {
    let key: SecretKey = super::made::key(rng);
    Ok(Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key)
        .bind()
        .await?)
}

/// A directory's whole page, read as a stranger reads it.
async fn read_page(net: &SimNet, rng: &mut Rng, machine: EndpointId) -> Result<Vec<ListingEntry>> {
    let me = stranger(net, rng).await?;
    let conn = me.connect(sim_addr(machine), MACHINE_ALPN).await?;
    let mut all = Vec::new();
    let mut since = 0;
    loop {
        let (mut send, mut recv) = conn.open_bi().await?;
        write_frame(&mut send, &MachineRequest::Listing { since, limit: 100 }).await?;
        send.finish()?;
        let MachineResponse::Listing { entries, latest } = read_frame(&mut recv).await? else {
            bail!("not a listing")
        };
        let done = entries.is_empty() || since >= latest;
        since = entries.last().map_or(latest, |e| e.seq);
        all.extend(entries);
        if done || since >= latest {
            break;
        }
    }
    conn.close(0u32.into(), b"done");
    me.close().await;
    Ok(all)
}

/// Kim's node asked for objects by `ids` over the social protocol, by a
/// stranger: the IDs it gave back.
async fn ask_objects(
    net: &SimNet,
    rng: &mut Rng,
    node: EndpointId,
    ids: &[ObjectId],
) -> Result<Vec<ObjectId>> {
    let me = stranger(net, rng).await?;
    let conn = me.connect(sim_addr(node), SOCIAL_ALPN).await?;
    let mut got = Vec::new();
    for chunk in ids.chunks(osp_proto::social::MAX_GET_OBJECTS) {
        let (mut send, mut recv) = conn.open_bi().await?;
        write_frame(
            &mut send,
            &SocialRequest::GetObjects {
                ids: chunk.to_vec(),
            },
        )
        .await?;
        send.finish()?;
        match read_frame(&mut recv).await? {
            SocialResponse::Objects { objects } => got.extend(objects.iter().map(SignedObject::id)),
            other => bail!("unexpected {other:?}"),
        }
    }
    conn.close(0u32.into(), b"done");
    me.close().await;
    Ok(got)
}

struct Kim {
    node: Option<Node>,
    home: PathBuf,
    observed: Option<Observed>,
}

impl Kim {
    async fn start(&mut self, net: &SimNet) -> Result<()> {
        let node = Node::spawn_sim(&self.home, sim(net)).await?;
        self.observed = Some(Observed::open(&osp_node::Home::new(&self.home).db())?);
        self.node = Some(node);
        Ok(())
    }

    async fn stop(&mut self) -> Result<()> {
        self.observed = None;
        if let Some(n) = self.node.take() {
            n.shutdown().await?;
        }
        Ok(())
    }

    fn node(&self) -> &Node {
        self.node.as_ref().expect("running")
    }

    fn observed(&self) -> &Observed {
        self.observed.as_ref().expect("running")
    }

    /// Syncs, reads the directories, and waits for her passes.
    async fn settle(&self) -> Result<()> {
        call(self.node(), ClientRequest::Sync).await?;
        call(self.node(), ClientRequest::ReadDirectories).await?;
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            if self.observed().due()? == 0 {
                tokio::time::sleep(GROUPS_EVERY * 3).await;
                if self.observed().due()? == 0 {
                    return Ok(());
                }
            }
            ensure!(Instant::now() < deadline, "Kim's passes didn't finish");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn pyrite(&self) -> Result<Vec<Kept>> {
        Ok(self
            .observed()
            .groups()?
            .into_iter()
            .filter(|k| k.tag == TAG && k.suggested)
            .collect())
    }
}

/// The reshares a node made today: (reshare id, original id).
async fn reshare_today(
    node: &Node,
    day: i64,
    mine: &str,
    rng: &mut Rng,
    n: usize,
) -> Result<Vec<(ObjectId, ObjectId)>> {
    let ClientResponse::Feed { items } = call(node, ClientRequest::Feed { limit: 200 }).await?
    else {
        bail!("no feed")
    };
    let today = format!("Day {day}:");
    let mut others: Vec<_> = items
        .iter()
        .filter(|i| {
            i.reshared_by.is_none() && i.content.starts_with(&today) && i.actor.to_string() != mine
        })
        .map(|i| i.id)
        .collect();
    rng.shuffle(&mut others);
    let mut done = Vec::new();
    for id in others.into_iter().take(n) {
        if let ClientResponse::Posted { id: reshare } =
            call(node, ClientRequest::Reshare { id, host: false }).await?
        {
            done.push((reshare, id));
        }
    }
    Ok(done)
}

pub async fn run(settings: &Settings) -> Result<String> {
    let started = Instant::now();
    let net = SimNet::new(settings.seed);
    let mut rng = Rng::new(settings.seed ^ 0xf0);
    let root = &settings.dir;
    let day0 = next_midnight();
    clock_to(day0);

    // The real directory, and the four it lists.
    let mut config = Config::local_test("The directory");
    config.directory.serve = true;
    Node::init(&root.join("directory"), &config)?;
    let directory = Node::spawn_sim(&root.join("directory"), sim(&net)).await?;
    let dir_machine = wait_machine(&directory).await?;
    let real = KnownDirectory {
        machine: dir_machine,
        node: directory.node_id(),
    };
    let names = ["Jimmy", "Alice", "Dan", "Eve"];
    let mut four = Vec::new();
    for name in names {
        let mut config = Config::local_test(name);
        config.directory.list_me = true;
        config.directory.known = vec![real.clone()];
        let home = root.join(name.to_lowercase());
        Node::init(&home, &config)?;
        four.push(Node::spawn_sim(&home, sim(&net)).await?);
    }
    let mut four_ids = Vec::new();
    for n in &four {
        four_ids.push(identity(n).await?);
    }
    for (i, x) in four.iter().enumerate() {
        for (j, y) in four.iter().enumerate() {
            if i != j {
                follow(x, y).await?;
            }
        }
    }

    // Fay, Gus and Hal, made up; and the outdated directory, empty until
    // day 3.
    let mut world = World::new(settings.seed);
    let fgh: Vec<usize> = ["Fay", "Gus", "Hal"]
        .iter()
        .map(|n| world.add(n, day0 - 100 * DAY_MS))
        .collect::<Result<_>>()?;
    let pyrite_dir = Served::start(&net, "Pyrite", &mut rng).await?;
    let stale_dir = Served::start(&net, "Stale", &mut rng).await?;

    let project = super::made::key(&mut rng);
    let mut config = Config::local_test("Kim");
    config.directory.known = vec![
        real.clone(),
        pyrite_dir.known.clone(),
        stale_dir.known.clone(),
    ];
    config.lists.hide_key = Some(project.public());
    config.lists.hide = Some(true);
    let mut kim = Kim {
        node: None,
        home: root.join("kim"),
        observed: None,
    };
    Node::init(&kim.home, &config)?;
    kim.start(&net).await?;
    for n in &four {
        follow(kim.node(), n).await?;
    }

    let mut expected: Vec<String> = four_ids.clone();
    expected.extend(fgh.iter().map(|p| world.people[*p].id.clone()));
    let mut reshares: BTreeMap<(usize, i64), Vec<(ObjectId, ObjectId)>> = BTreeMap::new();
    let mut posts: BTreeMap<(usize, i64), ObjectId> = BTreeMap::new();
    let mut marks: Vec<(String, bool, String)> = Vec::new();
    let mut log = String::new();
    let mut handle = None;
    let mut jimmy_deleted: Option<ObjectId> = None;
    let mut alice_deleted: Option<ObjectId> = None;
    let mut eve_hidden: Option<ObjectId> = None;
    let mut jimmy_before: Vec<(String, String, String, i64)> = Vec::new();
    let mut stale_lists_deleted = false;

    for day in 0..13i64 {
        let day_start = day0 + day * DAY_MS;
        if day == 3 {
            let page = read_page(&net, &mut rng, dir_machine).await?;
            stale_dir.dir.freeze(page);
        }
        // The four post, then reshare each other's posts of the day.
        clock_to(day_start + 2 * 3_600_000);
        for (i, n) in four.iter().enumerate() {
            let ClientResponse::Posted { id } = call(
                n,
                ClientRequest::Post {
                    content: format!("Day {day}: out with {} @-Pyrite", names[i]),
                    attachments: vec![],
                    uploads: vec![],
                    upload: None,
                },
            )
            .await?
            else {
                bail!("no post")
            };
            posts.insert((i, day), id);
        }
        for n in &four {
            call(n, ClientRequest::Sync).await?;
        }
        clock_to(day_start + 8 * 3_600_000);
        for (i, n) in four.iter().enumerate() {
            let done = reshare_today(n, day, &four_ids[i], &mut rng, 3).await?;
            reshares.insert((i, day), done);
        }
        // Fay, Gus and Hal post, and reshare each other's and the four's
        // posts of the day, as the real directory lists them.
        clock_to(day_start + 12 * 3_600_000);
        let mut fresh: Vec<SignedObject> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            fresh.clear();
            for e in read_page(&net, &mut rng, dir_machine).await? {
                if let ListingItem::Person { posts, .. } = e.item
                    && let Some(p) = posts.first()
                    && matches!(p.verify(), Ok(Payload::Note(n)) if n.content.starts_with(&format!("Day {day}:")))
                {
                    fresh.push(p.clone());
                }
            }
            if fresh.len() == 4 {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "the directory didn't list the four's day-{day} posts"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        // Fay stops once she withdraws, and nobody reshares her after.
        let active: Vec<usize> = fgh
            .iter()
            .copied()
            .filter(|p| day < 11 || *p != fgh[0])
            .collect();
        for p in &active {
            world.post(
                *p,
                &format!("Day {day}: by the creek @-Pyrite"),
                day_start + 12 * 3_600_000,
            )?;
        }
        for (k, p) in active.iter().enumerate() {
            let other = active[(k + 1) % active.len()];
            let theirs = world.people[other].newest.clone().expect("posted");
            world.reshare(*p, &theirs, day_start + 13 * 3_600_000)?;
            let four_post = fresh[(k + day as usize) % 4].clone();
            world.reshare(*p, &four_post, day_start + 14 * 3_600_000)?;
        }
        clock_to(day_start + 20 * 3_600_000);
        for p in &active {
            pyrite_dir.dir.list(*p, world.listing(*p));
        }

        // The day's step, before Kim's read and pass.
        match day {
            5 => {
                let page = stale_dir_page(&net, &mut rng, &stale_dir).await?;
                let (id, _) = reshares[&(0, 2)]
                    .iter()
                    .find(|(r, _)| page_lists(&page, r))
                    .or_else(|| reshares[&(0, 2)].first())
                    .copied()
                    .context("Jimmy reshared nothing on day 2")?;
                stale_lists_deleted = page_lists(&page, &id);
                call(&four[0], ClientRequest::Delete { id }).await?;
                jimmy_deleted = Some(id);
            }
            6 => {
                let id = posts[&(1, 1)];
                call(&four[1], ClientRequest::Delete { id }).await?;
                alice_deleted = Some(id);
            }
            7 => {
                let (id, _) = reshares[&(3, 6)]
                    .first()
                    .copied()
                    .context("Eve reshared nothing")?;
                let mut list = HideList::new(project.public());
                list.add(HideKind::Post, post_entry(&id), &osp_proto::now_rfc3339());
                list.seq = 1;
                let list = SignedList::sign(&list, &project)?.to_json();
                call(kim.node(), ClientRequest::ApplyHideList { list }).await?;
                eve_hidden = Some(id);
            }
            9 => {
                jimmy_before = acts_with_by(kim.observed(), &four_ids[0], day0 / DAY_MS + 8)?;
                call(
                    kim.node(),
                    ClientRequest::Unfollow {
                        actor: four_ids[0].parse()?,
                    },
                )
                .await?;
            }
            10 => {
                call(
                    kim.node(),
                    ClientRequest::Block {
                        target: BlockTarget::Account {
                            actor: four_ids[2].parse()?,
                        },
                    },
                )
                .await?;
            }
            11 => {
                world.withdraw(fgh[0], day_start + 20 * 3_600_000)?;
                pyrite_dir.dir.list(fgh[0], world.listing(fgh[0]));
            }
            _ => {}
        }
        for n in &four {
            call(n, ClientRequest::Sync).await?;
        }
        kim.settle().await?;
        let groups = kim.pyrite()?;
        let line = format!(
            "day {day}: Kim's pyrite groups {:?}, {} acts in all; {:.0} s",
            groups.iter().map(|g| g.members.len()).collect::<Vec<_>>(),
            kim.observed().totals()?.0,
            started.elapsed().as_secs_f64()
        );
        println!("{line}");
        writeln!(log, "{line}")?;

        // The day's check.
        match day {
            4 => {
                let exact = groups.iter().find(|g| same(&g.members, &expected));
                handle = exact.map(|g| g.handle);
                marks.push((
                    "Day 4: the group".into(),
                    exact.is_some(),
                    format!(
                        "{:?} people",
                        groups.iter().map(|g| g.members.len()).collect::<Vec<_>>()
                    ),
                ));
            }
            5 => {
                let id = jimmy_deleted.expect("set").to_string();
                let n = kim.observed().acts_by_reshare(&id)?;
                marks.push((
                    "Day 5: Jimmy's deleted reshare".into(),
                    n == 0,
                    format!("{n} acts left; the outdated page lists it: {stale_lists_deleted}"),
                ));
            }
            6 => {
                let n = kim
                    .observed()
                    .acts_by_post(&alice_deleted.expect("set").to_string())?;
                marks.push((
                    "Day 6: Alice's deleted post".into(),
                    n == 0,
                    format!("{n} acts on it left"),
                ));
            }
            7 => {
                let n = kim
                    .observed()
                    .acts_by_reshare(&eve_hidden.expect("set").to_string())?;
                marks.push((
                    "Day 7: the hidden reshare".into(),
                    n == 0,
                    format!("{n} acts left"),
                ));
            }
            8 => {
                let before = kim.observed().acts_by_tag()?;
                kim.stop().await?;
                kim.start(&net).await?;
                kim.settle().await?;
                let after = kim.observed().acts_by_tag()?;
                let still = kim.pyrite()?.iter().any(|g| Some(g.handle) == handle);
                marks.push((
                    "Day 8: restart".into(),
                    before == after && still,
                    format!(
                        "acts by tag the same: {}; the handle kept: {still}",
                        before == after
                    ),
                ));
            }
            10 => {
                let n = kim.observed().acts_with(TAG, &four_ids[2])?;
                let without = groups.iter().all(|g| !g.members.contains(&four_ids[2]));
                marks.push((
                    "Day 10: Dan blocked".into(),
                    n == 0 && without,
                    format!("{n} of his acts left; out of the group: {without}"),
                ));
            }
            11 => {
                let fay = world.people[fgh[0]].id.clone();
                let n = kim.observed().acts_with(TAG, &fay)?;
                let without = groups.iter().all(|g| !g.members.contains(&fay));
                marks.push((
                    "Day 11: Fay withdrawn".into(),
                    n == 0 && without,
                    format!("{n} of her acts left; out of the group: {without}"),
                ));
            }
            _ => {}
        }
        // Jimmy's deleted reshare never comes back, though the outdated page
        // keeps listing it.
        if let Some(id) = jimmy_deleted
            && day > 5
            && kim.observed().acts_by_reshare(&id.to_string())? > 0
        {
            marks.push((
                format!("Day {day}: Jimmy's deleted reshare came back"),
                false,
                String::new(),
            ));
        }
        if day >= 11 {
            let fay = world.people[fgh[0]].id.clone();
            if day > 11 && kim.observed().acts_with(TAG, &fay)? > 0 {
                marks.push((
                    format!("Day {day}: Fay's acts came back"),
                    false,
                    String::new(),
                ));
            }
        }
        if day == 12 {
            // His acts from before the unfollow, but for those with Dan,
            // blocked, and Fay, withdrawn, which those steps take away.
            let jimmy = &four_ids[0];
            let fay = world.people[fgh[0]].id.clone();
            let gone_on_purpose = |a: &(String, String, String, i64)| {
                [&four_ids[2], &fay]
                    .iter()
                    .any(|p| a.1 == **p || a.2 == **p)
            };
            let now = acts_with_by(kim.observed(), jimmy, day0 / DAY_MS + 8)?;
            let wanted: Vec<_> = jimmy_before
                .iter()
                .filter(|a| !gone_on_purpose(a))
                .collect();
            let missing = wanted.iter().filter(|a| !now.contains(a)).count();
            let in_group = groups.iter().any(|g| g.members.contains(jimmy));
            marks.push((
                "Days 9–12: Jimmy unfollowed".into(),
                missing == 0 && in_group,
                format!(
                    "of his {} acts up to day 8 (leaving out those with Dan or Fay), {missing} are gone on day 12; in the group: {in_group}. \
                     The node never evicts posts it holds (only media), so his stay ordinary objects and no copy moves in",
                    wanted.len()
                ),
            ));
        }
    }

    // Day 12: kept evidence never appears.
    let only: Vec<String> = kim.observed().copies_only()?;
    let only_ids: Vec<ObjectId> = only.iter().filter_map(|s| s.parse().ok()).collect();
    let mut seen_in = Vec::new();
    let mut texts = Vec::new();
    texts.push((
        "feed",
        serde_json::to_string(&call(kim.node(), ClientRequest::Feed { limit: 500 }).await?)?,
    ));
    texts.push((
        "search",
        serde_json::to_string(
            &call(
                kim.node(),
                ClientRequest::Search {
                    words: "pyrite".into(),
                    limit: 500,
                },
            )
            .await?,
        )?,
    ));
    texts.push((
        "universe",
        serde_json::to_string(
            &call(
                kim.node(),
                ClientRequest::Universe {
                    level: Default::default(),
                    region: None,
                    layers: vec![],
                    since: None,
                },
            )
            .await?,
        )?,
    ));
    for id in expected.iter().filter_map(|s| s.parse().ok()) {
        for kind in [ProfileItemKind::Posts, ProfileItemKind::Reshares] {
            if let Ok(resp) = call(
                kim.node(),
                ClientRequest::ProfileItems {
                    actor: id,
                    kind,
                    before: None,
                    limit: 500,
                },
            )
            .await
            {
                texts.push(("a profile", serde_json::to_string(&resp)?));
            }
        }
    }
    for (place, text) in &texts {
        for id in &only {
            if text.contains(id.as_str()) {
                seen_in.push(format!("{} in {place}", &id[..8]));
            }
        }
    }
    let served = ask_objects(&net, &mut rng, kim.node().node_id(), &only_ids).await?;
    marks.push((
        "Day 12: kept evidence never appears".into(),
        seen_in.is_empty() && served.is_empty(),
        format!(
            "{} IDs held only as copies; seen in {:?}; {} served over the social protocol. Kept evidence holds no files, so the media endpoint has none to serve",
            only.len(),
            seen_in,
            served.len()
        ),
    ));

    kim.stop().await?;
    for n in four {
        n.shutdown().await?;
    }
    directory.shutdown().await?;
    pyrite_dir.stop().await?;
    stale_dir.stop().await?;
    osp_proto::clock::reset();

    let mut report = String::new();
    writeln!(
        report,
        "# Part 2: Kim, her friends and kept evidence\n\nSeed {}, {:.0} s.\n\n## Marks\n",
        settings.seed,
        started.elapsed().as_secs_f64()
    )?;
    for (name, met, detail) in &marks {
        writeln!(
            report,
            "- **{name}:** {} {detail}",
            if *met { "met." } else { "MISSED." }
        )?;
    }
    writeln!(report, "\n## Log\n\n```\n{log}```")?;
    std::fs::write(root.join("follow-report.md"), &report)?;
    Ok(report)
}

async fn wait_machine(node: &Node) -> Result<EndpointId> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(m) = node.machine_id() {
            return Ok(m);
        }
        ensure!(Instant::now() < deadline, "no machine name");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn stale_dir_page(net: &SimNet, rng: &mut Rng, dir: &Served) -> Result<Vec<ListingEntry>> {
    read_page(net, rng, dir.known.machine).await
}

fn page_lists(page: &[ListingEntry], reshare: &ObjectId) -> bool {
    page.iter().any(|e| match &e.item {
        ListingItem::Person { reshares, .. } => {
            reshares.iter().any(|r| r.announce.id() == *reshare)
        }
        _ => false,
    })
}

/// Acts under the tag by or of `person` on the store's days up to
/// `last_day`.
fn acts_with_by(
    obs: &Observed,
    person: &str,
    last_day: i64,
) -> Result<Vec<(String, String, String, i64)>> {
    Ok(obs
        .acts()?
        .into_iter()
        .filter(|(tag, r, a, d)| tag == TAG && (r == person || a == person) && *d <= last_day)
        .collect())
}
