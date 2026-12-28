# The core

**In short:** the core works on up to six bundles at once, each in a different stage. The
belt holds no values, only the numbers of the registers they are in.

This page is about
[`millet_core.v`](https://github.com/mkmik/millet/blob/main/hw/rtl/millet_core.v).

## Six stages

One bundle takes six clocks. But every clock a new one can start, because each stage
works on another bundle:

```text
clock        1    2    3    4    5    6    7    8    9
bundle 0     F    D    R    X    Y    Z
bundle 1          F    D    R    X    Y    Z
bundle 2               F    D    R    X    Y    Z
bundle 3                    F    D    R    X    Y    Z
```

| stage | what happens |
|---|---|
| **F**, fetch | read the bundle, and guess where the next one is |
| **D**, decode | find out which register each belt position stands for, and what the belt looks like after this bundle |
| **R**, read | read the registers |
| **X**, execute | both ALUs compute, and the address for the memory is added up. The operands of stores, spills and slot F are read |
| **Y**, memory | loads read, stores write, faults stop the program. A branch finds out if the guess was right |
| **Z**, write | results go to the registers |

## No hardware to find parallel work

A processor that finds parallel instructions by itself compares them all with each other,
renames registers, and puts the results back in order. This core does none of that. The
bundle says what runs together, and the program says when each result lands. The core only
has to have the result there by then.

A result does not have to go through a register first. It goes from the output of an ALU
straight to the input of either ALU, so the next bundle can use it.

## How phases fit in

The operations of a bundle [use each other's results](../ideas/bundles.md#steps-inside-a-bundle).
That does not make the clock slower, because they are in different stages:

```text
stage         D         R         X            Y
constants     known ────────────→ used by the ALUs
ALU results                       made ──────→ used by store and branch
```

One thing does not fit. The *address* of a store is added up in stage X, at the same time
as the ALUs compute. So it cannot use a result of its own bundle. The same is true for
values that a call or return copies. The core then does the bundle in two steps, which costs
a clock.

## The belt is a list of register numbers

The values are in three groups of 64 registers, one group for each slot that makes results:
A0, A1 and M. The belt is 16 register numbers. When a result drops, the numbers move, and the values
stay where they are:

```text
              b0    b1    b2    b3                registers
belt        │  5  │  9  │  2  │  7  │             2: 40    5: 3
                                                  7: 11    9: 4
add b0, b1 gets the free register 12

              b0    b1    b2    b3    b4
belt        │ 12  │  5  │  9  │  2  │  7  │       the same, and 12: 7
```

`rescue` and the list of a branch only pick numbers, and put them in another order. All of this
happens in stage D, in one clock, for up to six drops.

## Finding a free register

All results of a bundle get the same register number, each in its own group. So the core has to find
one free number per bundle, not three. The three registers with one number are called
a **row**.

A row is free if its number is not on the belt, and no result in flight will go there. There
is no list of free rows. The core looks at up to four rows per clock, and keeps up to two free ones
ready.

It looks only at the rows that the current function has. At first that is 8. It gets four
more, up to 32, if a bundle had to wait or if one round of the search found fewer than
three.

## Calls

Each frame has rows of its own, in groups of four. In one clock, a call saves the 16
numbers of the belt and the list of results in flight, and gives the called function the
rows behind the caller's. A return takes them back. Arguments and results have to be copied, and the
ALU slots that are empty in that bundle do it.

When all rows are used, the values of the oldest frame go to block RAM. They come back when a
return reaches that frame. The program notices nothing but the time.

## Branches

The core guesses which way a branch goes, and starts the bundles there. It remembers what
branches did before, in 1024 counters. Which one it uses depends on the address and the
last eight branches.

A right guess costs nothing. A wrong one costs 5 clocks, because five bundles have been
started for nothing:

```text
clock        1    2    3    4    5    6    7    8
brt          F    D    R    X    Y                    the guess was wrong
wrong way         F    F    F    F    F               five bundles, thrown away
right way                                  F    D ...
```

Nothing has to be undone. Stores and faults happen in stage Y or later, and the bundles on
the wrong way have not come that far.

The belt goes back to what it was after the branch. For a branch that
[lists values](../reference/rules.md#reshaping-the-belt), there are two such belts: the list if it is taken, and
the whole belt if it is not. The core goes on with the one that fits its guess, and keeps the
other for the case that the guess was wrong.

## Slow operations

None of these stops the pipeline:

| operation | takes |
|---|---|
| `load`, `fill`, `mul` | 3 clocks |
| division | 17 to 41 clocks |
| a load that only the DRAM can answer | about 25 clocks or more |

The core remembers which register the result will go to, and in how many bundles it lands. Other
bundles run meanwhile.

**Division** has its own unit beside the pipeline. It does two bits per clock and skips
zeros at the front, so small numbers are faster. It does one division at a time. The quotient
and the remainder of the same two numbers, in the same bundle, count as one. With these
delays, there is no wait:

| the number that is divided has | delay |
|---|---|
| up to 8 bits | 18 |
| up to 24 bits | 25 |
| any size | 41 |

Two details:

- Give the quotient and the remainder delays that differ by one. Then they do not land
  in the same bundle.
- The result is written in a clock where the division's ALU slot makes no other
  result. If there is none, the core has to make room, and these delays are up to 4 longer.

If you need the quotient at once, take a short delay and let the core wait. That is
shorter than writing empty bundles.

How long loads take is in [The memory](memory.md).

## When no bundle can start

| reason | clocks lost |
|---|---|
| a branch was guessed wrong | 5 |
| `bri`, `calli` | 6 |
| a call or return copies more than its bundle has empty ALU slots | 1 or 2 |
| the address of a store, or what a call or return copies, lands in the same bundle | 1 |
| a return right behind a call | 1 or 2 |
| two or more old results (divisions, loads with a delay of 4 or more) land in one bundle | 1, and 2 for each one after the second; 2 more with a `retire` |
| `retire` drops Nones, in the first rounds of a loop that overlaps | 2, and 1 for each None |
| a division had too short a delay, or another one starts before it is done | what is missing, up to 37 |
| a load from the DRAM had too short a delay | what is missing, about 25 if the delay is under 8 |
| a division or a load from the DRAM is done, but every bundle writes a result of its slot | 1 |
| no free row was found in time | 1. It gets rare, because the frame then gets more rows |
| `sys`, a return with three values, a return to a frame whose values were moved out | until the pipeline is empty, and a few more |

`make -C hw test` prints how many clocks each program took, and
`hw/build/tests/<program>/hw.stats` says where they went. `just page` shows it
[clock by clock](../tools/watching.md#as-a-web-page).

## Values

A value has 66 bits: 64 for the number, and 2 for plain, None or NaR. A NaR has the same
bits as in `msim`, which say what failed and in which bundle.
