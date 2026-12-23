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
port, which is where `sys write` and `sys read` go. Only `au.xdc` and
`rtl/au_top.v` know about the board.

## How it works

The ISA is defined one bundle at a time: every read sees the belt as it was
when the bundle started, and every drop happens at the end. The hardware keeps
that contract but spends as many clock cycles on each bundle as it needs —
about 26 on average. That trade is what makes it small: there is one ALU, one
memory port, and the belt shifts by one position per clock.

A bundle goes through these steps (`rtl/millet_core.v`):

1. **Fetch** the bundle. If it starts an EBB, cut the belt down to that EBB's
   arity.
2. **A0, A1, M**: read operands, compute, and add each result to a *pending
   list* along with the bundle it is due in. `mul` and `div` take 64 clocks
   (one bit per clock), and loads and stores move one byte per clock.
3. **F**: branch, call, return, `sys`, or `halt`.
4. **Retire**: walk the pending list in issue order and drop whatever is due
   now. Issue order is exactly the drop order PRD §3.1 asks for, so no
   sorting is needed. What is not due yet moves down to fill the gaps.
5. **Reshape**: `conform` / `rescue`, applied to the belt after the drops.
6. Exit, return, branch, or go on to the next bundle.

Nothing writes to the belt before step 4, so the reads in steps 2 and 3 see
the entry belt without keeping a copy of it.

**Calls.** A call saves the caller's belt, scratchpad-valid mask and
bookkeeping to a frame stack in block RAM, then runs the callee to completion
inside step 3, just as `msim` does. Each frame keeps its own bundle counter,
so the caller's in-flight results wait in the pending list while the callee
runs, and become due in the same caller bundle they would have without the
call (PRD §6.2). The callee's pending entries go above the caller's, and are
thrown away when it returns.

**Values** are 66 bits: 64 data bits plus a 2-bit tag (plain, None, NaR). A
NaR carries the same payload `msim` gives it — what failed, and in which
bundle — so a trace shows identical bits.

## Fit and speed

| resource | used | XC7A35T |
|---|---|---|
| LUTs | 8.2k | 20,800 |
| flip-flops | 2.9k | 41,600 |
| block RAM (36 Kb) | 34 | 50 |
| DSP | 0 | 90 |

The whole ISA is there, whatever program runs: synthesis cannot delete
logic for opcodes a program never uses, as it could when each bitstream held
one program (those builds took 3k–7.6k LUTs). The program memories are twice
as deep as a program can use: the lower half holds the monitor, the upper
half the program it loads. That costs block RAM, not LUTs.

The board has a 100 MHz oscillator, and the core runs at a quarter of it,
25 MHz. After routing, nextpnr puts the core at 55 MHz, so there is about
twice the needed margin. That is an estimate, not sign-off, and the design
has not run on a board yet. At roughly 26 clocks per bundle, 25 MHz is close
to a million bundles per second: `fib(20)` (175k bundles) takes about 0.2 s.

`CLKDIV=1` builds for 50 MHz instead, which leaves almost no margin.

## Differences from msim

These are size limits, not differences in meaning. A program that stays inside
them behaves exactly as it does in `msim`.

| | msim | hardware |
|---|---|---|
| memory | 2⁶⁴ bytes, sparse | 32 KB at address 0; a store or `sys read` above that faults (`F_MEM`) |
| call depth | 200,000 | 63 (`F_DEPTH`) |
| results in flight | unbounded | 511, all frames together (`F_PEND`) |
| code / EBBs / functions | unbounded | 1024 each (`mhex` refuses more) |
| `sys read` | one `read()` call | waits for the first byte, then takes only bytes that are already waiting |
| end of input | `sys read` returns 0, `getc` all ones | never comes: the serial port stays open |
| `sys 5`, `sys 6` | no monitor: 0, and a fault | the monitor's (`docs/ISA.md`); a program it runs faults on `sys 6` |
| faults | a message | a number (`F_*` in `millet_core.v`) and the bundle where it happened |

A memory page (4 KB) counts as backed when a `.data` section covers it or
something has been stored to it, just as in `msim`. Loads from other pages
produce a NaR. The first store to a page zeroes the page (4096 clocks), so
it reads as zero apart from what was stored, whatever ran before.

The pending list holds 511 entries shared by all frames, one for each result
that has not dropped yet. A result's entry is free again as soon as it drops,
so only results in flight at the same moment count, a caller's included.

## Building and testing

You need Rust, Verilator ≥ 5, yosys, and Docker. Docker runs the
`regymm/openxc7` image, which provides nextpnr-xilinx and prjxray.

From `hw/`:

```
make test                             # 1. core RTL vs msim, all 41 programs; the monitor's protocol
make top  PROG=../examples/fib.mil    # 2. the whole board design: load through the monitor, run, in RTL
make reload                           #    two programs in a row
make pty                              #    the board RTL on a pseudo-terminal, for mdb
make gls  PROG=tests/alu.mil          # 3. the same on the synthesized netlist
make gls-quick                        #    the same for the six programs CI runs
make gls-all                          #    every program but io.mil, byteio.mil and fib.mil
make bit                              # 4. place, route, bitstream (CLKDIV=1: 50 MHz)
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
   `hw/tests/` holds the inline programs from `millet-sim/tests/semantics.rs`
   plus ALU, memory, I/O and call-frame programs written for this.
2. **Board RTL** (`sim/tb_top.sv`) drives only the board's pins and plays
   the host: it sends the monitor the packets that load the program, waits
   for each reply, and runs the program. It compares what the program wrote
   with `msim`'s stdout, and the monitor's stop reply with `msim`'s exit
   status. The board has no end of input, so `io.mil` and `byteio.mil`,
   which read stdin to its end, run at level 1 only.
3. **Gate level** runs the same testbench on yosys' Xilinx netlist, with
   yosys' cell models. yosys' block RAM models are empty placeholders, so
   `sim/bram_models.v` supplies working ones for the configurations
   synthesis uses. This checks synthesis, including how the memories were
   mapped to block RAM. Like level 2 it sees only the serial output and the
   stop reply, not the belt, so `hw/tests/alu.mil` and `hw/tests/mem.mil`
   write every result they compute to stdout.
4. **Place and route** reports timing in `build/net/pnr.log`. nextpnr-xilinx
   writes no back-annotated netlist, so there is no timing simulation after
   routing.

Synthesis (about 30 s) and place and route (about 2 minutes) happen once,
not per program. `make chipdb` builds the nextpnr device database once (about
5 minutes) the first time it is needed. `millet-asm`'s `mhex` binary converts
an image into `prog.rsp`, the packets that load it through the monitor, and
into `$readmemh` files. The core testbench preloads a program from those
files; synthesis puts the monitor's into the block RAM's initial contents.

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
takes about a second, `fib.mil` 8 s, loading `tests/alu.mil` 12 s. A program
that never stops (one reading input until it ends) leaves the simulated board
busy, as on the real one: restart `make pty`, the simulated reset button.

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
`tests/alu.mil`, is 4.9 KB of packets.

### The monitor

`mon.mil` is 215 bundles of Millet assembly in 14 functions, and it keeps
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
| `10000` + 16 × *i* | bundle *i*: the A0, A1, M, F words, little-endian |
| `20000` + *i* | bundle *i*'s EBB byte: `0x20` + arity where an EBB starts |
| `30000` + 4 × *i* | EBB table entry *i* |
| `40000` + 4 × *i* | function table entry *i* |
| `50000` | the counts of bundles, EBBs and functions, and the entry bundle, 2 bytes each |
| `50008` | which RAM pages are in use, a bit each; 0 frees all of RAM |
| `60000` | the packet buffer, the monitor's own; `M` cannot write it |

A program the monitor runs sees only RAM, and only the monitor can write the
rest. Loading a program means: free RAM, write its `.data`, its code and its
tables, then `c` (`prog.rsp` is exactly that list of packets). The program
starts with a fresh belt. Memory is fresh as well: freed pages read as
unused, and a page zeroes itself the first time something is stored to it.
After the program stops, its memory stays as it was, so `m` can read it.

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
light while a program runs. The reset button stops a running program and
restarts the monitor; the program stays in memory until the next one is
loaded.
