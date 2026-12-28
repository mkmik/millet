# Loops that overlap

**In short:** a loop can start the next round before the last one is finished.
Then other rounds do their work while one waits for its load.

## The idea

Copying a byte takes a load and a store, and the load takes 3 bundles.
`examples/memcpy.mil` copies one byte after the other, and needs 4 bundles for
each. `examples/memcpy_pipelined.mil` needs 2:

```text
bundle      0      1      2      3      4      5      6      7
            ├─ round 0 ─┤ ├─ round 1 ─┤ ├─ round 2 ─┤ ├─ round 3 ─┤

byte 0      load ─ ─ ─ ─ lands   store
byte 1                    load ─ ─ ─ ─ lands   store
byte 2                                  load ─ ─ ─ ─ lands   store
```

Each round starts the load of one byte, and stores the byte that the round before
it loaded. So when the loop branches back, a load is still in flight. That is
allowed. It lands in the next round.

## The code

```mil
.ebb mp_loop(dst, src, left, _, _, _, one)
    a0  sub %left, %one -> left1
    a1  retire 1                    ; the last round's load lands here
    m   load %src, 0, 1, zero, 3 -> byte
    f   rescue 0b100001111          ; keeps left1, byte, dst, src, one

    a0  add %src, %one -> src1
    a1  add %dst, %one -> dst1
    m   store %dst, -1, 1, %byte    ; the last round's byte
    f   brt %left1, mp_loop
```

Both bundles need the memory slot. So the branch cannot have
[a list](loops.md#when-the-list-does-not-fit), and the values have to be in their places without one.
The belt behind the last bundle is `dst1`, `src1`, `left1`, `byte`, `dst`, `src`, `one`. The block
takes seven values, but nobody reads the three in the middle. `_` says that they have no name.

## The first round

In the first round there is no earlier load. But the belt has to look the same in
every round, or all positions would be wrong.

That is what `retire 1` is for. It says: one result from an earlier bundle lands
here. If the result comes, `retire` does nothing. If not, it drops a None in its
place:

```text
                         b0       b1
round 0                │ left1 │  None  │     no load yet: retire drops a None
round 1 and later      │ left1 │  byte  │     the load lands
```

The first round then stores that None, and
[storing a None does nothing](../ideas/metadata.md). So the first round can run
the same code as all others, and the loop needs no extra code in front of it.

## The last round

The loop runs one round more than there are bytes, to store the last one. That
round also loads the byte behind the source. Nobody uses it, and `retn` throws
away what is still in flight. So the loop needs no extra code behind it, either.

The extra load is harmless even if there is no memory at its address. It would
make a NaR that nobody uses.

## Before you use this

- Each byte is loaded before the one in front of it is stored. So source and
  destination must not overlap.
- The assembler works out what is in flight at the start of each block. It tells
  you if a `retire` is missing or has the wrong number (`E9`, `E11`).
- `mspec` and the C compiler do not make such loops yet. You have to write them by
  hand.

Exact rules:
[Results that land after a branch](../reference/rules.md#results-that-land-after-a-branch).
