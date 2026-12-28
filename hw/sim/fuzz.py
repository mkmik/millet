"""Random programs, run on msim and on the RTL: the belt after every bundle,
the output and the way the program stops must match.

    fuzz.py <Vtb_core> <dir with msim and mhex> <first seed> <how many> [jobs]

The programs are images made straight from encoded bundles, not assembly, so
they do what the assembler would refuse or never write: results in flight over
branches, calls and returns, operands that are not there, four busy slots in
every bundle. They run into loops and faults; a run is cut after LIMIT bundles.
A seed that fails leaves its files in build/fuzz/<seed>.
"""

import collections
import os
import random
import re
import shutil
import struct
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

import trace2txt

LIMIT = 3000
HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.environ.get("WORK", os.path.join(HERE, "..", "build", "fuzz"))

ADD, MUL, DIV, REMU, LAST2 = 0x01, 0x09, 0x0A, 0x0D, 0x13
PICK, CON, NONE, ISNAR, ISNONE, RETIRE = 0x14, 0x15, 0x16, 0x17, 0x18, 0x19
LOAD, STORE, SPILL, FILL = 0x20, 0x21, 0x22, 0x23
SUB, OR, SHL = 0x02, 0x04, 0x06
LOW = "LOW" in os.environ       # the DRAM is at 0, and nothing is where it is otherwise


class Gen:
    def __init__(self, seed):
        r = self.r = random.Random(seed)
        self.bundles, self.ebbs, self.funcs = [], [], []
        self.free = 0                               # the first bundle that may still be changed
        # the flavour of this program: how often each thing happens
        self.p_call = r.choice([0.05, 0.2, 0.5])
        self.p_long = r.choice([0.0, 0.2, 0.7])     # loads that take 4 to 63
        self.p_div = r.choice([0.0, 0.03, 0.2])
        self.plain = r.random() < 0.3               # nothing takes longer than 3, so what lands when is known
        if self.plain:
            self.p_long = self.p_div = 0.0
        self.p_ret = r.choice([0.0, 0.05, 0.3])     # retire
        self.p_a = r.choice([0.3, 0.7, 0.95])
        self.p_m = r.choice([0.1, 0.5, 0.9])
        self.reach = r.choice([3, 6, 16])           # belt positions it reads
        self.p_bad = r.choice([0.0, 0.0, 0.002])    # nonsense words
        self.deep = r.random() < 0.3                # a long chain of calls
        self.safe = r.random() < 0.6                # avoids faults, so it gets further
        if self.deep:
            self.p_call = r.choice([0.5, 0.9])
        # its data has addresses in the DRAM, and so has its DRAM
        self.far = r.random() < 0.4 and not LOW
        nf = r.randint(20, 45) if self.deep else r.randint(1, 8)
        self.sig = [(0, 0)] + [(r.randint(0, 3), r.randint(0, 3)) for _ in range(nf - 1)]
        for f in range(nf):
            self.func(f)

    def risk(self, p):
        return not self.safe and self.r.random() < p

    def pos(self):
        return self.r.randrange(self.reach)

    def con(self, v):
        return CON << 24 | v & 0xFFFFFF

    def a_op(self):
        r = self.r
        k = r.random()
        if k < self.p_div:
            op = r.randint(DIV, REMU)
        elif k < 0.15:
            op = MUL
        elif k < 0.35:
            return self.con(r.choice([0, 1, 2, 7, -1, 0x1000, 0x1FF9, 0x2FFD, r.getrandbits(24)]))
        elif k < 0.40:
            op = r.choice([PICK, PICK, PICK, NONE, ISNAR, ISNONE])
        else:
            op = r.randint(ADD, LAST2)
            if DIV <= op <= REMU:
                op = ADD
        x, y, z = self.pos(), self.pos(), self.pos()
        if op == PICK:
            return op << 24 | x << 20 | y << 16 | z << 12
        if op == NONE:
            return op << 24
        if op in (ISNAR, ISNONE):
            return op << 24 | x << 20
        d = 0
        if DIV <= op <= REMU:       # when it lands: often with a load, or after the next one took its place
            d = r.choice([4, 5, 8, r.randint(4, 15), r.randint(4, 63)]) << 10
            if self.risk(0.02):
                d = r.randrange(4) << 10    # too soon to be legal
        return op << 24 | x << 20 | y << 16 | d

    def m_op(self):
        r = self.r
        k = r.random()
        off = r.choice([0, 1, 5, 8, r.randrange(-4096, 4096)]) & 0x1FFF
        w = r.randrange(4) << 14
        if k < 0.5:                 # some land after eight others were issued, and so never do
            d = r.choice([r.randint(4, 15), r.randint(8, 12), r.randint(4, 63)]) if r.random() < self.p_long else 3
            return LOAD << 24 | self.pos() << 20 | d << 14 | w >> 2 | r.getrandbits(1) << 11 | off & 0x7FF
        if k < 0.65 and self.risk(0.1):
            return STORE << 24 | self.pos() << 20 | self.pos() << 16 | w | off << 1
        slot = r.choice([0, 1, 2, 63]) << 18
        return SPILL << 24 | slot | self.pos() << 14 if k < 0.8 else FILL << 24 | slot

    def operands(self, n, top):
        w = 0
        for i in range(n):
            w |= self.pos() << (top - 4 * i)
        return w

    def no_f(self, b):
        """Nothing in slot F, so that the belt behind b is what it looks like. A direct branch may stay."""
        if not 0x30 <= b[3] >> 24 <= 0x32:
            b[3] = 0
            if b[2] >> 31:
                b[2] = 0

    def branch_list(self, arity):
        """Slot M's word for a branch that lists what it takes along."""
        r = self.r
        if self.risk(0.02):
            return 1 << 31 | r.getrandbits(31)      # most often not a legal one
        if self.risk(0.02):         # one thing wrong with it: no positions, or something behind them
            n = r.choice([0, r.randint(1, 6)])
            return (8 | n) << 28 | self.operands(n, 24) | (n and r.randint(1, (1 << 28 - 4 * n) - 1))
        least = 1 if self.risk(0.1) else max(1, min(arity, 7))      # perhaps too few for a bri
        n = r.randint(least, 7)
        return (8 | n) << 28 | self.operands(n, 24)

    def before(self, a1, a0=None):
        """Make the bundle before drop a1 last, so that it is b0 now."""
        b = self.bundles[-1]
        b[1] = a1
        if a0 is not None:
            b[0] = a0
        self.no_f(b)

    def delay(self, *some):
        return 3 if self.plain else self.r.choice(some)

    def shift(self, b, i):
        """How much further down slot F and a store of b, the i-th bundle of
        its EBB, see what was on the belt before. None if there is no telling."""
        if not self.plain or i < 2:
            return None
        ops = [w >> 24 for w in b[:2]]
        two = [w >> 24 for w in self.bundles[-2]]
        lands = sum(op == MUL for op in two[:2]) + (two[2] in (LOAD, FILL))
        missing = sum(max(0, (w >> 20 & 15) - lands) for w in b[:2] if w >> 24 == RETIRE)
        return lands + missing + sum(op not in (0, MUL, RETIRE) for op in ops)

    def last(self, b, i, a1):
        """Where slot F of b finds a1's result: it is an op of b, or of the bundle before."""
        old = self.r.random() < 0.4 and self.shift(b, i) is not None and self.free < len(self.bundles)
        self.free = len(self.bundles) + 1
        if old:
            self.before(a1)
            if self.shift(b, i) < 16:
                return self.shift(b, i)
        if self.r.random() < 0.3 and b[1] >> 24 not in (MUL, RETIRE):
            b[0] = a1
            return int(b[1] != 0)
        b[1] = a1
        return 0

    def dram(self, b, i, sys):
        """Make b and the bundles before leave a DRAM address for a load of b
        in b1: where a page starts, or a 32 KB block, or where the DRAM starts
        or ends. For a sys, it is b's own op, b2 is a length, and half of the
        time that many bytes end there."""
        r = self.r
        pre = self.bundles[-2:]
        self.free = len(self.bundles) + 1
        for x in pre:
            x[2] = 0
            self.no_f(x)
        page = r.choice([0x10000, 0x10001, 0x10008, 0x10010, 0x20000])
        pre[0][0], pre[0][1] = self.con(page), self.con(12)
        pre[1][0] = SHL << 24 | 2 << 20 | 1 << 16       # b0 is the constant beside it
        if sys:
            pre[1][1] = self.con(r.choice([0, 1, 3, 7, 8, 9, 30, 200]))
            b[2] = 0
            b[0], b[1] = 0, self.con(sys - 1)
            sure = self.shift(b, i) == 1        # only then is b2 that length
            # b's own constant is b0 for its ALU op
            b[0] = SUB << 24 | 2 << 20 | 1 << 16 if page == 0x20000 or sure and page != 0x10000 and r.random() < 0.5 \
                else OR << 24 | 2 << 20 | 2 << 16
            if page == 0x20000 and not sure:
                b[0] = OR << 24 | 1 << 20 | 1 << 16     # the end, and no telling how far: no address at all
        else:
            pre[1][1] = self.con(r.getrandbits(16))
        return page

    def call(self, f, b, i):
        """A call to a later function (so that every chain ends)."""
        r = self.r
        if f + 1 >= len(self.sig):
            return 0
        t = min(len(self.sig) - 1, f + r.randint(1, 1 if self.deep else 3))
        ar, nr = self.sig[t]
        if r.random() < 0.15:       # through the belt
            return 0x3F << 24 | ar << 22 | nr << 20 | self.operands(ar, 16) | self.last(b, i, self.con(t)) << 4
        return 0x33 << 24 | ar << 22 | self.operands(ar, 18) | t

    def func(self, f):
        r = self.r
        ar, nr = self.sig[f]
        n = r.randint(10, 40) if f == 0 else r.randint(1, 3 if self.deep else 6)
        first = len(self.ebbs)
        self.funcs.append((first, ar, nr))
        lens = [r.randint(1, 8) for _ in range(n)]
        arity = [ar] + [r.choice([0, 2, 5, 9, 16]) for _ in range(n - 1)]
        for e in range(n):
            self.ebbs.append((len(self.bundles), arity[e]))
            again = None
            for i in range(lens[e]):
                last = i == lens[e] - 1
                b = [self.a_op() if r.random() < self.p_a else 0,
                     self.a_op() if r.random() < self.p_a else 0,
                     self.m_op() if r.random() < self.p_m else 0, 0]
                if r.random() < self.p_ret:
                    b[r.randrange(2)] = RETIRE << 24 | r.choice([1, 1, 2, 3, r.randint(1, 15)]) << 20
                    if self.risk(0.02):
                        b[0] = b[1] = RETIRE << 24 | r.randrange(3) << 20     # two, or none at all
                k = r.random()
                can = min(i, len(self.bundles) - self.free)     # so many before it may be changed for it
                if e == n - 1 and (last or i > 1 and k > 0.95):
                    k = nr ^ self.risk(0.01)      # sometimes the wrong count
                    b[3] = 0x34 << 24 | k << 22 | self.operands(k, 18)
                elif i > 0 and k < self.p_call:
                    b[3] = self.call(f, b, i)
                elif last or e < n - 1 and len(self.bundles) > 2 and k < self.p_call + 0.15:
                    t = first + r.randint(min(n - 1, e + 1), n - 1)
                    kind = r.random()
                    if kind < 0.8 and not self.deep and r.random() < 0.15:
                        t = first + r.randrange(n)      # perhaps a loop
                    if kind < 0.8:
                        c = self.pos() if self.risk(0.1) else self.last(b, i, r.choice([
                            self.con(r.getrandbits(1)), ISNONE << 24 | self.pos() << 20, ISNAR << 24 | self.pos() << 20]))
                        b[3] = r.choice([0x31, 0x32]) << 24 | c << 20 | t
                    elif kind < 0.98:
                        b[3] = 0x30 << 24 | t
                    else:
                        b[3] = 0x3E << 24 | self.last(b, i, self.con(t)) << 20
                    if kind < 0.98 and self.risk(0.02):
                        b[3] |= r.getrandbits(20)       # most often there is no such block
                    # only bri looks at how many are there
                    least = arity[t - first] if kind >= 0.98 else 0
                    if r.random() < 0.7 and (least <= 7 or not self.safe):
                        b[2] = self.branch_list(least)
                elif k < self.p_call + 0.30:
                    b[3] = 0x3B << 24 | r.getrandbits(16) << 8
                elif not LOW and can > 1 and k < self.p_call + 0.36 and r.random() < 0.7:
                    page = self.dram(b, i, False)
                    off = r.choice([-9, -8, -4, -2, -1, 0, 1, 2, 60, 64, r.randrange(-1020, 1020)])
                    w = r.randrange(4)
                    # no store outside the DRAM
                    there = off >= 0 if page == 0x10000 else page != 0x20000 or off + (1 << w) <= 0
                    b[0] = b[1] = 0
                    if there and r.random() < 0.7:
                        down = self.shift(b, i)
                        if down is None or down > 14 or r.random() < 0.5:     # its own ops make the address and the value
                            pre = self.bundles[-1]
                            pre[0], pre[1], b[1] = self.con(page), self.con(12), pre[1]
                            b[0], down = SHL << 24 | 2 << 20 | 1 << 16, 0
                        b[2] = STORE << 24 | 1 + down << 20 | down << 16 | w << 14 | (off & 0x1FFF) << 1    # b0 at b1
                    else:
                        b[2] = LOAD << 24 | 1 << 20 | self.delay(3, 8, r.randint(3, 63)) << 14 | w << 12 | off & 0x7FF
                    again = off + r.choice([0, 0, 1, -1, 2])
                elif not LOW and can > 1 and k < self.p_call + 0.40:
                    sys = r.choice([1, 2, 2])               # read, write, write; sys 2 and 1
                    self.dram(b, i, sys)
                    b[3] = 0x3C << 24 | (3 - sys) << 16
                elif can > 0 and k < self.p_call + 0.33 and not self.risk(0.3):
                    self.free = len(self.bundles) + 1
                    value, addr = self.con(r.getrandbits(7)), self.con(r.choice([0x1000, 0x1FFB, 0x7FF8]))
                    if self.far and can > 1:      # an address in the DRAM, which con cannot make
                        self.bundles[-1][:3] = [self.con(1), self.con(28), 0]
                        self.no_f(self.bundles[-1])
                        b[0], b[1] = SHL << 24 | 2 << 20 | 1 << 16, value
                        off = r.choice([0, 8, 0x3D, 0x40, r.randrange(4096)])
                        b[2] = r.choice([STORE << 24 | 1 << 20 | r.randrange(4) << 14 | off << 1,
                                         LOAD << 24 | 1 << 20 | self.delay(3, 8, r.randint(3, 63), 60) << 14 | 3 << 12 | off & 0x3F8])
                    elif can > 1 and r.random() < 0.3:      # a store to an address that lands in its bundle
                        self.bundles[-2][1] = self.con(0x3010 + 8 * r.randrange(16))
                        self.bundles[-2][2] = LOAD << 24 | 3 << 14 | 3 << 12
                        self.no_f(self.bundles[-2])
                        b[0], b[1] = r.choice([0, value, RETIRE << 24 | r.randint(1, 4) << 20]), value
                        b[2] = STORE << 24 | 1 + (b[0] == value) << 20 | r.randrange(4) << 14
                    elif r.random() < 0.7:      # a store that has its operands, or putc, getc
                        k = r.randrange(3)
                        if k == 0:              # both are its own constants
                            b[0], b[1], at = addr, value, 0
                        elif k == 1:            # the address is an ALU op's
                            self.before(self.con(0), addr)
                            b[0], b[1], at = ADD << 24 | 2 << 20 | 1 << 16, value, 0
                        else:
                            self.before(value, addr)
                            at = self.shift(b, i)
                            if at is None or at > 14:
                                b[0], b[1], at = addr, value, 0
                        b[2] = STORE << 24 | 1 + at << 20 | at << 16 | r.randrange(4) << 14
                    else:
                        b[3] = 0x3C << 24 | r.choice([3, 4]) << 16
                elif can > 1 and k < self.p_call + 0.33:
                    self.free = len(self.bundles) + 1
                    # where, how much and what: b1 and b0 are its own, b2 perhaps the length
                    self.before(self.con(r.choice([0, 1, 7, 8, 9, 30])))
                    b[0], b[1] = self.con(r.choice([0x1000, 0x1FFB, 0x1003])), self.con(1)
                    b[3] = 0x3C << 24 | r.choice([1, 1, 3, 4, 5]) << 16
                elif self.risk(0.005):
                    b[3] = r.choice([0x3D << 24, 0x3C << 24, 0x3C << 24 | 9 << 16])
                if again is not None and b[0] | b[1]:       # the bundle after: the same place
                    own = sum(w >> 24 in (CON, NONE) for w in b[:2])
                    b[2] = LOAD << 24 | 1 + own << 20 | self.delay(3, 3, r.randint(3, 63)) << 14 | r.randrange(4) << 12 | r.getrandbits(1) << 11 | again & 0x7FF
                    again = None
                if self.risk(0.003):
                    b[2] = self.branch_list(0)      # whatever is in slot F
                for s in range(4):
                    if r.random() < self.p_bad:
                        b[s] = r.choice([0x1A, 0x1F, 0x24, 0x2F, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x40, 0x80, 0xFF]) << 24 \
                            | r.choice([0, r.getrandbits(24)])
                self.bundles.append(b)

    def image(self):
        r = self.r
        data = [(0x1000, bytes(r.getrandbits(8) for _ in range(4096))), (0x3000, bytes(range(1, 17)))]
        # where to store to
        data += [(0x3010, b"".join(struct.pack("<Q", 0x1000 + r.randrange(0x2000)) for _ in range(16)))]
        if self.far:                # 17 lines that share a place in the cache, and two pages in a row
            near = lambda: 0x10000000 + r.choice([r.randrange(0x2100), r.randrange(17) * 0x4000 + r.randrange(64)])
            data = [(a, b"".join(struct.pack("<Q", near()) for _ in range(n)))
                    for a, n in [(0x1000, 512), (0x10000000, 512)] + [(0x10000000 + 0x4000 * i, 8) for i in range(1, 17)]]
        out = b"MILT" + struct.pack("<6I", 4, len(self.bundles), len(self.ebbs), len(self.funcs), len(data), 0)
        for b in self.bundles:
            out += struct.pack("<4I", *b)
        for bundle, arity in self.ebbs:
            out += struct.pack("<3I", bundle, arity, 0)
        for ebb, ar, nr in self.funcs:
            out += struct.pack("<4I", ebb, ar, nr, 0)
        for addr, b in data:
            out += struct.pack("<QI", addr, len(b)) + b
        return out


def one(sim, bins, seed):
    d = os.path.join(WORK, str(seed))
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    at = lambda n: os.path.join(d, n)
    g = Gen(seed)
    if len(g.bundles) > 1024:
        shutil.rmtree(d)
        return None, 0, {}, False
    with open(at("p.mimg"), "wb") as f:
        f.write(g.image())
    with open(at("stdin"), "wb") as f:
        f.write(b"some bytes to read\n")
    subprocess.run([f"{bins}/mhex", *["--low"] * LOW, at("p.mimg"), at("prog")], check=True)
    ref = subprocess.run([f"{bins}/msim", "--trace-json", "--max-bundles", str(LIMIT), at("p.mimg")],
                         stdin=open(at("stdin")), capture_output=True)
    want = list(trace2txt.lines(ref.stderr.decode(errors="replace").splitlines()))
    with open(at("ref.err"), "wb") as f:
        f.write(ref.stderr)
    status = subprocess.run(["bash", "-c", '. "$1/ref_status.sh"; ref_status "$2" "$3"', "-", HERE,
                             str(ref.returncode), at("ref.err")], capture_output=True, text=True).stdout.strip()
    limit = "bundle limit" in status
    run = subprocess.run([sim, "+verilator+quiet", f"+prog={d}/prog", f"+trace={at('hw.trace')}", f"+status={at('hw.status')}",
                    f"+out={at('hw.out')}", f"+stdin={at('stdin')}", f"+maxbundles={LIMIT}", "+maxcycles=1000000", "+stats",
                    # half of them with branches that were already guessed, one way or the other
                    *["+bht", f"+verilator+seed+{seed + 1}"] * (seed % 2)],
                         capture_output=True, check=True, text=True)
    clocks = {m[2]: int(m[1]) for m in re.finditer(r"^ *(\d+) +[\d.]+%  (.*)$", run.stdout, re.M)}
    got = open(at("hw.trace")).read().splitlines()
    hw = open(at("hw.status")).read().strip()
    out = open(at("hw.out"), "rb").read()
    # the hardware has fewer frames and less memory than msim; but a program
    # that avoids faults only stores where there is memory
    short = hw.startswith("fault 8 ") or hw.startswith("fault 10 ") and not g.safe
    err = None
    for i, (a, b) in enumerate(zip(want, got)):
        if a != b:
            err = f"bundle trace differs at line {i + 1}"
            break
    if not err and not short:
        if status.startswith("fault 7 ") and hw.startswith("fault 7 "):
            hw = status             # a wrong result count: msim names the call, the hardware the retn
        if limit and hw != "limit" or not limit and hw != status:
            err = f"msim: {status}, rtl: {hw}"
        elif limit and abs(len(want) - len(got)) <= 2:      # they do not stop at the very same place
            late = len(ref.stdout) - len(out)           # one `sys 1` writes up to 200 bytes
            if abs(late) > 200 or not (out.startswith(ref.stdout) or ref.stdout.startswith(out)):
                err = "the output differs"
        elif len(want) != len(got) or ref.stdout != out:
            err = f"{len(want)} and {len(got)} trace lines, or the output differs"
    if err:
        with open(at("ref.trace"), "w") as f:
            f.write("\n".join(want) + "\n")
        return f"seed {seed}: {err}", len(got), clocks, short
    shutil.rmtree(d)
    return None, len(got), clocks, short


def main():
    sim, bins, first, count = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
    jobs = int(sys.argv[5]) if len(sys.argv) > 5 else 4
    bad = bundles = cut = 0
    where = collections.Counter()
    with ThreadPoolExecutor(jobs) as ex:
        for err, n, clocks, short in ex.map(lambda s: one(sim, bins, s), range(first, first + count)):
            bundles += n
            cut += short
            where.update(clocks)
            if err:
                bad += 1
                if bad <= 20:
                    print(err, flush=True)
    print(f"fuzz: {count} programs, {bundles} bundles, {bad} failed, {cut} cut short by the hardware's limits")
    print("clocks spent on: " + ", ".join(f"{w} {n}" for w, n in where.most_common()))
    sys.exit(bad != 0 or cut > count // 4)      # more than a quarter: the hardware does not run them


if __name__ == "__main__":
    main()
