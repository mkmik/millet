# Compared with a RISC-V core

How fast is Millet, next to an ordinary processor that fits on the same FPGA?

**In short:** with the same simple compiler for both, Millet is 1.41 times as fast. With LLVM
for both, it is 0.92 times as fast, so a little slower. That is at the same clock, on the 13
Embench programs.

The other processor is [VexiiRiscv](https://github.com/SpinalHDL/VexiiRiscv), one of the fastest
open RISC-V cores for FPGAs. RISC-V is a widely used kind of processor with 32 registers.

## The result in one table

How many times as fast Millet is. Above 1, Millet is faster:

| programs | with qbe for both | with LLVM for both |
|---|---:|---:|
| Embench: 13 small programs, typical for such processors | 1.41 | 0.92 |
| CoreMark: a well-known one | 1.42 | 0.85 |
| five that use memory a lot | 0.97 | 0.62 |

**qbe** optimizes little. **LLVM** optimizes a lot.

## What the numbers say

**With qbe, bundles win.** Millet needs 1.74 times fewer bundles than the RISC-V core needs
instructions, because one bundle does several things. The RISC-V core gets some of that back. It
starts slightly more than one instruction per clock, and Millet slightly less than one bundle.

**With LLVM, the belt is short.** LLVM makes Millet 1.8 times as fast, but the RISC-V core 2.8
times. It keeps many values in use at once, which is good with 32 registers. The belt has 16
positions, and the rest has to go to the scratchpad and back. The main block of
`nettle-aes` shows it: in 54 of its 62 bundles the memory slot is busy, but only 20 of those are
the program's own loads.

**The cache needs a second way.** `copy` and `clash` are the same program, with arrays of 125 and
of 128 KB. With 128 KB, `a[i]`, `b[i]` and `c[i]` all want
[the same line](memory.md#the-cache) of Millet's cache, and throw each other out:

```text
              Millet: one place             RISC-V: four places
a[i]    →     │ a │                         │ a │   │   │   │
b[i]    →     │ b │   a is gone             │ a │ b │   │   │
c[i]    →     │ c │   b is gone             │ a │ b │ c │   │
a[i+1]  →     │ a │   again from the DRAM   │ a │ b │ c │   │   still there
```

This makes `clash` four times as slow as `copy`. With only one place, the RISC-V core has the
same problem: it takes 8.6 million clocks then, a little more than Millet
(`make RV=direct`).

**The search for free registers costs almost nothing**: 0.15% of the clocks. In the core
before, it was under 1% on average, but 10% for `matmult-int` with LLVM.

`chase` follows a list through 256 KB, and waits for the DRAM at every step. A step takes 26
clocks on Millet, 28 on the RISC-V core with qbe, and 23 with clang.

## What is compared

| | Millet | RISC-V |
|---|---|---|
| core | one bundle per clock: up to two calculations, one load or store, one branch | VexiiRiscv, RV64IM: up to two instructions per clock, in order |
| data cache | 16 KB, 1 way, lines of 64 bytes | 16 KB, 4 ways, lines of 64 bytes |
| code | in block RAM, 2048 bundles (32 KB) | in the DRAM, behind a cache of 16 KB |
| cache misses at the same time | 1, and the core goes on until it needs the data | 2 |
| data, heap, stack | in the DRAM | in the DRAM |
| DRAM | the board's: DDR3 at 312.5 MHz, controller at 78.1 MHz | the same |

What runs is the Verilog of both cores, the same that goes into the FPGA. So every clock
is counted as it happens. The real DRAM controller decides when the memory answers. Its clock
stays the same if you change the cores' clocks.

- The C library is the same everywhere. For Millet, `mspec` makes the bundles both times.
- Each file is compiled alone (`mcc --no-lto`). Otherwise LLVM finds out that nobody needs some
  of the results, and leaves the work out.
- Only the part that counts is measured, without the setup before it and the check after it.
  Each program checks its own result, and `run.py` compares what all four versions print.

## All programs

In clocks, both cores at 50 MHz. The last three columns are one time divided by another.

The column "Millet, qbe" is older than the others. Since then, the core got a new way to find free
registers, and a branch can [list the values it brings](../reference/rules.md#reshaping-the-belt). With LLVM,
the two together save 3% of the clocks on Embench. With qbe it was not measured again, so
"LLVM's speed" is a little too good.

| program | Millet, qbe | Millet, LLVM | RISC-V, qbe | RISC-V, clang | LLVM's speed, qbe's = 1 | Millet's speed, RISC-V's = 1: both qbe | both LLVM |
|---|---:|---:|---:|---:|---:|---:|---:|
| aha-mont64 | 1,703,522 | 1,522,750 | 2,959,286 | 1,802,820 | 1.12 | 1.74 | 1.18 |
| crc32 | 3,897,261 | 3,660,673 | 5,057,586 | 3,312,177 | 1.06 | 1.30 | 0.90 |
| depthconv | 28,395,769 | 1,385,006 | 32,198,343 | 1,349,279 | 20.50 | 1.13 | 0.97 |
| edn | 4,855,693 | 3,357,443 | 7,828,422 | 2,736,177 | 1.45 | 1.61 | 0.81 |
| matmult-int | 4,790,000 | 876,013 | 7,072,852 | 1,177,763 | 5.47 | 1.48 | 1.34 |
| md5sum | 2,721,207 | 1,910,268 | 3,364,692 | 1,688,194 | 1.42 | 1.24 | 0.88 |
| nettle-aes | 3,492,669 | 2,615,856 | 7,684,164 | 2,480,070 | 1.34 | 2.20 | 0.95 |
| sglib-combined | 5,001,099 | 3,377,887 | 6,800,849 | 2,901,619 | 1.48 | 1.36 | 0.86 |
| slre | 4,726,124 | 3,630,211 | 7,165,549 | 2,642,663 | 1.30 | 1.52 | 0.73 |
| statemate | 2,415,874 | 1,918,138 | 4,549,452 | 1,745,517 | 1.26 | 1.88 | 0.91 |
| tarfind | 1,788,559 | 1,219,160 | 2,081,991 | 1,326,016 | 1.47 | 1.16 | 1.09 |
| ud | 5,523,111 | 3,584,342 | 6,139,462 | 2,483,623 | 1.54 | 1.11 | 0.69 |
| xgboost | 6,144,726 | 5,658,158 | 6,308,517 | 4,886,500 | 1.09 | 1.03 | 0.86 |
| coremark | 4,855,421 | 3,732,035 | 6,915,211 | 3,166,600 | 1.30 | 1.42 | 0.85 |
| copy | 2,061,186 | 1,631,915 | 2,871,247 | 1,198,820 | 1.26 | 1.39 | 0.73 |
| clash | 8,276,177 | 7,875,409 | 3,216,980 | 1,605,243 | 1.05 | 0.39 | 0.20 |
| chase | 428,080 | 428,135 | 466,009 | 375,014 | 1.00 | 1.09 | 0.88 |
| sort | 7,007,166 | 5,868,601 | 9,695,420 | 4,777,264 | 1.19 | 1.38 | 0.81 |
| sieve | 8,411,588 | 7,298,691 | 9,083,472 | 6,293,071 | 1.15 | 1.08 | 0.86 |
| geometric mean, Embench | | | | | 1.81 | 1.41 | 0.92 |
| geometric mean, the ones for memory | | | | | 1.13 | 0.97 | 0.62 |

Most of what LLVM gains on Millet comes from two programs. The other eleven become 1.31
times as fast.

- In the inner loop of `matmult-int`, qbe computes the address of every array element from the start, with
  two multiplications. It writes the sum to memory and reads it back in every round. LLVM
  writes out all 20 rounds, needs no multiplication for the addresses, and writes the sum once.
- In `depthconv`, LLVM sees which parameters never change, and most of the work disappears.

## Size, and each at its best clock

`make fit` puts both cores on the Alchitry Au's FPGA, with the DRAM controller and a serial port, using the same
open-source tools. Each core gets five tries, because
[luck plays a part](size.md#how-fast-the-clock-is). A try counts as the best only if the DRAM controller reaches its 78.1
MHz, too.

| | LUTs | block RAM (of 50) | multipliers | clock, all tries | best |
|---|---:|---:|---:|---:|---:|
| Millet, before those two changes | 26.1k | 43.5 | 14 | 43.0 to 56.4 MHz | 56.4 MHz |
| RISC-V, `dual`: the one above | 19.1k | 43 | 16 | 35.5 to 44.5 MHz, once no result | 44.5 MHz |
| RISC-V, `fast`: about 16% more clocks, but a faster clock | 16.5k | 43 | 16 | 39.9 to 52.5 MHz | 52.5 MHz |

So 50 MHz for both is a bit kind to `dual`. Here is Millet's speed with each core at its best
clock, and the DRAM as slow as before. This is still the older Millet, also with LLVM:

| | `fast`, both qbe | `fast`, both LLVM | `dual`, both qbe | `dual`, both LLVM |
|---|---:|---:|---:|---:|
| | `RV=fast MHZ=56.4,52.5` | | `RV=dual MHZ=56.4,44.5` | |
| Embench | 1.69 | 1.12 | 1.78 | 1.13 |
| CoreMark | 1.75 | 1.11 | 1.81 | 1.06 |
| the ones for memory | 1.05 | 0.69 | 1.18 | 0.72 |

If each runs as fast as it can, Millet is a little faster on Embench and CoreMark. It takes more
of the FPGA for that.

**Take these clocks with care.**

- Millet's 56.4 MHz were luck. Two versions that differ only in the search for free registers
  got less: the one before reached 53.2 MHz, and the one after 49.1 to 51.9 MHz, with 24.5k LUTs. At 51.9
  MHz, Millet's numbers in the last table would be up to 8% lower. With LLVM, it would then be
  about as fast as the RISC-V cores on Embench and CoreMark.
- Millet was written with these tools at hand, and VexiiRiscv was not. Its authors use Vivado,
  which makes most designs much faster. They report 134 MHz for two instructions per clock without caches. We have
  not tried either core in Vivado.

## Can the numbers be trusted?

- **The DRAM.** `make dram` sends 3000 random requests to the part that was used here, and to the
  complete design with Micron's model of the chip. Every request is taken and answered at the same
  clock.
- **The RISC-V core.** The CoreMark program as its authors compiled it reaches 4.7 CoreMark/MHz here. A
  note in their source says 4.8 for a core with these options. So the way it is connected does not
  hold it back. With plain `clang -O2`, as above, it is 3.2.
- **Millet.** The core does the same as `msim` in every test.
- **Chance.** Nothing is random: the same programs always take the same clocks. But a change that only
  moves code to other addresses can make a few percent of difference, up to 7% here.

## What is not the same as on the board

- The board has 32 KB of block RAM at address 0 and the DRAM at `0x10000000`. `mcc` cannot use the DRAM there
  yet. So the measured core has its DRAM at address 0, and room for 2048 bundles, not 1024. The
  Verilog is the same, with other parameters. The monitor cannot load programs into this one yet.
- Six programs of Embench are left out: three are longer than 2048 bundles, two need `math.h`, and
  one does not go through cproc.
- cproc does not know `volatile`, so it is removed for cproc. clang sees it.
- Neither core has run on a real board for this.

## Run it yourself

In `bench/`:

```
make                                      # all programs, about a minute and a half
make PROGS="crc32 copy" STATS=--stats     # two of them, and where the clocks went
make RV=fast MHZ=56.4,52.5                # another RISC-V core, and other clocks (Millet's first)
make RV=direct                            # the RISC-V core with a cache of one way
make dram                                 # is the simulated DRAM as slow as the real one?
make fit                                  # how large are the two boards, and how fast could they run?
```

You need Rust, Verilator 5 or later, a JDK (17 or later), [LLVM 22 for Millet](../guide/c.md), and a C compiler
for RISC-V: clang with lld, or `make RISCV_CC=riscv-none-elf-gcc`. The numbers here are with the clang of LLVM 22.
The first run downloads and compiles the generator of the RISC-V core, which takes two minutes. `make dram` also needs Icarus
Verilog, and `make fit` needs yosys and Docker.
