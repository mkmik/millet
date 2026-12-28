# Millet next to a RISC-V core

How fast is Millet, compared with an ordinary processor of the same size on
the same board? `make` here answers that. It compiles C programs for both,
runs them in two simulations that are exact to the clock, and prints a table.

The other processor is [VexiiRiscv](https://github.com/SpinalHDL/VexiiRiscv),
one of the fastest open RISC-V cores for FPGAs. It is set up here to start two
instructions per clock, and it fits on the same FPGA.

```
make                                      # all programs, about a minute and a half
make PROGS="crc32 copy" STATS=--stats     # two of them, and where the clocks went
make RV=fast MHZ=56.4,52.5                # another RISC-V core, and other clocks than 50 MHz (first Millet's)
make dram                                 # is the simulated DRAM as slow as the real one?
make fit                                  # how large are the two boards, and how fast could they run?
```

You need Rust, Verilator ≥ 5, a JDK (17 or later), LLVM 22 for Millet
(`../cc/README.md`), and a C compiler for RISC-V: clang with lld, or
`make RISCV_CC=riscv-none-elf-gcc`. For the table below that was the clang of
LLVM 22, too. The first run
downloads and compiles the RISC-V core's generator, which takes two minutes.
`make dram` also needs Icarus Verilog, `make fit` needs yosys and Docker.

## What is compared

| | Millet | RISC-V |
|---|---|---|
| core | `hw/rtl/millet_core.v`: one bundle per clock, up to two calculations, one load or store and one branch | VexiiRiscv, RV64IM: up to two instructions per clock, in order |
| data cache | 16 KB, 1 way, lines of 64 bytes | 16 KB, 4 ways, lines of 64 bytes |
| code | in block RAM, 2048 bundles (32 KB) | in the DRAM, behind a cache of 16 KB |
| cache misses at the same time | 1, and the core goes on until it needs the data | 2 |
| data, heap, stack | in the DRAM | in the DRAM |
| DRAM | the board's: DDR3 at 312.5 MHz, controller at 78.1 MHz | the same |

What runs in the simulation is not a model of the cores. It is their Verilog,
the same that goes into the FPGA, so every clock is counted as it happens.
This is also true for the memory: `hw/sim/dram_ctrl.sv` runs the real
controller, which decides when each answer comes. Its clock stays at 78.1 MHz
if you change the cores' clocks. So a faster core waits more clocks for the
same DRAM, as it would on the board.

Every program is compiled four times, for each core with two compilers:

- **qbe**: cproc and qbe, which optimize little. qbe has its own part for RISC-V.
- **LLVM**: clang and LLVM with `-O2`, which optimize a lot. For Millet that is
  what `mcc` does without options; qbe is `mcc --qbe`.

For Millet, `mspec` makes the bundles both times. The C library is the same for
all four (`cc/lib/libc.c`).

Each file is compiled alone (`mcc --no-lto`). `mcc` normally optimizes the
whole program at once. Then LLVM finds out that nobody needs some of the
results, and leaves out the work: `depthconv` on the RISC-V core takes 906
clocks that way.

The programs are 13 of the 19 in [Embench](https://github.com/embench/embench-iot),
which are small and typical for such processors, the well-known CoreMark, and five
for the memory in `progs/`. Only the part that counts is measured. A mark in
the program's output starts and stops the count, without the setup before and
the check of the result after. Each program checks its own result, and
`run.py` also compares what the four versions print.

## Results

In clocks, with both cores at 50 MHz, which is what Millet's board runs at. The
last three columns are one time divided by another: how many times as fast
LLVM's code is as qbe's on Millet, and how many times as fast Millet is as the
RISC-V core. Above 1, Millet is faster.

Millet's columns were measured just before its core got a new way to find free registers.
Today's core takes 0.4% fewer clocks on average. The largest changes are 10% fewer for
`matmult-int` with LLVM and 2% more for `sglib-combined` with LLVM.

| program | Millet, qbe | Millet, LLVM | RISC-V, qbe | RISC-V, clang | LLVM's speed, qbe's = 1 | Millet's speed, RISC-V's = 1: both qbe | both LLVM |
|---|---:|---:|---:|---:|---:|---:|---:|
| aha-mont64 | 1,703,522 | 1,583,160 | 2,959,286 | 1,802,820 | 1.08 | 1.74 | 1.14 |
| crc32 | 3,897,261 | 3,835,430 | 5,057,586 | 3,312,177 | 1.02 | 1.30 | 0.86 |
| depthconv | 28,395,769 | 1,409,527 | 32,198,343 | 1,349,279 | 20.15 | 1.13 | 0.96 |
| edn | 4,855,693 | 3,349,654 | 7,828,422 | 2,736,177 | 1.45 | 1.61 | 0.82 |
| matmult-int | 4,790,000 | 971,096 | 7,072,852 | 1,177,763 | 4.93 | 1.48 | 1.21 |
| md5sum | 2,721,207 | 2,028,861 | 3,364,692 | 1,688,194 | 1.34 | 1.24 | 0.83 |
| nettle-aes | 3,492,669 | 2,614,876 | 7,684,164 | 2,480,070 | 1.34 | 2.20 | 0.95 |
| sglib-combined | 5,001,099 | 3,484,668 | 6,800,849 | 2,901,619 | 1.44 | 1.36 | 0.83 |
| slre | 4,726,124 | 3,665,060 | 7,165,549 | 2,642,663 | 1.29 | 1.52 | 0.72 |
| statemate | 2,415,874 | 1,978,077 | 4,549,452 | 1,745,517 | 1.22 | 1.88 | 0.88 |
| tarfind | 1,788,559 | 1,236,429 | 2,081,991 | 1,326,016 | 1.45 | 1.16 | 1.07 |
| ud | 5,523,111 | 3,671,815 | 6,139,462 | 2,483,623 | 1.50 | 1.11 | 0.68 |
| xgboost | 6,144,726 | 5,761,740 | 6,308,517 | 4,886,500 | 1.07 | 1.03 | 0.85 |
| coremark | 4,855,421 | 3,786,729 | 6,915,211 | 3,166,600 | 1.28 | 1.42 | 0.84 |
| copy | 2,061,186 | 1,633,844 | 2,871,247 | 1,198,820 | 1.26 | 1.39 | 0.73 |
| clash | 8,276,177 | 7,877,633 | 3,216,980 | 1,605,243 | 1.05 | 0.39 | 0.20 |
| chase | 428,080 | 428,135 | 466,009 | 375,014 | 1.00 | 1.09 | 0.88 |
| sort | 7,007,166 | 6,293,897 | 9,695,420 | 4,777,264 | 1.11 | 1.38 | 0.76 |
| sieve | 8,411,588 | 7,779,904 | 9,083,472 | 6,293,071 | 1.08 | 1.08 | 0.81 |
| geometric mean, Embench | | | | | 1.75 | 1.41 | 0.90 |
| geometric mean, the ones for memory | | | | | 1.10 | 0.97 | 0.60 |

What this says:

- **With qbe for both, Millet is faster**: by 41% on Embench and by 42% on
  CoreMark. It needs 1.74 times fewer bundles than the RISC-V core needs
  instructions, because one bundle does several things. The RISC-V core wins
  some of that back: it starts slightly more than one instruction per clock, and
  Millet slightly less than one bundle.
- **LLVM makes Millet 1.75 times as fast** on Embench. Most of that comes from two
  programs; the other eleven become 1.28 times as fast. The inner loop of
  `matmult-int` shows what LLVM does better: qbe computes the address of every
  array element from the start, with two multiplications, and writes the sum to
  memory and reads it back in every round. LLVM writes out all 20 rounds, needs
  no multiplication for the addresses, and writes the sum once. It also puts
  small functions into their callers. `depthconv` is the extreme: LLVM sees
  which parameters never change, and most of the work disappears.
- **With LLVM for both, Millet is 0.90 times as fast as the RISC-V core** on
  Embench, and faster on three of the 13 programs. The RISC-V core gains more from
  LLVM: 2.8 times. LLVM keeps many values in use at once, because that is good on a
  machine with 32 registers. A belt holds 16, and the rest have to go to the
  scratchpad and back. The main block of `nettle-aes` shows it: it takes 62
  bundles. In 54 of them the memory slot is busy, but only 20 of those are the
  program's own loads, the others are spills and fills.
- **Almost none of Millet's clocks go to the search for free registers.** The belt is
  made of registers, and every result needs a free one. A value that a loop needs all
  the time keeps its register, and the core has to look past it to find a free one.
  The core of this table looked at two registers per slot and clock, and lost under 1%
  this way, but 10% on `matmult-int` with LLVM, which keeps more values in use.
  Today's core takes one register number for a whole bundle and looks at four numbers
  per clock (t8y:/core/pipeline). It loses 0.15%, and `matmult-int` with LLVM
  takes 875,995 clocks.
- **The cache needs a second way.** `copy` and `clash` are the same program,
  with arrays of 125 and of 128 KB. With 128 KB, `a[i]`, `b[i]` and `c[i]` all
  belong in the same line of Millet's cache, so each of them throws out the
  one before. That costs a factor of four. The RISC-V core has room for four such lines.

To check that this last difference comes from the ways alone, `make RV=direct` gives
the RISC-V core a data cache with one way too. `clash` then takes it 8.6
million clocks, a little more than Millet.

`chase` follows a list through 256 KB, and every step has to wait for the DRAM. A step
takes 26 clocks on Millet. On the RISC-V core it takes 28 with qbe, and 23 with
clang.

### Size, and each at its own best clock

`make fit` puts both cores on the Alchitry Au's FPGA, with the DRAM controller and a
serial port, using the same open-source tools for both (yosys and nextpnr).
nextpnr starts from random positions, so the result depends on luck. Each core gets
five tries (`make fit SEEDS="1 2 3 4 5"`). A try only counts as the best one if the DRAM
controller reaches its 78.1 MHz, too.

| | LUTs | block RAM (of 50) | multipliers | clock, all tries | best |
|---|---:|---:|---:|---:|---:|
| Millet, as measured here | 26.1k | 43.5 | 14 | 43.0 to 56.4 MHz | 56.4 MHz |
| RISC-V, `dual`: the one in the table above | 19.1k | 43 | 16 | 35.5 to 44.5 MHz, once no result | 44.5 MHz |
| RISC-V, `fast`: about 16% more clocks, but a higher clock rate | 16.5k | 43 | 16 | 39.9 to 52.5 MHz | 52.5 MHz |

An XC7A35T is sold with 20,800 LUTs. Millet needs more, and only fits because the
chip really has 32,600 (`../hw/README.md`). The RISC-V cores fit either way, `dual` just so.

So 50 MHz for both, as in the table above, is a bit kind to `dual`. This is
Millet's speed with each core at its best clock, and the DRAM as slow as before:

| | `fast`, both qbe | `fast`, both LLVM | `dual`, both qbe | `dual`, both LLVM |
|---|---:|---:|---:|---:|
| | `RV=fast MHZ=56.4,52.5` | | `RV=dual MHZ=56.4,44.5` | |
| Embench | 1.69 | 1.12 | 1.78 | 1.13 |
| CoreMark | 1.75 | 1.11 | 1.81 | 1.06 |
| the ones for memory | 1.05 | 0.69 | 1.18 | 0.72 |

So on Embench and CoreMark, Millet is a little faster than either of them if each runs
as fast as it can. It takes more of the FPGA for that.

Take the clocks with care. Millet's 56.4 MHz are luck. Two versions of its core that
differ only in how they find free registers got less from five tries: the one before
reached 53.2 MHz, and today's reaches 49.1 to 51.9 MHz, with 24.5k LUTs. The search is
not what limits the clock in any of today's tries. At 51.9 MHz, Millet's numbers in the
last table would be up to 8% lower. With LLVM for both, it would then be only about as
fast as the RISC-V cores on Embench and CoreMark.

For the RISC-V cores, this table uses the times from before. Millet was written with
these tools at hand, and VexiiRiscv was not: its authors use Vivado, which makes most
designs much faster, and report 134 MHz for two instructions per clock without caches.
We have not tried either core in Vivado.

## Can the numbers be trusted?

- **The DRAM.** `make dram` sends 3000 random requests to `dram_ctrl.sv`, and to
  the complete design: the controller, Xilinx' I/O cells and Micron's
  model of a DDR3 chip. Every request is taken and answered at the same clock.
- **The RISC-V core.** The authors' own CoreMark program, as they compiled it
  (GCC, with options chosen for CoreMark), reaches 4.7 CoreMark/MHz in this
  setup. A note in their source says 4.8 for a core with these options. So the way
  it is connected here does not hold it back. With plain clang -O2, as in the table, it is 3.2.
- **Millet.** The core does the same as `msim` in every test (`make -C ../hw test`).
- Nothing in the simulations is random: the same programs always take the
  same clocks. But a change that only moves code to other addresses
  can make a few percent of difference, up to 7% here.

## What is not the same as on the board

- The board's Millet has its data in 32 KB of block RAM at address 0, and the
  DRAM at `0x10000000`. `mcc` cannot use the DRAM there yet. So the measured
  core has its DRAM at address 0 instead (`LOW=1` in `hw/sim/tb_core.sv`), and
  room for 2048 bundles instead of 1024. The Verilog is the same, with
  other parameters. The monitor cannot load programs into this one yet.
- Six programs of Embench are left out: three are longer than 2048 bundles,
  two need `math.h`, and one does not go through cproc.
- cproc does not know `volatile`, so it is removed for cproc. clang sees it.
- Neither core has run on a real board for this.
