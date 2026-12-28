# C programs

`mcc` compiles C programs to Millet programs. It uses clang and LLVM 22.

```
brew install llvm@22                  # Ubuntu: clang-22 and llvm-22-dev, from apt.llvm.org
make -C cc                            # once: builds the part for Millet
cc/mcc -o hello.mimg hello.c          # compiles
target/release/msim hello.mimg        # runs
```

## Looking at the steps

`mcc` stops where the ending of the output file says:

| output | what is in it |
|---|---|
| `x.ll` | the optimized program, in LLVM's own language |
| `x.gm` | Millet operations on named values |
| `x.mil` | bundles |
| `x.mimg` | the assembled program |

## Options

| option | effect |
|---|---|
| `-O0`, `-O1`, `-O2`, `-O3`, `-Os`, `-Oz` | how to optimize; `-O2` is the default |
| `-I dir`, `-D name` | as in every C compiler, for the files after them |
| `--no-lto` | optimize each file alone, and not the program and the library as one |
| `--member 4,2,32` | make code for a larger machine, which `msim` cannot run |
| `--qbe` | use the small compiler, see below |

## What works

All of C that clang takes, except floating point. `volatile` and 128-bit integers
work, too.

The C library is `cc/lib/libc.c`. It has `printf` and its family, `malloc`,
`qsort`, the common functions for strings and characters, and not much more. A
program contains only the functions that it uses. If it defines a function that the
library has, too, the program's own is used, also by the library.

`<millet.h>` has the machine's system calls as C functions.

## What does not work

You get an error for each of these:

- Calculating with `float` and `double`. The machine has no operations for them,
  and the library has no functions that do it with integers.
- Inline assembly, unless it is empty.
- `__attribute__((destructor))`: nothing runs after `main`.
- `__builtin_frame_address` and `__builtin_return_address`.
- `__attribute__((musttail))`: every call takes a frame until it returns.
- More than 8 MB of data, or in the frame of one function. A constant has 24 bits,
  and that is where an address comes from.
- With `--qbe` also: writing to a `volatile` variable, and `__int128`.

## Programs for the board

The FPGA has room for 1024 bundles, and for calls 63 deep. Data, heap and stack have
to fit into the 32 KB of block RAM, because the compiler does not use the board's
DRAM yet.

Use `-Os`. With it, every program in `cc/tests` fits into the 1024 bundles. With
`-O2`, four of the eleven C programs do not. A program with `printf` in it starts at
about 510 bundles, one with `puts` at 14.

The simulator does not have these limits. A program whose data, or whose largest
array on the stack, does not fit into 32 KB gets a megabyte for its heap and stack
there.

## Other languages

`mcc` also takes `.ll` and `.bc` files. So other languages work if their compiler
can write LLVM's language for this target. For example, C++:

```
clang++ --target=riscv64 -march=rv64ima -mabi=lp64 -O2 -fno-exceptions -fno-rtti \
	-S -emit-llvm -o x.ll x.cc
cc/mcc -o x.mimg x.ll
```

It says `riscv64` because clang does not know Millet. Of the machines it does know,
this one has the same sizes and the same way to pass arguments. Use the clang of
LLVM 22, which is in `cc/build/llvm/bin`. The library has no C++ part, not even
`new`.

## The small compiler

There is a second way from C to `.gm`, with [cproc](https://sr.ht/~mcf/cproc/) and
[QBE](https://c9x.me/compile/). They are small, build in seconds, and optimize
little. LLVM's code is [1.75 times as fast](../inside/riscv.md) on the Embench
programs.

```
make -C cc qbe                        # once: fetches and builds both
cc/mcc --qbe -o hello.mimg hello.c
```

This needs `cc`, `make`, `curl`, `git`, `patch` and `xz`, but no LLVM. It takes `.c`
and `.ssa` files. `.ssa` is QBE's language. With `-o x.ssa` you see what cproc makes.

## How fast is it

```
make -C cc bench                                          # with the board's cache
make -C cc bench MSIM="--cache 32k,4 --mem-latency 60"    # with another one
```

This runs four larger programs in `msim`, and prints
[where their time goes](../tools/speed.md):

| program | what it does |
|---|---|
| `lz.c` | packs and unpacks 48 KB of text, like LZ4 |
| `matrix.c` | one matrix product in two loop orders, one of them bad for the cache |
| `paths.c` | shortest paths on a grid, with a binary heap |
| `words.c` | counts words in a hash table on the heap, and sorts them |

For exact clocks, and another processor to compare with, see
[Compared with a RISC-V core](../inside/riscv.md). How the compiler works is in
[The compiler](../inside/compiler.md).
