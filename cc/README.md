# C on Millet

`mcc` compiles C programs to Millet programs.

```
make -C cc                            # once: fetches and builds the compiler
cc/mcc -o hello.mimg hello.c          # compiles
target/release/msim hello.mimg        # runs
```

It needs `cc`, `make`, `curl`, `git`, `patch`, `xz` and Rust.

## The steps

| step | done by | what comes out |
|---|---|---|
| preprocess | the computer's own `cc -E` | C without `#include` and `#define` |
| C to IL | [cproc](https://sr.ht/~mcf/cproc/) | `.ssa`: [QBE](https://c9x.me/compile/)'s language, simple operations on named values |
| optimize, IL to Millet | `qbe -t millet`, the target in `qbe/millet/` | `.gm`: Millet operations, without bundles or belt positions |
| schedule | `mspec` | `.mil`: bundles for one member of the family |
| assemble | `mas` | `.mimg`: the program |

`mcc` does all of them. The ending of the output file says where it stops, so
this is how to look at what a step makes:

```
cc/mcc -o x.ssa x.c
cc/mcc -o x.gm  x.c
cc/mcc -o x.mil x.c
cc/mcc --member 4,2,32 -o x.mil x.c   # for a wider member; msim cannot run it
```

Inputs can be `.c` and `.ssa` files, more than one of them.

QBE and cproc are not copied into this repository. The `Makefile` downloads a
fixed version of each and patches it. `qbe/qbe.patch` makes room for the Millet
target. `cproc.patch` fixes a bug: a constant like `6 || 0` came out as 6, not
as 1.

## What works

What cproc supports, except floating point. That is most of C11 and a part of
C23.

The C library is `lib/libc.c`. It has `printf` and its family, `malloc`,
`qsort`, the common functions on strings and characters, and not much more. A
program only contains the functions that it uses. If a program defines a
function with the same name as one in the library, the program's is used.

`<millet.h>` has the machine's system calls as C functions.

## What does not

The compiler stops with an error for each of these:

- `float` and `double`. The machine has no operations for them.
- Writing to a `volatile` variable, and inline assembly. cproc does not have
  them.
- A function with too many values that are in use across branches at the same
  time. The limit is about 48: there are 64 scratchpad slots to keep them in,
  and `mspec` needs some. Arrays do not count, they are in memory.
- A call with fewer arguments than the function has.

The FPGA has room for 1024 bundles and calls 63 deep. A program with `printf`
in it starts at about 460 bundles, one with `puts` at 24. Data, heap and stack
have to fit into the 32 KB of block RAM at address 0: the compiler does not use
the board's 256 MB of DRAM yet. Every program in `tests/` fits. The simulator
does not have these limits: a program whose data does not fit into 32 KB gets a
megabyte for its heap and stack there.

## How the code works

Each file in `qbe/millet/` starts with a longer explanation.

**Blocks.** A block of the IL becomes an EBB. Up to six values go from one EBB
to the next on the belt, those that are needed soonest. The others wait in the
scratchpad.

**Calls.** The first three arguments are passed on the belt, the rest in
memory. A function always returns one value. The machine saves the belt and
the scratchpad of the caller, so the code around a call does not have to.

**The stack.** Only arrays, structs and variables whose address is taken are in
memory. The stack pointer is in memory too, at address 0x1000, because there is
no register for it. Functions without such variables do not touch it.

**32-bit numbers.** All of Millet's operations work on 64 bits. After an `int`
addition the upper half of the result can be wrong. The compiler puts that
right, with two shifts, only where the upper half matters: in a comparison, a
division, a shift to the right, or when the number becomes a `long` or an array
index.

**Divisions.** On the FPGA a division takes 17 to 41 clocks. The compiler gives
each one a delay of 4 bundles, the shortest there is, and the core waits for the
rest. A longer delay lets the core do other work meanwhile, but these programs
have too little of it: with 8 or 17 bundles they take the same number of clocks,
to within 1%, and more room.

**Loops.** The test at the top of a loop is copied to the bottom, so that each
time around takes one branch instead of two.

**Memory.**

| address | what |
|---|---|
| 0x0 | nothing: using a null pointer is a fault |
| 0x1000 | the stack pointer, `argv` |
| 0x1018 | the program's data |
| after it | the heap, growing up |
| up to 0x8000 | the stack, growing down |

## Benchmarks

The programs in `tests/` are small and check the compiler. Those in `bench/`
do more work, on more data than the board's 16 KB cache holds:

| program | what it does |
|---|---|
| `lz.c` | packs and unpacks 48 KB of text, like LZ4 |
| `matrix.c` | one matrix product in two loop orders, one of them bad for the cache |
| `paths.c` | shortest paths on a grid, with a binary heap |
| `words.c` | counts words in a hash table on the heap, and sorts them |

```
make -C cc bench                                          # with the board's cache
make -C cc bench MSIM="--cache 32k,4 --mem-latency 60"    # with another one
```

runs them and prints what `msim --stats` says about each. They need more memory
than the compiler uses on the board, so they run only in `msim`.

`../bench` is something else: it runs C programs on the core's Verilog, next to a
RISC-V core, and counts the exact clocks.

## Tests

```
make -C cc test
```

compiles each program in `tests/` and `bench/` twice: with the computer's own C compiler,
and for Millet. Both have to print the same and return the same exit status.

To run one on the simulated hardware, and compare each step with `msim`:

```
make -C hw test                       # once: builds the simulated core
cc/mcc -o sort.mil cc/tests/sort.c
hw/sim/run_tests.sh hw/build/obj_core/Vtb_core sort.mil
```
