+++
title = "A small operating system"
summary = "Runs several programs that cannot harm each other"
aka = ["kernel", "Unix"]
kind = "software"
intent = "aspiration"
research = "deferred"
milestone = "m4"
status = "todo"

[[needs]]
on = "/sys/interrupts#timer"
why = "To take the core back from a program that never stops"

[[needs]]
on = "/sys/protection"
why = "To keep programs apart"

[[needs]]
on = "/sys/portals#pass"
why = "System calls"

[[needs]]
on = "/sys/threads"
why = "To run more than one program"

[[needs]]
on = "/tools/cc#c"
why = "Nobody should write it in assembly"

[[needs]]
on = "/mem/translation"
soft = true
why = "With 256 MB for all, a first version can use real addresses"

[[needs]]
fuzzy = "somewhere to load programs from, such as an SD card"
why = "Today they arrive over the serial port, one at a time"
+++

The reason to build the rest of this area, and the test that it works.
