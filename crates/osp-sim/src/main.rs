//! `osp-sim`: runs one creator and many followers as real nodes in this
//! process, and measures the creator's upload (docs/testing/b8-creator-upload.md).

use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use clap::Parser;
use osp_node::{DirectRule, SimSettings};
use osp_sim::{Network, Scenario};

/// Runs one creator and many followers as real nodes in this process. The
/// creator posts a video; this measures what the creator sends and when
/// each follower holds the video.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Directory for the nodes' homes, on a real disk: a full run needs about
    /// 16 GB. It must be empty or not exist yet, and is deleted afterwards.
    #[arg(long)]
    dir: PathBuf,
    #[arg(long, default_value_t = 300)]
    followers: usize,
    /// About how big the video is once encoded, in megabytes.
    #[arg(long, default_value_t = 52.3)]
    video_mb: f64,
    /// The creator's upload speed, in megabits per second.
    #[arg(long, default_value_t = 20)]
    creator_mbps: u64,
    /// Followers' upload speeds, in megabits per second, given in turn.
    #[arg(long, value_delimiter = ',', default_values_t = [5, 10, 20])]
    follower_mbps: Vec<u64>,
    /// Run over a simulated network instead of loopback: each node's
    /// connection has its upload speed (above), and a download speed, a
    /// delay and packet loss (below). The followers' are given in turn, as
    /// their upload speeds are, and strangers and latecomers get them too.
    #[arg(long)]
    net: bool,
    /// With --net: the creator's download speed, in megabits per second.
    #[arg(long, default_value_t = 100, requires = "net")]
    creator_down_mbps: u64,
    /// With --net: the creator's delay to the middle of the network, in
    /// milliseconds each way. A round trip between two nodes takes twice
    /// the sum of their delays.
    #[arg(long, default_value_t = 20, requires = "net")]
    creator_delay_ms: u64,
    /// With --net: the percentage of the creator's packets lost each way.
    #[arg(long, default_value_t = 0.0, requires = "net")]
    creator_loss: f64,
    /// With --net: followers' download speeds, in megabits per second.
    #[arg(long, value_delimiter = ',', default_values_t = [50, 100, 300], requires = "net")]
    down_mbps: Vec<u64>,
    /// With --net: followers' delays, in milliseconds each way.
    #[arg(long, value_delimiter = ',', default_values_t = [10, 20, 30, 40], requires = "net")]
    delay_ms: Vec<u64>,
    /// With --net: the percentage of followers' packets lost each way.
    #[arg(long, value_delimiter = ',', default_values_t = [0.0], requires = "net")]
    loss: Vec<f64>,
    /// With --net: nodes also cap their upload at their connection's speed
    /// (`max_upload_mbps`), as on loopback. By default they set no cap, as
    /// a node doesn't unless its owner does.
    #[arg(long, requires = "net")]
    caps: bool,
    /// With --net: this many followers' connections drop out now and then,
    /// taking turns: the middle one of each group of `followers / flaky`.
    #[arg(long, default_value_t = 0, requires = "net")]
    flaky: usize,
    /// With --endpoints: media endpoints go through a relay with the limits
    /// of n0's public relays, as measured (`osp_sim::N0_RELAY`), unless both
    /// ends allow a direct connection.
    #[arg(long, requires = "endpoints")]
    relay: bool,
    /// With --endpoints: this share of followers, strangers and latecomers, in
    /// percent, allow nobody to connect directly: every fifth with 20, every
    /// other with 50.
    #[arg(long, default_value_t = 0, requires = "endpoints")]
    relay_only: usize,
    /// How long each outage lasts, in seconds.
    #[arg(long, default_value_t = 30, requires = "flaky")]
    outage_secs: u64,
    /// How often a flaky follower's connection drops out, in seconds.
    #[arg(long, default_value_t = 300, requires = "flaky")]
    outage_every_secs: u64,
    /// With --net: the random packet losses follow from this.
    #[arg(long, default_value_t = 1, requires = "net")]
    seed: u64,
    /// Followers join the follower swarm: they share what they prefetch.
    #[arg(long)]
    swarm: bool,
    /// With `--swarm`, followers spread their fetches of the video over up
    /// to this many seconds. The default is a real node's.
    #[arg(long)]
    spread_secs: Option<u64>,
    /// Most nodes a follower fetches a file from at once, each sending a
    /// part of it. The default is a real node's; 1 fetches from one node
    /// at a time.
    #[arg(long, default_value_t = SimSettings::default().download_sources)]
    sources: usize,
    /// This many followers stop partway through: the last of each group of
    /// `followers / drop-out`.
    #[arg(long, default_value_t = 0)]
    drop_out: usize,
    /// When they stop, in seconds after posting. By default, when about 40%
    /// held the video in the B8 swarm run, and the creator had sent all it
    /// would.
    #[arg(long, default_value_t = 480)]
    drop_out_secs: u64,
    /// Also run this many nodes that follow only the first follower, which
    /// reshares the post, hosting its media, as soon as it holds the video.
    #[arg(long, default_value_t = 0)]
    strangers: usize,
    /// Then this many nodes follow the creator, one after another, each
    /// fetching the video at once: how long each takes shows how fast a
    /// download from the swarm is.
    #[arg(long, default_value_t = 0)]
    latecomers: usize,
    /// The creator posts this many videos in all, each once the last has
    /// spread (or the time limit passed, counted for each), with followers
    /// alone: ADR 0023's gate.
    #[arg(long, default_value_t = 1)]
    posts: usize,
    /// Followers don't try their partners first (ADR 0023): the rules before,
    /// to compare with.
    #[arg(long)]
    no_partners: bool,
    /// The first latecomer follows no sooner than this many seconds after
    /// posting, so followers that stopped have been gone a while.
    #[arg(long, default_value_t = 0, requires = "latecomers")]
    latecomers_after_secs: u64,
    /// End this many minutes after posting, if not every follower and
    /// stranger holds the video by then.
    #[arg(long, default_value_t = 60)]
    minutes: u64,
    /// The creator trusts the followers with these upload speeds, in
    /// megabits per second (ADR 0013): each asks, and the creator allows it.
    #[arg(long, value_delimiter = ',')]
    trust_mbps: Vec<u64>,
    /// Delay social requests between nodes as if they went over Tor; media
    /// isn't delayed.
    #[arg(long)]
    tor_delay: bool,
    /// With --net: nodes have media and direct endpoints (ADR 0014), and media
    /// goes through them. The value is who may connect directly: anyone,
    /// follows, approved or nobody.
    #[arg(long, requires = "net", value_parser = direct_rule)]
    endpoints: Option<DirectRule>,
    /// Nodes keep a place for a recently verified host when they name who
    /// hosts their media (ADR 0025), which real nodes don't by default.
    #[arg(long)]
    recent_host_place: bool,
    /// With --relay: then this many newcomers arrive, evenly over
    /// `--newcomers-over-mins`, following nobody. Each finds the post through
    /// a directory listing the creator, and opens it through a viewing
    /// endpoint (ADR 0024); some share it with hosting (ADR 0025).
    #[arg(long, default_value_t = 0, requires = "relay")]
    newcomers: usize,
    #[arg(long, default_value_t = 180, requires = "newcomers")]
    newcomers_over_mins: u64,
    /// The share of newcomers, in percent, that share the post with hosting
    /// and ask to be listed: every fifth with 20, the first included.
    #[arg(long, default_value_t = 20, requires = "newcomers")]
    newcomer_share_percent: usize,
    /// Write the full report here, as JSON.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Free text kept with the report, such as the commit tested.
    #[arg(long, default_value = "")]
    label: String,
    /// Keep the nodes' homes afterwards.
    #[arg(long)]
    keep: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                "osp_sim=info,osp_node=warn,iroh=error,iroh_blobs=error".into()
            }),
        )
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    // Checked here too, before anything can delete the directory.
    anyhow::ensure!(
        !cli.dir.exists() || cli.dir.read_dir()?.next().is_none(),
        "{} isn't empty",
        cli.dir.display()
    );
    let scenario = Scenario {
        dir: cli.dir.clone(),
        followers: cli.followers,
        video_bytes: (cli.video_mb * 1e6) as u64,
        creator_mbps: cli.creator_mbps,
        follower_mbps: cli.follower_mbps,
        network: cli.net.then_some(Network {
            creator_down_mbps: cli.creator_down_mbps,
            creator_delay_ms: cli.creator_delay_ms,
            creator_loss_percent: cli.creator_loss,
            down_mbps: cli.down_mbps,
            delay_ms: cli.delay_ms,
            loss_percent: cli.loss,
            caps: cli.caps,
            flaky: cli.flaky,
            outage_secs: cli.outage_secs,
            outage_every_secs: cli.outage_every_secs,
            relay: cli.relay.then_some(osp_sim::N0_RELAY),
            seed: cli.seed,
        }),
        swarm: cli.swarm,
        prefetch_spread: cli.spread_secs.map_or_else(
            || SimSettings::default().prefetch_spread,
            Duration::from_secs,
        ),
        download_sources: cli.sources,
        drop_out: cli.drop_out,
        drop_out_after: Duration::from_secs(cli.drop_out_secs),
        strangers: cli.strangers,
        latecomers: cli.latecomers,
        latecomers_after: Duration::from_secs(cli.latecomers_after_secs),
        time_limit: Duration::from_secs(cli.minutes * 60),
        sample: Duration::from_secs(60),
        trust_mbps: cli.trust_mbps,
        tor_delay: cli.tor_delay,
        endpoints: cli.endpoints,
        relay_only_percent: cli.relay_only,
        recent_host_place: cli.recent_host_place,
        newcomers: (cli.newcomers > 0).then(|| osp_sim::newcomers::Newcomers {
            count: cli.newcomers,
            over: Duration::from_secs(cli.newcomers_over_mins * 60),
            share_percent: cli.newcomer_share_percent,
        }),
        posts: cli.posts,
        partners_first: !cli.no_partners,
        label: cli.label,
    };
    let result = osp_sim::run(&scenario).await;
    if !cli.keep && cli.dir.exists() {
        std::fs::remove_dir_all(&cli.dir)
            .with_context(|| format!("removing {}", cli.dir.display()))?;
    }
    let report = result?;
    if let Some(out) = &cli.out {
        std::fs::write(out, serde_json::to_string_pretty(&report)?)
            .with_context(|| format!("writing {}", out.display()))?;
    }
    print!("{}", report.summary());
    Ok(())
}

fn direct_rule(rule: &str) -> Result<DirectRule, String> {
    match rule {
        "anyone" => Ok(DirectRule::Anyone),
        "follows" => Ok(DirectRule::Follows),
        "approved" => Ok(DirectRule::Approved),
        "nobody" => Ok(DirectRule::Nobody),
        other => Err(format!(
            "{other}: expected anyone, follows, approved or nobody"
        )),
    }
}
