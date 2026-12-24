//! `osp-hosting`: the exploratory and measured runs of community hosting
//! (ADR 0047 §4.6, `docs/testing/p12-hosting.md`). Each part writes its
//! report into `--dir`.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use osp_sim::hosting::{self, fails, founders, growth, places};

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
        /// The day by whose start every subscriber has joined: 3 as
        /// planned, 2 to end the joining a day earlier.
        #[arg(long, default_value_t = 3)]
        join_days: i64,
        /// Owners open no files, as in the runs before stage 4's
        /// amendment.
        #[arg(long)]
        no_opens: bool,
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
        /// Write each node's decisions on fetching to `<case>/decisions.jsonl`,
        /// with the wanted files it passed over and why, to trace a slow
        /// post. Nothing a node does changes.
        #[arg(long)]
        trace: bool,
        #[command(flatten)]
        waits: WaitArgs,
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
    /// Every run's headline numbers under `--dir` (to two levels down), side
    /// by side, a table for each world.
    Compare {
        #[arg(long)]
        dir: PathBuf,
    },
    /// One variant of the comparison of ADR 0047's amendment of 2026-12-21
    /// (kept places, and an overlooked node introducing itself again), in
    /// `--dir/<variant>`: part 8's world as is with 25 late joiners, 50
    /// slower lines and 50 notes. Every node's two switches are set as the
    /// variant has them and recorded. The defaults are the comparison as
    /// approved; anything else is to try the harness, and is recorded too.
    Places {
        #[arg(long)]
        dir: PathBuf,
        /// a (today's rules), b (retention alone), c (reintroduction
        /// alone) or d (both).
        #[arg(long)]
        variant: places::Variant,
        #[arg(long, default_value_t = places::SEED)]
        seed: u64,
        #[arg(long, default_value_t = places::SUBSCRIBERS)]
        subscribers: usize,
        #[arg(long, default_value_t = places::DAYS)]
        days: i64,
        /// The cap on every wait for a peer that doesn't answer, in
        /// seconds: 3, so that a round trip between two slower lines
        /// (0.6 s) isn't read as no answer.
        #[arg(long, default_value_t = places::WAIT_SECS)]
        wait_secs: f64,
        /// When the test clock starts, as an RFC 3339 UTC time.
        #[arg(long, value_parser = clock_start, default_value = places::CLOCK_START)]
        clock_start: i64,
        /// Every node's upload cap in Mbit/s, and each file's size in MiB.
        #[arg(long, default_value_t = places::UPLOAD_MBPS)]
        upload_mbps: u64,
        #[arg(long, default_value_t = places::FILE_MIB)]
        file_mib: usize,
        /// Fewer late joiners, slower lines or notes of day 0, another
        /// day for the late joiners or hour for the notes, or a slower
        /// line: to try the harness.
        #[arg(long)]
        late: Option<usize>,
        #[arg(long)]
        late_day: Option<i64>,
        #[arg(long)]
        slow: Option<usize>,
        #[arg(long)]
        slow_mbps: Option<u64>,
        #[arg(long)]
        slow_delay_ms: Option<u64>,
        #[arg(long)]
        notes_each: Option<usize>,
        #[arg(long)]
        notes_hour: Option<i64>,
    },
    /// The comparison's report from the variants run under `--dir` (`a`,
    /// `b`, `c`, `d`): each one's settings as it recorded them, B, C and D
    /// judged against A by the marks fixed on 2026-12-21 and 2026-12-23,
    /// and the variant the fixed order chooses.
    PlacesTable {
        #[arg(long)]
        dir: PathBuf,
        /// A new or empty directory to write the report in. Without it the
        /// report is only printed.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// One run's figures for the marks, from its files under `--dir`:
    /// printed as JSON, nothing written. Also for a run of part 8 as is
    /// saved before the comparison, which has the figures growth kept.
    PlacesFigures {
        #[arg(long)]
        dir: PathBuf,
    },
}

fn empty(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    if std::fs::read_dir(dir)?.next().is_some() {
        bail!("{} isn't empty", dir.display());
    }
    Ok(())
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
            join_days,
            no_opens,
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
                join_days,
                opens: !no_opens,
                fails: None,
                founders: None,
                trace: false,
                waits: growth::Waits::default(),
                media: media.media(),
                founding_members,
                places: None,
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
            trace,
            waits,
            media,
        } => {
            std::fs::create_dir_all(&dir)?;
            let waits = waits.waits();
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
                    join_days: fails::JOIN_DAYS,
                    opens: true,
                    fails: Some(case),
                    founders: None,
                    trace,
                    waits,
                    media,
                    founding_members: 1,
                    places: None,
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
                    join_days: founders::JOIN_DAYS,
                    opens: true,
                    fails: None,
                    founders: Some(case),
                    trace: false,
                    waits: growth::Waits::default(),
                    media,
                    founding_members: 1,
                    places: None,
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
        Part::Compare { dir } => {
            let text = hosting::compare(&dir)?;
            std::fs::write(dir.join("compare.md"), &text)?;
            println!("{text}");
        }
        Part::Places {
            dir,
            variant,
            seed,
            subscribers,
            days,
            wait_secs,
            clock_start,
            upload_mbps,
            file_mib,
            late,
            late_day,
            slow,
            slow_mbps,
            slow_delay_ms,
            notes_each,
            notes_hour,
        } => {
            let approved = places::Plan::approved(variant);
            let plan = places::Plan {
                late: late.unwrap_or(approved.late),
                late_day: late_day.unwrap_or(approved.late_day),
                slow: slow.unwrap_or(approved.slow),
                slow_mbps: slow_mbps.unwrap_or(approved.slow_mbps),
                slow_delay_ms: slow_delay_ms.unwrap_or(approved.slow_delay_ms),
                notes_each: notes_each.unwrap_or(approved.notes_each),
                notes_hour: notes_hour.unwrap_or(approved.notes_hour),
                ..approved
            };
            std::fs::create_dir_all(&dir)?;
            let d = dir.join(variant.to_string());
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
                clock_start: Some(clock_start),
                join_days: fails::JOIN_DAYS,
                opens: true,
                fails: Some(fails::Case::AsIs),
                founders: None,
                trace: false,
                waits: growth::Waits::default(),
                media: growth::Media {
                    file_bytes: file_mib << 20,
                    upload_mbps,
                },
                founding_members: 1,
                places: Some(plan),
            };
            println!("{}", growth::run(&s).await?);
        }
        Part::PlacesTable { dir, out } => {
            regenerated(&dir, out.as_deref(), &places::compare(&dir)?, None)?;
        }
        Part::PlacesFigures { dir } => {
            println!("{}", serde_json::to_string_pretty(&places::figures(&dir)?)?);
        }
    }
    Ok(())
}

/// `--clock-start`: an RFC 3339 time in Unix milliseconds.
fn clock_start(s: &str) -> Result<i64, String> {
    osp_proto::parse_rfc3339_ms(s).ok_or_else(|| format!("not an RFC 3339 time: {s}"))
}
