//! What each identity holds among the newcomers' on each node of a run, by the
//! judge's count and by the nodes' own rows.

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

use osp_sim::threads::{NodeInfo, marks::Judged};

/// The identities of the run's people.
pub fn people(run: &Path) -> HashSet<String> {
    let nodes = std::fs::read(run.join("nodes.json")).unwrap();
    let nodes: Vec<NodeInfo> = serde_json::from_slice(&nodes).unwrap();
    nodes.into_iter().map(|n| n.identity).collect()
}

/// What the judge adds up each identity to hold among the newcomers' on each
/// node in the end is what that node's own rows come to. The judge has it
/// from the logs and the signed records, and only this test reads the rows.
/// Gives how many of those compared were people's.
pub fn the_judge_adds_up_what_the_nodes_hold(run: &Path, judged: &Judged) -> usize {
    let people = people(run);
    let mut compared = 0;
    for (name, by_the_judge) in &judged.newcomers_hold {
        let home = run.join("homes").join(name.to_lowercase());
        let db = rusqlite::Connection::open(home.join("osp.db")).unwrap();
        let mut rows = db
            .prepare(
                "SELECT author, SUM(bytes) FROM (
                     SELECT author, bytes + text_bytes AS bytes FROM community_replies
                     WHERE part = 'newcomers'
                     UNION ALL
                     SELECT actor, bytes FROM community_pending
                     WHERE room IS NOT NULL AND beside IS NOT NULL)
                 GROUP BY author",
            )
            .unwrap();
        let rows: BTreeMap<String, u64> = rows
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(*by_the_judge, rows, "{name}'s node");
        compared += rows.keys().filter(|who| people.contains(*who)).count();
    }
    compared
}
