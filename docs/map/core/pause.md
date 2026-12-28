+++
title = "Pause and go on"
summary = "Stop a program at any bundle, keep all its state, continue later"
aka = ["context switch", "breakpoint", "result replay", "single step"]
kind = "hw"
intent = "induced"
research = "outline"
refs = ["docs/src/background/mill-notes.md#q2-results-in-flight-calls-and-returns"]

[[feature]]
id = "save"
title = "Belt, results in flight and calls survive a stop, and the monitor can read them"
status = "todo"
note = "Today the monitor's own run overwrites them"

[[feature]]
id = "resume"
title = "Continue a stopped program where it was"
status = "todo"
needs = ["#save"]

[[feature]]
id = "step"
title = "Run one bundle, then stop"
status = "todo"
needs = ["#resume"]

[[needs]]
on = "/core/spiller"
why = "A pause can be a call the program did not write: everything is saved the same way"
+++

The debugger needs this first, and later interrupts and threads need the same
thing. The Mill treats an interrupt as a call that nobody wrote: results still
in flight are kept, and land after the return with the timing they would have
had.
