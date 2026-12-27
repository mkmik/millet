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

You need Rust, Verilator ≥ 5, a JDK (17 or later), and a C compiler for
RISC-V: clang with lld, or `make RISCV_CC=riscv-none-elf-gcc`. The first run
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

Every program is compiled three times:

- **Millet**: by `cc/mcc`, which is cproc, qbe and `mspec`.
- **RISC-V, same compiler**: by the same cproc and qbe. Only the last step is
  different, qbe's own part for RISC-V. This column compares the processors.
- **RISC-V, -O2**: by clang, which optimizes far better than qbe. This
  column compares all of it, processor and compiler.

The C library is the same for all three (`cc/lib/libc.c`).

The programs are 13 of the 19 in [Embench](https://github.com/embench/embench-iot),
which are small and typical for such processors, the well-known CoreMark, and five
for the memory in `progs/`. Only the part that counts is measured. A mark in
the program's output starts and stops the count, without the setup before and
the check of the result after. Each program checks its own result, and
`run.py` also compares what the three versions print.

## Results

Both at 50 MHz, which is what Millet's board runs at. The last two columns
are the RISC-V core's time divided by Millet's: above 1, Millet is faster.

| program | Millet | RISC-V, same compiler | RISC-V, -O2 | Millet's speed: same compiler | -O2 |
|---|---:|---:|---:|---:|---:|
| aha-mont64 | 2,140,601 | 2,965,408 | 1,802,820 | 1.39 | 0.84 |
| crc32 | 3,835,297 | 5,057,586 | 3,312,177 | 1.32 | 0.86 |
| depthconv | 30,713,310 | 33,142,407 | 1,349,279 | 1.08 | 0.04 |
| edn | 7,003,657 | 8,224,217 | 2,736,177 | 1.17 | 0.39 |
| matmult-int | 6,943,406 | 7,073,585 | 1,177,763 | 1.02 | 0.17 |
| md5sum | 3,931,865 | 3,430,708 | 1,688,194 | 0.87 | 0.43 |
| nettle-aes | 6,474,504 | 7,651,346 | 2,480,070 | 1.18 | 0.38 |
| sglib-combined | 5,738,058 | 6,784,747 | 2,901,619 | 1.18 | 0.51 |
| slre | 5,773,698 | 7,470,844 | 2,642,663 | 1.29 | 0.46 |
| statemate | 3,163,590 | 4,572,734 | 1,745,517 | 1.45 | 0.55 |
| tarfind | 1,958,503 | 2,091,738 | 1,326,016 | 1.07 | 0.68 |
| ud | 6,577,803 | 6,139,462 | 2,483,623 | 0.93 | 0.38 |
| xgboost | 7,371,067 | 6,276,502 | 4,886,500 | 0.85 | 0.66 |
| coremark | 6,635,634 | 6,892,961 | 3,166,600 | 1.04 | 0.48 |
| copy | 2,149,931 | 2,871,247 | 1,198,820 | 1.34 | 0.56 |
| clash | 8,387,629 | 3,216,980 | 1,605,243 | 0.38 | 0.19 |
| chase | 461,015 | 466,009 | 375,014 | 1.01 | 0.81 |
| sort | 10,510,938 | 9,695,420 | 4,777,264 | 0.92 | 0.45 |
| sieve | 9,445,769 | 9,083,472 | 6,293,071 | 0.96 | 0.67 |
| geometric mean, Embench | | | | 1.12 | 0.40 |
| geometric mean, the ones for memory | | | | 0.86 | 0.48 |

What this says:

- **With the same compiler, Millet is a little faster**: 12% on Embench, 4%
  on CoreMark. It needs 1.34 times fewer bundles than the RISC-V core
  needs instructions, because one bundle does several things. The RISC-V core
  wins some of that back: it starts slightly more than one instruction per
  clock, and Millet slightly less than one bundle.
- **The compiler is what is missing.** On Embench, clang's code for the RISC-V
  core is 2.8 times as fast as qbe's. The inner loop of `matmult-int` shows why:
  qbe computes the address of every array element from the start, with two
  multiplications, and writes the sum to memory and reads it back in every
  round. clang writes out all 20 rounds, needs no multiplication for the
  addresses, and writes the sum once. cproc and qbe also never put a small
  function into its caller, and clang does. `depthconv` is the
  extreme: clang sees which parameters never change, and most of the work
  disappears. As long as nothing does this for Millet, a RISC-V core with
  an ordinary compiler is about 2.5 times as fast on Embench.
- **The cache needs a second way.** `copy` and `clash` are the same program,
  with arrays of 125 and of 128 KB. With 128 KB, `a[i]`, `b[i]` and `c[i]` all
  belong in the same line of Millet's cache, so each of them throws out the
  one before. That costs a factor of four. The RISC-V core has room for four such lines.

To check that this last difference comes from the ways alone, `make RV=direct` gives
the RISC-V core a data cache with one way too. `clash` then takes it 8.6
million clocks, a little more than Millet.

`chase` follows a list through 256 KB, and every step has to wait for the DRAM. A step
takes 28 clocks on Millet and on the RISC-V core with the same compiler, and
23 with clang.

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

| | `fast`, same compiler | `fast`, -O2 | `dual`, same compiler | `dual`, -O2 |
|---|---:|---:|---:|---:|
| | `RV=fast MHZ=53.2,52.5` | | `RV=dual MHZ=53.2,44.5` | |
| Embench | 1.30 | 0.48 | 1.34 | 0.48 |
| CoreMark | 1.22 | 0.60 | 1.24 | 0.57 |
| the ones for memory | 0.89 | 0.53 | 1.00 | 0.56 |

Take the clocks with care. Millet was written with these tools at hand, and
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
