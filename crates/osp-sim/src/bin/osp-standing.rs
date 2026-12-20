//! `osp-standing`: the measured run of community standing (ADR 0048 §5.6,
//! `docs/testing/p12-standing.md`). Each part runs in its own world and
//! writes its logs and report into `--dir`.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use osp_sim::standing::{derive, part1};

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Runs one part on one seed.
    Part {
        /// The part, 1 to 12, all but part 11, which `derive` measures.
        /// Part 5 is its copied worlds, in part 1's.
        number: u32,
        #[arg(long)]
        seed: u64,
        /// An empty directory for the nodes' homes, logs and report.
        #[arg(long)]
        dir: PathBuf,
        /// Fewer days, to try the harness. A measured run keeps 120.
        #[arg(long, default_value_t = 120)]
        days: i64,
        /// Part 6: the directory of a part 1 run on the same seed, read as
        /// the same members with their work served directly. Part 7: a
        /// run of `--case five`. Part 8: a run of the same seed whose
        /// Mallory had other help.
        #[arg(long)]
        beside: Option<PathBuf>,
        /// Part 12, which runs one case at a time: `flood` (50 sponsorships
        /// on day 60) or `churn` (a sponsorship signed and withdrawn 20
        /// times a day, from day 60 to day 75). Part 7: `circle` (10
        /// newcomers serving each other alone), `circle-vouching` (the
        /// same, vouching for each other anyway), `sam` (a newcomer
        /// serving only her own posts), `oscar` (one node binding 5
        /// identities), and `five` (5 nodes of their own), the run `oscar`
        /// is read beside. Part 3, one way a run: `honest`,
        /// `least-named`, `per-key`, `one-machine`, `apart`, or `oracle`
        /// (way 6, the oracle-assisted hypothetical). Part 8:
        /// `alone`, nobody vouching for Mallory once she has left, read
        /// beside the run as written, which has two colluders.
        #[arg(long)]
        case: Option<String>,
        /// Part 3: the directories of runs of its other ways on the same
        /// seed, each set beside this one. Given once for each.
        #[arg(long)]
        ways: Vec<PathBuf>,
    },
    /// The report again, from the logs a run under `--dir` wrote, printed
    /// and not written under `--dir`: the run's own `report.md` stays. Set
    /// `OSP_REPORT_COMMIT` to the commit this harness was built from: the
    /// report says it was made again, and by which harness. For a world run
    /// on one seed: `OSP_SEEDS_HELD_BACK` names the seeds held back, or
    /// `OSP_SEEDS_NOT_RUN` those the maintainer decided not to run.
    Table {
        #[arg(long)]
        dir: PathBuf,
        /// Part 6: the directory of a part 1 run on the same seed.
        #[arg(long)]
        beside: Option<PathBuf>,
        /// Part 3: the directories of runs of its other ways on the same
        /// seed.
        #[arg(long)]
        ways: Vec<PathBuf>,
    },
    /// Part 11's last measure, run apart from the worlds, on the machine
    /// the times are wanted for: generates a community's chain of
    /// vouchers, has one node keep up with it and a second derive it from
    /// the first's records.
    Derive {
        #[arg(long)]
        seed: u64,
        /// An empty directory for the two nodes' homes and the report.
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 1000)]
        members: usize,
        #[arg(long, default_value_t = 120)]
        days: i64,
    },
    /// Carries a saved part 1 world on for a few test days, on copies of
    /// its nodes' homes, and reports what the nodes' rounds cost: for
    /// measuring a change to the node on a world of that age, before and
    /// after. Nothing is judged, and the saved run is only read.
    Bench {
        /// A finished part 1 run's directory, with its nodes' homes.
        #[arg(long)]
        from: PathBuf,
        /// An empty directory for the copies and the logs.
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 1)]
        days: i64,
        /// Seeds the posts of those days.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Runs with the nodes' standing event log off.
        #[arg(long)]
        no_log: bool,
        /// Counts what each database statement costs, in steps of SQLite's
        /// engine. Not for a run that is timed.
        #[arg(long)]
        statements: bool,
    },
}

fn empty(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    if std::fs::read_dir(dir)?.next().is_some() {
        bail!("{} isn't empty", dir.display());
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();
    match Cli::parse().command {
        Command::Part {
            number,
            seed,
            dir,
            days,
            beside,
            case,
            ways,
        } => {
            empty(&dir)?;
            if ![3, 7, 8, 12].contains(&number) && case.is_some() {
                bail!("only parts 3, 7, 8 and 12 have cases");
            }
            if number != 3 && !ways.is_empty() {
                bail!("only part 3 sets other runs' ways beside it");
            }
            // Part 5 runs part 1's world, copied as days 10, 60 and 110
            // start. Part 9 runs in part 1's world, with restarts and a late
            // joiner; part 10 in its Philosophy, with Writers; part 8 there
            // too, with nodes away, members leaving and Mallory going on
            // vouching once she has left; part 6 in part 1's
            // world, with three profiles binding no media endpoint; part 12
            // in its Film, with a Writer signing sponsorships past the
            // issuing limits; part 2 in three quiet communities, with one
            // more node shared by three identities; part 4 in part 3's
            // honest shared world, with one answer changed.
            let whole = match number {
                1 => part1::Settings::new(dir, seed),
                2 => part1::Settings::part2(dir, seed),
                3 => match case.as_deref().and_then(part1::Way::from_case) {
                    Some(way) => part1::Settings::part3(way, dir, seed),
                    None => bail!(
                        "part 3 runs one way at a time: --case honest, least-named, per-key, one-machine, apart or oracle"
                    ),
                },
                4 => part1::Settings::part4(dir, seed),
                5 => part1::Settings::part5(dir, seed),
                7 => match case.as_deref() {
                    Some("circle") => part1::Settings::part7_circle(dir, seed),
                    Some("circle-vouching") => part1::Settings::part7_circle_vouching(dir, seed),
                    Some("sam") => part1::Settings::part7_sam(dir, seed),
                    Some("oscar") => part1::Settings::part7_oscar(dir, seed),
                    Some("five") => part1::Settings::part7_five(dir, seed),
                    _ => bail!(
                        "part 7 runs one case at a time: --case circle, circle-vouching or sam; or oscar, read beside --case five"
                    ),
                },
                6 => part1::Settings::part6(dir, seed),
                8 => match case.as_deref() {
                    None => part1::Settings::part8(dir, seed),
                    Some("alone") => part1::Settings::part8_alone(dir, seed),
                    Some(other) => bail!(
                        "part 8 runs as written, with Mallory's two colluders, or as --case alone, with no help for her; not {other}"
                    ),
                },
                9 => part1::Settings::part9(dir, seed),
                10 => part1::Settings::part10(dir, seed),
                12 => match case.as_deref() {
                    Some("flood") => part1::Settings::part12_flood(dir, seed),
                    Some("churn") => part1::Settings::part12_churn(dir, seed),
                    _ => bail!("part 12 runs one case at a time: --case flood, or --case churn"),
                },
                _ => bail!("part {number} isn't built yet"),
            };
            let s = part1::Settings { days, ..whole };
            let report = part1::run(&s).await?;
            match &beside {
                Some(beside) => {
                    println!("{}", part1::table_beside(&s.dir, Some(beside.as_path()))?);
                }
                None if !ways.is_empty() => println!("{}", part1::table_ways(&s.dir, &ways)?),
                None => println!("{report}"),
            }
        }
        Command::Table { dir, beside, ways } => {
            let Ok(harness) = std::env::var("OSP_REPORT_COMMIT") else {
                bail!(
                    "set OSP_REPORT_COMMIT to the commit this harness was built from: a report made again says which harness made it"
                );
            };
            println!(
                "{}",
                part1::table_again(&dir, beside.as_deref(), &ways, &harness)?
            );
        }
        Command::Derive {
            seed,
            dir,
            members,
            days,
        } => {
            empty(&dir)?;
            let plan = derive::Plan {
                members,
                days,
                ..derive::Plan::new(seed)
            };
            println!("{}", derive::run(&dir, &plan).await?.report);
        }
        Command::Bench {
            from,
            dir,
            days,
            seed,
            no_log,
            statements,
        } => {
            empty(&dir)?;
            let bench = part1::Bench {
                from,
                dir,
                days,
                seed,
                log: !no_log,
                statements,
            };
            println!("{}", part1::bench(&bench).await?);
        }
    }
    Ok(())
}
