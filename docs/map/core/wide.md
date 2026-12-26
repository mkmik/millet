+++
title = "A wider core"
summary = "3 ALUs and 2 memory slots, still with 16 belt positions"
aka = ["ILP", "4+2", "3+2"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["millet-asm/src/spec.rs", "millet-sim/src/ilp.rs"]

[[needs]]
on = "/isa/wide-encoding#slots"
why = "Bundles that can say it"

[[needs]]
on = "/tools/mspec#reorder"
why = "The gain is there only if the ops are in the right order"

[[needs]]
on = "/board/bigger-fpga"
why = "Today's core already takes all the LUTs the XC7A35T is sold with"
+++

Bundles for one pass of the inner loop with 16 belt positions, with the best
source order found for each member:

| member | life | mandel |
|---|---|---|
| 2 ALU + 1 memory (today) | 58 | 73 |
| 3 ALU + 2 memory | 43 | 42 |
| 4 ALU + 2 memory | 44 | 39 |

The fourth ALU adds almost nothing at this belt length. Programs that are
mostly branches and calls, such as `fib`, gain nothing from width.
