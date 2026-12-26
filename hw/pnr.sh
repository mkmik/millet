#!/usr/bin/env bash
# pnr.sh <nextpnr> <chipdb> <dir> <MHz> <seed>...
# Places and routes <dir>/au_top.json once per seed, all at the same time. The
# first result in which the core reaches <MHz>, and the DRAM controller its
# 78.125, becomes <dir>/au_top.fasm, and the others are stopped. Placement starts
# from random positions: the same netlist comes out up to 8 MHz faster or
# slower, and with some seeds routing never ends (they are stopped after an hour).
# Fails if none of them is fast enough.
set -um                                   # m: a process group for each seed, to stop it by
nextpnr=$1 db=$2 d=$3 mhz=$4; shift 4
rm -rf "$d"/au_top.fasm "$d"/won

# What the log says of each clock, after routing. The core's clock is two (board.v):
# cclk always runs, gclk stops now and then (nextpnr names it after one of its
# users, board.core.alu0.clk). For paths from one clock to another nextpnr only
# prints how long they are. Between cclk and gclk, and from them to board.clk,
# which is `go` on its way to the buffer that makes gclk, they have one period,
# less 4 ns for what nextpnr does not count: the clock is at that buffer about
# 2 ns before it is at the flip-flops, and at some of them up to 0.3 ns before
# the others. (cclk and gclk start out together: one wire of the PLL goes to
# both buffers, which are next to each other.) To and from dclk, a word has to
# be there one dclk period after it was sent (dcache.v).
speed() {
    awk -v seed="$1" -v mhz="$mhz" -v q="'" '
        /Running main router loop/ { split("", f); split("", bad); split("", clocks); split("", paths) }   # so far they were guesses
        /Max frequency for clock/ { split($0, a, q); n = a[2]; sub(/.*: */, ""); f[n] = $1; clocks[n]
                                    bad[n] = /FAIL/ || $1 < (n ~ /dclk/ ? 78.125 : mhz); unit[n] = "MHz" }
        /Max delay / {
            sub(/.*Max delay */, ""); n = $0; sub(/ *:[^:]*$/, "", n); gsub(/ +/, " ", n)
            sub(/.*: */, ""); f[n] = $1; paths[n]
            bad[n] = $1 > (n ~ /dclk/ ? 12.8 : 1000 / mhz - 4); unit[n] = "ns" }
        END { for (n in f) { worst += bad[n]; s = s sprintf(", %s %.1f %s%s", n, f[n], unit[n], bad[n] ? " (too slow)" : "") }
              for (n in clocks) { c++; if (n != "board.cclk" && n != "board.dclk") gclk = n }
              for (n in paths) p++
              split("board.cclk>board.clk board.cclk>" gclk " board.cclk>board.dclk " gclk ">board.cclk " gclk ">board.clk board.dclk>board.cclk", want, " ")
              for (i in want) { sub(/>/, " -> posedge ", want[i]); if (!(("posedge " want[i]) in paths)) c = -1 }
              if (c != 3 || p != 6) { worst++; s = s ", not the 3 clocks and 6 pairs of them there should be" }
              gsub(/posedge /, "", s); print "seed " seed ": " substr(s, 3); exit worst > 0 }'
}

# mkdir: two may be done at the same time, and only one of them can make it
one() {
    timeout --foreground 1h "$nextpnr" --chipdb "$db" --xdc au.xdc --json "$d/au_top.json" --freq "$mhz" --seed "$1" \
        --timing-allow-fail --fasm "$d/seed$1.fasm" --log "$d/pnr$1.log" --quiet 2> "$d/pnr$1.err" \
        || { echo "seed $1: nextpnr failed or took too long, see $d/pnr$1.log"; return 1; }
    speed "$1" < "$d/pnr$1.log" && mkdir "$d/won" 2> /dev/null && cp "$d/pnr$1.log" "$d/pnr.log" && mv "$d/seed$1.fasm" "$d/au_top.fasm"
}

for s in "$@"; do one "$s" & done
for s in "$@"; do
    if wait -n; then kill -- $(jobs -p | sed 's/^/-/') 2> /dev/null; exit 0; fi
done
echo "none is fast enough: try other SEEDS"; exit 1
