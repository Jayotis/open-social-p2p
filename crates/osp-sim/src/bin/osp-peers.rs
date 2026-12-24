//! `osp-peers`: worlds for how a node finds and keeps the nodes it pulls a
//! community from (`osp_sim::peers`). The small world of ADR 0047's
//! amendment of 2026-12-22 is run once on each of two builds of the node,
//! and `compare` sets the two runs side by side.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use osp_sim::peers::{askers, marks, world};

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Runs the small world: 30 nodes for 10 days, with its cases. Set
    /// `OSP_COMMIT` to the commit this binary was built from: the report
    /// names the build by it.
    Small {
        #[arg(long)]
        seed: u64,
        /// An empty directory for the nodes' homes, logs and report.
        #[arg(long)]
        dir: PathBuf,
        /// Fewer days, to try the harness: what the plan has after them
        /// doesn't happen. A measured run keeps 10.
        #[arg(long, default_value_t = 10)]
        days: i64,
        /// A plan of its own, as JSON, to try the harness: when each case
        /// happens and how many founding members there are
        /// (`world::Plan`). A measured run names none.
        #[arg(long)]
        plan: Option<PathBuf>,
        /// The asker rule of ADR 0047's amendment of 2026-12-23, set at
        /// every node and recorded: `on`, or `off` for the side without
        /// it. Never left to the build's default.
        #[arg(long)]
        askers: OnOff,
    },
    /// The report again, from the files a run under `--dir` wrote, printed
    /// and not written: the run's own `report.md` stays.
    Table {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Two runs of one world side by side, from their files: `--before` on
    /// the build without the change, `--after` with it.
    Compare {
        #[arg(long)]
        before: PathBuf,
        #[arg(long)]
        after: PathBuf,
    },
    /// What the amendment of 2026-12-23 adds to a run's marks, from its
    /// files, printed: the three nodes with no peer, their notes, and the
    /// askers taken. With `--against`, a run of 2026-12-23, every case is
    /// set beside how it ended then.
    Askers {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        against: Option<PathBuf>,
    },
    /// The world with the asker rule off and on, side by side, from the
    /// two runs' files.
    AskersCompare {
        #[arg(long)]
        off: PathBuf,
        #[arg(long)]
        on: PathBuf,
        #[arg(long)]
        against: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum OnOff {
    On,
    Off,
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
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,osp_sim=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    match Cli::parse().command {
        Command::Small {
            seed,
            dir,
            days,
            plan,
            askers,
        } => {
            empty(&dir)?;
            let mut settings = world::Settings {
                days,
                ..world::Settings::new(dir, seed, matches!(askers, OnOff::On))
            };
            if let Some(path) = plan {
                settings.plan = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
            }
            println!("{}", world::run(&settings).await?);
        }
        Command::Table { dir } => println!("{}", marks::report(&dir)?.1),
        Command::Compare { before, after } => println!("{}", marks::compare(&before, &after)?),
        Command::Askers { dir, against } => {
            println!("{}", askers::report(&dir, against.as_deref())?.1);
        }
        Command::AskersCompare { off, on, against } => {
            println!("{}", askers::compare(&off, &on, against.as_deref())?);
        }
    }
    Ok(())
}
