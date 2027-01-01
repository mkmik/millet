#!/usr/bin/env bash
# Differential test: every program runs on msim and on the RTL; stdout, the
# final status and the per-bundle belt trace must all match.
#
#   run_tests.sh <sim-binary> [prog.mil ...]   (default: examples/ and hw/tests/)
#   WORK=<dir>: where the files of each test go (default: hw/build/tests)
#   LOW=1: the simulation has its DRAM at 0 (LOW in tb_core.sv)
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
sim=$1; shift
progs=("$@")
[ ${#progs[@]} -eq 0 ] && progs=("$root"/examples/*.mil "$root"/hw/tests/*.mil)
. "$here/ref_status.sh"
bin="$root/target/release"
work=${WORK:-$root/hw/build/tests}
mkdir -p "$work"

pass=0; fail=0
for p in "${progs[@]}"; do
    name=$(basename "$p" .mil)
    d="$work/$name"
    rm -rf "$d"; mkdir -p "$d"      # nothing left over from an earlier run
    stdin="$d/stdin"
    [ -f "${p%.mil}.stdin" ] && cp "${p%.mil}.stdin" "$stdin" || : > "$stdin"

    "$bin/mhex" ${LOW:+--low} "$p" "$d/prog" || { echo "FAIL $name (mhex)"; fail=$((fail+1)); continue; }
    "$bin/msim" --trace-json "$p" < "$stdin" > "$d/ref.out" 2> "$d/ref.err"
    ref=$(ref_status $? "$d/ref.err")
    python3 "$here/trace2txt.py" < "$d/ref.err" > "$d/ref.trace"

    "$sim" +verilator+quiet +prog="$d/prog" +trace="$d/hw.trace" +status="$d/hw.status" +stdin="$stdin" \
        +out="$d/hw.out" +stats > "$d/hw.stats" 2> "$d/hw.err" \
        || { echo "FAIL $name: the hardware simulation did not run  [$d]"; fail=$((fail+1)); continue; }
    got=$(cat "$d/hw.status")
    clocks=$(sed -n 's/^rtl: //p' "$d/hw.err" | tail -1)      # hw.stats says what they went to

    why=""
    [ "$got" = "$ref" ] || why="status: msim '$ref', rtl '$got'"
    cmp -s "$d/ref.out" "$d/hw.out" || why="$why stdout differs"
    cmp -s "$d/ref.trace" "$d/hw.trace" || why="$why trace differs at line $(cmp "$d/ref.trace" "$d/hw.trace" | sed -n 's/.*line \([0-9]*\).*/\1/p')"
    # what these examples are there to show
    [ "$name" != latency ] || ! grep -q division "$d/hw.stats" || why="$why it waits for its division"
    [ "$name" != free_regs ] || ! grep -q "no free register" "$d/hw.stats" || why="$why it waits for a free register"
    [ "$name" != dram_ways ] || awk '/DRAM/ && $1 > 1000 { exit 1 }' "$d/hw.stats" || why="$why its four lines do not stay in the cache"
    [ "$name" != miss ] || ! grep -q DRAM "$d/hw.stats" || why="$why it waits for the DRAM"
    if [ -z "$why" ]; then
        pass=$((pass+1)); echo "ok   $name ($(wc -l < "$d/ref.trace" | tr -d ' ') bundles, $clocks, $ref)"
    else
        fail=$((fail+1)); echo "FAIL $name: $why  [$d]"
    fi
done
echo "$pass passed, $fail failed"
[ $fail -eq 0 ]
