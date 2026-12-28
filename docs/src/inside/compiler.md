# The compiler

**In short:** the first half of the compiler knows C but not the machine. The second half
knows the machine but not C. Between them is `.gm`: a list of operations on named
values.

## The steps

```mermaid
flowchart TD
    subgraph A["for any machine"]
        C[".c"] -->|"clang"| BC["LLVM's language"]
        BC -->|"llvm-link, opt: program and library<br/>as one, optimized"| BC2["LLVM's language"]
        BC2 -->|"llc, with the Millet target"| GM[".gm"]
        GM -->|"mld: only what the program uses"| GM2["one .gm"]
    end
    GM2 -->|"mspec: bundles, belt, scratchpad"| MIL[".mil"]
    MIL -->|"mas: checks, bits"| IMG[".mimg"]
```

The steps in the box know nothing about slots or the belt. `mspec` is the first that does.

The Mill is a family of processors with different numbers of slots and belt positions.
So its compilers write code for no processor in particular, and a program called the
**specializer** makes the code for the one it will run on. `mspec` is Millet's.

The Millet target is a plugin that LLVM's own programs load. So nobody has to build LLVM,
which takes hours. But a plugin fits only one version, and that is 22.

With `--qbe`, cproc and QBE take the place of clang and LLVM. From `.gm` on, all is the
same.

## From C to operations

Both targets, LLVM's and QBE's, make the same kind of code.

**Values.** There are as many as the program needs, each with a name. Where two ways meet,
the block has parameters, and each branch says what it brings.

**Calls.** The first three arguments go on the belt, the rest in memory. A function always
returns at least one value. With LLVM, a struct of two or three values also comes back on the
belt. Belt and scratchpad belong to one call, so there is nothing to save.

**32-bit numbers.** All operations work on 64 bits. After an addition of two `int`, the
upper half can be wrong. Two shifts put it right. The compiler adds them only where the
upper half matters: in a comparison, a division, a shift to the right, or when the number
becomes a `long` or an index.

**Divisions.** Each one gets a delay of 4, the shortest there is. `mspec` makes it longer
if there is other work to do meanwhile. The core waits for the rest.

## Memory

`mld` decides what goes where:

| address | what |
|---|---|
| `0x0` | nothing, so using a null pointer is a fault |
| `0x1000` | the stack pointer, then `argv` for `main` |
| `0x1018` | the program's data |
| after it | the heap, which grows up |
| below `0x8000` | the stack, which grows down |

Arrays, structs, and variables whose address is taken are on the stack. Most functions need
no stack at all.

There is no register for the stack pointer, so it is in memory, too. A function that needs
a part of the stack starts with `frame 48 -> sp, old`, and `mspec` makes the loads and stores
for that. A function that calls no other one does not have to change the stack pointer.

## How `mspec` makes the bundles

1. **Read.**
2. **Simplify.** A block with one way into it becomes a part of the block that leads there.
   What nobody needs is left out.
3. **Decide what crosses.** Where several ways meet, it picks the values that go along on
   the belt. The others wait in the scratchpad. Such a value is written there once, right
   after it was made, and can be read back everywhere.
4. **Schedule**, one block after the other, and one bundle after the other. At each bundle it knows
   what is on the belt. An operation starts early only if everything that is still needed
   fits, too.
5. **Agree on an order.** Where ways meet, the belt must look the same on all of them. The
   way that is taken most decides. In a loop that is the way back, and how the belt looks
   there is known only when the loop is done. So all of this runs a few times, and the best
   result counts.
6. **Hand out scratchpad places.** Two values share one if they are never needed at the same
   time. If the 64 places are not enough, some values move to the stack, and it starts again
   from step 2.
7. **Check.** It follows every value through the finished bundles, to find its own mistakes.

Two limits:

- Rounds of a loop [never overlap](../guide/overlapped-loops.md). Everything has landed
  before a branch leaves a block.
- Memory cannot keep a NaR. So in a function that has values waiting on the stack, a load
  or division that fails is a fault, even if nobody looks at its result.

## Where to find it

| directory or file | what |
|---|---|
| [`cc/mcc`](https://github.com/mkmik/millet/blob/main/cc/mcc) | runs all the steps |
| [`cc/llvm/`](https://github.com/mkmik/millet/tree/main/cc/llvm) | the target for LLVM |
| [`cc/qbe/millet/`](https://github.com/mkmik/millet/tree/main/cc/qbe/millet) | the target for QBE |
| [`cc/lib/`](https://github.com/mkmik/millet/tree/main/cc/lib) | the C library |
| [`millet-asm/src/link.rs`](https://github.com/mkmik/millet/blob/main/millet-asm/src/link.rs) | `mld` |
| [`millet-asm/src/spec/`](https://github.com/mkmik/millet/tree/main/millet-asm/src/spec) | `mspec` |

Each file starts with an explanation.

QBE and cproc are not in this repository. The `Makefile` downloads a fixed version of each
and patches it. The patches add the target, and fix two mistakes: QBE could change the order
of two calls (`cc/tests/order.c`), and cproc made 6 out of the constant `6 || 0`, not 1.

## Tests

```
make -C cc test                       # at every -O level, and with --no-lto
make -C cc test-qbe                   # with --qbe
```

These compile each program in `cc/tests` and `cc/bench` twice: with your computer's own C
compiler, and for Millet. Both have to print the same, and exit with the same code.

To run one on the simulated hardware as well, and compare every bundle:

```
make -C hw test                       # once: builds the simulated core
cc/mcc -o sort.mil cc/tests/sort.c
hw/sim/run_tests.sh hw/build/obj_core/Vtb_core sort.mil
```
