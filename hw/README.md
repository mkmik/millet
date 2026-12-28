# Millet in hardware

A Verilog implementation of the Millet core for the **Alchitry Au**
(XC7A35T-1FTG256C), built with the open-source openXC7 flow: yosys for
synthesis, nextpnr-xilinx for place and route, prjxray for the bitstream.

It runs the same images as `msim`, and it produces the same results: the same
output, the same exit status, and the same belt contents after every bundle.
The test suite checks all three.

There is one bitstream for every program. The only program it holds is a
small monitor, `mon.mil`, written in Millet assembly. The monitor talks to
the host over the USB serial port with a subset of the GDB remote protocol.
The host uses it to write a program into the board's memory and run it
(`make run`); when the program stops, the monitor reports how and waits for
the next one.

## Why the Alchitry Au

Both boards carry the same FPGA, so the core fits either one equally well.
The Au won on tooling: `openFPGALoader` knows it by name (`-b alchitry_au`),
its pinout is published, and the USB cable that programs it is also a serial
port, which is where `sys write` and `sys read` go. It also has 256 MB of
DDR3 DRAM. Only `au.xdc` and `rtl/au_top.v` know about the board.

## How it works

The core (`rtl/millet_core.v`) is a pipeline. It starts a new bundle every
clock, and all four slots of a bundle run at the same time: two ALUs, one
memory unit, and the branch unit. A bundle passes through six stages, one
clock each, with up to six bundles inside at once:

1. **F, fetch.** Read the bundle, and predict where the next one is.
2. **D, decode.** Work out which value each belt position stands for, and
   what the belt looks like after this bundle.
3. **R, read.** Read the operands.
4. **X, execute.** Both ALUs compute, and the memory address is added up. The
   operands of stores, spills and slot F are read here.
5. **Y, memory.** Loads read, stores write, faults stop the program. A branch
   finds out whether it was predicted right.
6. **Z, write.** Results go to the registers.

**No scheduling hardware.** A processor that finds parallel instructions by
itself needs hardware to compare them all with each other, to rename
registers and to put results back in order. Millet does not need any of that.
The bundle says which operations run together, and the ISA says how many
bundles later each result lands. The core only has to have each result ready
by then. An ALU result is ready for the next bundle: it goes from one ALU
straight to the input of either ALU, without waiting to be written first.

**One bundle, several steps.** The operations of a bundle can use each other's
results (*phases*, `docs/ISA.md`): first the constants, then the ALUs, then the
store, the spill and slot F. The clock does not have to be slower for this,
because the steps are in different stages. The core has a bundle's constants
at decode, before the ALUs need them. The store and the branch read their
operands one stage after the ALUs did, and get the ALU's result straight from
its output. Only one thing does not fit: a store's *address* is added up in
stage X, so it cannot use a result that lands in the same bundle in time. The
same goes for a value that a call or return copies. The core then handles the
bundle in two steps, which costs a clock.

**Slow operations run in the background.** A load, a `fill` and a `mul` take 3
clocks, a division takes 17 to 41, and a load of something only the DRAM has
takes about 25 or more. None of them stops the pipeline: a new bundle starts in the
next clock. The core keeps the register name each result will go to and the
number of bundles until it lands. The programmer (or `mspec`) fills those
bundles with other work. `../examples/latency.mil` does, and loses no clock to
its division; `../examples/miss.mil` loses none to its loads from the DRAM.

**The belt holds names, not values.** Values stay in three groups of 64
registers, one group for each slot that makes results (A0, A1, M). The belt
is 16 short register numbers. When a result drops, the numbers move by one
position; the 64-bit values stay where they are. `conform` and `rescue`
reorder the numbers. All of this happens in stage D, in one clock, for up to
six drops.

**Finding a free register.** A bundle takes one register number for all its
results. If A0 and M both make one, they go into, say, register 12 of their own
group. Such a number is called a *row* here. A row is free when no name on the
belt and no result in flight has its number, whatever the group. This leaves
registers empty when a bundle makes only one result, but the core has to find
one free number per bundle, not three.

The core does not keep a list of the free rows. It looks at up to four rows per clock,
and keeps up to two free ones in reserve for the next bundles. The numbers of four
neighbours differ in the last two bits only. So the core compares each name once, and
that tells it which of the four are in use. The search goes round and round in the rows
the frame already has, at first 8. At the end of a round the frame gets four more, up to
32, if a bundle had to wait in this round or the search found fewer than three.

**Calls.** Each frame has its own rows, in groups of four. A call puts the 16 names
and the list of results in flight in a small memory, in one clock, and gives
the callee the rows after the caller's. A return takes the caller's
names back. Arguments and results are copied by the A slots the call or
return bundle leaves empty. When the registers run out, the oldest frame's
values move to block RAM (a *spill*), and come back when a return reaches
that frame.

**Branches.** Fetch guesses which way a conditional branch goes from what it
did before (1024 two-bit counters, chosen by the address and the last eight
branches). A wrong guess costs 5 clocks. It was 4 before a branch could use a
result of its own bundle: the branch now looks at its condition one stage later.
A right guess, a jump, a call and a return cost none.

**Clocks in which no bundle starts:**

| reason | clocks |
|---|---|
| a branch was guessed wrong | 5 |
| a call or return has more to copy than its bundle has empty A slots | 1 or 2 |
| the address of a store, or what a call or return copies, is a result that lands in the same bundle | 1 |
| a return right behind a call | 1 or 2 |
| two or more old results (loads of delay 4 and up, divisions) land in one bundle | 1, and 2 for each one more; with a `retire` 2 on top |
| `retire` drops Nones, in the first passes of an overlapped loop | 2, and 1 for each None |
| a division was given too few bundles, or another one starts before it is done | what is missing, up to 37 for one division |
| a load from the DRAM was given too few bundles (see *Memory*) | what is missing, about 25 for a delay under 8 |
| a division or a load from the DRAM is done, but every bundle writes a result of its slot | 1 |
| no free row is found in time: the search met only rows in use for two clocks, and every bundle makes a result | 1; the frame gets more rows then, so in a loop this gets rare |
| `bri`, `calli` | 6 |
| `sys`, a return with three values, and returning to a frame that was spilled | until the pipeline is empty, then a few steps |

`make test` prints how many clocks each program took, and
`build/tests/<program>/hw.stats` says what they went to. `make page` shows it,
clock by clock.

**Division** does two bits per clock beside the pipeline, one at a time, and
skips leading zeros. The quotient and remainder of the same two numbers, in
one bundle, are one division. Give them delays one apart, so that they do not
land in the same bundle.

The program says in how many bundles the result lands. With at least this many
there is no wait:

| dividend | delay |
|---|---|
| up to 8 bits | 18 |
| up to 24 bits | 25 |
| any | 41 |

The result is written when a bundle leaves the division's ALU slot empty. If
none does, the core leaves one clock free for it, and the numbers above are up
to 4 higher. With too short a delay the result is still right, but the bundle it
lands in waits until the divider is done. That is the best a program can do if
it needs the quotient at once: a short delay takes fewer `nop`s than a long one.

**Values** are 66 bits: 64 data bits plus a 2-bit tag (plain, None, NaR). A
NaR carries the same payload `msim` gives it — what failed, and in which
bundle — so a trace shows identical bits.

## Memory

A program has two memories:

| address | what | a load or store takes |
|---|---|---|
| `0` – `7fff` | 32 KB of block RAM, inside the FPGA | no extra clocks |
| `10000000` – `1fffffff` | 256 MB of DRAM, the DDR3 chip on the board | no extra clocks if the cache has it, else about 25 clocks or more, in the background |

**How long a delay to give a load from the DRAM.** With at least this many
bundles, a load on its own does not make anything wait:

| the load | delay |
|---|---|
| the cache has it | 3 |
| it crosses from one 64-byte line to the next, and the cache has both | 13 |
| the cache does not have it | 30, and up to 50 if the DRAM is just being refreshed |

The last row is measured with the real controller and Micron's model of the
chip. The simpler model that most tests use is a little slower and needs 34.
If every bundle writes a result of the M slot, a load that was put off may need
up to 4 more, because it waits for a free clock to write its own.

Loads are done in order, so one that waits for the DRAM holds up those behind
it that are put off too. A second line takes about 25 clocks more. Eight loads
with a delay over 3 fit in a frame at a time.

The bundles of a function the program calls meanwhile do not count, so a load
can have a delay of 8 and still have hundreds of clocks: `../examples/miss.mil`
does that. If a load is late, the bundle it lands in waits for it, and nothing
before that bundle does. A delay under 8 is too short to wait that way. Such a load
stops the whole core until it is done, if the cache does not have it at once.

Stores never make the core wait, unless 15 accesses are waiting already.

The DRAM needs no setup and no new instructions: loads, stores, `.data`,
`sys read` and `sys write` all work there.

```
.data 0x10000000
.ascii "this is in the DRAM\n"
```

**The controller.** A DDR3 chip needs a controller that sends its commands at
the right times, refreshes it, and measures the delay of each wire after
power-on. Vivado comes with one, but only Vivado can build it. This design
uses [UberDDR3](https://github.com/AngeloJacobo/UberDDR3), which is open
source and which openXC7 can build. The DRAM runs at 312.5 MHz, and
the controller at 78.1 MHz. `make` downloads a fixed version of it into
`build/`, and changes one number in it: it would refresh the DRAM every
8.2 µs, and the chip wants 7.8. (That is up to 85 °C; a hotter chip
needs twice as many refreshes, which this design does not do.) The controller is not kept in this repository because its license is
GPL-3.0; a bitstream you give to others contains it, so that license applies
to it.

**The cache** (`rtl/dcache.v`) sits between the core and the controller. It
holds 16 KB: 256 lines of 64 bytes. An address can be in one line only, the
one bits 13–6 of it name. A store changes the line in the cache, and the DRAM
gets it when another address needs that line.

**Waiting.** What the cache does not have goes into a queue of 16 accesses,
and the core goes on. The cache works through the queue in order, so a load
still reads what memory held when it was issued. When a load is done, its
result goes into its register in a clock in which the core writes none of that
group. The core keeps one bit per register that says its value is still to
come, and looks at it only in the bundle the load lands in. While a line is on
its way, loads of other lines the cache has are still done at once, if no store
is waiting.

Some accesses cannot be put off: a load with a delay under 8, one of `sys`,
and any access when the queue is full. For these the cache stops the core's
clock until they are done, so the core needs no logic for them. The serial
port and the LEDs are on a clock that never stops.

**Fresh pages.** As in `msim`, a page nobody stored to gives a NaR, and the
rest of a page reads as zero after the first store to it. The cache keeps one
bit per 4 KB page for this. The first store to a page writes zeros to that
page in the DRAM. That takes about 4 µs, but the core only waits for it when it
needs the DRAM again before it is done. Loading a program clears the bits, not
the 256 MB.

After power-on the controller sets the DRAM up and tests it. The outer
two LEDs are lit until that is done. The monitor and programs that do not use
the DRAM run meanwhile; an access to the DRAM waits. If these LEDs never go
off, the DRAM did not come up. The reset button works even then.

## Fit and speed

| resource | used | XC7A35T |
|---|---|---|
| LUTs | 24.5k | 20,800 |
| flip-flops | 7.2k | 41,600 |
| block RAM (36 Kb) | 41.5 | 50 |
| DSP | 14 | 90 |

The DRAM's controller and cache are about 5k of the LUTs, and the core is the
rest. That is more LUTs than the XC7A35T is sold with. It still goes on the
board: the XC7A35T is the same silicon
as the XC7A50T (32,600 LUTs), and nextpnr uses all of it. AMD does not
promise that the extra part works in a chip sold as an XC7A35T.

About 3.4k of the LUTs are small memories, mostly the registers: a pipeline
that starts four operations per clock reads many of them at once, and each
value read at once needs a copy of its own.

The whole ISA is there, whatever program runs. The program memories are twice
as deep as a program can use: the lower half holds the monitor, the upper
half the program it loads. That costs block RAM, not LUTs.

The board has a 100 MHz oscillator, and the core runs at half of it, 50 MHz.
nextpnr's result depends on the random positions it starts from: with some
starts the same netlist is too slow, and with some routing never ends. `make
bit` starts six at once and takes the first in which the core reaches 50 MHz
and the DRAM controller its 78.1 MHz. With `make fit`, the core reached 45.7 to
51.5 MHz with six starts. Four of the six were good enough for both clocks, so
the margin is small. These are nextpnr's estimates, and the
design has not run on a board yet. If it misbehaves there,
`make bit CLKDIV=2` builds the core for 25 MHz.

| program | bundles | operations | clocks | time at 50 MHz |
|---|---|---|---|---|
| `examples/fib.mil` (recursive calls) | 65,727 | 153,291 | 127,169 | 2.5 ms |
| `examples/ilp/life.mil` | 40,910 | 118,947 | 44,210 | 0.9 ms |
| `examples/ilp/mandel.mil` | 584,597 | 1,796,313 | 590,741 | 11.8 ms |

`life` and `mandel` have enough to do for two ALUs, and finish 2.7 and 3.0
operations per clock. 1.8 and 1.4 of them are the program's own. The others,
`rescue`, `spill` and `fill`, keep its values within reach. The times leave out
the serial port, which sends a character in 87 µs.

`bench/README.md` compares Millet's speed on C programs with a RISC-V core on the
same FPGA and the same DRAM.

`make fit` shows how fast the core could run: it places and routes the board once per
seed, asks for more than it can get, and prints the clock that each seed
reached. `make bit` stops at the first seed that is good enough.

## Differences from msim

These are size limits, not differences in meaning. A program that stays inside
them behaves exactly as it does in `msim`.

| | msim | hardware |
|---|---|---|
| memory | 2⁶⁴ bytes, sparse | 32 KB at address 0 and 256 MB at `0x10000000`; a store or `sys read` anywhere else faults (`F_MEM`) |
| call depth | 200,000 | 63, and 2048 values in the frames that were spilled (`F_DEPTH`) |
| code / EBBs / functions | unbounded | 1024 each (`mhex` refuses more) |
| `sys read` | one `read()` call | waits for the first byte, then takes only bytes that are already waiting |
| end of input | `sys read` returns 0, `getc` all ones | never comes: the serial port stays open |
| `sys 5`, `sys 6` | no monitor: 0, and a fault | the monitor's (`docs/ISA.md`); a program it runs faults on `sys 6` |
| faults | a message | a number (`F_*` in `millet_core.v`) and the bundle where it happened |

A memory page (4 KB) counts as backed when a `.data` section covers it or
something has been stored to it, just as in `msim`. Loads from other pages
produce a NaR. Loading a program zeroes all of the block RAM first (4096
clocks) and marks all of the DRAM as unused, so a page reads as zero apart from
what was stored, whatever ran before.

## Building and testing

You need Rust, Verilator ≥ 5, yosys, and Docker. Docker runs the
`regymm/openxc7` image, which provides nextpnr-xilinx and prjxray. `make ddr`
also needs Icarus Verilog, and `make load` and `make flash` need openFPGALoader.

From `hw/`:

```
make test                             # 1. core RTL vs msim, all 58 programs; the cache; the monitor's protocol
make page PROG=../examples/miss.mil   #    open a web page that shows the run clock by clock (LOW=1: with the small cache)
make fuzz                             #    the same on 300 random programs (SEED=, N=)
make ddr                              #    the cache and the DRAM controller on a model of the DDR3 chip
make top  PROG=../examples/fib.mil    # 2. the whole board design: load through the monitor, run, in RTL
make reload                           #    two programs in a row
make pty                              #    the board RTL on a pseudo-terminal, for mdb
make gls  PROG=tests/alu.mil          # 3. the same on the synthesized netlist
make gls-quick                        #    the same for the eight programs CI runs
make gls-all                          #    every program but io.mil, byteio.mil and fib.mil
make bit                              # 4. place, route, bitstream (CLKDIV=2: 25 MHz)
make fit                              #    place and route only: how fast could the core run?
make flash                            #    write it to the board's flash (`make load`: until power-off)
make run  PROG=../examples/fib.mil PORT=/dev/cu.usbserial-XXXX2
```

The levels:

1. **Core RTL** (`sim/tb_core.sv`, `sim/run_tests.sh`) runs every program in
   `examples/` and `hw/tests/` on `msim` and on the RTL. It compares stdout,
   the exit status, and a line per executed bundle: cycle, frame, bundle,
   liveness before and after, the NaR and None masks, and all 16 belt values.
   For a fault it also compares which one it was and in which bundle.
   `sim/test_mon.py` then sends the monitor good and bad packets on `msim` and
   checks its exact replies.
   All of this runs twice. The second time (`make test-low`) every address is
   in the DRAM, behind a cache of only two lines, so that every program that
   uses memory waits for it often. `sim/dram_model.sv` stands in for the controller and the chip.
   `bench/` measures times with the same testbench, but with the board's cache and with
   `sim/dram_ctrl.sv`, which runs the real controller.
   `make test-cache` (`sim/tb_ddr.sv`) makes 300,000 random accesses to the
   cache alone, with resets and freed memory in between, and compares every
   load with what was stored. It does so with a cache of four lines and with one
   of 256, as on the board. Half of the loads may be put off.
   Two examples are also there to show that slow operations cost nothing, so
   the test fails if `latency.mil` loses a clock to its division or `miss.mil`
   one to the DRAM, or `free_regs.mil` one because it finds no free register.
   In every clock the testbench also checks that nothing names a row in reserve,
   and that it is not an older frame's (`sim/trace.sv`). A mistake there would give wrong values and no other sign.
   `make fuzz` (`sim/fuzz.py`) makes the same comparison on random programs.
   They do what the assembler would refuse, or what nobody would write:
   results that land after a branch, a call or a return, operands that are not
   there, faults on paths that were guessed wrong, and every way for the
   operations of a bundle to use each other's results. Four in ten also follow
   addresses through the DRAM.
   `hw/tests/` holds the inline programs from `millet-sim/tests/semantics.rs`
   plus ALU, memory, I/O and call-frame programs written for this.
   `make page` lets the core write down what it does in every clock
   (`+clocks=`, described in `sim/trace.sv`), and `mview` shows it as a web page
   (`sim/run_page.sh`).
   The page works out by itself where each value came from, what is in memory and
   which lines the cache has. `make test-page` checks that against both traces, for a
   few programs on both cores. It needs Node.js.
   `make ddr` checks what that model leaves out: the same accesses, far fewer,
   go through the cache and the real controller to Micron's model of a DDR3
   chip.
2. **Board RTL** (`sim/tb_top.sv`) drives only the board's pins and plays
   the host: it sends the monitor the packets that load the program, waits
   for each reply, and runs the program. It compares what the program wrote
   with `msim`'s stdout, and the monitor's stop reply with `msim`'s exit
   status. The board has no end of input, so `io.mil` and `byteio.mil`,
   which read stdin to its end, run at level 1 only.
3. **Gate level** runs the same testbench on yosys' Xilinx netlist, with
   yosys' cell models. yosys' block RAM models are empty placeholders, so
   `sim/bram_models.v` supplies working ones for the configurations
   synthesis uses. The netlist is made of `board.v`, so the DRAM controller and
   the clocks are not in it. Its serial port runs at 1.5 Mbaud instead of
   115200, or most of the time would go into waiting for it. This checks synthesis, including how the memories were
   mapped to block RAM. Like level 2 it sees only the serial output and the
   stop reply, not the belt, so `hw/tests/alu.mil` and `hw/tests/mem.mil`
   write every result they compute to stdout.
4. **Place and route** (`pnr.sh`) runs once for each of `SEEDS`, all at the
   same time, and takes the first result that reaches the clock.
   `build/net/pnr.log` has its timing; the build fails if none gets there.
   nextpnr-xilinx itself only checks the time from one flip-flop to the next.
   It says nothing about paths that begin or end at a block RAM, a multiplier,
   the DRAM's I/O cells, or the buffer that stops the core's clock.
   `nextpnr.patch` adds the times of those. It also corrects two settings of the
   clock generator (PLL), which nextpnr-xilinx always writes as if the PLL
   multiplied by 8; here it multiplies by 25. `make bit` builds a nextpnr with
   the patch first (20 s). Still not checked: hold times, and the wires to the DRAM
   chip, whose delays the controller measures on the board. There is no timing
   simulation after routing.

Synthesis (about 45 s) and place and route (12 minutes in a Docker that
emulates x86, less without) happen once, not per program. `make chipdb` builds
the nextpnr device database once (about 5 minutes) the first time it is needed.
`millet-asm`'s `mhex` binary converts an image into `prog.rsp`, the packets
that load it through the monitor, and into `$readmemh` files. The core
testbench preloads a program from those files; synthesis puts the monitor's
into the block RAM's initial contents.

`make reload` runs two programs one after the other on the board RTL. The
second must see memory as `msim` would, not what the first one stored.

`make pty` runs the board RTL with its serial port on a pseudo-terminal
(`sim/pty.cpp`) until Ctrl-C, and prints the port's path. `mdb` then runs
programs on it as it would on the board, one after another:

```
make pty                                   # tb_top: the board's serial port is /dev/ttys012
../target/release/mdb ../examples/fib.mil /dev/ttys012
```

`just run-sim examples/fib.mil [more.mil …]` (the `justfile` at the top of
the repository) does both: it starts the simulated board, runs each program
on it with `mdb`, stops the board, and exits with the last program's exit
code.

It is the real monitor and core at 115200 baud, so it is slow: `hello.mil`
takes about 2 s, `fib.mil` 8 s, loading and running `tests/alu.mil` 27 s. A
program that never stops (one reading input until it ends) leaves the
simulated board busy, as on the real one: restart `make pty`, the simulated
reset button.

## On the board

Put the bitstream on the board once, then run programs over the serial port:

```
make flash                                         # or `make load`: gone at power-off
make run PROG=../examples/fib.mil PORT=/dev/cu.usbserial-XXXX2
```

`mdb` (`millet-asm/src/bin/mdb.rs`) is the board's debugger. So far it only
loads and runs: it turns the program into the same packets `mhex` writes,
sends them to the monitor, prints what the program writes, and exits with the
program's exit code. A halt or a fault is printed
on stderr, with exit status 1. Standard input goes to the program; the board
holds 63 bytes the program has not read yet. `mdb` sets the port up with
`stty`, so it runs on macOS and Linux. Loading takes under a second at 115200
baud: each byte travels as two hex digits, and the largest program here,
`tests/alu.mil`, is 5.7 KB of packets.

### The monitor

`mon.mil` is 213 bundles of Millet assembly in 14 functions, and it keeps
nothing in RAM: its state lives on the belt, and a packet's bytes wait in a
256-byte buffer of their own until its checksum is known to be good. A packet
that arrived damaged changes nothing. It reads and writes the serial port one
byte at a time through the belt (`sys 3` and `sys 4`, which any program may
use). A packet looks like `$M1000,2:abcd#30`: a body between `$` and `#`,
then the sum of the body's bytes mod 256 in hex. The monitor answers `+` if
the sum matches and `-` if not (the host sends the packet again), then
replies:

| packet | does | reply |
|---|---|---|
| `m1000,10` | read 16 bytes at 0x1000 | their hex, or `E01` if the first is unreadable |
| `M1000,2:abcd` | write 2 bytes at 0x1000, 256 at most | `OK`, or `E01` and nothing written if they do not fit there or are not 2 bytes |
| `c` | run the loaded program | when it stops: `W2a;pc:0003` (exit code 0x2a, in bundle 3), `X03;pc:0001` (fault 3), `X00;...` (halt) |
| anything else | nothing | an empty packet |

Everything is in one address space, all of it written with `M`:

| address | what |
|---|---|
| `0` – `7fff` | RAM |
| `10000000` – `1fffffff` | DRAM |
| `10000` + 16 × *i* | bundle *i*: the A0, A1, M, F words, little-endian |
| `20000` + 4 × *i* | bundle *i*'s link word: where its branch or call goes, and the arity if an EBB starts there (`link` in `millet-asm/src/board.rs`) |
| `30000` + 4 × *i* | EBB table entry *i* |
| `40000` + 4 × *i* | function table entry *i* |
| `50000` | the counts of bundles, EBBs and functions, and the entry bundle, 2 bytes each |
| `50008` | which RAM pages are in use, a bit each; 0 also zeroes the RAM and frees the DRAM, another number does not |
| `60000` | the packet buffer, the monitor's own; `M` cannot write it |

A program the monitor runs sees only RAM and DRAM, and only the monitor can write the
rest. Loading a program means: free RAM and DRAM, write its `.data`, its code and its
tables, then `c` (`prog.rsp` is exactly that list of packets). The program
starts with a fresh belt. Memory is fresh as well: freeing RAM zeroes all of
it and marks every page of both as unused. After the program stops, its memory stays
as it was, so `m` can read it.

While the program runs, the serial port is the program's: what it writes
goes to the host, and what the host sends is its stdin. The board holds up to
63 bytes the program has not read yet; what it never reads, the monitor gets
when the program stops. The monitor writes nothing of its own until then.

A program can write any bytes, also ones that look like the monitor's report.
So the board sends a program's `$` and `}` the way GDB escapes them: as `}`
and then the byte with bit 5 flipped (`}` `04` and `}` `5d`). A plain `$` is
always the monitor's. `mdb` undoes this; a terminal program shows it as it is.

The protocol is GDB's (packets, checksums, `+`/`-`, `m`, `M`, `c`, `W`, `X`),
but `gdb` itself cannot drive it: there is no Millet target for it, and the
stop reply adds the bundle number.

The LEDs blink the middle two while the monitor waits, and show a running
light while a program runs. The outer two are lit while the DRAM is not up
yet. The reset button stops a running program and
restarts the monitor; the program stays in memory until the next one is
loaded.
