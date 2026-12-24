#!/usr/bin/env bash
# pnr.sh <chipdb> <dir> <MHz> <seed>...
# Places and routes <dir>/au_top.json once per seed, all at the same time. The
# first result that reaches <MHz> becomes <dir>/au_top.fasm, and the others are
# stopped. Placement starts from random positions: the same netlist comes out
# up to 8 MHz faster or slower, and with some seeds routing never ends.
# Fails if none of them reaches <MHz>.
set -um                                   # m: a process group for each seed, to stop it by
db=$1 d=$2 mhz=$3; shift 3
rm -f "$d"/au_top.fasm

one() {
    nextpnr-xilinx --chipdb "$db" --xdc au.xdc --json "$d/au_top.json" --freq "$mhz" --seed "$1" \
        --timing-allow-fail --fasm "$d/seed$1.fasm" --log "$d/pnr$1.log" --quiet 2> "$d/pnr$1.err" \
        || { echo "seed $1: nextpnr failed, see $d/pnr$1.log"; return 1; }
    f=$(sed -n "s/.*Max frequency for clock.*'cclk': *\([0-9.]*\) MHz.*/\1/p" "$d/pnr$1.log" | tail -1)
    echo "seed $1: $f MHz"
    awk "BEGIN{exit !($f >= $mhz)}" && cp "$d/pnr$1.log" "$d/pnr.log" && mv "$d/seed$1.fasm" "$d/au_top.fasm"
}

for s in "$@"; do one "$s" & done
for s in "$@"; do
    if wait -n; then kill -- $(jobs -p | sed 's/^/-/') 2> /dev/null; exit 0; fi
done
echo "none reaches $mhz MHz: try other SEEDS"; exit 1
