# Millet next to a RISC-V core

`make` compiles C programs for Millet and for VexiiRiscv, a RISC-V core for the same FPGA. It runs them in
simulations that are exact to the clock, and prints a table.

```
make                                      # all programs, about a minute and a half
make PROGS="crc32 copy" STATS=--stats     # two of them, and where the clocks went
```

The results, what exactly is compared, and what you need to run it:
[Compared with a RISC-V core](../docs/src/inside/riscv.md), in the book.
