//! `osp-hosting`: the exploratory and measured runs of community hosting
//! (ADR 0047 §4.6, `docs/testing/p12-hosting.md`). Each part writes its
//! report into `--dir`.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use osp_sim::hosting::{catchup, grid, growth, scale};

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    part: Part,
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
    },
    /// Part 1's report again, from what a run under `--dir` saved.
    GrowthTable {
        #[arg(long)]
        dir: PathBuf,
    },
    /// The measured run's part 2: one node in 20 communities, all catching
    /// up at once, and the same world with none, to compare.
    Catchup {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 102)]
        seed: u64,
        #[arg(long, default_value_t = 48)]
        hours: i64,
    },
    /// Part 2's report again, from what a run under `--dir` saved.
    CatchupTable {
        #[arg(long)]
        dir: PathBuf,
    },
    /// The tables and the decision for every cell found under `--dir`, one
    /// level down.
    Table {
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

fn table(dir: &Path) -> Result<String> {
    let cells = grid::summaries(dir)?;
    let text = format!(
        "# Part 1a: target and delay\n\n{}\n## The decision\n\n{}",
        grid::report(&cells),
        grid::decide(&cells)
    );
    std::fs::write(dir.join("report.md"), &text)?;
    Ok(text)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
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
        } => {
            empty(&dir)?;
            let s = grid::Settings {
                dir,
                seed,
                target,
                delay_hours: delay,
                days,
            };
            let summary = grid::run(&s).await?;
            println!("{}", grid::report(&[summary]));
        }
        Part::Grid { dir, seed, days } => {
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
                    };
                    grid::run(&s).await?;
                }
            }
            println!("{}", table(&dir)?);
        }
        Part::Scale {
            dir,
            seed,
            target,
            delay,
            days,
        } => {
            empty(&dir)?;
            let s = scale::Settings {
                dir,
                seed,
                target,
                delay_hours: delay,
                days,
            };
            println!("{}", scale::report(&scale::run(&s).await?));
        }
        Part::Growth {
            dir,
            seed,
            subscribers,
            days,
            trial_hours,
        } => {
            empty(&dir)?;
            let s = growth::Settings {
                dir,
                seed,
                subscribers,
                days,
                trial_hours,
            };
            println!("{}", growth::run(&s).await?);
        }
        Part::GrowthTable { dir } => println!("{}", growth::table(&dir)?),
        Part::Catchup { dir, seed, hours } => {
            empty(&dir)?;
            let s = catchup::Settings { dir, seed, hours };
            println!("{}", catchup::run(&s).await?);
        }
        Part::CatchupTable { dir } => println!("{}", catchup::table(&dir)?),
        Part::Table { dir } => println!("{}", table(&dir)?),
    }
    Ok(())
}
