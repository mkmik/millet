#!/usr/bin/env python3
"""How fast could the core run? Places and routes a board once per seed.

    fit.py <nextpnr> <chipdb> <dir with au_top.json> <seed> ...

pnr.sh stops at the first result that is good enough for a bitstream. This one
waits for all of them, and asks for more than any will reach, so that nextpnr
keeps trying. The rules are pnr.sh's: a path between the core's two clocks
(Millet has two, board.v) has one period, less 4 ns, and a result only counts
if the DRAM controller reaches its 78.1 MHz.
"""
import re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

nextpnr, db, d, *seeds = sys.argv[1:]


def speed(log):
    log = log[log.rindex("Running main router loop"):]          # the numbers before it are guesses
    clocks = dict(re.findall(r"Max frequency for clock +'([^']+)': ([\d.]+) MHz", log))
    core = [float(f) for c, f in clocks.items() if not c.endswith("dclk")]
    for a, b, ns in re.findall(r"Max delay posedge (\S+) +-> posedge (\S+) *: ([\d.]+) ns", log):
        if not a.endswith("dclk") and not b.endswith("dclk"):
            core.append(1000 / (float(ns) + 4))
    return min(core), min(float(f) for c, f in clocks.items() if c.endswith("dclk"))


def one(seed):
    log = f"{d}/fit{seed}.log"
    cmd = [nextpnr, "--chipdb", db, "--xdc", "au.xdc", "--json", f"{d}/au_top.json", "--freq", "75", "--seed", seed,
           "--timing-allow-fail", "--fasm", f"{d}/fit{seed}.fasm", "--log", log, "--quiet"]
    try:
        r = subprocess.run(cmd, capture_output=True, timeout=3000)
    except subprocess.TimeoutExpired:
        return f"seed {seed}: not routed after 50 minutes", 0
    if r.returncode:
        return f"seed {seed}: nextpnr failed, see {log}", 0
    core, dram = speed(open(log).read())
    ok = dram >= 78.12          # nextpnr prints two digits
    return (f"seed {seed}: core {core:.1f} MHz, DRAM controller {dram:.1f} MHz"
            + ("" if ok else ", too slow: it needs 78.1"), core if ok else 0)


with ThreadPoolExecutor(len(seeds)) as pool:
    results = list(pool.map(one, seeds))
print(*(text for text, _ in results), sep="\n")
used = re.findall(r"^Info:\s+(SLICE_LUTX|SLICE_FFX|RAMB18E1|RAMB36E1|DSP48E1): *(\d+)/", open(f"{d}/fit{seeds[0]}.log").read(), re.M)
print(", ".join(f"{n} {what}" for what, n in used))
best = max(mhz for _, mhz in results)
print(f"best: {best:.1f} MHz" if best else "none is good enough")
sys.exit(best == 0)
