+++
title = "Blocks and branches"
summary = "Code in blocks with one entry, many exits, and a declared number of values at the entry"
aka = ["EBB", "conform", "rescue", "bri", "extended basic block"]
kind = "isa"
intent = "goal"
research = "done"
refs = ["docs/src/reference/rules.md#blocks-and-edges", "docs/src/reference/rules.md#reshaping-the-belt"]

[[feature]]
id = "branches"
title = "br, brt, brf, and the check that every edge delivers enough values"
status = "done"

[[feature]]
id = "reshape"
title = "conform and rescue reorder the belt before an edge"
status = "done"

[[feature]]
id = "indirect"
title = "bri branches to a block chosen at run time"
status = "done"
+++

Entering a block cuts the belt to the number of values the block declares.
`conform` and `rescue` take the flow slot, so they sit in the bundle before
the branch. See t8y:/loops/carrying-branch for the Mill's later answer.
