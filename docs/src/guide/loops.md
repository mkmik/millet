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
    f   brt %n1, loop, %sum1, %n1

    f   br done, %sum1

.ebb done(sum)
    f   sys 0
```

The block `loop` takes two values. Each round makes new ones, `sum1` and `n1`. The
branch lists them behind the label, in the order in which `loop` wants them:

```text
                               b0      b1      b2      b3
the loop starts             │  sum  │   n   │
con 1, add                  │  sum1 │  one  │  sum  │   n   │
sub                         │   n1  │  sum1 │  one  │  sum  │ ...
brt %n1, loop, %sum1, %n1   │  sum1 │   n1  │                      the next round
```

The way from `main` into the loop has to bring the same two values, and it does
without a list: `sum` is `b0`, because `a1` drops last.

The last `brt` is not taken. Then its list does nothing, and the whole belt is still
there. So the `br` behind the loop can name `sum1`.

The program exits with 15. It takes 13 bundles: 1 to start, 2 for each round, and
2 to end.

## Saving a bundle

Each round makes the constant 1 again. That takes an ALU slot, so there is none left
for the `sub`, and it needs a second bundle. Make the constant once, in front of the
loop, and take it along:

```mil
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.func main(0) -> 0
    a0  con 5 -> n
    a1  con 0 -> sum

    a0  con 1 -> one

.ebb loop(one, sum, n)
    a0  add %sum, %n -> sum1
    a1  sub %n, %one -> n1
    f   brt %n1, loop, %one, %sum1, %n1

    f   br done, %sum1

.ebb done(sum)
    f   sys 0
```

Now a round is a single bundle: it adds, counts, branches, and puts the belt in
order. The program takes 9.

## When the list does not fit

A list has up to 7 positions, and a bundle with a list cannot load or store. There are
two ways around that:

- **No list.** Look at the order in which the loop's values drop, and declare the block
  that way. [Loading in a loop](#loading-in-a-loop) has an example.
- **`rescue`**, in an earlier bundle. It takes out what is in between and keeps the
  order. `examples/memcpy_pipelined.mil` does that.

## A mistake the assembler does not find

It checks *how many* values a branch brings, not which ones. In the first version,
write `%n1, %sum1` in the list. The next round takes `n1` for the sum and `sum1` for
the counter. The loop runs on and on.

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

It needs no list. The values drop in the order `count1`, `p1`, `byte`, and the block
takes them as they are.

But most slots of these three bundles are empty, because everything waits for the
load. [Loops that overlap](overlapped-loops.md) use that time.
