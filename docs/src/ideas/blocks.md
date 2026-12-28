# Blocks and branches

**In short:** code is made of blocks. You can only branch to the start of a block,
and each block says how many values it wants on the belt.

## The problem

The position of a value depends on what ran before. So what is in `b1` at a place
that two ways lead to? It has to be the same thing, whichever way was taken.

```mermaid
flowchart TD
    A["start"] -->|"brings sum, n"| L
    L["loop<br/>wants b0 = sum, b1 = n"] -->|"again: brings sum, n"| L
    L -->|"finished"| D["done"]
```

## The solution

Each block says what it takes:

```mil
.ebb loop(sum, n)
```

`.ebb` starts a block. (It is short for *extended basic block*: one way in, any
number of ways out.) This one takes two values. When it starts, they are `b0` and
`b1`, and everything behind them is gone.

Every branch to `loop` must bring them, in this order. The assembler checks that
there are enough of them. It cannot check that they are the right ones.

## The branches

| operation | goes to `loop` |
|---|---|
| `br loop` | always |
| `brt b1, loop` | if `b1` is not zero (*true*) |
| `brf b1, loop` | if `b1` is zero (*false*) |

`bri b1` goes to the block whose number is in `b1`. It is for jump tables.

If a branch is not taken, the next bundle runs. That may be the start of the next
block. Then the values this block wants have to be there, just as after a branch.

## Putting them in order

After some work, the values that a block wants are somewhere on the belt. So a
branch can say where they are, in a list behind the label. The first one becomes
`b0`. Everything that is not in the list is gone:

```text
                          b0      b1      b2      b3
before                 │   n1  │  sum1 │  one  │  sum  │
brt b0, loop, b1, b0
taken: `loop` finds    │  sum1 │   n1  │
not taken              │   n1  │  sum1 │  one  │  sum  │
```

If the branch is not taken, the list does nothing.

A list has up to 7 positions, and takes the place of the memory operation in its
bundle. If that place is needed, there is **`rescue`**. It takes the positions to
keep, one bit for each, and leaves them in their order:

```text
                   b0      b1      b2      b3      b4
before          │  sum1 │   x   │   n1  │  one  │   p1  │
rescue 0b10101      ↑               ↑               ↑        keep 0, 2 and 4
after           │  sum1 │   n1  │   p1  │
```

`rescue` can keep all 16. It is an operation of its own, in the slot for branches. So
it runs in a bundle before the branch.

Neither of the two computes anything.

Next: [Calls](calls.md).

Exact rules: [Blocks and edges](../reference/rules.md#blocks-and-edges),
[Reshaping the belt](../reference/rules.md#reshaping-the-belt).
