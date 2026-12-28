# Loops

This page adds up 5, 4, 3, 2 and 1: first in a plain way, then in fewer bundles.

## A plain loop

```mil
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.func main(0) -> 0
    a0  con 5 -> n
    a1  con 0 -> sum

.ebb loop(sum, n)
    a0  con 1 -> one
    a1  add %sum, %n -> sum1

    a0  sub %n, %one -> n1
    f   conform %sum1, %n1

    f   brt %n1, loop

.ebb done(sum, n)
    f   sys 0
```

The block `loop` takes two values. Each round makes new ones, `sum1` and `n1`.
Before the branch, `conform` puts them where `loop` wants them:

```text
                          b0      b1      b2      b3
the loop starts        │  sum  │   n   │
con 1, add             │  sum1 │  one  │  sum  │   n   │
sub                    │   n1  │  sum1 │  one  │  sum  │ ...
conform %sum1, %n1     │  sum1 │   n1  │
brt %n1, loop          the loop starts again, with the same layout
```

The way from `main` into the loop has to bring the same two values, and it does:
`sum` is `b0`, because `a1` drops last.

The program exits with 15. It takes 17 bundles: 1 to start, 3 for each round, and
1 to end.

## Saving a bundle

`conform` and `brt` both need slot `f`, so they cannot share a bundle. But this
loop can do without the `conform`. After the `sub`, the belt starts with
`n1, sum1`. So let the block take its values in that order:

```mil
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.func main(0) -> 0
    a0  con 5 -> n
    a1  con 0 -> sum
    f   conform %n, %sum

.ebb loop(n, sum)
    a0  con 1 -> one
    a1  add %sum, %n -> sum1

    a0  sub %n, %one -> n1
    f   brt %n1, loop

.ebb done(n, sum)
    f   conform %sum

    f   sys 0
```

Now a round takes 2 bundles. The `conform` is in front of the loop, where it runs
only once.

This is a good way to write any loop: look at the order in which its values drop,
and declare the block that way. If other values are in between, `rescue` leaves
them out and keeps the order. `examples/arraysum.mil` does that.

## A mistake the assembler does not find

It checks *how many* values a branch brings, not which ones. In the first version,
leave out the `conform` and put `brt %n1, loop` into the second bundle. The next
round takes `n1` for the sum and `sum1` for the counter. The loop never ends.

`msim --max-bundles 100 --trace` shows such a mistake quickly.

## Loading in a loop

A load takes at least 3 bundles, and the loop can do its other work meanwhile.
`examples/strlen.mil` counts the bytes of a string, with 3 bundles for each:

```mil
.ebb sl_loop(last, p, count)
    a0  con   1 -> one
    a1  add   %count, %one -> count1
    m   load  %p, 0, 1, zero, 3 -> byte

    a0  add   %p, %one -> p1

    f   brt   %byte, sl_loop                ; the load lands here
```

It needs no `conform`. The values drop in the order `count1`, `p1`, `byte`, and
the block takes them as they are.

But most slots of these three bundles are empty, because everything waits for the
load. [Loops that overlap](overlapped-loops.md) use that time.
