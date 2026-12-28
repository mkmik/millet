# Bundles

**In short:** a bundle is up to four operations that start together. The
processor can start one bundle per clock. The program decides what goes into it.

## Four slots

A bundle has four places, called **slots**. Each is for one kind of operation:

```text
┌───────────┬───────────┬───────────┬───────────┐
│    a0     │    a1     │     m     │     f     │
│  compute  │  compute  │  memory   │   flow    │
├───────────┼───────────┼───────────┼───────────┤
│ add, sub  │ the same  │ load      │ branch    │
│ compare   │ as a0     │ store     │ call      │
│ con       │           │ spill     │ return    │
│ ...       │           │ fill      │ reorder   │
└───────────┴───────────┴───────────┴───────────┘
```

In the source, each line starts with its slot. An empty line ends the bundle:

```mil
    a0  con 2
    a1  con 3

    a0  add b0, b1
    f   sys 0
```

These are two bundles. A slot that is not mentioned does nothing.

## Which result drops first

The results of one bundle drop in the order of the slots: `a0`, `a1`, `m`, `f`.
So the later slot ends up newer:

```text
                b0    b1
a0  con 2
a1  con 3     │  3  │  2  │
```

## Steps inside a bundle

The operations of a bundle can use each other's results, in one direction. A
bundle has three **phases**, and each sees what the ones before it made:

```mermaid
flowchart LR
    P1["phase 1: constants<br/>con, none"] --> P2["phase 2: computation<br/>add, sub, load, ..."] --> P3["phase 3: effects<br/>store, spill, branch, call"]
```

So this is one bundle:

```mil
    a0  con 1 -> one
    a1  sub %left, %one -> left1    ; uses the constant beside it
    f   brt %left1, loop            ; uses the result of the subtraction
```

`brt` branches if a value is not zero. So "count down and repeat" is one step.

What does *not* work: `a1` cannot use the result of an `add` in `a0`, because both
are in phase 2. The second one has to go into the next bundle.

## Counting positions

Phases change how you count. In the bundle above, the constant is already on the
belt when the `sub` reads it. So for the `sub`, everything else is one position
further back than it was before the bundle. The branch reads the belt when both
results have dropped.

You do not have to work this out. A name like `%one` always finds the right
position.

## Why do it this way

The processor does not have to find out which operations can run together,
because the program says so. That saves a large part of the hardware of an
ordinary fast processor.

The price: somebody has to fill the bundles well. That is you, or
[`mspec`](../guide/gm.md), which does it for you.

Next: [Blocks and branches](blocks.md).

Exact rules: [Phases](../reference/rules.md#phases).
