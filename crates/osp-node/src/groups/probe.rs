//! Measures for the measured run (ADR 0046 §3.4, `osp-groups` in
//! `osp-sim`), not used by the node. Each works on a copy of a node's
//! database that no node has open.
//!
//! On the hardware being sized, the pass's cost is the ignored test below,
//! cross-built as the runbook's phone probe is:
//!
//! ```text
//! OSP_GROUPS_DB=/data/local/tmp/groups/osp.db \
//!     ./osp_node-… --ignored --exact groups::probe::tests::every_tag_due --nocapture
//! ```

use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

use anyhow::Result;

use super::{PASS_BUDGET, PASS_EVERY, Runner};
use crate::{cluster, db::Db};

/// CPU time this thread has used, from `/proc` (Linux and Android).
pub fn thread_cpu() -> Duration {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .map(Duration::from_nanos)
        .unwrap_or_default()
}

/// The process's peak resident memory (`VmHWM`), in bytes.
pub fn peak_memory() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("VmHWM:"))
                .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        })
        .map_or(0, |kib| kib * 1024)
}

/// One pass over every tag.
#[derive(Debug)]
pub struct Cost {
    pub tags: usize,
    pub cpu: Duration,
    pub wall: Duration,
    /// Peak memory before the pass and after it.
    pub memory: (u64, u64),
}

/// Every tag with kept acts marked due, and all of them evaluated, with no
/// time limit.
pub fn every_tag(db_path: &Path) -> Result<Cost> {
    let db = Db::open(db_path)?;
    db.mark_every_tag_due()?;
    let before = peak_memory();
    let (cpu, wall) = (thread_cpu(), Instant::now());
    let report = Runner::default().pass(&db, &mut || false)?;
    Ok(Cost {
        tags: report.tags,
        cpu: thread_cpu() - cpu,
        wall: wall.elapsed(),
        memory: (before, peak_memory()),
    })
}

/// Every tag due at once, then passes as the node runs them: at most
/// [`PASS_BUDGET`] each, [`PASS_EVERY`] apart.
#[derive(Debug)]
pub struct Queue {
    pub backlog: usize,
    /// Each pass: tags evaluated, and its wall time.
    pub passes: Vec<(usize, Duration)>,
    /// How long the last tag waited, counting passes as [`PASS_EVERY`]
    /// apart and the first at the start.
    pub longest_wait: Duration,
}

pub fn queue(db_path: &Path) -> Result<Queue> {
    let db = Db::open(db_path)?;
    db.mark_every_tag_due()?;
    let backlog = db.tags_due()?.len();
    let mut runner = Runner::default();
    let mut passes = Vec::new();
    while !db.tags_due()?.is_empty() && passes.len() < 1_000 {
        let started = Instant::now();
        let report = runner.pass(&db, &mut || started.elapsed() >= PASS_BUDGET)?;
        passes.push((report.tags, started.elapsed()));
    }
    let longest_wait = PASS_EVERY * passes.len().saturating_sub(1) as u32
        + passes.last().map_or(Duration::ZERO, |p| p.1);
    Ok(Queue {
        backlog,
        passes,
        longest_wait,
    })
}

/// Every group the finder suggests from what the database keeps, under
/// every tag, as (tag, sorted identities): what's detected before the
/// limits on groups kept ([`crate::db::groups::MAX_SUGGESTED`]) and shown
/// ([`osp_proto::rpc::MAX_EMERGING_GROUPS`]) apply.
pub fn detected(db_path: &Path) -> Result<Vec<(String, Vec<String>)>> {
    let db = Db::open(db_path)?;
    let mut out = Vec::new();
    for tag in db.tags_with_acts()? {
        for c in super::find(db.tag_links(&tag)?) {
            if c.suggested {
                out.push((tag.clone(), c.members));
            }
        }
    }
    Ok(out)
}

/// A copy of a node's database fed listings directly, as a directory reader
/// keeps them (`Db::keep_found_with`), with passes only when the caller runs
/// them. Two copies of one database fed the same listings in the same
/// order, with passes at the same points, end the same, but for what only
/// one was fed: how a burst's effect on other tags is measured, with no
/// network timing between the two. The checks a reader makes that the
/// harness's listings never meet (a followed person, a withdrawal, a
/// tombstone) are left out; signatures are checked.
pub struct Replay {
    db: Db,
    runner: Runner,
    directory: iroh::EndpointId,
}

impl Replay {
    /// Opens the copy at `db_path`, as read from `directory` (its machine).
    pub fn open(db_path: &Path, directory: iroh::EndpointId) -> Result<Self> {
        Ok(Self {
            db: Db::open(db_path)?,
            runner: Runner::default(),
            directory,
        })
    }

    /// Keeps one listed person at `now`.
    pub fn keep(&self, item: &osp_proto::machine::ListingItem, now: i64) -> Result<()> {
        use osp_proto::{Payload, machine::ListingItem};
        let ListingItem::Person {
            profile,
            posts,
            reshares,
        } = item
        else {
            return Ok(());
        };
        let Payload::Person(person) = profile.verify()? else {
            anyhow::bail!("not a profile");
        };
        let mut checked = Vec::new();
        for post in posts {
            checked.push((post.clone(), post.verify()?));
        }
        let mut found = Vec::new();
        for r in reshares {
            found.push(crate::db::FoundReshare {
                announce: r.announce.clone(),
                announce_payload: r.announce.verify()?,
                post: r.post.clone(),
                post_payload: r.post.verify()?,
                hosting: false,
            });
        }
        self.db
            .keep_found_with(&self.directory, &person, profile, &checked, &found, now)?;
        Ok(())
    }

    /// One pass with no time limit: the trim, then every due tag.
    pub fn pass(&mut self) -> Result<()> {
        self.runner.pass(&self.db, &mut || false)?;
        Ok(())
    }
}

/// The Universe's Louvain (`cluster.rs`) over one tag's links, at
/// resolution 1 with no tree: its groups as sorted identities, largest
/// first.
pub fn louvain(db_path: &Path, tag: &str) -> Result<Vec<Vec<String>>> {
    let db = Db::open(db_path)?;
    let links = db.tag_links(tag)?;
    let mut index: HashMap<String, u32> = HashMap::new();
    let mut names = Vec::new();
    let mut number = |p: &str| {
        *index.entry(p.to_string()).or_insert_with(|| {
            names.push(p.to_string());
            names.len() as u32 - 1
        })
    };
    let lines: Vec<(u32, u32, f64)> = links
        .iter()
        .map(|l| (number(&l.a), number(&l.b), l.weight))
        .collect();
    let mut groups: Vec<Vec<String>> =
        cluster::communities(&cluster::Graph::new(names.len(), lines))
            .into_iter()
            .map(|g| g.into_iter().map(|p| names[p as usize].clone()).collect())
            .collect();
    for g in &mut groups {
        g.sort();
    }
    groups.sort_by(|x, y| y.len().cmp(&x.len()).then_with(|| x.cmp(y)));
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pass's cost on this hardware, from the database in
    /// `OSP_GROUPS_DB` (a copy: the test marks every tag due in it).
    #[test]
    #[ignore]
    fn every_tag_due() {
        let path = std::env::var("OSP_GROUPS_DB").expect("OSP_GROUPS_DB");
        let cost = every_tag(Path::new(&path)).unwrap();
        println!(
            "every tag due: {} tags, {:.3} s CPU, {:.3} s wall, peak memory {} MiB before, {} MiB after",
            cost.tags,
            cost.cpu.as_secs_f64(),
            cost.wall.as_secs_f64(),
            cost.memory.0 >> 20,
            cost.memory.1 >> 20,
        );
    }
}
