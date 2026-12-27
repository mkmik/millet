+++
title = "Trace viewer (mview)"
summary = "Shows a run, forwards and backwards: in the terminal, or as a web page"
aka = ["mview"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["millet-view/src/main.rs", "millet-view/src/page.rs", "millet-view/src/page.html"]

[[feature]]
id = "step"
title = "Belt, call stack, memory and output at every bundle"
status = "done"

[[feature]]
id = "page"
title = "A web page for learning: pipeline, units, belt, cache and memory in every clock"
status = "done"
note = "just page examples/miss.mil"
needs = ["/tools/msim#machine", "/core/pipeline"]
refs = ["hw/sim/trace.sv", "hw/sim/run_page.sh", "hw/sim/check_page.js"]

[[feature]]
id = "source"
title = "Show the real source, with its comments, not the disassembly"
status = "todo"
needs = ["/tools/mas#source-map"]
refs = ["BACKLOG.md item 3"]

[[needs]]
on = "/tools/msim"
why = "It shows msim's trace"
+++

The web page needs nothing but itself. `mview` makes it, serves it to this computer and
opens a browser; no file is written. It draws the machine that the
traces describe, so other members (t8y:/isa/members) will show up in it as soon
as something can run them.

In the terminal it keeps the whole trace in memory. That is fine up to about ten times the
length of `fib.mil`.
