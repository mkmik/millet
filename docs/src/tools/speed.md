# Where the time goes

**In short:** at best, a program takes one clock per bundle. Sometimes the processor
has to wait. `msim --stats` says how long, and for what.

## An example

```
$ cc/mcc -o paths.mimg cc/bench/paths.c
$ target/release/msim --cache 16k paths.mimg
to the other corner 843, to the farthest field 843, 10859 pushes
msim: 2815692 bundles, 3 calls, max depth 3, slot occupancy 64.1% (a0 2098081 a1 2017003 m 1015268 f 2088336)
ops per bundle   2.56
ops per clock    2.25  (effective ILP; 1.58 without spill, fill, rescue, retire)
clocks           3201983  (estimate, 1.14 per bundle)
stalled          386291  (12.1% of the clocks)
        255976    8.0%  memory
        130075    4.1%  mispredicted branch
             2    0.0%  call and return copies
             1    0.0%  store address from the same bundle
            11    0.0%  several old results at once
             2    0.0%  no free register
           224    0.0%  sys
branches         335375, 26015 mispredicted (7.8%)
cache            16384 bytes, 1-way, 64-byte lines; a miss takes 25 clocks
  loads          403883, 10057 missed (2.5%)
  stores         146108, 1026 missed (0.7%)
  written back   4805 lines
```

## How to read it

Two things make a program slow, and each has its own number:

```mermaid
flowchart LR
    T["clocks"] --> A["too many bundles:<br/>their slots are empty"] --> A1["ops per bundle<br/>4 is full"]
    T --> B["waiting between bundles"] --> B1["stalled,<br/>and the list below it"]
```

- **ops per bundle** is how many of the four slots have something to do on average. The list of a
  branch is not an operation.
- **ops per clock** counts the waiting, too. The number behind it leaves out the
  operations that only move values around.
- **stalled** is the waiting. The list says what for. [The core](../inside/core.md#when-no-bundle-can-start)
  explains each reason.

## Choosing the memory

| option | meaning |
|---|---|
| (none) | memory is always fast, like the board's block RAM |
| `--cache 16k` | the board's cache: 16 KB, 1 way, lines of 64 bytes |
| `--cache 32k,4` | 32 KB, 4 ways |
| `--cache 32k,4,32` | the same, with lines of 32 bytes |
| `--mem-latency 60` | a miss takes 60 clocks. The default is 25, about what the board's DRAM takes |

`--mem-latency` without `--cache` means that there is no cache, and every load and
store takes that long.

These options change only the numbers at the end, never what the program computes. All
addresses go through the cache, also those that would be block RAM on the board.

## How good is the estimate

The clocks are an estimate by the rules of the core, in
[`clock.rs`](https://github.com/mkmik/millet/blob/main/millet-sim/src/clock.rs). It was
compared with the simulation of the Verilog, which is exact:

| programs | error |
|---|---|
| from `examples/` and `cc/tests`, over 5000 clocks | mostly within 3% |
| the same, with a cache of only two lines | up to 11% too low |
| from `bench/`, with the board's cache | mostly within 3%, at most 10% |
| `fib` and `recurse`, which call very deep | 7% and 9% too low |

Left out are saving the registers of deep calls, refreshing the DRAM, and clearing new
pages in it. Short programs are further off, because starting the core takes some
clocks, too.

For exact numbers, run the program on the simulated hardware: `make -C hw test`, or
`make -C bench` for C programs.

## Would a larger machine help?

`msim --ilp` takes the operations that a run did, and packs them again for machines
with more slots. It says how many bundles they would need, and how long a belt.
`mspec --table` [does something similar](../guide/gm.md#for-other-machines) for one
block of a `.gm` file.
