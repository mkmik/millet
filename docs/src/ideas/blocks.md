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

## Putting them in order

After some work, the values that a block wants are somewhere on the belt. Two
operations move them to the front. They compute nothing.

**`conform`** takes a list. The first one in it becomes `b0`:

```text
                   b0      b1      b2      b3
before          │   n1  │  sum1 │  one  │  sum  │
conform b1, b0
after           │  sum1 │   n1  │
```

**`rescue`** takes the positions to keep, one bit for each, and leaves them in
their order:

```text
                   b0      b1      b2      b3      b4
before          │  sum1 │   x   │   n1  │  one  │   p1  │
rescue 0b10101      ↑               ↑               ↑        keep 0, 2 and 4
after           │  sum1 │   n1  │   p1  │
```

`conform` can take up to 6 positions, `rescue` all 16.

## The branches

| operation | goes to `loop` |
|---|---|
| `br loop` | always |
| `brt b1, loop` | if `b1` is not zero (*true*) |
| `brf b1, loop` | if `b1` is zero (*false*) |

`bri b1` goes to the block whose number is in `b1`. It is for jump tables.

If a branch is not taken, the next bundle runs. That may be the start of the next
block. Then the values this block wants have to be there, just as after a branch.

Next: [Calls](calls.md).

Exact rules: [Blocks and edges](../reference/rules.md#blocks-and-edges).
