# The belt

**In short:** the belt holds the last 16 results. `b0` is the newest, `b15` the
oldest. Every new result moves all others back by one.

## Naming a value by its age

An operation reads belt positions and makes a new value:

```mil
add b0, b1
```

means "add the newest value and the second newest". The sum becomes the new
`b0`. This is called a **drop**: the result drops onto the belt.

Here are three operations, one after the other:

```text
                b0    b1    b2
con 2         │  2  │
con 3         │  3  │  2  │
add b0, b1    │  5  │  3  │  2  │
```

`con` makes a constant. Reading does not remove anything: after the `add`, 3 and
2 are still there, one position further back.

## The same value has many names

A value keeps moving, so its name keeps changing. The 2 above was `b0`, then
`b1`, then `b2`. This takes getting used to. You can count positions by hand, or
give a value a name and let the assembler count:

```mil
con 2 -> x
con 3 -> y
add %x, %y -> sum
```

Both ways make the same program, bit for bit.

## Falling off

The belt has 16 positions. When one more value drops, the oldest one is gone:

```text
             b0   b1   b2        b13  b14  b15
           │ 16 │ 15 │ 14 │ ... │  3 │  2 │  1 │
17 drops   │ 17 │ 16 │ 15 │ ... │  4 │  3 │  2 │   the 1 is gone
```

Nothing happens to warn the running program. Most values are used soon after they
are made, so this is usually fine. A value that is needed much later goes to the
**scratchpad**, which has 64 places with fixed numbers:

```mil
spill s3, b0        ; keep b0 in place 3
...
fill s3             ; drop it onto the belt again
```

## Why do it this way

- **A result needs no name.** So instructions are shorter.
- **Nothing is overwritten.** A value is made once and never changes. With
  registers, an instruction that writes to `r3` must not do so before everybody
  has read the old `r3`. Fast processors have special hardware for that. Here the
  problem does not exist.
- **The belt is known before the program runs.** The assembler can work out
  which value is where at every point of the program. So it can check the
  positions you write.

Next: [Bundles](bundles.md), or how several operations run at once.

Exact rules: [The belt](../reference/rules.md#the-belt).
