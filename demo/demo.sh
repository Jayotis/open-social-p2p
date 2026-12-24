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
  seq "$copies" | env "$@" xargs -P "$at_once" -I{} taskset -c "$cpus" bash -c '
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

# What the copies said for the demonstration, the same said together.
said() { echo "   what they said:"; grep -h "^DEMO" "$LAST"/*.log | sed -E "$1" | sort | uniq -c | sort -rn | head -"${2:-12}" | sed 's/^/   /'; }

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
  many "Unchanged, 40 at once on 1 CPU" before_$T $X 600 40 0
  many "Fixed, 40 at once on 1 CPU" $T $X 600 40 0
  many "Unchanged, 40 at once on 2 CPUs" before_$T $X 600 40 0,1
  many "Fixed, 40 at once on 2 CPUs" $T $X 600 40 0,1
  many "Fixed, against a node without the limit (must fail)" $T $X 5 1 0-3 DEMO_BROKEN_NO_LIMIT=1
  many "Fixed, the same with the pause (must fail)" $T $X 5 1 0-3 DEMO_BROKEN_NO_LIMIT=1 $P
  whole "The whole file unchanged, with the pause" before_$T $P
  whole "The whole file fixed, with the pause" $T $P
  whole "The whole file fixed" $T
  ;;
meeting)
  X=a_machine_passing_fakes_fills_only_its_share_and_others_still_get_met
  P=DEMO_TRY_AGAIN_MS=4000
  many "Unchanged, one at a time" before_$T $X 4 1 0-3
  cat "$LAST"/1.log | grep "^DEMO" | sed 's/^/   /'
  many "Unchanged, 4 s between two dials of a fake" before_$T $X 6 3 0-3 $P
  cat "$LAST"/1.log | grep "^DEMO" | sed 's/^/   /'
  many "Fixed, 4 s between two dials of a fake" $T $X 6 3 0-3 $P
  many "Unchanged, 40 at once on 2 CPUs" before_$T $X 80 40 0,1
  said 's/ +[0-9.]+ s:/ .. s:/'
  for f in $(grep -Lx 0 "$LAST"/*.exit | head -3); do echo "   one that failed:"; grep "^DEMO" "${f%.exit}.log" | sed 's/^/     /'; done
  many "Fixed, 40 at once on 2 CPUs" $T $X 80 40 0,1
  many "Unchanged, 40 at once on 1 CPU" before_$T $X 80 40 0
  said 's/ +[0-9.]+ s:/ .. s:/'
  many "Fixed, 40 at once on 1 CPU" $T $X 80 40 0
  many "Fixed, against a node that forgives every fake (must fail)" $T $X 3 3 0-3 DEMO_BROKEN_FORGIVES_ALL=1
  whole "The whole file fixed" $T
  ;;
endpoints)
  X=nodes_that_allow_each_other_connect_directly
  P=DEMO_LISTEN_LATE_MS=300
  N='s/after [0-9.]+ s more/after .. s more/; s/announced after \.\. s more: [1-9][0-9]*/announced after .. s more: some/; s/by then: [1-9][0-9]*/by then: some/'
  many "Unchanged, one at a time" before_$T $X 10 1 0-3
  many "Unchanged, iroh listens 300 ms late" before_$T $X 10 1 0-3 $P
  said "$N"
  many "Fixed, iroh listens 300 ms late" $T $X 10 1 0-3 $P
  many "Unchanged, 30 at once on 2 CPUs" before_$T $X 120 30 0,1
  said "$N"
  many "Fixed, 30 at once on 2 CPUs" $T $X 120 30 0,1
  many "Unchanged, 30 at once on 1 CPU" before_$T $X 60 30 0
  said "$N"
  many "Fixed, 30 at once on 1 CPU" $T $X 60 30 0
  many "Fixed, against a node that tells nobody its addresses (must fail)" $T $X 3 1 0-3 DEMO_BROKEN_TELLS_NOTHING=1
  whole "The whole file unchanged, iroh listens 300 ms late" before_$T $P
  whole "The whole file fixed, iroh listens 300 ms late" $T $P
  whole "The whole file fixed" $T
  ;;
esac
echo; echo "=== $T"; cat "$TABLE"
{ echo "## $T"; cat "$TABLE"; } >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
