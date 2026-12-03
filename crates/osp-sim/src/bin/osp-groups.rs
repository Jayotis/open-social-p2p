//! `osp-groups`: the measured run of emerging groups (ADR 0046 §3.4,
//! `docs/testing/p12-discovery.md`). Each part writes its report into
//! `--dir`.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use osp_sim::groups::{cases, cost, follow};

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    part: Part,
}

#[derive(Subcommand)]
enum Part {
    /// Part 1: the case world, 13 observers over 60 days.
    Cases {
        /// An empty directory for the observers' homes and the report.
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 46)]
        seed: u64,
        /// Fewer days, to try the harness.
        #[arg(long, default_value_t = 60)]
        days: i64,
    },
    /// Part 2: Kim, her friends and kept evidence, 13 days.
    Follow {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 46)]
        seed: u64,
    },
    /// Part 3: cost at 5,000 people, a full store, and floods.
    Cost {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 46)]
        seed: u64,
        #[arg(long, default_value_t = 30)]
        days: i64,
        #[arg(long, default_value_t = 3)]
        flood_days: i64,
        /// Days read after the floods stop.
        #[arg(long, default_value_t = 4)]
        recovery_days: i64,
    },
}

fn empty(dir: &std::path::Path) -> Result<()> {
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
    match Cli::parse().part {
        Part::Cases { dir, seed, days } => {
            empty(&dir)?;
            let report = cases::run(&cases::Settings { dir, seed, days }).await?;
            println!("{report}");
        }
        Part::Follow { dir, seed } => {
            empty(&dir)?;
            println!("{}", follow::run(&follow::Settings { dir, seed }).await?);
        }
        Part::Cost {
            dir,
            seed,
            days,
            flood_days,
            recovery_days,
        } => {
            empty(&dir)?;
            let settings = cost::Settings {
                dir,
                seed,
                days,
                flood_days,
                recovery_days,
            };
            println!("{}", cost::run(&settings).await?);
        }
    }
    Ok(())
}
