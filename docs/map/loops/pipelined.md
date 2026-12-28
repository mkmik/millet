+++
title = "Overlapped iterations"
summary = "A loop starts a new iteration before the last one is done"
aka = ["software pipelining", "steady state", "prologue", "epilogue", "DSP"]
kind = "isa"
intent = "goal"
research = "done"
milestone = "m2"
refs = ["examples/memcpy_pipelined.mil", "hw/tests/pipeline.mil", "https://millcomputing.com/pptx/pipelining.06.pptx", "docs/src/background/mill-notes.md#1c-loops-retire-stations-and-retire"]

[[feature]]
id = "by-hand"
title = "memcpy written by hand at 2 bundles per byte instead of 4"
status = "done"
note = "Load and store share the one memory slot, so 2 is the least on today's member"

[[needs]]
on = "/loops/in-flight-branches"
why = "Without it every iteration has to wait for its own load before the branch"

[[needs]]
on = "/mem/load-as-landing#rule"
soft = true
why = "Then an overlapped loop reads the same values as the plain one, also when its addresses overlap"

[[needs]]
on = "/loops/retire-op"
why = "It makes the first iterations use the same code as all others"

[[needs]]
on = "/isa/phasing"
soft = true
why = "It makes the chain of operations in an iteration shorter"

[[needs]]
on = "/loops/loop-frames"
soft = true
why = "Leaves the loop without waiting for what is still in flight"

[[needs]]
on = "/loops/rotator"
soft = true
why = "For values that a much later iteration needs"

[[needs]]
on = "/loops/carrying-branch"
soft = true
why = "Puts the belt in order without a bundle of its own, where the memory slot is free"
+++

`memcpy.mil` loads a byte, waits for it, stores it and branches. That is 4
bundles per byte, and most slots are empty.

`memcpy_pipelined.mil` does what the Mill does: the loop body is the steady
state. Each pass does one step of several iterations at once. In the first
passes the later steps have no input yet, so they get Nones. A None goes
through the arithmetic, and the store of a None does nothing. So the same body
also starts the loop. It needs 2 bundles per byte.

A machine that finds parallel work by itself needs a lot of hardware to do
this. Here the program says it, so this is where Millet can show its strength.
