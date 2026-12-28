+++
title = "Calls"
summary = "One instruction gives the callee a fresh belt and scratchpad, and saves the caller's"
aka = ["call", "retn", "calli", "frames"]
kind = "isa"
intent = "goal"
research = "done"
refs = ["docs/src/reference/rules.md#calls-and-returns", "docs/src/background/mill-notes.md#q2-results-in-flight-calls-and-returns"]

[[feature]]
id = "direct"
title = "call and retn, up to 3 arguments and 3 results"
status = "done"

[[feature]]
id = "indirect"
title = "calli calls a function chosen at run time"
status = "done"

[[feature]]
id = "in-flight"
title = "What the caller has in flight lands after the call, as if it took no time"
status = "done"

[[feature]]
id = "hidden-return"
title = "No program can read or change a return address"
status = "done"
note = "So overwriting return addresses on the stack, a common attack, is impossible"
+++

There is nothing to save by hand. All of this is as on the Mill, apart from
the limit of three arguments and results.
