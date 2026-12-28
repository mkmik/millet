# Millet in hardware

The processor in Verilog, for the Alchitry Au FPGA board. It runs the same programs as the
simulator, with the same results.

```
make test                             # compare it with msim, on every program
make page PROG=../examples/miss.mil   # see a run in the browser, clock by clock
make bit                              # make the bitstream
make flash                            # put it on the board
make run PROG=../examples/fib.mil PORT=/dev/cu.usbserial-XXXX2
```

The top of the [`Makefile`](Makefile) lists all commands. The rest is in the book:

- [Millet on an FPGA](../docs/src/board/overview.md): what is on the board
- [Running programs on the board](../docs/src/board/running.md), also on a simulated one
- [Building and testing the hardware](../docs/src/board/building.md)
- [The core](../docs/src/inside/core.md), [the memory](../docs/src/inside/memory.md) and
  [the monitor](../docs/src/inside/monitor.md): how they work
- [Size and speed](../docs/src/inside/size.md)

| directory | what |
|---|---|
| `rtl/` | the Verilog that goes into the FPGA |
| `sim/` | everything around it for the tests |
| `tests/` | programs that test one thing each |
| `mon.mil` | the monitor, the program that is always on the board |
