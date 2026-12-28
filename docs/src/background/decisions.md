# Design decisions

Why Millet is the way it is. The rules themselves are in [How a program runs](../reference/rules.md).

## The goal

Keep what makes the Mill interesting, and leave out what makes it large. A person must be able to write a
loop or a recursive function by hand, run it, and learn how such a machine feels.

That decides most of the rest. If something only makes programs smaller or hardware faster, and teaches
nothing about the belt, it can wait.

## The machine

**A belt of 16.** With 8, the hardware would be smaller, but writing by hand would be too hard. 16 also
fits into 4 bits. The length is a number in one place (`Config` in `millet-core`), so another one can be
tried.

**Two ALU slots, one for memory, one for flow.** Two ALUs are enough to make you think about what runs
together. This was a guess. Real code may want a second memory slot.

**Bundles of 16 bytes.** Every slot has its place, also when it is empty. That wastes space and makes everything
else simple: finding the next bundle, decoding, reading a dump. The Mill packs its code much tighter.

**No immediate operands.** `add b0, 5` does not exist, the 5 needs a `con`. That costs a slot, and a
belt position. Since [phases](../reference/rules.md#phases) it no longer costs a bundle.

**Constants of 24 bits, and nothing that makes longer ones.** An assembler could expand one line to several
operations. But each of them would drop a value, and the belt would move behind your back.

## The belt at a branch

**Blocks declare how many values they take, and the machine removes the rest.** It would be enough if the assembler
checked it. But if the machine does it, too, a mistake fails the same way every time, and traces are easier to read.

**A way into a block may bring too many values, but not too few.** A loop often has more on the belt than the next round
needs, such as the condition of the branch. A warning about that would come up in every loop.

**`rescue` and the list of a branch read the belt after the drops.** So a value that was made in the same bundle can go
along. This was the most confusing rule of all, as long as every other operation read the belt from before the bundle.
Since phases, all of slot F works this way.

**The list of a branch puts the first value at `b0`, `call` the last one.** The list describes the new belt, from the
front. `call` drops its arguments one after the other, as everything else drops.

**Putting the belt in order is a part of the branch.** At first it was an operation of its own, `conform`, as it once was on
the Mill. That needed one more bundle in front of the branch, in every round of many loops. It also changed the
belt for both ways out of a branch, although the way that goes on rarely wants the same values. Now the list counts
only if the branch is taken. Most of the C programs in `cc/` need 1 to 7% fewer bundles since then.

**The list takes the bits of slot M, and has up to 7 positions.** A branch and its list do not fit into the 32 bits of one slot.
The Mill's instructions can have any length, but here a bundle is always 16 bytes. The price is that a bundle with a list cannot
load or store. The order in the word leaves room for no more than 7.

**`rescue` stayed.** It is for bundles where slot M is busy, for more than 7 values, and for making room on the belt when
nothing branches.

## Results in flight

**They cross branches.** At first, everything had to land before a branch. That was simple, and made fast loops impossible.
With `retire`, a loop that copies bytes went from 6 bundles per byte to 2.

**The Nones of `retire` drop first.** On the Mill they go to the front of the belt. That comes from another drop
order. Here the missing results are always the oldest ones, so they drop first.

**The program chooses the delay of a load and of a division.** How long they take depends on the machine and on the
data, but only the program knows how much other work there is.

**A delay counts the start.** With a delay of 4, a load that starts in bundle 0 lands at the end of bundle 3. So all latencies are on
one scale, where an `add` has 1.

**The bundles of a called function do not count.** This is the Mill's rule. Without it, the caller would have to know how long
the function takes.

**`retn` throws away what is in flight.** This is also the Mill's rule, and it is how an overlapped loop
ends without extra code.

## Memory

**A store is done before a `call` or `sys` in its bundle.** Otherwise the called function would not see what the caller has
just stored.

**A load sees only the stores before its start.** This was the simple choice. The Mill does the opposite, and
Millet will, too. The reason: a compiler often cannot tell if two addresses are the same. With today's rule it has to
wait with the load until the store is done. With the new one it can start the load early, because the
load will see the store. A loop whose rounds overlap has the same problem. The
[map](https://github.com/mkmik/millet/blob/main/docs/map/mem/load-as-landing.md) has the details.

**Memory loses the tag of a value, the scratchpad keeps it.** The scratchpad holds values, so a value that is
only parked there must not change. Memory holds bytes, and there is no place for a tag.

## None and NaR

**What nobody has written reads as None.** The first version read zeros. But a zero looks like a real value. A None makes the
mistake visible at the first branch or system call.

**A None wins over a NaR.** A None means that the operation was not supposed to happen. Then it must not
report a failure either.

**No tag for the width of a value.** On the Mill, an `add` looks at the tag to see how many bits to add. Here the width is a
part of `load` and `store`, and nothing would read the tag.

## The assembler

**It checks, but it never decides.** It does not pick a position, a slot or an order. The point of writing `.mil` is to see what
that means. Names for values are only another way to write positions. Everything that decides is in
`mspec`, which is a program of its own.

**The empty bundle is written `a0 nop`.** An empty line already ends a bundle, so it cannot be one.

## The tools

**Rust without other libraries**, for all that defines the machine: the format, the assembler, the simulator. Only the viewer uses
one, `ratatui`, because drawing in a terminal has nothing to do with the Mill.

**The simulator is the reference.** The hardware is right if it does the same as `msim`, belt by belt.

**`mview`, and no debugger with breakpoints in `msim`.** `mview` already goes through the whole run, in both
directions.

## Open questions

- Would a belt of 8 be enough, or is 32 better? [The comparison with RISC-V](../inside/riscv.md#what-the-numbers-say) says that 16 is
  short for optimized code.
- Would a second memory slot help more than a third ALU?
- Bundles are wasteful. Is a mask that says which slots are there enough, or does it take more?

What is planned, and in which order, is on the
[map](https://github.com/mkmik/millet/blob/main/docs/map/README.md).
