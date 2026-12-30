//! `osp-threads`: the worlds of stage 6.5, community threads as a
//! community uses them (ADR 0049, `docs/testing/p12-threads.md`). A world
//! writes its nodes' homes, its logs and its report into `--dir`; the
//! report is made from those files alone, and can be made again.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use osp_sim::threads::{
    Change, Settings, compare,
    marks::{self, Options},
    world,
};

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// World A: ordinary talk in a quiet community and a busy one, 50
    /// subscribers' nodes and 4 visitors'. It keeps its nodes' homes as
    /// days 20 and 30 start, for the copies.
    A {
        #[arg(long)]
        seed: u64,
        /// An empty directory for the nodes' homes, logs and report.
        #[arg(long)]
        dir: PathBuf,
        /// Fewer days, to try the harness. The world as planned has 45,
        /// and its marks need them: a copy needs the day it starts from.
        #[arg(long, default_value_t = 45)]
        days: i64,
        /// For a size trial of a few days: everyone who would join later
        /// joins on day 0, so all 50 subscribers' nodes run from the
        /// start. Its marks aren't the plan's.
        #[arg(long)]
        everyone: bool,
    },
    /// A copy of world A (A′), going on from the homes it kept as `--day`
    /// started, with one thing changed. The run copied from is only read.
    Copy {
        /// A finished world A's directory.
        #[arg(long)]
        from: PathBuf,
        /// The day whose start the copy goes on from: 20 or 30 in the
        /// world as planned.
        #[arg(long)]
        day: i64,
        #[arg(long, value_enum)]
        change: Changed,
        /// How many days the copy runs.
        #[arg(long)]
        days: i64,
        /// An empty directory for the copy.
        #[arg(long)]
        dir: PathBuf,
    },
    /// World C: one community of 20 subscribers' nodes with world A's
    /// busy talk for 8 days, and Mallory's three nodes, which list a
    /// flood of reactions from days 2 to 5. With `--control`, the same
    /// seed and the same 20 without Mallory's.
    C {
        #[arg(long)]
        seed: u64,
        /// An empty directory for the nodes' homes, logs and report.
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        control: bool,
        /// Each flood's size divided by this, to try the harness: 1 is
        /// the plan's.
        #[arg(long, default_value_t = 1)]
        scale: usize,
        /// Each node with 64 MiB for the community where the plan has
        /// 400, so the flood passes the newcomers' tenth and the room
        /// fills while it comes. With `--control`, its control.
        #[arg(long)]
        little_room: bool,
    },
    /// A world beside its control: each mark's verdict in both and each
    /// day's figures over the subscribers' nodes. Printed, and written
    /// into `--run` as `compared.md`.
    Compare {
        #[arg(long)]
        run: PathBuf,
        #[arg(long)]
        control: PathBuf,
    },
    /// What a round costs one node by its phases, on a copy of the home a
    /// run left: a measurement beside a run. The node is started alone,
    /// with the clock at `--at-ms`, and runs `--rounds` rounds.
    Phases {
        /// A copy of the node's home: the node writes to it.
        #[arg(long)]
        home: PathBuf,
        /// The test time the home was left at, in Unix milliseconds.
        #[arg(long)]
        at_ms: i64,
        #[arg(long, default_value_t = 20)]
        rounds: usize,
    },
    /// The report again, from the files a run under `--dir` wrote: printed,
    /// and written there as `report.md` and `marks.json`, or under `--to`.
    Report {
        #[arg(long)]
        dir: PathBuf,
        /// Also reads every file of every subscriber's home for a
        /// visitor's identity or endpoint (aim 8). It reads the homes
        /// whole: minutes on a large world.
        #[arg(long)]
        search_homes: bool,
        /// Writes `report.md` and `marks.json` to this directory and
        /// leaves the run's own as they are: a run judged again by a
        /// later judge keeps the verdicts it was first given.
        #[arg(long)]
        to: Option<PathBuf>,
        /// For a copy: the folder of the world it copies, if the copy's
        /// own files don't say or the world has moved. Credited work is
        /// then judged from that world's first line, the copy's first
        /// day included.
        #[arg(long)]
        copy_of: Option<PathBuf>,
    },
}

/// What a copy changes.
#[derive(Clone, Copy, ValueEnum)]
enum Changed {
    /// The author's node and every founder's node off for 48 hours: the
    /// interruption aim 1 names.
    FoundersOff,
    /// A fifth of the nodes gone for good: a fault scenario.
    FifthGone,
    /// Every subscriber's room set so the talk held is three times what
    /// discussion may keep, and a post's file then wanted by every node.
    LittleRoom,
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
    let report = match Cli::parse().command {
        Command::A {
            seed,
            dir,
            days,
            everyone,
        } => {
            empty(&dir)?;
            let settings = if everyone {
                Settings::world_a_size_trial(dir, seed, days)
            } else {
                Settings::world_a_for(dir, seed, days)
            };
            world::run(&settings).await?
        }
        Command::Copy {
            from,
            day,
            change,
            days,
            dir,
        } => {
            empty(&dir)?;
            let change = match change {
                Changed::FoundersOff => Change::FoundersOff,
                Changed::FifthGone => Change::FifthGone,
                Changed::LittleRoom => Change::LittleRoom,
            };
            world::run_copy(&from, day, change, days, &dir).await?
        }
        Command::C {
            seed,
            dir,
            control,
            scale,
            little_room,
        } => {
            empty(&dir)?;
            let mut s = if little_room {
                Settings::world_c_little_room(dir, seed, !control)
            } else {
                Settings::world_c(dir, seed, !control)
            };
            if let Some(h) = &mut s.hostile {
                h.scale = scale.max(1);
            }
            world::run(&s).await?
        }
        Command::Compare { run, control } => {
            let compared = compare::compare(&run, &control)?;
            std::fs::write(run.join("compared.md"), &compared)?;
            compared
        }
        Command::Phases {
            home,
            at_ms,
            rounds,
        } => world::round_phases(&home, at_ms, rounds).await?,
        Command::Report {
            dir,
            search_homes,
            to: None,
            copy_of,
        } => marks::report_with(
            &dir,
            Options {
                search_homes,
                copy_of,
            },
        )?,
        Command::Report {
            dir,
            search_homes,
            to: Some(to),
            copy_of,
        } => {
            let judged = marks::judge(
                &dir,
                Options {
                    search_homes,
                    copy_of,
                },
            )?;
            std::fs::create_dir_all(&to)?;
            std::fs::write(to.join("marks.json"), serde_json::to_vec_pretty(&judged)?)?;
            std::fs::write(to.join("report.md"), &judged.report)?;
            judged.report
        }
    };
    println!("{report}");
    Ok(())
}
