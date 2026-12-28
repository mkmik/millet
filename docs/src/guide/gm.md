# Without slots and belt

**In short:** a `.gm` file says what to compute. `mspec` decides which operations
go together, what stays on the belt, and what waits in the scratchpad.

## The same loop again

This is `sum.gm`:

```text
.func main(0) -> 0
    con 5 -> n
    con 0 -> zero
    br loop(%zero, %n)

.ebb loop(sum, left)
    add %sum, %left -> sum1
    con 1 -> one
    sub %left, %one -> left1
    brt %left1, loop(%sum1, %left1)
    br done

.ebb done(0)
    sys 0, %sum1
```

There are no slots, no bundles, no positions and no `.member` line.

```
target/release/mspec sum.gm > sum.mil
target/release/msim sum.mil
```

The loop that `mspec` makes takes 1 bundle per round, as the better one in
[Loops](loops.md) does:

```mil
.ebb loop(left, sum, one)
    a0  add %sum, %left -> sum1
    a1  sub %left, %one -> left1
    f   brt %left1, loop, %left1, %sum1, %one
```

It keeps the constant 1 on the belt and does not make it again in every round.

## What is different from `.mil`

- **One operation per line.** The order of the lines is not the order in which they
  will run.
- **A value can be read everywhere after it was made**, also in other blocks. Above,
  `done` reads `%sum1`, which `loop` made.
- **A block takes parameters only for what differs** from one way in to another. Here
  that is `sum` and `left`. Each branch says what it brings: `loop(%sum1, %left1)`.
- **`bri` brings nothing.** A block that it can go to has no parameters. It can still read
  every value that was made before it.
- **`con &name` is the only way to the address of a block.** `mspec` leaves out blocks that nobody names,
  and moves the others around. So `&name` plus 1 is not the next block.
  And if a block only goes on to another one, both can have the same address.
- **Values that do not fit on the belt wait somewhere else**: first in the scratchpad, then on the
  stack, if `.def __sp` says where that is. Memory cannot hold a [NaR](../ideas/metadata.md), so there
  a value that is one stops the program, even if nobody would have needed it.
- **`sys` lists what it reads**, `b0` first: `sys 1, %fd, %buf, %len`.
- **A division has the shortest delay that is allowed.** `mspec` makes it longer if
  there is other work to do.
- **After a `brt` or `brf`, a `br`** is for the way that is taken more often.
- **`frame 48 -> sp, old`**, first in a function, gives it 48 bytes on the stack.
  `%sp` is their address. `%old` is where the caller's part starts.

`call` and `retn` are as in `.mil`: the last value in the list is `b0` on the other
side. So `call f, %x, %y` goes with `.func f(y, x) -> 1`.

## For other machines

The file says nothing about the machine, so it also works for a larger one. This
is for 4 ALU slots, 2 memory slots and a belt of 32:

```
target/release/mspec --member 4,2,32 sum.gm
```

Nothing can run the result yet. The assembler, the simulator and the core know only
the one machine. But you can see how much a larger one would help. This is a part
of what `mspec --table it examples/ilp/life.gm` prints for the main loop of the Game
of Life:

```text
bundles for one pass through `it`, and the speedup over 2 ALU + 1 memory slot with 16 belt positions
 ALU mem      belt 16        belt 32        belt 64
   2   1      41  1.00x      38  1.08x      38  1.08x
   3   2      30  1.37x      28  1.46x      27  1.52x
   4   2      26  1.58x      22  1.86x      22  1.86x
   8   2      27  1.52x      17  2.41x      17  2.41x
```

With more slots, a longer belt matters more: the values in between need a place.

## Several files

`mld` is the linker. It puts `.gm` files together, decides which address the data
gets, and leaves out what the program does not use:

```
target/release/mld a.gm b.gm -l lib.gm > all.gm
```

The files after `-l` are libraries. `mld` adds these lines to the language:

| line | meaning |
|---|---|
| `.data @name 8` | data with a name, at an address that `mld` picks, a multiple of 8 |
| `@name`, `@name+16` | that address, in a `con` or a `.u64`. For a function: its number, for `calli` |
| `.local name` | other files do not see this name |
| `.weak name` | if another file defines this, too, that one counts |
| `.alias name other` | a second name for something in this file |
| `.align name 2` | the address of this function is a multiple of 2 |
| `.init name 101` | this function runs before `main`, lower numbers first |

## What it cannot do

`mspec` never lets two rounds of a loop [overlap](overlapped-loops.md). That still
takes a person.

How it works is in [The compiler](../inside/compiler.md). The complete description of
the two languages is at the top of
[`spec/mod.rs`](https://github.com/mkmik/millet/blob/main/millet-asm/src/spec/mod.rs)
and [`link.rs`](https://github.com/mkmik/millet/blob/main/millet-asm/src/link.rs).
