# millet

Explorations on the Mill ISA — a minimum-viable Mill-like ISA with an
assembler and a simulator. `PRD.md` is the specification; `docs/ISA.md` is the
opcode table as built; this file is how to drive it. `hw/` runs the same
images on an FPGA (an Alchitry Au); `hw/README.md` covers that. `cc/` compiles
C programs for it, with LLVM; `cc/README.md` covers that.

There are no registers. Every value lives on a 16-position belt and is named
by how recently it was produced. You place every operation in a specific slot
of a specific bundle, and you track the belt yourself — the assembler checks
your offsets but never invents them. If you would rather not, write `.gm` and
let `mspec` do it: see [Without slots and belt](#without-slots-and-belt).

## Build and run

```
cargo build
cargo test

cargo run -p millet-asm --bin mas -- examples/fib.mil -o /tmp/fib.mimg
cargo run -p millet-sim --bin msim -- /tmp/fib.mimg
cargo run -p millet-view --bin mview -- /tmp/fib.mimg
```

`msim` and `mview` take a `.mil` source directly and assemble it on the fly, so
`cargo run -p millet-view --bin mview -- examples/fib.mil` skips the `mas` step.

Useful flags:

```
mas  --check prog.mil        run the static checks, write nothing
mas  -d prog.mimg            disassemble (round-trips byte-identically)
mas  --predict p.json        dump the predicted per-bundle belt liveness

msim --trace       prog.mimg per-bundle belt, drops, memory and scratch effects
msim --trace-json  prog.mimg the same, one JSON object per line
msim --stats       prog.mimg ops per clock, and what the core would wait for
msim --cache 16k   prog.mimg the same with a data cache and a slow memory
msim --ilp         prog.mil  bundles the same run needs on wider members

mld a.gm b.gm -l lib.gm      put member-independent files together to one
mspec prog.gm                schedule member-independent source into .mil
mspec --member 4,2,32 prog.gm  the same for another member (ALU, memory, belt)
mspec --table it prog.gm     bundles of the EBB `it` on a range of members

mview prog.mimg              step through the run in a terminal viewer
mview --web        prog.mil  show the run as a web page instead, in a browser
```

Traces go to stderr, program output to stdout. A `--trace` line names the EBB
the bundle belongs to and lists what is still in flight and when it lands:

```
[     3] frame 1 bundle 4 in as_loop  (in flight: +1)
       a0  con 1
       a1  sub b4, b0
       drop <- 1  (slot a0 issued at +0)
       drop <- 4  (slot a1 issued at +0)
       belt b0=4 b1=1 b2=4104 b3=8 b4=0 b5=5 b6=4096
```

`--trace-json` writes one record per executed bundle. `belt_in`/`belt` are the
belt before the bundle and after it, `live_in`/`live_out` the matching
liveness masks, and `nar_in`/`none_in`/`nar`/`none` the metadata as masks over
the same positions; `drops` (value, slot, bundles since issue), `mem` (address,
width, value), `scr`, `flight` (bundles until it lands) and `out` are the
bundle's effects, and are omitted when it had none. A tagged value carries a
`"t"` field and its `v` is the tag's payload, not a number worth reading. A bundle containing a
`call` is written out only once the callee has returned, so records are in
completion order — `cycle` is the execution order. If the program ends inside
the callee, the record of the `call` says `"stopped":true`.

The first line says which machine the trace is from, so that a reader does not
have to assume one:

```
{"machine":{"slots":["a0","a1","m","f"],"belt":16,"scratch":64}}
```

## How fast it runs

`msim` counts bundles. The FPGA core sometimes has to wait before it can start
the next one, so a run takes more clocks than bundles. `--stats` estimates how
many, and says what the core waited for:

```
$ cc/mcc -o paths.mimg cc/bench/paths.c
$ msim --cache 16k paths.mimg
to the other corner 843, to the farthest field 843, 10859 pushes
msim: 2875991 bundles, 3 calls, max depth 3, slot occupancy 63.2% (a0 2084231 a1 2006151 m 1015271 f 2161283)
ops per bundle   2.53
ops per clock    2.23  (effective ILP; 1.54 without spill, fill, conform, rescue, retire)
clocks           3264995  (estimate, 1.14 per bundle)
stalled          389004  (11.9% of the clocks)
        256001    7.8%  memory
        132180    4.0%  mispredicted branch
             2    0.0%  call and return copies
             1    0.0%  store address from the same bundle
            11    0.0%  several old results at once
           585    0.0%  no free register
           224    0.0%  sys
branches         335375, 26436 mispredicted (7.9%)
cache            16384 bytes, 1-way, 64-byte lines; a miss takes 25 clocks
  loads          403886, 10057 missed (2.5%)
  stores         146108, 1026 missed (0.7%)
  written back   4805 lines
```

- *Ops per bundle* is how well the program fills the bundles. *Ops per clock*,
  the effective ILP, also counts the waiting.
- `--cache size[,ways[,line]]` puts a data cache in front of a slow memory, and
  counts what it misses. `16k` alone means the board's cache: 16 KB, one way,
  64-byte lines. `32k,4` is 32 KB with four ways.
- `--mem-latency n` is how many clocks a miss takes. The default, 25, is about
  what the board's DRAM takes. Without `--cache`, every load and store goes to
  the memory.
- With neither of the two, memory never makes the core wait, as with the
  board's block RAM.

None of this changes what the program computes, only the numbers printed at the
end. All addresses go through the cache, also those below 32 KB, which on the
board are block RAM.

It is an estimate. The rules are the core's (`millet-sim/src/clock.rs`). Left
out are saving registers of deep calls, DRAM refresh, and clearing new DRAM
pages. Code is always there at once: the core has no instruction cache.

It was compared with the Verilog simulation on the 13 programs from `examples/`
and `cc/tests` that take over 5000 clocks. It is mostly within 3%. It is 7% too low for
`fib` and 9% for `recurse`, which call so deep that the core has to save registers. The
programs in `bench/`, with the board's cache, are mostly within 3%, too, and at most 10% off.
With all data behind a cache of two lines (`make -C hw test-low`) it is up to 11%
too low, with `--mem-latency 29` to match the DRAM model of that test, which is
slower than the real one. Short programs are further off, because starting the
core takes some clocks too.

## Watching it run

`mview` runs the image and steps through the trace, forwards or backwards:

```
 mview  arraysum.mimg   cycle 15/28   bundle 6 in as_loop   frame 1
 CODE  sum                          │ BELT  frame 1       entry → exit
 · .func sum(2) -> 1                │ b0     30 ←a0       60 a0 add b0, b5
 ·    2  a0  con 0                  │ b1      2       2 ← b2
 ·       f   conform b0, b2, b1     │ b2      1    4120 ← b4
 · .ebb as_loop(3)                  │ b3   4120       ·
 ·    3  a0  con 8                  │ b4      8       ·
 ·       a1  add b3, b0             │ b5     30 ←a0        ·
 ·       m   load b3, 0, 8, zero, 3 │ b6      3       ·
 ·    4  a0  con 1                  │ b7   4112       ·
 ·       a1  sub b4, b0             │
 ·    5  nop                        │ STACK  depth 1
 ▸    6  a0  add b0, b5             │  #1 sum  bundle 6 in as_loop
         f   rescue 0x0015          │  #0 main  bundle 0
 MEMORY  (following stores)         │
  0x00001000  0a 00 00 00 ...       │
 ▁▁██████████████████████████████████████████████████████████████████████▁▁
```

Every bundle is shown twice: the belt before it, and the belt it left behind. Values that landed this bundle are green and carry the op that
produced them (`m fill s3 (-2)` — issued two bundles ago); `←a0` marks the
values this bundle's ops read, on whichever side they were; a `conform`/`rescue` line says where each
surviving value was picked up from. The bar at the bottom is call depth over
the whole run, with the cursor showing where you are in it.

`←`/`→` step a bundle, `↑`/`↓` ten, `n`/`p` jump to the next or previous run of
*this* bundle — the loop-iteration key — `o` steps over a call and `u` out of
one, `?` lists the rest.

The mouse works too: the wheel steps, clicking the depth bar seeks to that
point in the run and dragging scrubs it, and clicking a bundle in the code
jumps to the next time that bundle executes. Text selection needs shift while
the mouse is captured.

It can also read a trace someone else produced, which is the way to look at a
run that faulted under different flags:

```
msim --trace-json prog.mimg 2>trace.jsonl
mview prog.mimg trace.jsonl
```

## A run as a web page

This page is for seeing how a processor works, not for finding bugs:

```
just page examples/miss.mil        # opens it in your browser
just page examples/miss.mil 1      # the same program on a smaller machine
```

`mview` makes the page and serves it, to this computer only, until you press
Ctrl-C. It writes no files. It also prints the address, for when it finds no
browser. The page shows the run clock by clock, forwards and backwards:

- the pipeline: which bundle is in which stage, and why a clock was lost;
- the units: what each one computes, with the numbers, and how much of the
  time it works;
- the belt: every value, who made it, and who reads it now;
- the memories: registers, scratchpad, block RAM, cache, the accesses that wait,
  and DRAM. A click on a cell shows its bytes;
- the bits of a bundle, and what each of them means;
- a timeline of all this, from a few clocks to the whole run.

**Tour** lists the clocks where something happens for the first time: a wrong
guess at a branch, a line that comes from the DRAM, a value that falls off the
belt. It is the best place to start. `←`/`→` go one clock back and on, space runs, `,`/`.` go
to the previous and the next stop of the tour, and a click on a bundle follows it.

Two programs make the page. `msim` says what every value is. The Verilog
simulation of the core says what happens in every clock (`hw/sim/trace.sv`,
`+clocks=`). Both traces start with the machine they are from: slots, belt, stages, sizes of the
memories. The page draws what it finds there, so it also fits another machine.
`just page` needs Verilator. `mview --web prog.mil` alone does not, but then the
page has bundles instead of clocks, and no pipeline and no cache.

To send a page to somebody, use `mview --html prog.mil > page.html`, or
`hw/sim/run_page.sh` with `--html`. The file needs nothing else.

A page of a long run is large: about 130 bytes for each clock. `just page`
stops after 200,000 clocks; `make -C hw page PROG=... CLOCKS=...` changes that.

## Writing a program

One op per line, prefixed by its slot tag. A blank line ends the bundle; a
line with only a comment does not. Omitted slots assemble to `NOP`. Comments
start with `;`.

```
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.data 0x1000
.ascii "hello, millet\n"

.func main(0) -> 0
    a0  con 14                  ; len
    a1  con 0x1000              ; ptr
                                ; belt: b0=ptr b1=len   (a0 drops first)

    a0  con 1                   ; fd
                                ; belt: b0=fd b1=ptr b2=len, which is what
    f   sys 1                   ; slot F of this same bundle reads

    f   retn
```

The belt-state comments are the reference style. You will
want it.

A file starts with `.member`, the machine it is written for: ALU, memory
and flow slots per bundle, belt positions, scratchpad slots, in that order.
Which slot tags exist, which `bN` and `sN` are valid, and when a value falls
off the belt all depend on it, so the assembler refuses a file without it or
for a machine other than the one it encodes for. Latencies are the ISA's
(PRD §5.4) and not part of it yet. `.gm` files (see `mspec`) are written for
every member and have none; `mspec` writes it into the `.mil` it makes.

Directives: `.func name(arity) -> nres`, `.ebb name(arity)`, `.data addr`
followed by `.u8/.u16/.u32/.u64/.ascii/.asciiz/.zero`, `.def NAME value`, and
`.entry name`. Immediates accept decimal, `0x`, `0b`, `'c'`, and `.def` names.

`con &label` and `con @func` put a table index on the belt, which is what
`bri` and `calli` branch and call through — a jump table, a function pointer,
an interpreter's dispatch. `calli` writes its result count at the call site
(`calli b3, b1 -> 1`) because the belt has to renumber by an amount the
assembler knows and the callee is not one of those.

### Named belt values

`-> name` names what an op drops; `%name` reads it back at whatever position
it has drifted to by then. `examples/strlen.mil` is written this way.

```
.ebb sl_loop(last, p, count)                ; the entry values get names too
    a0  con   1 -> one                      ; the `add` beside it sees it
    a1  add   %count, %one -> count1
    m   load  %p, 0, 1, zero, 3 -> byte

    a0  add   %p, %one -> p1
```

Notation only: no scheduling, no allocation, no reordering, and the same
bytes out. Names mix freely with raw `bN`, and a name is scoped to its EBB,
so the checker can name which of the three things bit you —

```
bad.mil:9: error[E1]: `%count1` is dropped by this same bundle, too late to be
read here: ALU ops and loads see the bundle's constants, not its other results;
live here: %one %count %p
bad.mil:7: error[E1]: `%hi` fell off the belt 1 bundle(s) ago; live here: %lo
```

`.func f(lo, hi)` and `.ebb l(a, b)` name the entry values and count
themselves, so the arity stays where it was. `calli b3 -> lo, hi` does the
same for its result count. `rescue` still takes a mask: it selects by
position on purpose.

### The three things that will bite you

1. **Every drop renumbers the belt.** Two ALU ops in one bundle drop in slot
   order, so `a0`'s result ends up *above* `a1`'s: after `a0 con 3` and
   `a1 con 4` you have `b0=4, b1=3`.
2. **The ops of a bundle do not all read the same belt.** They run in phases.
   First come the bundle's constants. ALU ops and loads read the belt with
   those already on it. Stores, spills and slot F read it last, when
   everything that lands in this bundle has landed. So the same value can be
   `b3` in slot `a0` and `b5` in slot `m`. The next section has an example.
3. **Results land when their time is up, also after a branch.** A `mul` is
   3 bundles, a load or a `div` is however many you asked for. What has
   not landed at a branch lands in the next block and moves the belt there.
   If only some ways into that block bring it, `mas` asks for a `retire`.

### One bundle, several steps

A bundle can compute something and use it at once:

```
.ebb count(left)
    a0  con 1 -> one
    a1  sub %left, %one -> left1    ; sees the constant beside it
    f   brt %left1, count           ; sees the result of the subtraction
```

This is one bundle and takes one clock. On the Mill it is called *phasing*. It
works because the steps of a bundle run one after another in the pipeline,
while the next bundle is one step behind.

An ALU op cannot use the result of the other ALU op in its bundle, and a store
cannot see what a `call` in its bundle returns. The full rule is in
[`docs/ISA.md`](docs/ISA.md).

### Without slots and belt

A compiler has no reason to think about any of this, and neither do you if you
only want a program that works. `mspec` reads `.gm` files. They say what to
compute, with a name for each value, and nothing about bundles, belt positions
or the scratchpad:

```
.func sum(n, ptr) -> 1                  ; call sum, %ptr, %n
    con 0 -> zero
    br loop(%ptr, %n, %zero)

.ebb loop(p, left, total)
    load %p, 0, 8, zero, 3 -> x
    add %total, %x -> total1
    con 8 -> eight
    add %p, %eight -> p1
    con 1 -> one
    sub %left, %one -> left1
    brt %left1, loop(%p1, %left1, %total1)
    br done

.ebb done(0)
    retn %total1
```

`loop` has three parameters, because three values differ each time around. Every
branch to it says what they are. A value that is made once, like `%total1` for
`done`, can be read from everywhere after it. `call` and `retn` are as in `.mil`:
the value that is listed last is the first one on the other side.

`mspec` finds the bundles: which operations go together, what stays on the
belt, and what waits in the scratchpad. It does that for one member of the family, so
the same file also works for a machine with more slots or a longer belt. The
Mill has such a step, too, and calls it the specializer. `mspec` never lets two
iterations of a loop overlap. That still takes a person, and the next section
shows how.

`mld` puts several `.gm` files together, and gives data their addresses. The C
compiler in `cc/` is made of these parts. The comments at the top of
`millet-asm/src/spec/mod.rs` and `millet-asm/src/link.rs` describe the
language.

### Loops whose iterations overlap

A loop does not have to finish one iteration before it starts the next.
`memcpy_pipelined.mil` copies a byte every 2 bundles, where `memcpy.mil` needs
5, because it stores one byte while the next one is loading:

```
.ebb mp_loop(dst, src, left, one)
    a0  sub %left, %one -> left1
    a1  retire 1                    ; the last pass's load lands here
    m   load %src, 0, 1, zero, 3 -> byte
    f   conform %left1, %one, %src, %dst, %byte

    a0  add %src, %one -> src1
    a1  add %dst, %one -> dst1
    m   store %dst, -1, 1, %byte    ; the last pass's byte
    f   brt %left1, mp_loop
```

In the first pass there is no earlier load. `retire 1` says that one result
should land here, and drops a `None` because none does. Storing a `None` does
nothing. So the first pass runs the same code as all others, and the loop
needs nothing before or after it to start and stop. The full rule is in
[`docs/ISA.md`](docs/ISA.md).

### Slow operations run in the background

A division or a load does not stop the machine. It says how many bundles later
its result lands, and the bundles until then do other work:

```
    a0  div   %n, %k, 24 -> q       ; the quotient lands 24 bundles on
    m   load  %p, 0, 8, zero, 3 -> x

    m   load  %p, 8, 8, zero, 3 -> x        ; goes in the very next clock
```

The number is part of the program, so the assembler knows where every result
will be on the belt. The machine only waits if a result is not there yet in the
bundle it lands in. So a program that has enough other work never waits:

- `examples/latency.mil` adds up 21 words of memory while a division runs. The
  FPGA core loses no clock to the division.
- `examples/miss.mil` loads from the board's DRAM, which takes 25 to 45
  clocks, and calls a function while it waits. The bundles of the function do not count,
  so a delay of 10 is enough. The core loses no clock to the DRAM.

`hw/README.md` says how many bundles each needs there. A division can be given
4 to 63 bundles and a load 3 to 63. An ALU slot has one division under way at a
time, and a frame has eight loads with a delay over 3.

## Values carry metadata

A belt value is 64 bits **and** a tag: a plain value, a `None`, or a `NaR`.
That tag is what makes speculation safe, so it is what makes `pick` worth
having.

An operation that fails drops a `NaR` — "not a result" — instead of stopping
the machine. A load from an unbacked address, a divide by zero: the failure
information goes into the value, and the value keeps moving. Anything computed
from it is a `NaR` too. Nothing goes wrong until a `store`, a branch or a `sys`
tries to *realize* it, and then the fault names the bundle the `NaR` came from.

A `None` is a value that is not there — `none` drops one, and so does every
belt position and scratchpad slot nothing has reached yet. It propagates the
same way and wins over a `NaR`, because a `None` means the operation was never
meant to happen. A store handed one is simply suppressed.

```
    m   load b0, 0, 8, zero, 3   ; hoisted above the null test that guards it
    ...
    a0  pick b1, b0, b2          ; guard ? *p : 0 — and the NaR dies here
```

That is the whole point: `pick` keeps only the selected operand's tag, so a
load can be hoisted above the branch that would have guarded it, and then the
branch can go. `examples/speculate.mil` dereferences a null pointer with no
branches at all.

The scratchpad carries metadata too — `spill`/`fill` move whole operands, so a
spilled `NaR` fills back as the same `NaR`. Memory does not: it holds bytes,
which is exactly why a `store` has to realize what it is given. `isnar` and
`isnone` are the only way to look at a tag without realizing it.

Full rules in PRD §8.6; the Mill sources they follow are in `MILL-NOTES.md` §3.

## Examples

| file | what it shows |
|------|---------------|
| `hello.mil` | `sys 1`, dropping operands into the fixed `b0..b2` positions |
| `pick.mil` | `pick` as a conditional move |
| `scratch.mil` | `spill`/`fill`, `mul` latency |
| `sum_unrolled.mil` | four deferred loads in flight at once, no branches |
| `latency.mil` | a division in the background, and loads and adds in front of it |
| `miss.mil` | loads from the DRAM in the background, and a call in front of them |
| `strlen.mil` | a loop, `conform` on the back edge |
| `arraysum.mil` | the same shape reshaped with `rescue` instead |
| `memcpy.mil` | load deferred 4 bundles inside a 5-bundle body, no spills |
| `memcpy_pipelined.mil` | the same copy at 2 bundles per byte: iterations overlap, `retire` starts the loop |
| `divmod.mil` | a function returning two results |
| `fib.mil` | recursive `fib(20)`, plus decimal printing written by hand |
| `ackermann.mil` | `ack(2,3)`, three-way recursion across five EBBs |
| `speculate.mil` | a load hoisted above the null test that guards it, `pick` killing the `NaR`, a `None` suppressing a store |
| `dispatch.mil` | an accumulator VM: `bri` as computed goto, `calli` as function pointer |

## Static checks

Each check has a stable code and a test in `millet-asm/tests/checks.rs`.

| code | check |
|------|-------|
| E1 | a belt reference names a position holding no live value, or a `%name` is not on the belt there |
| E2 | an edge into an EBB does not deliver its entry arity |
| E3 | the op is not legal in its slot |
| E4 | a read of a position no value has reached yet, with ops in flight |
| E5 | `conform` over 6 positions, or a `rescue` mask past the belt |
| E6 | call/return arity disagrees with the declaration |
| E7 | scratchpad slot out of range |
| E8 | *(warning)* a store lands inside an in-flight load's delay window |
| E9 | a result lands where not every way into the EBB brings it, and there is no `retire`; or it is in flight at a `bri` |
| E10 | a division is issued while its slot's last one is still in flight, or a ninth load with a delay over 3 while eight are |
| E11 | `retire` with another count than the results that land there, or two in one bundle |
| E0 | syntax, encoding range, and structural errors |

E9 is a warning rather than an error at `retn`, where discarding in-flight
results is legal (PRD §6.3). There is no warning for results that came over a
branch: they are a loop's last iterations, which nobody needs.

E2 cannot see a `bri` edge and E6 cannot see a `calli`, because neither target
is known until it executes. The simulator enforces both at the transfer: the
entry arity on an indirect branch, and the callee's declared result count
against the one written at the call site.

## Layout

```
millet-core/   ISA definitions, encoding/decoding, the binary image format
millet-asm/    assembler + static belt model + disassembler   (binary: mas)
               the specializer                               (binary: mspec)
               the linker                                    (binary: mld)
millet-sim/    the simulator                                  (binary: msim)
millet-view/   the trace viewer, and the web page            (binary: mview)
examples/      hand-written .mil programs
examples/ilp/  programs with ILP, member-independent .gm and their .mil
cc/            the C compiler: clang, and a Millet target for LLVM; or, small and
               quick to build, cproc and QBE with a Millet target; C programs in
               cc/tests (small) and cc/bench (larger)
hw/            the core in SystemVerilog, and the FPGA board
bench/         C programs on Millet and on a RISC-V core, clock by clock
tests/golden/  committed --trace-json traces (MILLET_BLESS=1 to regenerate)
docs/ISA.md    opcode table, encodings, image format
```

Everything that defines the machine — the ISA, the assembler, the simulator —
is standard-library Rust with no dependencies. `millet-view` is the exception
and depends on `ratatui`: drawing a screen is a solved problem, and the 140
lines of width arithmetic and `stty` calls it replaces were the only part of
this repo that had nothing to do with the Mill.

The machine parameters (belt 16, 4 slots, 64 scratchpad slots, 16-byte
bundles) live in one `Config` struct in `millet-core`, so the FPGA-oriented
belt-8 variant is a parameter change rather than a fork.

## Testing

`cargo test` runs four layers:

- encoding and image round-trip unit tests in `millet-core`;
- one test per static-check class in `millet-asm/tests/checks.rs`;
- byte-identical disassembler round-trip over the whole corpus;
- every example assembled, run, and checked for its output — including the
  differential check of PRD §9.1, which compares the assembler's statically
  predicted belt liveness for each bundle against what the simulator actually
  had live when it executed it;
- golden `--trace-json` traces for the small programs.

`make -C cc test` compiles the programs in `cc/tests` and `cc/bench` for this
computer and for Millet, and compares what they print; `make -C cc test-qbe`
does it with the small compiler. `hw/README.md` has the tests of the hardware.

`make -C bench` measures how fast Millet is, next to a RISC-V core that fits on
the same FPGA. `bench/README.md` has the results.

`millet-sim/tests/semantics.rs` covers the rules the PRD flags as subtle: what
each op of a bundle sees of the others, post-drop reshape numbering, drop
ordering, the store/load window, frame-local latency across a call, and
machine-enforced belt truncation at edges.

## Where this deviates from PRD.md, and why

These came up while building; they are the interesting things to argue about.

- **Load `delay` is a latency on the same scale as everything else**, so
  `delay 4` retires at the end of bundle `t+3`. §5.4 lists it in the latency
  column next to `add = 1`, which only works if the scales match; the "retires
  at +4" comment in §9.2 reads the other way. One convention had to win.
- **Check E2 rejects an edge that delivers *too few* values, and accepts one
  that delivers more.** A loop often leaves more on the belt than the next pass
  needs, such as the branch condition — and truncation at entry is
  machine-enforced anyway (§4). Warning on it would
  have fired on every loop in `examples/`.
- **Check E4 is the decidable half of what §9.3 asks for.** "No read of a
  position occupied by an in-flight result" is not decidable in general: when
  you read `b0` a bundle after issuing a `mul`, `b0` holds a perfectly live
  older value and nothing in the program states which one you meant. What the
  assembler *can* catch — and does — is a read of a position that no value has
  reached yet while something is in flight, which is the shape the bug takes
  at the top of an EBB or with a short live prefix. The general case needs the
  symbolic layer of §9.2.
- **Stores and spills are applied before slot F**, not literally at bundle
  end. This is invisible except when the same bundle also contains a `call` or
  a `sys`, where the alternative is a callee that cannot see a store the caller
  just issued. Loads and fills still sample at issue, so the
  store→load and spill→fill hazard windows of §8.2/§8.3 are unaffected.
- **Empty bundles are written `a0 nop`.** A blank line is a bundle separator,
  so it cannot also denote a bundle. `nop` encodes to the all-zero word, so
  this is free.

## Not done in v0

No belt-state annotation in the disassembler (PRD M5) and no symbolic assembly
layer (§9.2) — that one is gated on writing enough raw-offset code to know what
it should do. `examples/fib.mil` is the argument for it.

`mview` holds the whole trace in memory and replays memory, scratch and output
from the start on a backwards seek. `fib.mimg` is 66k bundles and 13MB of
trace, which it loads in under a second; a program an order of magnitude longer
would want snapshots, or a trace that records only what changed.
