# Building and testing the hardware

All commands on this page run in `hw/`.

| for | you need |
|---|---|
| the tests | Rust, Verilator 5 or later |
| `make test-page`, a part of `make test` | Node.js |
| `make ddr` | Icarus Verilog |
| the bitstream | yosys, and Docker for the `regymm/openxc7` image |
| `make load`, `make flash` | openFPGALoader |

## The quick way

```
make test                             # every program, on the core and in msim
make page PROG=../examples/miss.mil   # look at a run in the browser
make bit                              # make the bitstream
```

## From Verilog to the board

```mermaid
flowchart LR
    V["Verilog<br/>rtl/"] -->|yosys| N["netlist: which<br/>parts, which wires"]
    N -->|nextpnr| P["where each part<br/>is on the chip"]
    P -->|prjxray| B["bitstream"]
    V -.-|"make test<br/>make top"| T1(["tested"])
    N -.-|"make gls"| T2(["tested"])
    P -.-|"timing only"| T3(["estimated"])
```

All tools are open source. The programs are not part of the bitstream, so it has to be made
only once.

## The tests, step by step

Each step tests something closer to the real chip, and takes longer.

### 1. The core

```
make test                             # the next five
make test-core                        # every program
make test-low                         # again, all in the DRAM, with a tiny cache
make test-cache                       # 300,000 random accesses to the cache alone
make test-mon                         # good and bad packets for the monitor
make test-page                        # is the web page right about what it shows?

make fuzz                             # 300 random programs, on both cores (SEED=, N=)
make ddr                              # the cache with the real DRAM controller
```

`make test-core` runs all 60 programs from `examples/` and `hw/tests/` on the Verilog and
on `msim`. It compares the output, the exit code, and a line for each bundle with all 16
belt values, which of them are a NaR or a None, and the frame. For a fault, it compares
which one it was and where. In `make test-low`, the cache has only two lines, so every
program that uses memory often has to wait for it.

Two more things are checked on the way:

- `latency.mil` must not lose a clock to its division, `miss.mil` none to the DRAM, and
  `free_regs.mil` none to the search for free registers.
- In every clock, the registers that the core holds ready as free must really be free.
  Such a mistake would only show as a wrong value somewhere later.

The random programs of `make fuzz` do what nobody would write, and what the assembler
would refuse: results that land after a branch, a call or a return, operands that are
not there, faults on a path that was guessed wrong.

The tests in `make test` use a simple model of the DRAM. `make ddr` uses the real controller and Micron's
model of the chip, with fewer accesses.

### 2. The whole board

```
make top  PROG=../examples/fib.mil    # load it through the monitor, run it
make reload                           # two programs in a row
make pty                              # keep the board running, for mdb
```

The test plays the part of your computer, and touches only the pins of the board. `make
reload` checks that a program does not see what the one before it left in memory.
`io.mil` and `byteio.mil` read to the end of the input, which never comes here, so they run
only in step 1.

### 3. After synthesis

```
make gls  PROG=tests/alu.mil
make gls-quick                        # the eight programs that CI runs
make gls-all                          # all but io.mil, byteio.mil and fib.mil
```

yosys turns the Verilog into the parts that the chip has. This runs the result, to find
mistakes in that step. The DRAM controller and the clock generator are not included.

### 4. Place and route

```
make fit                              # how fast could it run?
```

There is no simulation after this step. nextpnr says how fast the result can run.

## The bitstream

```
make bit                              # 50 MHz
make bit CLKDIV=2                     # 25 MHz, if 50 turns out to be too fast
```

Synthesis takes about 45 seconds. Place and route takes about 12 minutes if Docker has to
emulate an x86 processor, and less otherwise. The first time, `make chipdb` builds a
database of the chip, which takes 5 minutes more.

nextpnr starts from random positions, so the result is a matter of luck. `make bit` starts
six at once, and takes the first one that is fast enough. If none is, it fails, and
`build/net/pnr.log` says why.

`nextpnr.patch` corrects two things in nextpnr-xilinx:

- It did not count the time of paths that begin or end at a block RAM, a multiplier, the
  DRAM's pins, or the buffer that can stop the core's clock.
- It wrote two settings of the clock generator as if it multiplied by 8. Here it
  multiplies by 25.

Two things are still not checked: hold times, and the wires to the DRAM chip. The
controller measures those on the board.

The DRAM controller, [UberDDR3](https://github.com/AngeloJacobo/UberDDR3), is downloaded and
not kept in this repository, because its license is GPL-3.0. A bitstream contains it. So if
you give one to others, that license applies to it.
