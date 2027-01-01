# Millet on an FPGA

**In short:** `hw/` has the processor as hardware. It runs the same programs as the
simulator, with the same results.

An **FPGA** is a chip that can be turned into any digital circuit by loading a file into
it, the **bitstream**. The circuit here is written in Verilog, a language for hardware. The
board is the **Alchitry Au**, with a Xilinx XC7A35T.

> The design has not run on a real board yet. All that is said here was checked in
> simulation, and the clock speed is what the tools estimate.

## What is on the board

```mermaid
flowchart LR
    PC["your computer<br/>mdb"] <-->|"USB, serial port"| UART["serial port"]
    subgraph FPGA
        UART <--> CORE["the core"]
        CORE <--> RAM["block RAM<br/>32 KB, fast"]
        CORE <--> CACHE["cache<br/>32 KB"]
        CACHE <--> CTRL["DRAM controller"]
    end
    CTRL <--> DRAM["DRAM chip<br/>256 MB"]
```

- **The core** runs the bundles, at 50 MHz.
- **The block RAM** is small memory inside the FPGA. It never makes the core wait.
- **The DRAM** is a chip next to it. It is large and slow. The **cache** keeps copies of
  what was used last.
- **The serial port** is how programs get in, and what they print gets out.

One small program is always there, the **monitor**. It waits for a program from your
computer, starts it, and reports how it ended. So there is one bitstream for all
programs.

## Does it do the same as the simulator?

The tests run every program on both. They compare what it prints, how it ends, and the
whole belt after every single bundle.

What is different are the limits. A program that stays within them cannot tell:

| | simulator | board |
|---|---|---|
| memory | any address | 32 KB at address 0, and 256 MB at `0x10000000` |
| calls | 200,000 deep | 63 deep, and 2048 values in the frames that had to be saved |
| program | any size | 1024 bundles, 1024 blocks, 1024 functions |
| `sys 2` (read) | asks the system once | waits for the first byte, then takes those that are already there |
| end of the input | `sys 2` returns 0, `sys 3` all ones | never comes: the serial port stays open |
| `sys 5`, `sys 6` | 0, and a fault | only for [the monitor](../inside/monitor.md) |
| a fault | a sentence | a number, and the bundle |

A store or a `sys 2` to an address outside of both memories is a fault. A load from there
makes a NaR, as in the simulator.

## Why this board

`openFPGALoader`, the program that loads bitstreams, knows it by name. Its pins are
published. The USB cable that loads it is also its serial port. And it has the DRAM. Only
two files know about the board: `au.xdc` and `rtl/au_top.v`.

Next: [Running programs on the board](running.md).
