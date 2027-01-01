+++
title = "Branches that carry values"
summary = "A branch lists what the next block gets, and the list counts only if it is taken"
aka = ["conform", "long F", "fused reshape and branch"]
kind = "isa"
intent = "goal"
research = "done"
milestone = "m2"
status = "done"
refs = ["docs/src/reference/rules.md#reshaping-the-belt", "docs/src/background/decisions.md#the-belt-at-a-branch", "docs/src/background/mill-notes.md#1b-where-ways-meet-conform-rescue-and-branches-with-arguments"]

[[needs]]
on = "/isa/ebb#branches"
why = "The list is a part of the branch"

[[needs]]
on = "/core/branch-prediction"
why = "The belt behind the branch depends on the way it goes, so the core works out both and keeps the one it did not guess"
+++

`brt %n1, loop, %sum1, %n1` goes to `loop` with `sum1` in `b0` and `n1` in
`b1`. If it is not taken, the belt stays as it is.

The list can have up to 7 positions. It is stored in the memory slot's 32
bits, so such a bundle has no memory operation. Where that slot is busy, a
`rescue` in an earlier bundle does it.

The Mill had an operation `conform` for this, too, and later moved it into the
branch. Millet did the same.

**What it brings.** Most of the C programs in `cc/` need 1 to 7% fewer
bundles, and 1 to 6% fewer clocks. A loop that adds up numbers is one bundle
per round.

**What it costs.** No flip-flops. By yosys' count, about 700 LUTs on the board
(t8y:/board/au), and 200 in the setup of t8y:/tools/bench.
