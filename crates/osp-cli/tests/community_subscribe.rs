//! Subscribing to a community from the command line, and the contacts kept
//! for it, with real `osp` nodes on this machine and a relay on loopback
//! (ADR 0047, amended 2026-12-22, parts 3 and 4).
//!
//! Kim's node founded two communities. Bob subscribes to Gardeners through
//! two contacts, the first of them Alice's node, which is off. It doesn't
//! answer, Kim's is asked after it, and he's subscribed. His cancel then
//! comes too late and changes nothing: `unsubscribe` is what leaves. Both
//! are his contacts for it, in the order he named them. He takes Alice's
//! off and gives it again, and a ninth contact is one he's told isn't kept.
//! He subscribes to Birds through a node nobody can find. That one stays
//! being checked: its contact isn't taken off, and the cancel ends it with
//! nothing left.
//!
//! The nodes run as their owners run them, with no simulated network and
//! no test clock, so Alice's node is waited for as long as a built node
//! waits, 10 seconds. The `community` commands are only in a development
//! build, which CI makes for this test.

#![cfg(feature = "community-fixtures")]

use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use osp_node::{Config, Home, Node, RelayChoice};

/// Longest the test waits for something that's sure to come.
const SURE: Duration = Duration::from_secs(60);

/// Waits until `done`, looking every little while.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + SURE;
    while !done() {
        assert!(Instant::now() < until, "{what}: not in {SURE:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Someone's node: its home, and its daemon while it's on.
struct Osp {
    name: &'static str,
    home: PathBuf,
    daemon: Option<Child>,
}

impl Osp {
    /// A new node on `relay`, started.
    fn start(root: &Path, name: &'static str, relay: &str) -> Self {
        let mut config = Config::local_test(name);
        config.network.relay = RelayChoice::Custom(vec![relay.to_string()]);
        config.endpoints.enabled = true;
        let home = root.join(name.to_lowercase());
        Node::init(&home, &config).unwrap();
        let log = std::fs::File::create(root.join(format!("{name}.log"))).unwrap();
        let daemon = Command::new(env!("CARGO_BIN_EXE_osp"))
            .arg("--home")
            .arg(&home)
            .arg("daemon")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        let socket = Home::new(&home).socket();
        let node = Self {
            name,
            home,
            daemon: Some(daemon),
        };
        wait_for("the daemon's socket", || socket.exists());
        node
    }

    /// Its machine goes off, in the middle of whatever it was doing.
    fn off(&mut self) {
        if let Some(mut daemon) = self.daemon.take() {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_osp"))
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    /// What it printed. It has to have succeeded.
    fn says(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(out.status.success(), "{}: {args:?}: {out:?}", self.name);
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    /// Why it failed. It has to have.
    fn refuses(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(!out.status.success(), "{}: {args:?}: {out:?}", self.name);
        String::from_utf8(out.stderr).unwrap().trim().to_string()
    }

    /// Its media endpoint: what others name to reach a community through.
    fn media(&self) -> String {
        let status: serde_json::Value =
            serde_json::from_str(&self.says(&["--json", "status"])).unwrap();
        status["endpoints"]["media"].as_str().unwrap().to_string()
    }

    /// Follows `other`, whose profile says where its endpoints are: a
    /// contact is named by its ID alone.
    fn follow(&self, other: &Osp) {
        self.says(&["follow", &other.says(&["invite", "--no-qr"])]);
        self.says(&["sync"]);
        wait_for("the profile", || {
            self.says(&["following"]).contains(other.name)
        });
    }
}

impl Drop for Osp {
    fn drop(&mut self) {
        self.off();
    }
}

#[test]
fn a_second_contact_is_asked_and_a_cancel_never_unsubscribes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let server: Server = runtime.block_on(Server::spawn(config)).unwrap();
    let relay = format!("http://{}", server.http_addr().unwrap());

    let mut kim = Osp::start(root, "Kim", &relay);
    let mut alice = Osp::start(root, "Alice", &relay);
    let bob = Osp::start(root, "Bob", &relay);
    bob.follow(&kim);
    bob.follow(&alice);
    let identity: serde_json::Value =
        serde_json::from_str(&bob.says(&["--json", "status"])).unwrap();
    let identity = identity["identity"].as_str().unwrap();
    let found =
        |name: &str| kim.says(&["community", "fixture", "--name", name, "--member", identity]);
    let (gardeners, birds) = (found("Gardeners"), found("Birds"));
    let (alices, kims) = (alice.media(), kim.media());
    alice.off();

    // Gardeners, through Alice's node first and then Kim's.
    let said = bob.says(&[
        "community",
        "subscribe",
        &gardeners,
        "--from",
        &alices,
        "--from",
        &kims,
    ]);
    assert!(said.contains("Gardeners  active"), "{said}");
    let said = bob.says(&["community", "check", &gardeners]);
    let did: Vec<&str> = said.lines().map(str::trim).collect();
    assert_eq!(did[1], "the check ended: subscribed", "{said}");
    assert!(did[2].starts_with(&alices[..10]), "{said}");
    assert!(did[2].ends_with("no answer in 1 ask"), "{said}");
    assert!(did[3].starts_with(&kims[..10]), "{said}");
    assert!(did[3].ends_with("served the founding record"), "{said}");

    // Too late to cancel. He's told so, and stays subscribed.
    let why = bob.refuses(&["community", "cancel", &gardeners]);
    assert!(why.contains("too late to cancel"), "{why}");
    assert!(why.contains("you're subscribed"), "{why}");
    let list = bob.says(&["community", "list"]);
    assert!(list.contains("Gardeners  active"), "{list}");

    // Both are his contacts for it, by their whole IDs, in his order.
    let contacts = || -> Vec<String> {
        let list = bob.says(&["community", "list"]);
        let from = list.lines().skip_while(|l| !l.contains("contacts: "));
        from.map(|l| l.trim().trim_start_matches("contacts: ").to_string())
            .collect()
    };
    let contact = |args: &[&str]| {
        let mut all = vec!["community", "contact", &gardeners];
        all.extend(args);
        bob.says(&all)
    };
    assert_eq!(contacts(), [alices.as_str(), &kims]);
    let said = contact(&[&alices, "--remove"]);
    assert!(said.starts_with("Taken off"), "{said}");
    assert_eq!(contacts(), [kims.as_str()]);
    // It's off already: he's told so, and nothing changes.
    let off = ["community", "contact", &gardeners, &alices, "--remove"];
    let why = bob.refuses(&off);
    assert!(
        why.contains("isn't one of this community's contacts"),
        "{why}"
    );
    // Given again it comes last.
    let said = contact(&[&alices]);
    assert!(said.starts_with("Added: your node tries it soon"), "{said}");
    assert_eq!(contacts(), [kims.as_str(), &alices]);
    // With 8 kept, a ninth isn't, and he reads that.
    let id = || osp_proto::SecretKey::generate().public().to_string();
    for _ in 0..6 {
        let said = contact(&[&id()]);
        assert!(said.starts_with("Added"), "{said}");
    }
    let eight = contacts();
    assert_eq!(eight.len(), 8);
    let said = contact(&[&id()]);
    assert!(
        said.contains("doesn't keep it: it has 8 contacts"),
        "{said}"
    );
    assert_eq!(contacts(), eight);

    // Birds, through a node there is no way to: being checked, and what
    // the contact did and the time left are shown.
    let nobody = id();
    let said = bob.says(&["community", "subscribe", &birds, "--from", &nobody]);
    assert!(said.contains("checking"), "{said}");
    assert!(said.contains("no answer in 1 ask"), "{said}");
    assert!(said.contains("s left"), "{said}");
    // The check asks the contacts it was given. To name others he cancels
    // it and subscribes again.
    let off = ["community", "contact", &birds, &nobody, "--remove"];
    let why = bob.refuses(&off);
    assert!(why.contains("still being checked"), "{why}");
    // Cancelled, and nothing is left. Gardeners is as it was.
    let said = bob.says(&["community", "cancel", &birds]);
    assert!(said.contains("not subscribed"), "{said}");
    let list = bob.says(&["community", "list"]);
    assert!(!list.contains(&birds), "{list}");
    assert!(list.contains("Gardeners  active"), "{list}");
    let said = bob.says(&["community", "check", &birds]);
    assert!(said.contains("the check was cancelled"), "{said}");

    // Leaving is the other command, and it does. He's a member, so it's
    // public, and he's told of it until 3 nodes have confirmed it. Kim's is
    // off by now, so none has.
    kim.off();
    bob.says(&["community", "unsubscribe", &gardeners]);
    let list = bob.says(&["community", "list"]);
    let lines: Vec<&str> = list.lines().collect();
    let left = format!(
        "{gardeners}  Gardeners  left: no other node has confirmed your leaving yet; yours goes \
         on sending it"
    );
    assert_eq!(lines, ["No subscriptions.", left.as_str()]);
    drop(server);
}
