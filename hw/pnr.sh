#!/usr/bin/env bash
# pnr.sh <chipdb> <dir> <MHz> <seed>...
# Places and routes <dir>/au_top.json once per seed, all at the same time. The
# first result in which the core reaches <MHz>, and the DRAM controller its
# 78.125, becomes <dir>/au_top.fasm, and the others are stopped. Placement starts
# from random positions: the same netlist comes out up to 8 MHz faster or
# slower, and with some seeds routing never ends.
# Fails if none of them is fast enough.
set -um                                   # m: a process group for each seed, to stop it by
db=$1 d=$2 mhz=$3; shift 3
rm -f "$d"/au_top.fasm

# What the log says of each clock, in the end. The core's clock is two (board.v):
# cclk always runs, gclk stops now and then (nextpnr names it after one of its
# users, board.core.alu0.clk). Paths from one to the other have
# one period as well, but nextpnr only prints how long they are.
speed() {
    awk -v seed="$1" -v mhz="$mhz" -v q="'" '
        /Max frequency for clock/ { split($0, a, q); n = a[2]; sub(/.*: */, ""); f[n] = $1; bad[n] = $1 < (n ~ /dclk/ ? 78.125 : mhz) }
        /Max delay/ && /posedge [^ ]*clk .*-> posedge [^ ]*clk/ && !/dclk/ {
            sub(/.*Max delay */, ""); n = $0; sub(/:[^:]*$/, "", n); gsub(/ +/, " ", n)
            sub(/.*: */, ""); f[n] = 1000 / $1; bad[n] = f[n] < mhz }
        END { for (n in f) { any = 1; worst += bad[n]; s = s sprintf(", %s %.1f%s", n, f[n], bad[n] ? " (too slow)" : "") }
              print "seed " seed ": MHz" s; exit !any || worst }'
}

one() {
    nextpnr-xilinx --chipdb "$db" --xdc au.xdc --json "$d/au_top.json" --freq "$mhz" --seed "$1" \
        --timing-allow-fail --fasm "$d/seed$1.fasm" --log "$d/pnr$1.log" --quiet 2> "$d/pnr$1.err" \
        || { echo "seed $1: nextpnr failed, see $d/pnr$1.log"; return 1; }
    speed "$1" < "$d/pnr$1.log" && cp "$d/pnr$1.log" "$d/pnr.log" && mv "$d/seed$1.fasm" "$d/au_top.fasm"
}

for s in "$@"; do one "$s" & done
for s in "$@"; do
    if wait -n; then kill -- $(jobs -p | sed 's/^/-/') 2> /dev/null; exit 0; fi
done
echo "none is fast enough: try other SEEDS"; exit 1
