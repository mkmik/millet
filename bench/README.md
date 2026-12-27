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
make RV=fast MHZ=53.2,52.5                # another RISC-V core, and other clocks than 50 MHz (first Millet's)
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

| program | Millet, qbe | Millet, LLVM | RISC-V, qbe | RISC-V, clang | LLVM's speed, qbe's = 1 | Millet's speed, RISC-V's = 1: both qbe | both LLVM |
|---|---:|---:|---:|---:|---:|---:|---:|
| aha-mont64 | 1,990,026 | 1,791,504 | 2,959,286 | 1,802,820 | 1.11 | 1.49 | 1.01 |
| crc32 | 4,009,341 | 3,980,327 | 5,057,586 | 3,312,177 | 1.01 | 1.26 | 0.83 |
| depthconv | 28,397,407 | 1,476,791 | 32,198,343 | 1,349,279 | 19.23 | 1.13 | 0.91 |
| edn | 5,306,943 | 3,382,395 | 7,828,422 | 2,736,177 | 1.57 | 1.48 | 0.81 |
| matmult-int | 5,303,652 | 1,098,514 | 7,072,852 | 1,177,763 | 4.83 | 1.33 | 1.07 |
| md5sum | 2,743,909 | 2,048,507 | 3,364,692 | 1,688,194 | 1.34 | 1.23 | 0.82 |
| nettle-aes | 3,867,231 | 2,850,740 | 7,684,164 | 2,480,070 | 1.36 | 1.99 | 0.87 |
| sglib-combined | 5,050,095 | 3,498,112 | 6,800,849 | 2,901,619 | 1.44 | 1.35 | 0.83 |
| slre | 4,729,039 | 3,665,060 | 7,165,549 | 2,642,663 | 1.29 | 1.52 | 0.72 |
| statemate | 2,434,078 | 1,978,077 | 4,549,452 | 1,745,517 | 1.23 | 1.87 | 0.88 |
| tarfind | 1,855,412 | 1,249,944 | 2,081,991 | 1,326,016 | 1.48 | 1.12 | 1.06 |
| ud | 5,582,107 | 3,675,624 | 6,139,462 | 2,483,623 | 1.52 | 1.10 | 0.68 |
| xgboost | 6,189,749 | 5,769,035 | 6,308,517 | 4,886,500 | 1.07 | 1.02 | 0.85 |
| coremark | 5,044,997 | 3,880,578 | 6,915,211 | 3,166,600 | 1.30 | 1.37 | 0.82 |
| copy | 2,122,774 | 1,657,322 | 2,871,247 | 1,198,820 | 1.28 | 1.35 | 0.72 |
| clash | 8,335,548 | 7,880,785 | 3,216,980 | 1,605,243 | 1.06 | 0.39 | 0.20 |
| chase | 428,080 | 428,087 | 466,009 | 375,014 | 1.00 | 1.09 | 0.88 |
| sort | 7,134,945 | 6,852,953 | 9,695,420 | 4,777,264 | 1.04 | 1.36 | 0.70 |
| sieve | 8,688,926 | 7,780,624 | 9,083,472 | 6,293,071 | 1.12 | 1.05 | 0.81 |
| geometric mean, Embench | | | | | 1.77 | 1.35 | 0.87 |
| geometric mean, the ones for memory | | | | | 1.10 | 0.96 | 0.59 |

What this says:

- **With qbe for both, Millet is faster**: by 35% on Embench and by 37% on
  CoreMark. It needs 1.74 times fewer bundles than the RISC-V core needs
  instructions, because one bundle does several things. The RISC-V core wins
  some of that back: it starts slightly more than one instruction per clock, and
  Millet slightly less than one bundle.
- **LLVM makes Millet 1.77 times as fast** on Embench. Most of that comes from two
  programs; the other eleven become 1.30 times as fast. The inner loop of
  `matmult-int` shows what LLVM does better: qbe computes the address of every
  array element from the start, with two multiplications, and writes the sum to
  memory and reads it back in every round. LLVM writes out all 20 rounds, needs
  no multiplication for the addresses, and writes the sum once. It also puts
  small functions into their callers. `depthconv` is the extreme: LLVM sees
  which parameters never change, and most of the work disappears.
- **With LLVM for both, Millet is 0.87 times as fast as the RISC-V core** on
  Embench, and faster on three of the 13 programs. The RISC-V core gains more from
  LLVM: 2.8 times. LLVM keeps many values in use at once, because that is good on a
  machine with 32 registers. A belt holds 16, and the rest have to go to the
  scratchpad and back. The main block of `nettle-aes` shows it: it takes 62
  bundles. In 54 of them the memory slot is busy, but only 20 of those are the
  program's own loads, the others are spills and fills.
- **4% of Millet's clocks go to the search for free registers.** The belt is made
  of registers, and every result needs a free one. The core looks at one
  register per slot and clock, round and round. A value that a loop needs all the
  time sits in one of them, and the core comes by and looks at it in vain. In
  `matmult-int` that is 20% of the clocks. Looking at two per clock would help
  (t8y:/core/pipeline).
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
| Millet, as measured here | 26.4k | 43.5 | 14 | 47.2 to 53.2 MHz | 53.2 MHz |
| RISC-V, `dual`: the one in the table above | 19.1k | 43 | 16 | 35.5 to 44.5 MHz, once no result | 44.5 MHz |
| RISC-V, `fast`: about 16% more clocks, but a higher clock rate | 16.5k | 43 | 16 | 39.9 to 52.5 MHz | 52.5 MHz |

An XC7A35T is sold with 20,800 LUTs. Millet needs more, and only fits because the
chip really has 32,600 (`../hw/README.md`). The RISC-V cores fit either way, `dual` just so.

So 50 MHz for both, as in the table above, is a bit kind to `dual`. This is
Millet's speed with each core at its best clock, and the DRAM as slow as before:

| | `fast`, both qbe | `fast`, both LLVM | `dual`, both qbe | `dual`, both LLVM |
|---|---:|---:|---:|---:|
| | `RV=fast MHZ=53.2,52.5` | | `RV=dual MHZ=53.2,44.5` | |
| Embench | 1.53 | 1.02 | 1.61 | 1.03 |
| CoreMark | 1.59 | 1.02 | 1.64 | 0.98 |
| the ones for memory | 0.99 | 0.65 | 1.11 | 0.68 |

So on Embench and CoreMark, Millet is about as fast as either of them if each runs
as fast as it can. It takes more of the FPGA for that.

Take the clocks with care. One line of Millet's core has changed since `make fit`
ran (`../hw/tests/return_call.mil` is why). Millet was written with these tools at hand, and
VexiiRiscv was not: its authors use Vivado, which makes most designs much faster, and
report 134 MHz for two instructions per clock without caches. We have not
tried either core in Vivado.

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
