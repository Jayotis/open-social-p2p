//! `osp-hosting`: the exploratory and measured runs of community hosting
//! (ADR 0047 §4.6, `docs/testing/p12-hosting.md`). Each part writes its
//! report into `--dir`.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use osp_node::{SimSettings, community::Scarcity};
use osp_sim::hosting::{self, fails, faults, founders, grid, growth, scale};

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    part: Part,
}

/// What a fetch asks and how long a file and a part wait (ADR 0047, amended
/// 2026-12-11): the node's own numbers unless set.
#[derive(clap::Args)]
struct WaitArgs {
    /// The most sources one fetch asks.
    #[arg(long)]
    cycle_sources: Option<usize>,
    /// A file's first wait after a fetch that brought nothing, in minutes,
    /// doubled after each up to `--file-wait-cap-mins`.
    #[arg(long)]
    file_wait_mins: Option<u64>,
    #[arg(long)]
    file_wait_cap_mins: Option<u64>,
    /// A source's short wait after "not held" for a new post's file known
    /// to exist, in minutes, and how many it gets for one file.
    #[arg(long)]
    short_wait_mins: Option<u64>,
    #[arg(long)]
    short_waits: Option<u32>,
    /// How long a part goes with no new bytes before it's stalled, in
    /// minutes.
    #[arg(long)]
    part_stall_mins: Option<u64>,
}

impl WaitArgs {
    fn waits(&self) -> growth::Waits {
        let d = growth::Waits::default();
        growth::Waits {
            cycle_sources: self.cycle_sources.unwrap_or(d.cycle_sources),
            file_wait_mins: self.file_wait_mins.unwrap_or(d.file_wait_mins),
            file_wait_cap_mins: self.file_wait_cap_mins.unwrap_or(d.file_wait_cap_mins),
            short_wait_mins: self.short_wait_mins.unwrap_or(d.short_wait_mins),
            short_waits: self.short_waits.unwrap_or(d.short_waits),
            part_stall_mins: self.part_stall_mins.unwrap_or(d.part_stall_mins),
        }
    }
}

/// Holders announce and its variants (ADR 0047, amended 2026-12-13): the
/// node's own unless set, for the comparisons.
#[derive(clap::Args)]
struct SpreadArgs {
    /// Holders don't announce, nobody recovers missed announcements, and
    /// new posts' files are asked of peers at random, as before.
    #[arg(long)]
    no_announce: bool,
    /// A holder's new posts' files have a first spread of their own, a
    /// variant.
    #[arg(long)]
    holder_spread: bool,
    /// No peer recovery, as before the maintainer kept it (2026-12-15): a
    /// new post's file only its author's node is known to hold is asked
    /// about 30 minutes after its record came, not at once.
    #[arg(long)]
    no_recover_early: bool,
    /// The author's help, a variant: for new posts' files, the author's
    /// node checks copies in order of need and names one checked holder
    /// to a node about to ask it for the file, which asks it first.
    #[arg(long)]
    author_assist: bool,
    /// Community files are fetched from each node's media endpoint, as
    /// before the route's correction: the control of its cost.
    #[arg(long)]
    fetch_from_media: bool,
}

impl SpreadArgs {
    fn spread(&self) -> growth::Spread {
        let d = growth::Spread::default();
        growth::Spread {
            announce: d.announce && !self.no_announce,
            holder_spread: d.holder_spread || self.holder_spread,
            recover_early: d.recover_early && !self.no_recover_early,
            author_assist: d.author_assist || self.author_assist,
            from_media: d.from_media || self.fetch_from_media,
        }
    }
}

/// The files' size and every node's upload (ADR 0047, amended 2026-12-13,
/// second, part 6): 256 KiB and no cap unless set.
#[derive(clap::Args)]
struct MediaArgs {
    /// Every node's upload cap in Mbit/s, Alice's included (its
    /// `serving.max_upload_mbps`).
    #[arg(long, default_value_t = 0)]
    upload_mbps: u64,
    /// Each file's size in MiB.
    #[arg(long)]
    file_mib: Option<usize>,
}

impl MediaArgs {
    fn media(&self) -> growth::Media {
        let d = growth::Media::default();
        growth::Media {
            file_bytes: self.file_mib.map_or(d.file_bytes, |m| m << 20),
            upload_mbps: self.upload_mbps,
        }
    }
}

#[derive(Subcommand)]
enum Part {
    /// Part 1a, one cell: a target and a delay.
    Cell {
        /// An empty directory for the nodes' homes and the report.
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 47)]
        seed: u64,
        #[arg(long, default_value_t = 5)]
        target: usize,
        /// The longest delay before a picked copy is checked again, in hours.
        #[arg(long, default_value_t = 24)]
        delay: u64,
        /// Fewer days, to try the harness.
        #[arg(long, default_value_t = 10)]
        days: i64,
        /// ADR 0051's scarcity variant: a (as built), b, c, d, e or de.
        #[arg(long, default_value = "a")]
        scarcity: Scarcity,
    },
    /// Part 1a, the grid: targets 3, 5 and 8 and delays of 6, 24 and 72
    /// hours, each cell in its own directory under `--dir`.
    Grid {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 47)]
        seed: u64,
        #[arg(long, default_value_t = 10)]
        days: i64,
        #[arg(long, default_value = "a")]
        scarcity: Scarcity,
    },
    /// Part 1b: Kim's estimates with 3,000 files.
    Scale {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 48)]
        seed: u64,
        #[arg(long, default_value_t = 5)]
        target: usize,
        #[arg(long, default_value_t = 24)]
        delay: u64,
        #[arg(long, default_value_t = 10)]
        days: i64,
        #[arg(long, default_value = "a")]
        scarcity: Scarcity,
        /// When the test clock starts, as with `growth`.
        #[arg(long, value_parser = clock_start)]
        clock_start: Option<i64>,
    },
    /// The measured run's part 1: one community growing to 1,000
    /// subscribers. With `--trial-hours`, a trial that says how long the
    /// run would take.
    Growth {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 101)]
        seed: u64,
        #[arg(long, default_value_t = 1000)]
        subscribers: usize,
        #[arg(long, default_value_t = 6)]
        days: i64,
        #[arg(long)]
        trial_hours: Option<i64>,
        /// The cap on every wait for a peer that doesn't answer, in
        /// seconds.
        #[arg(long, default_value_t = 1.0)]
        wait_secs: f64,
        /// Nodes don't record their community decisions: measures what
        /// recording costs.
        #[arg(long)]
        no_decision_record: bool,
        /// Hours to profile with `perf`, 10 minutes of wall time from each
        /// one's start, such as `96,120`.
        #[arg(long, value_delimiter = ',')]
        perf_hours: Vec<i64>,
        /// When the test clock starts, as an RFC 3339 UTC time such as
        /// `2026-12-07T13:47:48.382Z`, so each UTC day's allowances begin
        /// at the same hours as in another run. Without it the clock starts
        /// at the time the run is launched.
        #[arg(long, value_parser = clock_start)]
        clock_start: Option<i64>,
        #[arg(long, default_value = "a")]
        scarcity: Scarcity,
        /// The day by whose start every subscriber has joined: 3 as
        /// planned, 2 to end the joining a day earlier.
        #[arg(long, default_value_t = 3)]
        join_days: i64,
        /// Files a node's plan may hold room for at once, while copies are
        /// let go for them: the node's own (8) unless set; 1 as before the
        /// amendment of 2026-12-09.
        #[arg(long, default_value_t = SimSettings::default().community_room_files)]
        room_files: usize,
        /// Most whole copies of one file a node sends an hour, so later
        /// fetchers copy from the first copies: the node's own (0, none)
        /// unless set.
        #[arg(long, default_value_t = SimSettings::default().community_file_copies_an_hour)]
        file_copies: usize,
        /// Nodes count copies, as before ADR 0047's amendment of 2026-12-10
        /// (stage 9b's counting). Variants B to E count whatever this says.
        #[arg(long)]
        counting: bool,
        /// Subscribers send no hosting notifications and ask no busy
        /// author `who_hosts` (ADR 0047, part E): 4.6's control.
        #[arg(long)]
        no_notifications: bool,
        /// Owners open no files, as in the runs before stage 4's
        /// amendment. With `--counting`, none open whatever this says.
        #[arg(long)]
        no_opens: bool,
        #[command(flatten)]
        spread: SpreadArgs,
        #[command(flatten)]
        media: MediaArgs,
        /// The community's founding members, Alice and the first
        /// subscribers to join: 1, Alice alone, unless set. With 1 no
        /// subscriber can become a member, as Alice, the only author, needs
        /// nothing from anyone; 4 is ADR 0050's smallest roster.
        #[arg(long, default_value_t = 1)]
        founding_members: usize,
    },
    /// Part 1's report again, from what a run under `--dir` saved.
    GrowthTable {
        #[arg(long)]
        dir: PathBuf,
        /// A new or empty directory to write the report in. Without it the
        /// report is only printed: a finished run's own files are never
        /// rewritten.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Part 8 of stage 4 as amended, asks that fail: growth's world at 50
    /// subscribers with 4 more authors, run as is, with the troll, and with
    /// Alice's outage, each in its own directory under `--dir`, then the
    /// part's report in `--dir`.
    Fails {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 108)]
        seed: u64,
        /// Fewer, to try the harness.
        #[arg(long, default_value_t = fails::SUBSCRIBERS)]
        subscribers: usize,
        #[arg(long, default_value_t = fails::DAYS)]
        days: i64,
        /// One case only (as-is, troll, outage or seeding); as-is, troll
        /// and outage unless set.
        #[arg(long)]
        case: Option<fails::Case>,
        /// The cap on every wait for a peer that doesn't answer, in
        /// seconds.
        #[arg(long, default_value_t = 1.0)]
        wait_secs: f64,
        /// When the test clock starts, as an RFC 3339 UTC time.
        #[arg(long, value_parser = clock_start)]
        clock_start: Option<i64>,
        /// Most whole copies of one file a node sends an hour: 3, the
        /// provisional limit every part runs with.
        #[arg(long, default_value_t = 3)]
        file_copies: usize,
        /// Write each node's decisions on fetching to `<case>/decisions.jsonl`,
        /// with the wanted files it passed over and why, to trace a slow
        /// post. Nothing a node does changes.
        #[arg(long)]
        trace: bool,
        /// Subscribers send no hosting notifications and ask no busy
        /// author `who_hosts` (ADR 0047, part E).
        #[arg(long)]
        no_notifications: bool,
        #[command(flatten)]
        waits: WaitArgs,
        #[command(flatten)]
        spread: SpreadArgs,
        #[command(flatten)]
        media: MediaArgs,
    },
    /// Part 8's report again, from the runs under `--dir`.
    FailsTable {
        #[arg(long)]
        dir: PathBuf,
        /// A new or empty directory to write the report in. Without it the
        /// report is only printed: a finished run's own files are never
        /// rewritten.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Parts 3, 5 and 7 of stage 4 as amended: part 3's world, 50
    /// subscribers and 5 more on day 5, with the founders leaving for good
    /// (part 3), unsubscribing and coming back (part 7), and subscribers
    /// telling lies, with the same world without them (part 5), each in its
    /// own directory under `--dir`, then the parts' report in `--dir`.
    Founders {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 103)]
        seed: u64,
        /// Days of each case: `founders::DAYS`, and for leaving and coming
        /// back `founders::LEAVING_DAYS`, unless set. Fewer, to try the
        /// harness.
        #[arg(long)]
        days: Option<i64>,
        /// One case only (away, leaving, liars or honest); all four unless
        /// set.
        #[arg(long)]
        case: Option<founders::Case>,
        /// The cap on every wait for a peer that doesn't answer, in
        /// seconds.
        #[arg(long, default_value_t = 1.0)]
        wait_secs: f64,
        /// When the test clock starts, as an RFC 3339 UTC time.
        #[arg(long, value_parser = clock_start)]
        clock_start: Option<i64>,
        /// Most whole copies of one file a node sends an hour: no limit
        /// (0), as the architecture chosen for 4.6 has.
        #[arg(long, default_value_t = 0)]
        file_copies: usize,
        #[command(flatten)]
        media: MediaArgs,
    },
    /// The report of parts 3, 5 and 7 again, from the runs under `--dir`.
    FoundersTable {
        #[arg(long)]
        dir: PathBuf,
        /// A new or empty directory to write the report in. Without it the
        /// report is only printed: a finished run's own files are never
        /// rewritten.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// ADR 0051's fault world: part 1a's world with dishonest claims, busy
    /// holders, files really scarce, departures and tight budgets.
    Faults {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 51)]
        seed: u64,
        #[arg(long, default_value_t = 7)]
        days: i64,
        /// Each ordinary subscriber's budget.
        #[arg(long, default_value_t = 20)]
        quota_mb: u64,
        #[arg(long, default_value = "a")]
        scarcity: Scarcity,
        /// When the test clock starts, as with `growth`.
        #[arg(long, value_parser = clock_start)]
        clock_start: Option<i64>,
        /// Files a node's plan may hold room for at once, as with `growth`.
        #[arg(long, default_value_t = SimSettings::default().community_room_files)]
        room_files: usize,
        /// Most whole copies of one file a node sends an hour, so later
        /// fetchers copy from the first copies: the node's own (0, none)
        /// unless set.
        #[arg(long, default_value_t = SimSettings::default().community_file_copies_an_hour)]
        file_copies: usize,
    },
    /// The fault world's report again, from what a run under `--dir` saved.
    FaultsTable {
        #[arg(long)]
        dir: PathBuf,
        /// A new or empty directory to write the report in. Without it the
        /// report is only printed: a finished run's own files are never
        /// rewritten.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Every run's headline numbers under `--dir` (to two levels down), side
    /// by side, a table for each world.
    Compare {
        #[arg(long)]
        dir: PathBuf,
    },
    /// The tables and the decision for every cell found under `--dir`, one
    /// level down.
    Table {
        #[arg(long)]
        dir: PathBuf,
        /// A new or empty directory to write the report in. Without it the
        /// report is only printed: a finished run's own files are never
        /// rewritten.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

fn empty(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    if std::fs::read_dir(dir)?.next().is_some() {
        bail!("{} isn't empty", dir.display());
    }
    Ok(())
}

fn table(dir: &Path) -> Result<String> {
    let cells = grid::summaries(dir)?;
    Ok(format!(
        "# Part 1a: target and delay\n\n{}\n## The decision\n\n{}",
        grid::report(&cells),
        grid::decide(&cells)
    ))
}

/// A report made again from what a finished run saved: printed, and
/// written (with its key, if it has one) only in `out`, a new or empty
/// directory outside the run's own, so the run's files stay as it wrote
/// them.
fn regenerated(
    dir: &Path,
    out: Option<&Path>,
    text: &str,
    key: Option<&hosting::Key>,
) -> Result<()> {
    println!("{text}");
    let Some(out) = out else { return Ok(()) };
    let run = std::fs::canonicalize(dir)?;
    std::fs::create_dir_all(out)?;
    if std::fs::canonicalize(out)?.starts_with(&run) {
        bail!("{} is inside the run's directory", out.display());
    }
    empty(out)?;
    std::fs::write(out.join("report.md"), text)?;
    if let Some(key) = key {
        key.write(out)?;
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();
    match Cli::parse().part {
        Part::Cell {
            dir,
            seed,
            target,
            delay,
            days,
            scarcity,
        } => {
            empty(&dir)?;
            let s = grid::Settings {
                dir,
                seed,
                target,
                delay_hours: delay,
                days,
                scarcity,
            };
            let summary = grid::run(&s).await?;
            println!("{}", grid::report(&[summary]));
        }
        Part::Grid {
            dir,
            seed,
            days,
            scarcity,
        } => {
            empty(&dir)?;
            for target in [3, 5, 8] {
                for delay in [6, 24, 72] {
                    let cell = dir.join(format!("t{target}-d{delay}-s{seed}"));
                    empty(&cell)?;
                    let s = grid::Settings {
                        dir: cell,
                        seed,
                        target,
                        delay_hours: delay,
                        days,
                        scarcity,
                    };
                    grid::run(&s).await?;
                }
            }
            let text = table(&dir)?;
            std::fs::write(dir.join("report.md"), &text)?;
            println!("{text}");
        }
        Part::Scale {
            dir,
            seed,
            target,
            delay,
            days,
            scarcity,
            clock_start,
        } => {
            empty(&dir)?;
            let s = scale::Settings {
                dir,
                seed,
                target,
                delay_hours: delay,
                days,
                scarcity,
                clock_start,
            };
            println!("{}", scale::report(&scale::run(&s).await?));
        }
        Part::Growth {
            dir,
            seed,
            subscribers,
            days,
            trial_hours,
            wait_secs,
            no_decision_record,
            perf_hours,
            clock_start,
            scarcity,
            join_days,
            room_files,
            file_copies,
            counting,
            no_notifications,
            no_opens,
            spread,
            media,
            founding_members,
        } => {
            empty(&dir)?;
            let s = growth::Settings {
                dir,
                seed,
                subscribers,
                days,
                trial_hours,
                wait: std::time::Duration::from_secs_f64(wait_secs),
                decision_record: !no_decision_record,
                perf_hours,
                clock_start,
                scarcity,
                join_days,
                room_files,
                file_copies,
                counting,
                notifications: !no_notifications,
                opens: !no_opens,
                fails: None,
                founders: None,
                trace: false,
                waits: growth::Waits::default(),
                spread: spread.spread(),
                media: media.media(),
                founding_members,
            };
            println!("{}", growth::run(&s).await?);
        }
        Part::GrowthTable { dir, out } => {
            let (text, key) = growth::table(&dir)?;
            regenerated(&dir, out.as_deref(), &text, Some(&key))?;
        }
        Part::Fails {
            dir,
            seed,
            subscribers,
            days,
            case,
            wait_secs,
            clock_start,
            file_copies,
            trace,
            no_notifications,
            waits,
            spread,
            media,
        } => {
            std::fs::create_dir_all(&dir)?;
            let waits = waits.waits();
            let spread = spread.spread();
            let media = media.media();
            for case in case.map_or(fails::Case::RUN.to_vec(), |c| vec![c]) {
                let d = dir.join(case.to_string());
                empty(&d)?;
                let s = growth::Settings {
                    dir: d,
                    seed,
                    subscribers,
                    days,
                    trial_hours: None,
                    wait: std::time::Duration::from_secs_f64(wait_secs),
                    decision_record: true,
                    perf_hours: Vec::new(),
                    clock_start,
                    scarcity: Scarcity::A,
                    join_days: fails::JOIN_DAYS,
                    room_files: SimSettings::default().community_room_files,
                    file_copies,
                    counting: false,
                    notifications: !no_notifications,
                    opens: true,
                    fails: Some(case),
                    founders: None,
                    trace,
                    waits,
                    spread,
                    media,
                    founding_members: 1,
                };
                growth::run(&s).await?;
            }
            let text = fails::report_dir(&dir)?;
            std::fs::write(dir.join("report.md"), &text)?;
            println!("{text}");
        }
        Part::FailsTable { dir, out } => {
            regenerated(&dir, out.as_deref(), &fails::report_dir(&dir)?, None)?;
        }
        Part::Founders {
            dir,
            seed,
            days,
            case,
            wait_secs,
            clock_start,
            file_copies,
            media,
        } => {
            std::fs::create_dir_all(&dir)?;
            let media = media.media();
            for case in case.map_or(founders::Case::ALL.to_vec(), |c| vec![c]) {
                let d = dir.join(case.to_string());
                empty(&d)?;
                let s = growth::Settings {
                    dir: d,
                    seed,
                    subscribers: founders::SUBSCRIBERS + founders::LATE,
                    days: days.unwrap_or(case.days()),
                    trial_hours: None,
                    wait: std::time::Duration::from_secs_f64(wait_secs),
                    decision_record: true,
                    perf_hours: Vec::new(),
                    clock_start,
                    scarcity: Scarcity::A,
                    join_days: founders::JOIN_DAYS,
                    room_files: SimSettings::default().community_room_files,
                    file_copies,
                    counting: false,
                    notifications: true,
                    opens: true,
                    fails: None,
                    founders: Some(case),
                    trace: false,
                    waits: growth::Waits::default(),
                    spread: growth::Spread::default(),
                    media,
                    founding_members: 1,
                };
                growth::run(&s).await?;
            }
            let text = founders::report_dir(&dir)?;
            std::fs::write(dir.join("report.md"), &text)?;
            println!("{text}");
        }
        Part::FoundersTable { dir, out } => {
            regenerated(&dir, out.as_deref(), &founders::report_dir(&dir)?, None)?;
        }
        Part::Faults {
            dir,
            seed,
            days,
            quota_mb,
            scarcity,
            clock_start,
            room_files,
            file_copies,
        } => {
            empty(&dir)?;
            let s = faults::Settings {
                dir,
                seed,
                days,
                quota_mb,
                scarcity,
                clock_start,
                room_files,
                file_copies,
            };
            println!("{}", faults::run(&s).await?);
        }
        Part::FaultsTable { dir, out } => {
            let (text, key) = faults::table(&dir)?;
            regenerated(&dir, out.as_deref(), &text, Some(&key))?;
        }
        Part::Compare { dir } => {
            let text = hosting::compare(&dir)?;
            std::fs::write(dir.join("compare.md"), &text)?;
            println!("{text}");
        }
        Part::Table { dir, out } => regenerated(&dir, out.as_deref(), &table(&dir)?, None)?,
    }
    Ok(())
}

/// `--clock-start`: an RFC 3339 time in Unix milliseconds.
fn clock_start(s: &str) -> Result<i64, String> {
    osp_proto::parse_rfc3339_ms(s).ok_or_else(|| format!("not an RFC 3339 time: {s}"))
}
