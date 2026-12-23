//! Subscribing to a community from the command line, with real `osp` nodes
//! on this machine and a relay on loopback (ADR 0047, amended 2026-12-22,
//! part 3).
//!
//! Kim's node founded two communities. Bob subscribes to Gardeners through
//! two contacts, the first of them Alice's node, which is off. It doesn't
//! answer, Kim's is asked after it, and he's subscribed. His cancel then
//! comes too late and changes nothing: `unsubscribe` is what leaves. He
//! subscribes to Birds through a node nobody can find. That one stays
//! being checked, and the cancel ends it with nothing left.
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

    let kim = Osp::start(root, "Kim", &relay);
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

    // Birds, through a node there is no way to: being checked, and what
    // the contact did and the time left are shown.
    let nobody = osp_proto::SecretKey::generate().public().to_string();
    let said = bob.says(&["community", "subscribe", &birds, "--from", &nobody]);
    assert!(said.contains("checking"), "{said}");
    assert!(said.contains("no answer in 1 ask"), "{said}");
    assert!(said.contains("s left"), "{said}");
    // Cancelled, and nothing is left. Gardeners is as it was.
    let said = bob.says(&["community", "cancel", &birds]);
    assert!(said.contains("not subscribed"), "{said}");
    let list = bob.says(&["community", "list"]);
    assert!(!list.contains(&birds), "{list}");
    assert!(list.contains("Gardeners  active"), "{list}");
    let said = bob.says(&["community", "check", &birds]);
    assert!(said.contains("the check was cancelled"), "{said}");

    // Leaving is the other command, and it does.
    bob.says(&["community", "unsubscribe", &gardeners]);
    let list = bob.says(&["community", "list"]);
    assert!(!list.contains(&gardeners), "{list}");
    drop(server);
}
