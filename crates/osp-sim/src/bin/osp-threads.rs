//! `osp-threads`: the worlds of stage 6.5, community threads as a
//! community uses them (ADR 0049, `docs/testing/p12-threads.md`). A world
//! writes its nodes' homes, its logs and its report into `--dir`; the
//! report is made from those files alone, and can be made again.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use osp_sim::threads::{
    Change, Settings,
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
    /// The report again, from the files a run under `--dir` wrote: printed,
    /// and written there as `report.md` and `marks.json`.
    Report {
        #[arg(long)]
        dir: PathBuf,
        /// Also reads every file of every subscriber's home for a
        /// visitor's identity or endpoint (aim 8). It reads the homes
        /// whole: minutes on a large world.
        #[arg(long)]
        search_homes: bool,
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
        Command::A { seed, dir, days } => {
            empty(&dir)?;
            world::run(&Settings::world_a_for(dir, seed, days)).await?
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
        Command::Report { dir, search_homes } => {
            marks::report_with(&dir, Options { search_homes })?
        }
    };
    println!("{report}");
    Ok(())
}
