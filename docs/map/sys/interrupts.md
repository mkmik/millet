+++
title = "Interrupts and faults"
summary = "A timer or a fault calls a handler, and the program goes on afterwards"
aka = ["trap", "exception", "timer", "fault handler"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m4"
refs = ["docs/src/background/mill-notes.md#q2-results-in-flight-calls-and-returns", "https://millcomputing.com/pptx/threading.02.pptx"]

[[feature]]
id = "timer"
title = "A timer that interrupts"
status = "todo"

[[feature]]
id = "faults"
title = "A fault calls a handler instead of ending the program"
status = "todo"

[[feature]]
id = "devices"
title = "Interrupts from the serial port"
status = "todo"
needs = ["#timer"]

[[needs]]
on = "/core/pause#resume"
why = "The program has to go on as if nothing had happened"

[[needs]]
on = "/sys/portals"
soft = true
why = "On the Mill a handler can be a portal, so it runs in the operating system's turf"
+++

On the Mill an interrupt is a call that the program did not write. The handler
gets a fresh belt, everything in flight is kept, and there is nothing to save
by hand.
