#!/bin/bash
# DEMONSTRATION ONLY, never merges: why three of osp-node's tests fail now and
# then, and what their fixes do. `demo.sh TEST`, after the two programs are
# built: `before_TEST` is the test as main has it, `TEST` the fixed one.
set -u
T=$1
OUT=$(mktemp -d)
ROOT=$PWD
TABLE=$OUT/table.md
printf '| What ran | Passed | Failed | Failing with |\n| --- | --- | --- | --- |\n' > "$TABLE"

# Where cargo puts a built test: target/debug/deps, and since Rust 1.101 a
# directory of its own under target/debug/build.
bin() { find "$ROOT/target/debug" -type f -perm -u+x -name "$1-*" ! -name '*.*' -printf '%T@ %p\n' | sort -rn | head -1 | cut -d' ' -f2; }
for p in "before_$T" "$T"; do
  b=$(bin "$p")
  [ -n "$b" ] || { echo "no program for $p"; exit 1; }
  echo "$p: $b"
done

# many LABEL PROGRAM TEST COPIES AT_ONCE CPUS [VARIABLE=VALUE...]
# Runs COPIES copies of one test, AT_ONCE at a time, on those CPUs only.
many() {
  local label=$1 prog=$2 test=$3 copies=$4 at_once=$5 cpus=$6; shift 6
  local dir=$OUT/$(tr -c 'a-zA-Z0-9' '_' <<< "$label"); mkdir -p "$dir"
  local b; b=$(bin "$prog")
  local began=$SECONDS
  export b test dir
  seq "$copies" | env "$@" xargs -P "$at_once" -I{} nice -n "${NICE:-0}" taskset -c "$cpus" bash -c '
    cd crates/osp-node
    timeout 240 "$b" --exact "$test" --nocapture > "$dir/{}.log" 2>&1
    echo $? > "$dir/{}.exit"'
  local passed; passed=$(grep -lx 0 "$dir"/*.exit | wc -l)
  local why
  why=$(for f in $(grep -Lx 0 "$dir"/*.exit); do
      l=${f%.exit}.log
      m=$(sed 's/\x1b\[[0-9;]*m//g' "$l" | grep -A3 "panicked at" | grep -m1 -A2 "tests/" | sed -E 's/^.*(tests\/[a-z_]+\.rs:[0-9]+).*$/\1/' | tr '\n' ' ' | cut -c1-170)
      echo "${m:-no panic, exit $(cat "$f")}"
    done | sort | uniq -c | sort -rn | sed -E 's/^ *([0-9]+) /\1 × /' | tr '|' '/' | paste -sd ';' | sed 's/;/; /g')
  printf '| %s | %s | %s | %s |\n' "$label" "$passed" "$((copies - passed))" "$why" | tee -a "$TABLE"
  echo "   ($((SECONDS - began)) s)"
  LAST=$dir
}

# busy LOOPS CPUS: that many loops doing nothing useful on those CPUs, as a
# computer busy with something else. Copies run with NICE set come after them.
LOOPS=()
busy() { for _ in $(seq "$1"); do taskset -c "$2" bash -c 'while :; do :; done' & LOOPS+=($!); done; }
idle() { kill "${LOOPS[@]}"; wait "${LOOPS[@]}" 2> /dev/null; LOOPS=(); }

# What the copies said for the demonstration, the same said together.
# With one CPU the first line comes after the test's name, on the same line.
said() { echo "   what they said:"; grep -ho "DEMO .*" "$LAST"/*.log | grep -v "DEMO   20" | sed -E "$1" | sort | uniq -c | sort -rn | head -"${2:-12}" | sed 's/^/   /'; }

# The copies counted by what each said of itself in one line.
in_all() { echo "   in all:"; grep -ho "DEMO IN ALL.*" "$LAST"/*.log | sed 's/^DEMO IN ALL: //' | sort | uniq -c | sort -rn | sed 's/^/   /'; }

# whole LABEL PROGRAM [VARIABLE=VALUE...]: the whole file, and which failed.
whole() {
  local label=$1 prog=$2; shift 2
  local b; b=$(bin "$prog")
  local log; log=$OUT/whole-$(tr -c 'a-zA-Z0-9' '_' <<< "$label").log
  (cd crates/osp-node && env "$@" timeout 600 "$b" --test-threads 4) > "$log" 2>&1
  local failed; failed=$(grep -E '^test .* FAILED$' "$log" | awk '{print $2}' | sort | paste -sd ' ')
  local n; n=$(grep -cE '^test .* ok$' "$log")
  printf '| %s | %s | %s | %s |\n' "$label" "$n" "$(wc -w <<< "$failed")" "$failed" | tee -a "$TABLE"
  grep -A1 "panicked at" "$log" | grep -v '^--' | cut -c1-200 | sort | uniq -c | sort -rn | head -12 | sed 's/^/   /'
}

echo "CPUs: $(nproc)"
case $T in
hostile_peers)
  X=unknown_devices_get_only_a_few_places
  P=DEMO_PAUSE_BETWEEN_PIECES_MS=50
  many "Unchanged, one at a time" before_$T $X 20 1 0-3
  many "Unchanged, 50 ms between a request's two pieces" before_$T $X 20 1 0-3 $P
  many "Fixed, 50 ms between the two pieces" $T $X 20 1 0-3 $P
  many "Fixed, one at a time" $T $X 20 1 0-3
  many "Unchanged, 40 at once on 2 CPUs" before_$T $X 600 40 0,1
  many "Fixed, 40 at once on 2 CPUs" $T $X 600 40 0,1
  many "Unchanged, 40 at once on 3 CPUs" before_$T $X 600 40 0-2
  many "Fixed, 40 at once on 3 CPUs" $T $X 600 40 0-2
  many "Fixed, against a node without the limit (must fail)" $T $X 5 1 0-3 DEMO_BROKEN_NO_LIMIT=1
  many "Fixed, the same with the pause (must fail)" $T $X 5 1 0-3 DEMO_BROKEN_NO_LIMIT=1 $P
  whole "The whole file fixed" $T
  whole "The whole file unchanged, with the pause" before_$T $P
  whole "The whole file fixed, with the pause" $T $P
  Y=a_flood_of_stalled_requests_gets_busy_replies_and_then_clears
  many "A sibling, unchanged, one at a time" $T $Y 10 1 0-3
  many "The sibling, 50 ms between the two pieces" $T $Y 10 1 0-3 $P
  many "The sibling, 40 at once on 2 CPUs" $T $Y 200 40 0,1
  ;;
meeting)
  # The first two rounds ruled out a busy computer: 0 of 420 copies failed.
  # This one is about which of the two machines that pass on fakes comes first.
  X=a_machine_passing_fakes_fills_only_its_share_and_others_still_get_met
  R=DEMO_MAP_REVERSED=1
  M=TMPDIR=/dev/shm
  many "Unchanged, files on disk" before_$T $X 120 40 0-3
  in_all
  many "Unchanged, the other machine first in the directory's map" before_$T $X 40 40 0-3 $R
  in_all
  echo "   one of them:"; grep -h "^DEMO" "$LAST"/1.log | sed 's/^/     /'
  many "Fixed, the other machine first in the directory's map" $T $X 40 40 0-3 $R
  many "Unchanged, all four heard of at the same moment" before_$T $X 120 40 0-3 $M DEMO_CLOCK_STEP_MS=1000
  in_all
  many "Fixed, all four heard of at the same moment" $T $X 120 40 0-3 $M DEMO_CLOCK_STEP_MS=1000
  many "Unchanged, files in memory, nothing forced" before_$T $X 240 40 0-3 $M
  in_all
  many "Fixed, files in memory, nothing forced" $T $X 240 40 0-3 $M
  many "Fixed, against a node that forgives every fake (must fail)" $T $X 3 3 0-3 DEMO_BROKEN_FORGIVES_ALL=1
  many "Fixed, the same with the other machine first (must fail)" $T $X 3 3 0-3 DEMO_BROKEN_FORGIVES_ALL=1 $R
  whole "The whole file fixed" $T
  whole "The whole file fixed, files in memory" $T $M
  ;;
endpoints)
  X=nodes_that_allow_each_other_connect_directly
  P=DEMO_LISTEN_LATE_MS=300
  Q=DEMO_TELL_LATE_MS=1500
  N='s/after [0-9.]+ s more/after .. s more/; s/announced after \.\. s more: [1-9][0-9]*/announced after .. s more: some/; s/by then: [1-9][0-9]*/by then: some/'
  many "Unchanged, one at a time" before_$T $X 10 1 0-3
  many "Unchanged, iroh listens 300 ms late" before_$T $X 10 2 0-3 $P
  said "$N"
  many "Fixed, iroh listens 300 ms late" $T $X 10 2 0-3 $P
  many "Unchanged, Bea's node tells its addresses 1.5 s late" before_$T $X 10 2 0-3 $Q
  said "$N"
  many "Fixed, Bea's node tells its addresses 1.5 s late" $T $X 10 2 0-3 $Q
  many "Unchanged, 30 at once on 2 CPUs" before_$T $X 120 30 0,1
  said "$N"
  many "Fixed, 30 at once on 2 CPUs" $T $X 120 30 0,1
  many "Unchanged, 30 at once on 1 CPU" before_$T $X 60 30 0
  said "$N"
  many "Fixed, 30 at once on 1 CPU" $T $X 60 30 0
  many "Fixed, against a node that tells nobody its addresses (must fail)" $T $X 3 3 0-3 DEMO_BROKEN_TELLS_NOTHING=1
  whole "The whole file unchanged, iroh listens 300 ms late" before_$T $P
  whole "The whole file fixed, iroh listens 300 ms late" $T $P
  whole "The whole file fixed" $T
  ;;
esac
echo; echo "=== $T"; cat "$TABLE"
{ echo "## $T"; cat "$TABLE"; } >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
