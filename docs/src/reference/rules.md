# How a program runs

This page is the specification: what a program means, on the simulator and on the hardware. If
some of the words are new, read [The ideas](../ideas/belt.md) first.

Comments in the code refer to the headings of this page, like this: `(docs: Drop order)`.

## The machine

| | |
|---|---|
| belt | 16 positions |
| slots in a bundle | 4: `A0`, `A1` (compute), `M` (memory), `F` (flow) |
| size of a value | 64 bits, and a tag |
| scratchpad | 64 places in each frame |
| memory | bytes, addresses of 64 bits, the lowest byte of a number first |
| size of a bundle | 16 bytes: 4 slots of 32 bits |
| registers | none |

Bundles start in order, one after the other. The program says when each result lands, and the
order never changes. The hardware may take longer than one clock for a bundle. The program cannot tell.

All times on this page are counted in bundles, not in clocks.

## The belt

`b0` is the value that dropped last, `b15` the oldest one. An operation can only name its inputs
by belt position. Reading a value does not remove it.

Values leave the belt when 16 newer ones have dropped, or when a block, the list of a branch or a
`rescue` drops them. This is not a fault, and nothing reports it.

Reading a position that nothing has dropped to gives a [None](#none-and-nar).

### Drop order

All results that land in a bundle drop at its end, one after the other, in this order:

1. by the bundle in which the operation started, the oldest first,
2. then by slot: `A0`, `A1`, `M`, `F`.

The last one to drop is `b0`.

So a load from three bundles ago drops before the sum that this bundle computes.

```text
bundle 0     m  load ..., 3 -> x                      x lands at the end of bundle 2
bundle 2     a0 add ... -> s
             a1 sub ... -> d

after bundle 2      b0 = d     b1 = s     b2 = x
```

### The belt is static

At every bundle it is known before the program runs which positions hold a value, which
operation made it, and what is in flight. Only the numbers themselves are not known. This is
what lets the assembler [check](checks.md) positions. The rules about
[blocks](#blocks-and-edges) keep it true where several ways meet.

## Phases

The operations of a bundle do not all read the same belt. There are three phases, and each
sees what the ones before it made:

| phase | operations | the belt they read |
|---|---|---|
| 1 | `con`, `none` | they read nothing |
| 2 | all other ALU operations, `load`, `fill` | the belt before the bundle, with the bundle's own constants dropped on it |
| 3 | `store`, `spill`, and everything in slot F | the belt after the bundle: all that lands at its end has dropped |

So `a = b + 5`, and then storing `a`, is one bundle:

```mil
    a0  con 5                ; b0 for the add
    a1  add b0, b1           ; b1 was b0 before the bundle
    m   store b3, 0, 8, b0   ; b0 is the sum, b1 the 5
```

```text
                             b0      b1      b2      b3
before the bundle         │   b   │  addr │
phase 2 reads             │   5   │   b   │  addr │
phase 3 reads             │  sum  │   5   │   b   │  addr │
```

When you count positions, remember:

- **A constant moves the others for its own bundle.** With one `con` next to an `add`, what was
  `b0` is `b1` for the `add`. With two of them, and a `load`, the one in A1 is `b0` and the one in
  A0 is `b1`.
- **Phase 3 sees everything that lands at the end of the bundle.** That is what its own ALU
  operations made, and older results that are due. Its own results of a longer latency are not
  there yet.
- **Two computations of one bundle cannot use each other's results.**
- **What slot F makes comes last.** The results of a `call` or a `sys` drop after phase 3. So the
  store next to a `call` does not see them. That store is done before the called function
  starts.

The phases do not change the [drop order](#drop-order).

## Latency

An operation of latency *L* that starts in bundle *t* lands at the end of bundle *t + L − 1*. So
latency 1 means the end of its own bundle.

Phase 3 can read the result in the bundle where it lands. ALU operations and loads can
read it in the next one.

```text
load with delay 4
bundle        t       t+1      t+2      t+3      t+4
              load                      lands
                                        store,   add, load
                                        branch   can use it
                                        can use it
```

| operation | latency |
|---|---|
| all ALU operations but those below | 1 |
| `mul` | 3 |
| `fill` | 3 |
| `div`, `divu`, `rem`, `remu` | the program says: 4 to 63 |
| `load` | the program says: 3 to 63 |
| `call`, `calli`, and `sys` with a result | 1 |

**Only the bundles of its own frame count.** The bundles of a called function do not.

**There is a limit to how much can be in flight:**

- Each ALU slot can have one division.
- A frame can have eight loads with a delay over 3. Loads with a delay of 3, and `fill`, do not
  count.

The assembler refuses to start more (`E10`). In an image, the new division takes the place of the old
one, and a ninth load that of the oldest. The result that lost its place never drops.

**The latency does not depend on the hardware.** If a result is not ready in the bundle where it
lands, the hardware waits there.

## Blocks and edges

A block (`.ebb`) has one entry and any number of exits. A branch can only go to the start of a
block.

A block declares its **arity**, the number of values it takes. They are `b0` to `b(k-1)`. Every way
into the block has to bring at least that many. When the block starts, everything
behind them is removed from the belt.

These are the ways into a block:

- a branch that is taken,
- the bundle right in front of it, if that does not branch away. So a `brt` or `brf` at the
  end of a block has two ways out, and both are checked.

A function (`.func`) is a block that also starts a [frame](#frames).

### Results that land after a branch

A branch does not wait for what is in flight. Such a result keeps counting down, and lands in the
block that runs next, or in one after it.

The belt must be the same whichever way a block was reached. In the first round of a loop, the results
of earlier rounds do not exist. `retire n` fills the gap. It says that `n` results from earlier bundles land
at the end of this one. For each one that does not come, it drops a None.

- The Nones drop first, before the real results. The missing results would have been the
  oldest, so all others land where they always do.
- Only results from earlier bundles count, not those that this bundle makes itself.
- There can be one `retire` in a bundle, in slot A0 or A1. A second one is a fault.
- If more than `n` results land, `retire` does nothing. The assembler refuses that (`E11`).

The assembler works out by itself what is in flight at the start of each block. A `retire` is
needed only where a result comes on some ways and not on others (`E9`).

Three transfers bring nothing along:

| | what is in flight |
|---|---|
| `call` | stays with the caller, and lands there after the return |
| `retn` | is thrown away |
| `bri` | nothing may be (`E9`), because the assembler does not know where it goes |

## Reshaping the belt

There are two ways to bring the values that a block wants: a list behind the branch, and `rescue`.

| | operands | result |
|---|---|---|
| `br`, `brt`, `brf` or `bri` with a list | 1 to 7 positions | if the branch is taken, the first one in the list becomes `b0`, the second `b1`, and so on |
| `rescue mask` | 16 bits, bit *i* for `b_i` | the chosen values keep their order. The newest of them becomes `b0` |

Everything else is removed from the belt.

- They read their positions in phase 3, so they can name what their own bundle made.
- They change the belt after everything else in the bundle.
- What is in flight does not change. It lands on the new belt.

About the list:

- A branch does not need one. Without it, the belt stays as it is.
- **A branch that is not taken changes nothing.** The next bundle finds the belt as if there were no list.
- A position can be in the list more than once.
- The list is stored in the bits of slot M. So a bundle with a list has no `load`, `store`, `spill`
  or `fill` (`E3`).
- The order is the opposite of the one in `call` and `retn`, where the *last* value in the list
  becomes `b0`.

`rescue` is in slot F. So a bundle with a `rescue` cannot branch.

## Calls and returns

### Frames

A call makes a new frame: an empty belt with only the arguments on it, an empty scratchpad, and a
return address, which no program can see. The called function cannot reach anything in the
caller's frame.

### Calls

```mil
call f, b_a, b_b, b_c        ; 0 to 3 arguments
calli b_f, b_a -> 1          ; the function's number is on the belt; 1 result
```

The arguments drop onto the new belt in the order of the list, so the last one is `b0`. Their number
must match the declaration of the function.

For the caller, a call is one operation of latency 1. The results drop at the end of its bundle, as those
of slot F. What the caller has in flight waits meanwhile, and goes on after the return as if there had been no
call.

`calli` says how many results it expects, because the assembler cannot know which function it
will call. If that number is wrong, it is a fault.

### Returns

```mil
retn b_x, b_y, b_z           ; 0 to 3 results
```

The results drop onto the caller's belt in the order of the list, so the last one is `b0`. The frame is gone, and so
is what it still had in flight.

A `retn` from `main` ends the program with exit code 0.

## Loads and stores

```mil
load  b_addr, offset, width, zero|sign, delay
store b_addr, offset, width, b_value
```

- `width` is 1, 2, 4 or 8 bytes. A shorter value is extended to 64 bits with zeros or with its
  sign.
- `offset` is −1024 to 1023 for a load, and −4096 to 4095 for a store.
- An address does not have to be a multiple of the width.

**A load reads memory when it starts.** It sees all stores from the bundles before it, and none from its
own bundle or later ones, also if they run before it lands. The assembler warns if it can tell that a store
hits a load in flight (`E8`).

> This will change. It is decided that a load will see what memory holds when it *lands*, as on
> the Mill ([map](https://github.com/mkmik/millet/blob/main/docs/map/mem/load-as-landing.md)).
> Until then, do not store to an address that a load in flight is reading.

A page of memory (4 KB) exists when a `.data` section covers a part of it, or when something was stored to
it. The rest of such a page is zero. A load from a page that does not exist drops a
[NaR](#none-and-nar). A store makes the page.

## Scratchpad

```mil
spill s5, b_x                ; writes at the end of its bundle
fill  s5                     ; drops the value, latency 3
```

The scratchpad has 64 places, `s0` to `s63`, for each frame. The number is a part of the instruction and
cannot be computed.

A `fill` sees the `spill`s from the bundles before it, not one from its own bundle.

`load`, `store`, `spill` and `fill` all need slot M, so a bundle can have only one of them.

## None and NaR

Every value on the belt and in the scratchpad has a tag: plain, **None** or **NaR**.

**Where they come from:**

| from | tag |
|---|---|
| `none` | None |
| a belt position or scratchpad place that nothing was written to | None |
| a `load` from memory that does not exist | NaR |
| a division by zero, or the smallest signed number divided by −1 | NaR |

The 64 bits of a NaR say what failed and in which bundle.

**Computing with them.** If an input is a None, the result is a None. If not, and an input is a NaR,
the result is that NaR, with the same bits. So a None wins. It means that the
operation was not supposed to happen, and then it must not report a failure.

**`pick` is different.** Only the tag of the value it takes counts, not that of the other one. If the
condition itself is a None or a NaR, that is the result.

**Where it ends.** These operations have an effect outside of the belt, so they cannot pass a tag on:

| operation | with a None | with a NaR |
|---|---|---|
| `store`: value or address | does nothing | fault |
| `brt`, `brf`: condition | fault | fault |
| `bri`, `calli`: target | fault | fault |
| `sys`: anything it reads | fault | fault |

`spill` and `fill` keep the tag. Memory cannot.

`isnar` and `isnone` drop 1 or 0, and are never a fault.

## System calls

`sys` reads `b0`, `b1` and `b2`, as they are at the end of its bundle.

| code | does | result |
|---|---|---|
| 0 | ends the program; the exit code is `b0 & 0xff` | |
| 1 | writes `b2` bytes from address `b1` to file `b0` | how many were written |
| 2 | reads up to `b2` bytes from file `b0` to address `b1` | how many were read |
| 3 | reads one byte from the standard input | the byte, or all ones at the end |
| 4 | writes the byte `b0 & 0xff` to the standard output | |
| 5 | says how the last program ended that the board's monitor ran | `kind << 24 \| code << 16 \| bundle`, or 0 |
| 6 | runs the program that the board's monitor has loaded | does not return |

Codes 5 and 6 are for [the monitor](../inside/monitor.md). `kind` is 1 for an exit, and `code` is the exit
code then. It is 2 for a `halt`, and 3 for a fault, where `code` is the number of the fault. In
`msim`, code 5 drops 0, and code 6 is a fault, as it is on the board for all other programs.

## How a program starts and ends

It starts at the function that `.entry` names, or at `main`. That function takes no arguments.

| end | exit code of `msim` |
|---|---|
| `sys 0` | `b0 & 0xff` |
| `retn` from the first function | 0 |
| `halt` | 3, with a message. It is for "this must not happen" |
| a fault | 70, with a message that says what happened and where |
