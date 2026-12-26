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
# users, board.core.alu0.clk). For paths from one clock to another nextpnr only
# prints how long they are. Between cclk and gclk they have one period, less
# 4 ns for what nextpnr does not count: `go` also has to reach the clock buffer
# that makes gclk, before the clock comes there, and cclk and gclk do not arrive
# everywhere at the same time. To and from dclk, a word has to be there one
# dclk period after it was sent (dcache.v).
speed() {
    awk -v seed="$1" -v mhz="$mhz" -v q="'" '
        /Max frequency for clock/ { split($0, a, q); n = a[2]; sub(/.*: */, ""); f[n] = $1; clocks[n]
                                    bad[n] = $1 < (n ~ /dclk/ ? 78.125 : mhz); unit[n] = "MHz" }
        /Max delay posedge .* -> posedge / {
            sub(/.*Max delay */, ""); n = $0; sub(/:[^:]*$/, "", n); gsub(/ +/, " ", n); gsub(/posedge /, "", n)
            sub(/.*: */, ""); f[n] = $1; paths[n]
            bad[n] = $1 > (n ~ /dclk/ ? 12.8 : 1000 / mhz - 4); unit[n] = "ns" }
        END { for (n in f) { worst += bad[n]; s = s sprintf(", %s %.1f %s%s", n, f[n], unit[n], bad[n] ? " (too slow)" : "") }
              for (n in clocks) c++
              for (n in paths) p++
              if (c != 3 || p != 4) { worst++; s = s ", not the 3 clocks and 4 pairs of them there should be" }
              print "seed " seed ": " substr(s, 3); exit worst > 0 }'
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
