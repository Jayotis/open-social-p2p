"""DEMONSTRATION ONLY: iroh 1.5.0 with a computer busy just as it would start to
listen for a new connection's addresses, a node that tells its own late, and one
that tells nobody, each asked for by a variable. `iroh.py DIRECTORY`."""
import sys
p = sys.argv[1] + "/src/socket/remote_map/remote_state.rs"
s = open(p, encoding="utf-8").read()
def put(old, new):
    global s
    assert s.count(old) == 1, (s.count(old), old)
    s = s.replace(old, new)
put("""        let (path_state_sender, path_state_receiver) = PathStateSender::new();
        self.state.metrics.num_conns_opened.inc();
""", """        if conn.side().is_client()
            && let Ok(ms) = std::env::var("DEMO_LISTEN_LATE_MS")
        {
            std::thread::sleep(std::time::Duration::from_millis(ms.parse().unwrap()));
        }
        let (path_state_sender, path_state_receiver) = PathStateSender::new();
        self.state.metrics.num_conns_opened.inc();
""")
put("""fn update_qnt_candidates(conn: &noq::Connection, direct_addrs: &BTreeSet<SocketAddr>) {
""", """fn update_qnt_candidates(conn: &noq::Connection, direct_addrs: &BTreeSet<SocketAddr>) {
    if std::env::var_os("DEMO_BROKEN_TELLS_NOTHING").is_some() {
        return;
    }
    // Only the telling waits. The connection goes on meanwhile.
    if conn.side().is_server()
        && let Ok(ms) = std::env::var("DEMO_TELL_LATE_MS")
    {
        let (conn, addrs) = (conn.clone(), direct_addrs.clone());
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms.parse().unwrap()));
            for addr in addrs {
                conn.add_nat_traversal_address(addr).ok();
            }
        });
        return;
    }
""")
open(p, "w", encoding="utf-8").write(s)
