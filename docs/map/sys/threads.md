+++
title = "Threads"
summary = "Start, park and switch threads with one instruction each"
aka = ["spawn", "dispatch", "context switch", "goroutines"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m4"
status = "todo"
refs = ["https://millcomputing.com/pptx/threading.02.pptx"]

[[needs]]
on = "/core/deep-calls"
why = "A parked thread's state has to live in memory"

[[needs]]
on = "/core/pause#resume"
why = "Switching is a pause of one thread and a resume of another"

[[needs]]
on = "/sys/interrupts#timer"
soft = true
why = "To switch without the thread's help"
+++

`spawn` makes a parked thread, and `dispatch` parks the current one and
continues another in the same turf. Neither needs special rights. Which thread
runs next is up to software.
