//! `osp-peers`' small world, shortened to try the harness: 11 founding
//! members and 4 test days, with every case of the plan brought forward to
//! fit. It checks that the harness did what its plan has, that each node's
//! lists were read and can be read back, and that the report is made from
//! the files alone. It judges nothing about the node: the same test passes
//! on a build with ADR 0047's parts 4 and 5 and on one without, and what
//! the two builds do is for the measured runs to show.
//!
//! It moves the test clock, so it's a test file of its own.

use osp_sim::peers::{
    Case, Did, Meta, NodeInfo, Role, marks,
    watch::{Log, PEERS},
    world,
};
use osp_sim::standing::read_lines;

#[tokio::test(flavor = "multi_thread")]
async fn a_short_small_world_runs_its_plan_and_reports_from_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let s = world::Settings {
        days: 4,
        plan: world::Plan {
            founding: 11,
            posts_a_day: 6,
            refused_h: 3,
            isolated_h: 4,
            second_after_h: 3,
            pair_h: 5,
            pair_contact_h: 36,
            away_h: (20, 50),
            leave_h: [24, 26, 28],
        },
        ..world::Settings::new(dir.path().to_path_buf(), 611)
    };
    assert_eq!(s.plan.nodes(), 24);
    let report = world::run(&s).await.unwrap();
    assert!(
        report.starts_with("# The small world of parts 4 and 5"),
        "{report}"
    );

    // What the harness did, as its log has it.
    let did: Vec<Did> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let not_done: Vec<&Did> = did
        .iter()
        .filter(|d| matches!(d, Did::NotDone { .. }))
        .collect();
    assert!(not_done.is_empty(), "{not_done:#?}\n{report}");
    let count = |is: fn(&Did) -> bool| did.iter().filter(|d| is(d)).count();
    assert_eq!(count(|d| matches!(d, Did::Started { .. })), 24);
    assert_eq!(count(|d| matches!(d, Did::Left { .. })), 5);
    assert_eq!(count(|d| matches!(d, Did::ContactGiven { .. })), 2);
    // 6 a day, and Alice's as she founds the community.
    assert_eq!(count(|d| matches!(d, Did::Posted { .. })), 25);
    // 11 founding members, 6 newcomers, 6 nodes that carry the community
    // alone, and the 2 who come back.
    assert_eq!(count(|d| matches!(d, Did::Subscribed { .. })), 25);
    // Tom's one contact doesn't carry the community: his node answers that
    // the subscription is being checked. Every other subscription is
    // active at once.
    let checking: Vec<&str> = did
        .iter()
        .filter_map(|d| match d {
            Did::Subscribed { node, state, .. } if state != "active" => Some(node.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(checking, ["Tom"], "{report}");
    // The two who come back held the founding record, and so did the
    // nodes the harness gave it to.
    let held: Vec<&str> = did
        .iter()
        .filter_map(|d| match d {
            Did::Subscribed {
                node,
                held_founding: true,
                ..
            } => Some(node.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        held,
        [
            "Alice", "Ivan", "Iris", "Lee", "Leo", "Ida", "Quinn", "Igor", "Rosa"
        ],
        "{report}"
    );

    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 24);
    let cases: Vec<Case> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("cases.json")).unwrap())
            .unwrap();
    let measured: Vec<(&str, &str)> = cases
        .iter()
        .map(|c| (c.id.as_str(), c.node.as_str()))
        .collect();
    assert_eq!(
        measured,
        [
            ("1a", "Tom"),
            ("1b", "Tina"),
            ("2a", "Uma"),
            ("2a", "Ivan"),
            ("2b", "Vera"),
            ("2b", "Iris"),
            ("3a", "Lee"),
            ("3a", "Kim"),
            ("3b", "Leo"),
            ("3b", "Kay"),
            ("4a", "Quinn"),
            ("4a", "Ida"),
            ("4b", "Rosa"),
            ("4b", "Igor"),
        ]
    );
    // The second contacts were given, and are in the cases.
    for node in ["Tina", "Vera", "Leo", "Rosa"] {
        let case = cases.iter().find(|c| c.node == node).unwrap();
        assert!(case.second_contact.is_some(), "{node}: {case:?}");
    }

    // Each node's lists were read, and read back they say what the
    // harness did: a member who stays has peers, Zed's node never carried
    // the community, and a member who left holds no list at the end.
    let meta: Meta =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("meta.json")).unwrap())
            .unwrap();
    // The last day's last round begins as the day ends, and is read a
    // moment after it.
    let end = meta.t0_ms + meta.days * 24 * 60 * 60 * 1000 + 3 * 60 * 1000 - 1;
    let log = |name: &str| {
        Log::read(
            &dir.path()
                .join("nodes")
                .join(name.to_lowercase())
                .join("watch.jsonl"),
        )
        .unwrap()
    };
    let media = |name: &str| nodes.iter().find(|n| n.name == name).unwrap().media.clone();
    for n in nodes.iter().filter(|n| n.role == Role::Staying) {
        let log = log(&n.name);
        assert_eq!(log.state_at(end), Some("active"), "{}", n.name);
        assert!(log.usable_at(end).len() >= 4, "{}\n{report}", n.name);
    }
    assert_eq!(log("Zed").state_at(end), None);
    assert!(log("Zed").keys(PEERS).next().is_none());
    for name in ["Mike", "Nina", "Omar"] {
        let log = log(name);
        assert_eq!(log.state_at(end), None, "{name}");
        assert!(log.usable_at(end).is_empty(), "{name}");
        // An hour before the first of them left, each had peers to leave.
        let before = meta.t0_ms + 23 * 60 * 60 * 1000;
        assert!(log.usable_at(before).len() >= 4, "{name}\n{report}");
    }
    // Tom never had a subscription that lasted: the check of it ended
    // without one, and its owner read what the contact did.
    let tom = log("Tom");
    assert_eq!(tom.state_at(end), None);
    assert!(
        tom.checks.iter().any(|(_, c)| c.is_some()),
        "Tom's check was never read"
    );
    // Uma's first peer is the node she subscribed through.
    assert!(log("Uma").usable_at(end).contains(&media("Ivan").as_str()));

    // The summary: every case judged or reported, the leavers' asks
    // counted from the nodes' logs, the founding record noted once by
    // those that subscribed without it, and the anchors read only where
    // the build keeps them.
    let (summary, again) = marks::report(dir.path()).unwrap();
    assert_eq!(again, report, "the report made again differs");
    assert_eq!(summary.cases.len(), 14);
    assert_eq!(summary.anchors.built, meta.anchors_built);
    if !summary.anchors.built {
        assert!(summary.anchors.taken.is_empty());
    }
    assert!(summary.anchors.taken_with_enough().is_empty(), "{report}");
    let tom = summary.cases.iter().find(|c| c.node == "Tom").unwrap();
    assert!(!tom.subscribed);
    assert_eq!(tom.verdict, marks::Verdict::Met, "{report}");
    assert!(
        tom.check
            .as_deref()
            .is_some_and(|c| c.contains("Zed not serving")),
        "{tom:?}"
    );
    let tina = summary.cases.iter().find(|c| c.node == "Tina").unwrap();
    assert!(tina.subscribed && tina.active_at_end, "{report}");
    assert_eq!(tina.verdict, marks::Verdict::Met, "{report}");
    let names: Vec<&str> = summary.leavers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Quinn", "Rosa", "Mike", "Nina", "Omar"]);
    for l in &summary.leavers {
        assert!(
            l.asks > 0 && l.askers > 0,
            "nobody asked {}: {report}",
            l.name
        );
        assert!(l.most_rechecks <= 3, "{report}");
        assert_eq!(
            l.asks,
            l.before_sign + l.rechecks + l.rechecks_uncounted + l.lead_tries,
            "{l:?}"
        );
        assert_eq!(l.asks, l.by_day.iter().sum::<u64>(), "{l:?}");
    }
    assert!(summary.leavers[0].back_h.is_some() && summary.leavers[2].back_h.is_none());
    // The 10 founding members after Alice, the 6 newcomers but Tom, and
    // nobody else.
    assert_eq!(summary.founding.expected, 15, "{report}");
    assert_eq!(summary.founding.once, 15, "{report}");
    assert!(summary.founding.exceptions.is_empty(), "{report}");
    assert_eq!(summary.staying.nodes, 6);
    assert!(summary.staying.least_usable >= 4, "{report}");
    assert_eq!(summary.lists.len(), 4);
    assert_eq!(summary.run.event_lines_unread, 0);
    assert!(summary.run.not_done.is_empty());

    // Two runs side by side read from the same files: here the run beside
    // itself.
    let both = marks::compare(dir.path(), dir.path()).unwrap();
    assert!(both.contains("| 4a | Quinn |"), "{both}");
    assert!(!both.contains("aren't a pair"), "{both}");
    // Shown with `--nocapture`, to read what a build makes of the plan.
    println!("{report}");
}
