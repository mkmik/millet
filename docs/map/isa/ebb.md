+++
title = "Blocks and branches"
summary = "Code in blocks with one entry, many exits, and a declared number of values at the entry"
aka = ["EBB", "rescue", "bri", "extended basic block"]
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
title = "rescue keeps some values, before an edge or anywhere else"
status = "done"

[[feature]]
id = "indirect"
title = "bri branches to a block chosen at run time"
status = "done"
+++

Entering a block cuts the belt to the number of values the block declares.
A branch can list the values that the block wants: t8y:/loops/carrying-branch.
`rescue` takes the flow slot, so it sits in a bundle before the branch.
