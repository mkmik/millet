+++
title = "Declared latencies"
summary = "The program says when a slow result lands, and does other work until then"
aka = ["deferred load", "division", "exposed pipeline", "slow operations"]
kind = "isa"
intent = "goal"
research = "done"
milestone = "m1"
refs = ["PRD.md section 5.4", "PRD.md section 8.2", "https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx"]

[[feature]]
id = "fixed"
title = "Every other operation lands a fixed number of bundles later"
status = "done"

[[feature]]
id = "loads"
title = "A load says itself when it lands, 3 to 15 bundles later"
status = "done"

[[feature]]
id = "division"
title = "A division says itself when it lands, 4 to 63 bundles later"
status = "wip"
note = "In progress in a worktree of its own. On main it is always 8 bundles, and the core waits for the rest"
+++

This is how the Mill hides slow operations without hardware that reorders
code. The operation starts early, bundles go on behind it, and its result
drops where the program said it would.

For a division the time is known, so this is enough. A load can take 3 clocks
or 300, so it also needs hardware that waits for the memory on its own
(t8y:/mem/retire-stations).
