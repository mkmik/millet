#!/usr/bin/env bash
# What the core does with a program in every clock (trace.sv), and what msim
# says the values are, as a web page. Leaves no files behind.
#
#   run_page.sh <tb_core-binary> <prog.mil> <most clocks> --web|--html
#   LOW=1: the simulation has its DRAM at 0 (LOW in tb_core.sv)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bin=$(cd "$here/../.." && pwd)/target/release
sim=$1 prog=$2 most=$3 how=$4
in=${prog%.mil}.stdin; [ -f "$in" ] || in=/dev/null
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
"$bin/mhex" ${LOW:+--low} "$prog" "$d"
"$sim" +verilator+quiet +prog="$d" +stdin="$in" +clocks="$d/clocks" +maxcycles="$most" > /dev/null 2>&1 \
    || { echo "run_page.sh: the hardware simulation did not run" >&2; exit 1; }
# mview stays until Ctrl-C, so the files go first: the trace is still there for who has it open
exec 3< "$d/clocks"
rm -rf "$d"
exec "$bin/mview" "$how" --clocks /dev/fd/3 --max-bundles "$most" "$prog" < "$in"
