# Size and speed

## How much of the chip it takes

An FPGA has a fixed number of parts of each kind. **LUTs** are the small tables that make up all
logic. **Flip-flops** store one bit each.

| part | used | XC7A35T has |
|---|---:|---:|
| LUTs | 24,500 | 20,800 |
| flip-flops | 7,200 | 41,600 |
| block RAM (36 Kb) | 41.5 | 50 |
| multipliers | 14 | 90 |

This was measured before a branch could [list values](../reference/rules.md#reshaping-the-belt). Yosys, which
makes LUTs out of the Verilog, says that this added about 200 LUTs and no flip-flops. The clock was not
measured again, either.

These are more LUTs than the chip is sold with. It still fits. The XC7A35T is the same chip
inside as the XC7A50T, which has 32,600, and nextpnr uses all of them. AMD does not promise that
the extra ones work.

- About 5,000 LUTs are the DRAM controller and the cache. The rest is the core.
- About 3,400 are small memories, mostly registers. A core that starts four operations per clock
  reads many registers at once, and each read at the same time needs its own copy.
- The memory for programs is twice as large as a program can use. The other half is for the
  monitor.

## How fast the clock is

The core runs at 50 MHz, half of the board's 100.

nextpnr starts from random positions, so each try gives another result. With some starts the
result is too slow, and with some it never ends. With six starts, the core reached 45.7 to 51.5
MHz, and four of the six were good enough. So there is little to spare. If 50 MHz turns out to be too fast on a real
board, `make bit CLKDIV=2` makes it 25.

`make fit` tries this for a number of starts, and prints what each one reached.

## How fast programs are

| program | bundles | operations | clocks | clocks per bundle | time at 50 MHz |
|---|---:|---:|---:|---:|---:|
| `examples/fib.mil` | 65,727 | 153,287 | 127,169 | 1.93 | 2.5 ms |
| `examples/ilp/life.mil` | 39,914 | 116,116 | 43,246 | 1.08 | 0.9 ms |
| `examples/ilp/mandel.mil` | 584,955 | 1,784,357 | 591,102 | 1.01 | 11.8 ms |

`fib` is all calls, so it waits more often. `life` and `mandel` have enough to do for two ALUs.
They finish 2.7 and 3.0 operations per clock. Of these, 1.8 and 1.4 are the program's own.
The others are `rescue`, `spill` and `fill`, which keep values within reach.

These times do not count the serial port, which needs 87 µs for each character.

[The next page](riscv.md) compares Millet with another processor.
