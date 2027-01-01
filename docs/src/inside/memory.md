# The memory

**In short:** there is a small fast memory inside the FPGA and a large slow one next to it.
A cache keeps copies of what was used last. A load that has to wait for the slow one does so in the
background.

## Two memories

| address | what | a load or store takes |
|---|---|---|
| `0` to `7fff` | 32 KB of block RAM, in the FPGA | no extra clocks |
| `10000000` to `1fffffff` | 256 MB of DRAM, a chip on the board | no extra clocks if the cache has it, else about 25 or more |

A program uses both in the same way. The DRAM needs no setup:

```mil
.data 0x10000000
.ascii "this is in the DRAM\n"
```

## What happens to a load

```mermaid
flowchart TD
    L["load"] --> R{"block RAM?"}
    R -->|yes| OK["done, no extra clocks"]
    R -->|"no, DRAM"| C{"in the cache?"}
    C -->|yes| OK
    C -->|no| D{"delay of 8<br/>or more?"}
    D -->|yes| Q["goes into a queue,<br/>the bundles go on"]
    D -->|no| S["the core stops<br/>until it is done"]
    Q --> LAND{"done when<br/>it lands?"}
    LAND -->|yes| FREE["no clock is lost"]
    LAND -->|no| W["that bundle waits<br/>for the rest"]
```

So give a load from the DRAM a delay of at least 8. Then only the bundle in which it lands may
have to wait.

## Which delay to choose

With these delays, a load on its own does not make anything wait:

| the load | delay |
|---|---|
| the cache has it | 3 |
| it reaches into the next line, and the cache has both | 13 |
| the cache does not have it | 30, or up to 50 if the DRAM is being refreshed |

The last row was measured with the real controller and Micron's model of the chip. The simpler
model that most tests use is a little slower, and needs 34.

- Loads are answered in order. One that waits for the DRAM holds up those behind it
  that are in the queue, too. Each further line takes about 25 clocks more.
- A frame can have eight loads with a delay over 3 in flight.
- The bundles of a called function do not count. So a load with a delay of 8, right in
  front of a call, can have hundreds of clocks. `examples/miss.mil` does this.
- If every bundle writes a result of the M slot, a load from the queue may take up to 4
  clocks more, because it needs a free clock to write its own.

Stores never make the core wait, unless 15 accesses are waiting already.

## The cache

[`dcache.v`](https://github.com/mkmik/millet/blob/main/hw/rtl/dcache.v) holds 32 KB: 512
lines of 64 bytes, in 128 sets of four. The address says which set is the right one. There the
line can be in any of the four places:

```text
bits of the address   │ 27 ............. 13 │ 12 ............. 6 │ 5 ......... 0 │
say                   │ what is in the line │ which of 128 sets  │ which byte    │
```

So four lines that are 8 KB apart can all be there at once. If a fifth one comes, the one that
came first has to go, also if it was just used. Looking at that would save less than 1% of
the clocks in `bench/`. With only one place for each address, a program could be
[four times as slow](riscv.md#what-the-numbers-say).

A store changes only the line in the cache. The DRAM gets it when another line needs its
place.

## Waiting

What the cache does not have goes into a queue of 16 accesses. The cache works through it in
order, so a load reads what memory held when the load started. The result goes into its register
in a clock in which the core writes nothing to that group of registers.

The core has one bit for each register that says "the value is still to come". It
looks at that bit only in the bundle where the load lands. While the cache fetches a line,
loads that it can answer are still answered at once, if no store is waiting.

Some accesses cannot wait in the queue: a load with a delay under 8, one that belongs to a `sys`,
and any access when the queue is full. For these the cache stops the clock of the core. So the core
itself needs no logic for them. The serial port and the LEDs have a clock that never stops.

## New pages

In `msim`, a load from a page (4 KB) that nobody has written to gives a NaR. After the first store
to a page, the rest of it reads as zero. The hardware does the same.

For the DRAM, the cache has one bit for each page. The first store to a page fills it
with zeros. That takes about 4 µs, but the core waits only if it needs the DRAM before that is
done. Loading a new program clears the bits, not the 256 MB. The block RAM is really cleared, in
4096 clocks.

## The controller

A DDR3 chip needs commands at the right times, and must be refreshed all the time. After
power-on, the delay of each wire has to be measured. A **controller** does all that. Xilinx has
one, but only Xilinx' own tool, Vivado, can build it.

This design uses [UberDDR3](https://github.com/AngeloJacobo/UberDDR3), which is open source. The
chip runs at 312.5 MHz, the controller at 78.1 MHz. `make` downloads it and changes one
number in it. It would refresh the chip every 8.2 µs, and the chip wants 7.8. (That is up to
85 °C. A hotter chip needs twice as many refreshes, which this design does not do.)
