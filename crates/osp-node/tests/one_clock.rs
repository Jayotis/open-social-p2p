//! Every part of the node reads the time from `osp_proto::clock`, so tests
//! can move it forward (ADR 0045, part 2.1). This keeps it that way: no
//! production code in `osp-node` or `osp-proto` reads the system clock
//! directly. Test modules (after `#[cfg(test)]`) may.

use std::path::Path;

fn direct_readers(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            direct_readers(&path, found);
            continue;
        }
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("osp-proto/src/clock.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("#[cfg(test)]") {
                break;
            }
            if line.contains("SystemTime::now()") {
                found.push(format!("{}:{}", path.display(), n + 1));
            }
        }
    }
}

#[test]
fn production_code_reads_the_one_clock() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = Vec::new();
    direct_readers(&crates.join("osp-node/src"), &mut found);
    direct_readers(&crates.join("osp-proto/src"), &mut found);
    assert!(
        found.is_empty(),
        "read the time through osp_proto::clock, not SystemTime::now(): {found:?}"
    );
}
