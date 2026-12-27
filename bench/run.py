#!/usr/bin/env python3
"""Runs C programs on Millet and on a RISC-V core, and compares the clocks.

    run.py [--mhz MILLET,RISCV] [--rv CORE] [--stats] [program ...]

Every program is compiled four times, for each core with two compilers: qbe,
which has a backend for both, and an optimizing one. That is LLVM -O2 for
Millet, and clang or GCC -O2 for RISC-V (RISCV_CC says which).
Every one has to finish with exit status 0, which is how the programs say
that their result is right, and has to print the same.
"""
import argparse, math, os, pathlib, re, struct, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
B = HERE / "build"
CC, BIN = ROOT / "cc", ROOT / "target/release"
EMBENCH, COREMARK = B / "embench", B / "coremark"
# clang or GCC. GCC knows its target, clang has to be told.
RISCV_CC = os.environ.get("RISCV_CC", "clang").split()
RISCV = [*RISCV_CC, "-march=rv64im_zicsr", "-mabi=lp64", "-mcmodel=medany"]
# The library's functions are not to be taken for the compiler's own: memset would call memset.
LIB = ["-ffreestanding", "-fno-builtin"]
if "clang" in RISCV_CC[0]:
    RISCV += ["--target=riscv64-unknown-elf", "-fuse-ld=lld"]
else:
    LIB += ["-fno-tree-loop-distribute-patterns"]
# cproc has no volatile and no attributes. These programs do not need them to be right.
PLAIN = ["-Dvolatile=", "-D__attribute__(x)=", "-D__attribute(x)="]

# The ones of Embench that both compilers take and that fit in Millet's 2048 bundles. Not here:
# nsichneu, picojpeg, qrduino (too long); huffbench, wikisort (math.h); nettle-sha256 (cproc).
SMALL = "aha-mont64 crc32 depthconv edn matmult-int md5sum nettle-aes sglib-combined slre statemate tarfind ud xgboost".split()
BIG = {
    "copy": ("copy.c", "-DN=16000"),
    "clash": ("copy.c", "-DN=16384"),  # the arrays are 128 KB, so all three want the same lines of a cache with one way
    "chase": ("chase.c",),
    "sort": ("sort.c",),
    "sieve": ("sieve.c",),
}


def program(name):
    """its C files and what the preprocessor has to know"""
    if name in BIG:
        return [HERE / "progs" / BIG[name][0]], list(BIG[name][1:])
    if name == "coremark":
        files = [COREMARK / f"core_{x}.c" for x in ("list_join", "main", "matrix", "state", "util")]
        return files + [HERE / "coremark/core_portme.c"], ["-I", HERE / "coremark", "-I", COREMARK, "-DITERATIONS=10", "-DPERFORMANCE_RUN=1"]
    return ([HERE / "progs/embench.c", EMBENCH / "support/beebsc.c", *sorted((EMBENCH / "src" / name).glob("*.c"))],
            ["-I", EMBENCH / "support", "-DCPU_MHZ=1", "-DWARMUP_HEAT=1", "-DGLOBAL_SCALE_FACTOR=1"])


def sh(*cmd, **kw):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, **kw)
    if r.returncode:
        raise RuntimeError(f"{' '.join(map(str, cmd))[:300]}\n{r.stderr.decode()[-2000:]}")
    return r.stdout


def millet(files, flags, d, best):
    split = [f"{a}{b}" for a, b in zip(flags, flags[1:]) if a == "-I"] + [f for f in flags if str(f).startswith("-D")]
    sh(CC / "mcc", *(["-O2", "--no-lto"] if best else ["--qbe", *PLAIN]), "-o", d / "a.mimg", *split, *files)
    sh(BIN / "mhex", "--low", d / "a.mimg", d)


def image(elf):
    """what an ELF file puts in memory, from address 0 on"""
    phoff, = struct.unpack_from("<Q", elf, 32)
    size, n = struct.unpack_from("<HH", elf, 54)
    mem = b""
    for i in range(n):
        kind, _, off, _, at, filesz, memsz = struct.unpack_from("<IIQQQQQ", elf, phoff + i * size)
        if kind == 1:  # PT_LOAD
            mem = mem.ljust(at, b"\0") + elf[off:off + filesz] + bytes(memsz - filesz)
    return mem + bytes(-len(mem) % 16)


def riscv(files, flags, d, best):
    files = [*files, CC / "lib/libc.c"]
    flags = ["-nostdinc", "-isystem", CC / "lib/include", *flags]
    objs = [HERE / "rv/start.S"]
    for i, f in enumerate(files):
        if best:
            own = LIB if f.name == "libc.c" else []
            objs.append(d / f"{i}.o")
            sh(*RISCV, "-O2", "-w", *own, "-ffunction-sections", "-fdata-sections", *flags, "-c", f, "-o", objs[-1])
        else:
            c = sh("cc", "-E", "-undef", *flags, *PLAIN, f)
            il = sh(CC / "build/cproc/cproc-qbe", "-t", "riscv64", input=c)
            objs.append(d / f"{i}.s")
            objs[-1].write_bytes(sh(CC / "build/qbe/qbe", "-t", "rv64", "-", input=il))
    sh(*RISCV, "-nostdlib", "-static", "-T", HERE / "rv/link.ld", "-Wl,--gc-sections", "-o", d / "a.elf", *objs)
    b = image((d / "a.elf").read_bytes())
    (d / "dram.hex").write_text("".join(b[i:i + 16][::-1].hex() + "\n" for i in range(0, len(b), 16)))


def run(name, side, mhz, sim, stats):
    d = B / "run" / f"{name}.{side}.{mhz:g}"
    d.mkdir(parents=True, exist_ok=True)
    for f in d.iterdir():
        f.unlink()
    files, flags = program(name)
    core, compiler = side.split("-")
    {"millet": millet, "riscv": riscv}[core](files, flags, d, compiler == "best")
    r = subprocess.run([sim, "+verilator+quiet", f"+prog={d}", f"+out={d}/out", f"+status={d}/status", "+marks",
                        "+maxcycles=100000000", f"+mhz={mhz}", "+stats"], capture_output=True, text=True)
    end = (d / "status").read_text().strip() if (d / "status").exists() else r.stderr[-500:]
    out = (d / "out").read_text(errors="replace")
    if end != "exit 0" or "ERROR" in out or name == "coremark" and "Correct operation validated" not in out:
        raise RuntimeError(f"{name} on {side}: {end}\n{out[-1000:]}")
    text = r.stdout[r.stdout.index(re.search(r"^\d+ clocks", r.stdout, re.M)[0]):]
    (d / "stats").write_text(text)
    if stats:
        print(f"--- {name} on {side}\n{text}", end="")
    return int(re.search(r"rtl: (\d+) clocks", r.stderr)[1]), out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mhz", default="50,50", help="the clocks of Millet and of the RISC-V core")
    ap.add_argument("--rv", default="dual", help="which RISC-V core: dual, fast, single or direct (Makefile)")
    ap.add_argument("--stats", action="store_true", help="where the clocks went")
    ap.add_argument("program", nargs="*")
    a = ap.parse_args()
    names = a.program or [*SMALL, "coremark", *BIG]
    mm, rm = map(float, a.mhz.split(","))
    rv = B / f"obj_{a.rv}/Vtb_rv"
    mv = B / "obj_millet/Vtb_core"
    sides = {"millet-qbe": (mm, mv), "millet-best": (mm, mv), "riscv-qbe": (rm, rv), "riscv-best": (rm, rv)}

    with ThreadPoolExecutor(max(1, (os.cpu_count() or 2) * 3 // 4)) as pool:
        slow = ("depthconv", "clash", "sieve")  # these first, so that no core waits for them at the end
        jobs = {(n, s): pool.submit(run, n, s, *sides[s], a.stats) for n in sorted(names, key=lambda n: n not in slow) for s in sides}
    failed = 0
    print(f"Clocks: Millet at {mm:g} MHz, RISC-V ({a.rv}) at {rm:g} MHz\n")
    print("| program | Millet, qbe | Millet, LLVM | RISC-V, qbe | RISC-V, clang | LLVM's speed, qbe's = 1 "
          "| Millet's speed, RISC-V's = 1: both qbe | both LLVM |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|")
    speed = {}
    for n in names:
        try:
            clocks, outs = zip(*(jobs[n, s].result() for s in sides))
            if len(set(outs)) > 1:
                raise RuntimeError(f"{n}: they print different things, see {B}/run/{n}.*/out")
        except (RuntimeError, FileNotFoundError) as e:
            print(f"| {n} | FAILED |")
            print(e, file=sys.stderr)
            failed = 1
            continue
        mq, mb, rq, rb = (c / mhz for c, (mhz, _) in zip(clocks, sides.values()))
        speed[n] = [mq / mb, rq / mq, rb / mb]  # one time divided by the other
        print(f"| {n} |", *(f"{c:,} |" for c in clocks), *(f"{s:.2f} |" for s in speed[n]))
    for title, group in ("Embench", SMALL), ("the ones for memory", BIG):
        logs = [[math.log(x) for x in speed[n]] for n in group if n in speed]
        if len(logs) > 1:
            means = (math.exp(sum(column) / len(logs)) for column in zip(*logs))
            print(f"| geometric mean, {title} | | | | |", *(f"{x:.2f} |" for x in means))
    return failed


if __name__ == "__main__":
    sys.exit(main())
