# Millet in hardware

A Verilog implementation of the Millet core for the **Alchitry Au**
(XC7A35T-1FTG256C), built with the open-source openXC7 flow: yosys for
synthesis, nextpnr-xilinx for place and route, prjxray for the bitstream.

It runs the same images as `msim`, and it produces the same results: the same
output, the same exit status, and the same belt contents after every bundle.
The test suite checks all three.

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
   sorting is needed.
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
| LUTs | 3.1k–7.7k | 20,800 |
| flip-flops | 2.0k–2.7k | 41,600 |
| block RAM (36 Kb) | 21–23, plus up to 5 half-size (18 Kb) | 50 |
| DSP | 0 | 90 |

The numbers depend on the program. The program sits in block RAM as fixed
contents, so yosys removes logic for opcodes the program never uses and bits
that never change. The largest program here (`hw/tests/alu.mil`, which uses
every ALU operation) needs about a third of the LUTs. The XC7A100T is not
needed.

The board has a 100 MHz oscillator, and the core runs at a quarter of it,
25 MHz. After routing, nextpnr puts the 25 MHz builds of `hello`, `fib` and
`alu` at 59–65 MHz, so there is more than twice the needed margin. Those
figures are estimates, not sign-off, and the design has not run on a board
yet. At roughly 26 clocks per bundle, 25 MHz is close to a million bundles per
second: `fib(20)` (175k bundles) takes about 0.2 s.

`CLKDIV=1` builds for 50 MHz instead. The same three programs routed at
51–69 MHz there, so `alu` meets it only barely.

## Differences from msim

These are size limits, not differences in meaning. A program that stays inside
them behaves exactly as it does in `msim`.

| | msim | hardware |
|---|---|---|
| memory | 2⁶⁴ bytes, sparse | 32 KB at address 0; a store or `sys read` above that faults (`F_MEM`) |
| call depth | 200,000 | 63 (`F_DEPTH`) |
| code / EBBs / functions | unbounded | 1024 each (`mhex` refuses more) |
| `sys read` | one `read()` call | waits for the first byte, then takes only bytes that are already waiting |
| faults | a message | a number (`F_*` in `millet_core.v`) and the bundle where it happened |

A memory page (4 KB) counts as backed when a `.data` section covers it or
something has been stored to it, just as in `msim`. Loads from other pages
produce a NaR.

The pending list holds 511 entries shared by all frames. A frame's entries
are freed whenever it has nothing in flight, and E9 already guarantees that at
every branch. Running out (`F_PEND`) would need hundreds of results in flight
across nested calls at once.

## Building and testing

You need Rust, Verilator ≥ 5, yosys, and Docker. Docker runs the
`regymm/openxc7` image, which provides nextpnr-xilinx and prjxray.

From `hw/`:

```
make test                             # 1. core RTL vs msim, all 35 programs
make top  PROG=../examples/fib.mil    # 2. the whole board design, UART included, in RTL
make gls  PROG=tests/alu.mil          # 3. the synthesized netlist vs msim
make gls-quick                        #    the same for the five programs CI runs
make gls-all                          #    every program but io.mil and fib.mil
make bit  PROG=../examples/fib.mil    # 4. place, route, bitstream (CLKDIV=1: 50 MHz)
make load PROG=../examples/fib.mil    #    program the board over USB
```

The levels:

1. **Core RTL** (`sim/tb_core.sv`, `sim/run_tests.sh`) runs every program in
   `examples/` and `hw/tests/` on `msim` and on the RTL. It compares stdout,
   the exit status, and a line per executed bundle: cycle, frame, bundle,
   liveness before and after, the NaR and None masks, and all 16 belt values.
   `hw/tests/` holds the inline programs from `millet-sim/tests/semantics.rs`
   plus ALU, memory, I/O and call-frame programs written for this.
2. **Board RTL** (`sim/tb_top.sv`) drives only the board's pins. It decodes
   the UART and compares what comes out with `msim`'s stdout plus the status
   line (see below).
3. **Gate level** runs the same testbench on yosys' Xilinx netlist, with
   yosys' cell models. yosys' block RAM models are empty placeholders, so
   `sim/bram_models.v` supplies working ones for the configurations
   synthesis uses. This checks synthesis, including how the memories were
   mapped to block RAM. Like level 2 it sees only the serial output and the
   status line, not the belt, so `hw/tests/alu.mil` and `hw/tests/mem.mil`
   write every result they compute to stdout.
4. **Place and route** reports timing in `build/<prog>/pnr.log`. nextpnr-xilinx
   writes no back-annotated netlist, so there is no timing simulation after
   routing.

The program is stored in block RAM as initial contents, so everything from
synthesis onward is done separately for each program: about 25 s to
synthesize and about 1.5 minutes to place and route.
`make chipdb` builds the nextpnr device database once (about 5 minutes)
the first time it is needed. `millet-asm`'s `mhex` binary converts an image
into the `$readmemh` files the RTL loads.

## On the board

`sys write` to fd 1 or fd 2 goes out over the USB serial port at 115200 8N1,
and `sys read` from fd 0 reads from it. When the program stops, the board
sends a status line:

```
[exit 2a @0003]     exit code 0x2a, from bundle 3
[halt 00 @0005]
[fail 03 @0001]     fault 3 (F_POISON), in bundle 1
```

The LEDs show a running light while the program runs. Afterwards they show
the exit code, the fault number blinking, or all eight blinking after `halt`.
The reset button runs the program again, but memory keeps whatever the
previous run stored in it.
