# C on Millet

`mcc` compiles C programs to Millet programs. It uses clang and LLVM 22, with a
Millet target for LLVM that is in `llvm/`.

```
brew install llvm@22                  # Ubuntu: clang-22 and llvm-22-dev, from apt.llvm.org
make -C cc                            # once: builds the target
cc/mcc -o hello.mimg hello.c          # compiles
target/release/msim hello.mimg        # runs
```

## The steps

| step | done by | what comes out |
|---|---|---|
| C to LLVM's language | `clang` | `.bc`, or `.ll` for people |
| put the program and the library together, optimize | `llvm-link`, `opt` | the same |
| LLVM's language to Millet | `llc`, with the target in `llvm/` | `.gm`: Millet operations on named values |
| link | `mld` | one `.gm`, with only the functions and the data that the program uses |
| specialize | `mspec` | `.mil`: bundles for one member of the family |
| assemble | `mas` | `.mimg`: the program |

The line is between `mld` and `mspec`. Everything before it knows nothing about how
wide the machine is or how long its belt is. Only `mspec` does. The Mill does it
the same way: compilers write code for all members of the family, and a
specializer makes the code for the one that it will run on.

`mcc` does all of the steps. The ending of the output file says where it stops, so
this is how to look at what a step makes:

```
cc/mcc -o x.ll  x.c
cc/mcc -o x.gm  x.c
cc/mcc -o x.mil x.c
cc/mcc --member 4,2,32 -o x.mil x.c   # for a wider member; msim cannot run it
```

`-O0`, `-O1`, `-O2`, `-O3`, `-Os` and `-Oz` are the usual levels; the default is
`-O2`. For the board use `-Os`: there every program in `tests/` fits into its
1024 bundles, with `-O2` four of the eleven C programs do not.

LLVM optimizes the program and the library together, as if they were one file.
`--no-lto` makes it do one file after the other.

The target is a plugin, a library that LLVM's own tools load. So LLVM does not
have to be built, which would take hours. The plugin only fits the version of
LLVM that it is written for, 22.

## Other languages

Inputs can also be `.ll` and `.bc` files. That is how other languages get in,
if their compiler can write LLVM's language for this target:

```
clang++ --target=riscv64 -march=rv64ima -mabi=lp64 -O2 -fno-exceptions -fno-rtti \
	-S -emit-llvm -o x.ll x.cc
cc/mcc -o x.mimg x.ll
```

It says riscv64 because clang does not know Millet. Of the machines it does
know, this one has the same sizes and the same way to pass arguments. Use the
clang of LLVM 22, it is in `cc/build/llvm/bin`. The library has no C++ part,
not even `new`.

## The small compiler: `--qbe`

There is a second way from C to `.gm`, with [cproc](https://sr.ht/~mcf/cproc/)
and [QBE](https://c9x.me/compile/). They are small, build in seconds, and
optimize little: LLVM's code is 1.77 times as fast on the Embench programs.
`../bench/README.md` has the measurements, and a comparison with RISC-V.

```
make -C cc qbe                        # once: fetches and builds both
cc/mcc --qbe -o hello.mimg hello.c
```

This needs `cc`, `make`, `curl`, `git`, `patch` and `xz`, but no LLVM. From `.gm` on,
all is the same. Inputs can be `.c` and `.ssa` files; `.ssa` is QBE's language, and
an output that ends in `.ssa` shows what cproc makes.

QBE and cproc are not copied into this repository. The `Makefile` downloads a
fixed version of each and patches it. `qbe/qbe.patch` makes room for the Millet
target, and fixes a bug: QBE could change the order of two calls
(`tests/order.c`). `cproc.patch` fixes another one: a constant like `6 || 0`
came out as 6, not as 1.

## What works

All of C that clang takes, except floating point. `volatile` and 128-bit
integers work, too.

The C library is `lib/libc.c`. It has `printf` and its family, `malloc`,
`qsort`, the common functions on strings and characters, and not much more. A
program only contains the functions that it uses. If a program defines a
function with the same name as one in the library, the program's is used, by
the library, too.

`<millet.h>` has the machine's system calls as C functions.

## What does not

You get an error for each of these:

- Calculating with `float` and `double`. The machine has no operations for them,
  and the library has no functions that do it with integers.
- Inline assembly, unless it is empty.
- `__attribute__((destructor))`: nothing runs after `main`.
- `__builtin_frame_address` and `__builtin_return_address`.
- `__attribute__((musttail))`: every call takes a frame until it returns.
- More than 8 MB of data, or in the frame of one function: a constant has 24 bits,
  and that is where an address comes from.
- With `--qbe` also: writing to a `volatile` variable, and `__int128`.

The FPGA has room for 1024 bundles and calls 63 deep. A program with `printf`
in it starts at about 510 bundles, one with `puts` at 14. Data, heap and stack
have to fit into the 32 KB of block RAM at address 0: the compiler does not use
the board's 256 MB of DRAM yet. The simulator does not have these limits: a
program whose data or whose largest array on the stack does not fit into 32 KB gets
a megabyte for its heap and stack there.

## How the code works

Each file in `llvm/` and `qbe/millet/` starts with a longer explanation. Both
targets make the same kind of code, with the same calls and the same memory.

**Values.** A value has a name, and every operation says which ones it reads.
There are as many as the program needs, and nobody has to say where they are.
Where two ways meet, the block takes the values that are different as parameters,
and each branch says which ones it brings: `br loop(%i1, %sum1)`.

**Where they are is up to `mspec`.** What is needed soon stays on the belt.
What is needed later is written to the scratchpad and read back in time. If its
64 slots are not enough, the rest waits on the stack.

**Calls.** The first three arguments are passed on the belt, the rest in
memory. A function always returns one value; with LLVM, a struct of two or three
values comes back on the belt, too. The machine saves the belt and
the scratchpad of the caller, so the code around a call does not have to.

**The stack.** Arrays, structs and variables whose address is taken are in
memory. The stack pointer is in memory too, at address 0x1000, because there is
no register for it. A function that needs a part of the stack starts with
`frame 48 -> sp, old`, and `mspec` makes the code for that. Most functions
do not need one.

**32-bit numbers.** All of Millet's operations work on 64 bits. After an `int`
addition the upper half of the result can be wrong. The compiler puts that
right, with two shifts, only where the upper half matters: in a comparison, a
division, a shift to the right, or when the number becomes a `long` or an array
index.

**Divisions.** On the FPGA a division takes 17 to 41 clocks. The compiler gives
each one a delay of 4 bundles, the shortest there is, and the core waits for the
rest. `mspec` makes the delay longer if there is other work to do meanwhile.

**Memory.** `mld` decides which data goes where.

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
make -C cc test                       # at every -O level, and with --no-lto
make -C cc test-qbe                   # with --qbe
```

compiles each program in `tests/` and `bench/` twice: with the computer's own C compiler,
and for Millet. Both have to print the same and return the same exit status.
`llvm/test.c` has what only LLVM can compile, and the `.ssa` files are for QBE.

To run one on the simulated hardware, and compare each step with `msim`:

```
make -C hw test                       # once: builds the simulated core
cc/mcc -o sort.mil cc/tests/sort.c
hw/sim/run_tests.sh hw/build/obj_core/Vtb_core sort.mil
```
