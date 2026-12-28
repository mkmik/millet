+++
title = "Debugger (mdb)"
summary = "Loads and runs programs on the board; later, looks inside them"
aka = ["mdb", "gdb", "breakpoints"]
kind = "tool"
intent = "goal"
research = "outline"
refs = ["millet-asm/src/bin/mdb.rs", "docs/src/board/running.md"]

[[feature]]
id = "run"
title = "Load, run, pass input and output through, report how it stopped"
status = "done"

[[feature]]
id = "inspect"
title = "Show belt, scratchpad and call stack after a stop"
status = "todo"
needs = ["/core/pause#save"]

[[feature]]
id = "breakpoints"
title = "Stop at a bundle, then go on"
status = "todo"
needs = ["/core/pause#resume"]

[[feature]]
id = "step"
title = "Run one bundle at a time"
status = "todo"
needs = ["/core/pause#step"]

[[needs]]
on = "/board/monitor"
why = "The monitor on the board does what mdb asks"
+++

The host side is small. GDB's protocol, which the monitor already speaks, has
packets for all of this. The work is in the core, which can stop a program but
not pause it (t8y:/core/pause).
