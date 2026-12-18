#!/usr/bin/env bash
# Builds the node as a release builds it, without the features the tests and
# the simulator turn on, and runs it: two nodes on this machine, Alice's and
# Kim's, on loopback only. No test runs that build otherwise: the tests
# build the node with their own features on.
#
# What it shows, each from what the nodes do:
#   - the build has no test-only parts: no `community` command, and its
#     status says so
#   - a new node makes its database, and its daemon answers a client
#   - a post is stored and read back
#   - background work runs: Kim follows Alice and her node counts a follower;
#     then Alice posts again and Kim's node fetches the post unasked
#   - the daemon stops cleanly, and started again holds what it held
#
# Usage: scripts/release-run.sh
# The nodes' homes and logs are in a temporary directory, printed if a step
# fails.
set -euo pipefail

cd "$(dirname "$0")/.."

# osp-cli alone: built with the workspace's other crates, the node gets the
# features they ask for.
cargo build --locked -p osp-cli
TARGET_DIR="$(cargo metadata --format-version 1 --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')"
OSP="$TARGET_DIR/debug/osp"
RUN="$(mktemp -d)"
osp() { local who=$1; shift; "$OSP" --home "$RUN/$who" "$@"; }

step() { printf '\n== %s\n' "$*"; }
fail() {
    echo "FAILED: $*" >&2
    for log in "$RUN"/*.log; do
        [[ -e "$log" ]] || continue
        echo "--- the last of $log" >&2
        tail -n 40 "$log" >&2
    done
    exit 1
}

declare -A PIDS
start() {
    local who=$1
    "$OSP" --home "$RUN/$who" daemon >>"$RUN/$who.log" 2>&1 &
    PIDS[$who]=$!
    for _ in $(seq 300); do
        [[ -S "$RUN/$who/osp.sock" ]] && return
        kill -0 "${PIDS[$who]}" 2>/dev/null || fail "$who's daemon ended while starting"
        sleep 0.1
    done
    fail "$who's daemon made no socket in 30 s"
}
# Stops a daemon as a service manager would, and wants it to end well.
stop() {
    local who=$1 code=0
    kill -TERM "${PIDS[$who]}"
    wait "${PIDS[$who]}" || code=$?
    unset "PIDS[$who]"
    [[ $code == 0 ]] || fail "$who's daemon ended with $code when stopped"
    [[ ! -e "$RUN/$who/osp.sock" ]] || fail "$who's daemon left its socket behind"
}
cleanup() { for pid in "${PIDS[@]}"; do kill "$pid" 2>/dev/null || true; done; }
trap cleanup EXIT

# One number from a node's status, wherever the answer keeps it.
status_number() { osp "$1" --json status | jq -e "first(.. | objects | select(has(\"$2\")) | .$2)"; }
# Waits until a command succeeds, for at most so many seconds.
wait_for() {
    local seconds=$1
    shift
    for _ in $(seq "$seconds"); do
        "$@" >/dev/null 2>&1 && return 0
        sleep 1
    done
    return 1
}
feed_has() { osp "$1" feed | grep -Fq "$2"; }
followers_are() { [[ "$(status_number "$1" followers)" == "$2" ]]; }

step "The build has no test-only parts"
if "$OSP" community --help >/dev/null 2>&1; then
    fail "this build has the test-only community commands"
fi

step "New nodes"
for who in alice kim; do
    name="$(tr '[:lower:]' '[:upper:]' <<<"${who:0:1}")${who:1}"
    osp "$who" init --skip-word-check --no-share --no-tor --name "$name" \
        --relay disabled --bind 127.0.0.1:0 --no-address-lookup \
        </dev/null >"$RUN/$who.init.log" 2>&1 || fail "$who's node wasn't made"
    start "$who"
done

step "Each daemon made its database and answers a client"
for who in alice kim; do
    [[ -s "$RUN/$who/osp.db" ]] || fail "$who's node has no database"
    osp "$who" status >"$RUN/$who.status.log" 2>&1 || fail "$who's node didn't answer status"
    cat "$RUN/$who.status.log"
    if grep -q '^Build:' "$RUN/$who.status.log"; then
        fail "$who's node says it's a development build"
    fi
    osp "$who" --json status | jq -e 'first(.. | objects | select(has("community_fixtures")) | .community_fixtures) == false' >/dev/null \
        || fail "$who's status doesn't say the build is without test-only communities"
done

step "Alice posts, and her feed has the post"
osp alice post "The first post from Alice" || fail "Alice's post wasn't published"
feed_has alice "The first post from Alice" || fail "Alice's feed lacks her post"

step "Kim follows Alice and syncs"
osp kim follow "$(osp alice invite --no-qr)" || fail "Kim couldn't follow Alice"
osp kim sync || fail "Kim's sync failed"
wait_for 30 feed_has kim "The first post from Alice" || fail "Kim's feed lacks Alice's first post"
wait_for 30 followers_are alice 1 || fail "Alice's node counts $(status_number alice followers) followers, not 1"

step "Alice posts again, and Kim's node fetches the post unasked"
osp alice post "The second post from Alice" || fail "Alice's second post wasn't published"
wait_for 180 feed_has kim "The second post from Alice" \
    || fail "Kim's node didn't fetch Alice's second post in 3 minutes"

step "Both stop cleanly"
stop kim
stop alice
if grep -l 'panicked' "$RUN"/*.log; then
    fail "a daemon panicked"
fi

step "Started again, Alice's node holds what it held"
start alice
feed_has alice "The first post from Alice" || fail "Alice's first post is gone after a restart"
feed_has alice "The second post from Alice" || fail "Alice's second post is gone after a restart"
followers_are alice 1 || fail "Alice's follower is gone after a restart"
stop alice

step "Done"
echo "The node built as a release ran: database, client requests, background work, stop and restart."
rm -rf "$RUN"
