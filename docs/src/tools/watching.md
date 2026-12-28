# Watching a program run

There are three ways to look at a run, from quick to detailed:

| way | shows |
|---|---|
| `msim --trace` | every bundle as text |
| `mview` | the same, but you can step through it, also backwards |
| `just page` | a web page with every clock: pipeline, memories, cache |

## As text

```
[     3] frame 1 bundle 4 in as_loop  (in flight: +1)
       a0  con 1
       a1  sub b4, b0
       drop <- 1  (slot a0 issued at +0)
       drop <- 4  (slot a1 issued at +0)
       belt b0=4 b1=1 b2=4104 b3=8 b4=0 b5=5 b6=4096
```

- `[     3]` counts the bundles that have run.
- `frame 1` is how deep in calls this is.
- `in flight: +1` lists the results that have not landed, and in how many bundles
  they will.
- Then come the operations, what drops, and the belt after the bundle.

## In the terminal

```
target/release/mview examples/arraysum.mil
```

```text
 mview  arraysum.mimg   cycle 13/23   bundle 6 in as_loop   frame 1
 CODE  sum                               │ BELT  frame 1       entry → exit
 · .func sum(2) -> 1                     │ b0     30 ←a0       60 a0 add b0, b5  → f  ← b0
 ·    2  a0  con 0                       │ b1      2 ←f         2 ← b2
 ·       f   br as_loop, b0, b2, b1      │ b2      1         4120 ← b4
 · .ebb as_loop(3)                       │ b3   4120 ←f         ·
 ·    3  a0  con 8                       │ b4      8            ·
 ·       a1  add b3, b0                  │ b5     30 ←a0        ·
 ·       m   load b3, 0, 8, zero, 3      │ b6      3            ·
 ·    4  a0  con 1                       │ b7   4112            ·
 ·       a1  sub b4, b0                  │
 ·    5  nop                             │ STACK  depth 1
 ▸    6  a0  add b0, b5                  │  #1 sum  bundle 6 in as_loop
         f   brt b2, as_loop, b0, b2, b4 │  #0 main  bundle 0
 MEMORY  (following stores)              │
  0x00001000  0a 00 00 00 ...            │
 ▁▁██████████████████████████████████████████████████████████████████████▁▁
```

The belt is shown twice: before the bundle and after it. `←a0` marks what an
operation of this bundle reads. A new value has the operation next to it that made
it, and `→ f` if slot F of the same bundle already reads it. After a `rescue`, or a
branch that lists values, you see where each one was before. A new value that is read but
not kept has a line of its own below, which ends with `gone`.

The bar at the bottom is how deep the calls are over the whole run, and shows where you are.

| key | goes to |
|---|---|
| `→`, `←` | the next or previous bundle |
| `↓`, `↑` | ten bundles on or back |
| `n`, `p` | the next or previous time that this bundle runs: the next round of a loop |
| `o` | the next bundle, but over a call |
| `u` | the end of this function |
| `?` | the list of all keys |
| `q` | quits |

The mouse works, too. The wheel steps. A click on the bar goes to that point, and a
click on a bundle goes to the next time that it runs. To select text, hold shift.

`mview` keeps the whole run in memory. `fib.mil`, with 66,000 bundles, loads in under a
second. The built-in run stops after 200,000 bundles; `--max-bundles` changes that.

## As a web page

This one is for seeing how a processor works. It needs
[just](https://just.systems) and Verilator, because it runs the program on the real
core, in a simulation:

```
just page examples/miss.mil        # opens it in your browser
just page examples/miss.mil 1      # the same program on a smaller machine
```

The page shows, clock by clock:

- the pipeline: which bundle is in which stage, and why a clock was lost,
- the units: what each one computes, and how much of the time it works,
- the belt: every value, who made it, and who reads it now,
- the memories: registers, scratchpad, block RAM, cache, the accesses that wait, and
  DRAM. A click on a cell shows its bytes,
- the bits of a bundle, and what each of them means,
- a timeline, from a few clocks to the whole run.

Start with **Tour**. It lists the clocks where something happens for the first time: a
wrong guess at a branch, a line that comes from the DRAM, a value that falls off the
belt. `,` and `.` go to the previous and the next stop. `←` and `→` go one clock back
and on, and space plays.

`mview` serves the page only to your own computer, until you press Ctrl-C, and writes
no files. To keep a page, or send it to somebody, make a file. It needs nothing else to
work:

```
target/release/mview --html examples/fib.mil > page.html
```

`mview --web` and `mview --html` do not need Verilator. But then the page has bundles
and not clocks, and no pipeline and no cache. For a file with clocks, use
`hw/sim/run_page.sh` with `--html`.

A page of a long run is large, about 130 bytes per clock. `just page` stops after
200,000 clocks. `make -C hw page PROG=... CLOCKS=...` changes that.

## For your own programs: the JSON trace

`msim --trace-json` writes one line for each bundle. The first line is different. It
says which machine the trace is from:

```
{"machine":{"slots":["a0","a1","m","f"],"belt":16,"scratch":64}}
```

| field | meaning |
|---|---|
| `cycle` | which bundle of the run this is |
| `belt_in`, `belt` | the belt before and after the bundle |
| `live_in`, `live_out` | which positions hold a value, one bit each |
| `nar_in`, `none_in`, `nar`, `none` | which positions are a NaR or a None, before and after |
| `drops` | what dropped: value, slot, bundles since it started |
| `mem` | what was stored or loaded: address, width, value |
| `scr` | what changed in the scratchpad |
| `flight` | what is in flight: bundles until it lands |
| `out` | what was printed |

The last five are left out if there is nothing to say. A value with a tag has a field
`"t"`. Its `v` then says what failed and where, and is not a number to compute with.

The record of a bundle with a `call` comes after those of the called function. Sort by
`cycle` to get the order in which they started. If the program ends inside the
function, that record says `"stopped":true`.
