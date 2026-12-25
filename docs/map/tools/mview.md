+++
title = "Trace viewer (mview)"
summary = "Steps through a run in the terminal, forwards and backwards"
aka = ["mview"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["millet-view/src/main.rs"]

[[feature]]
id = "step"
title = "Belt, call stack, memory and output at every bundle"
status = "done"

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

It keeps the whole trace in memory. That is fine up to about ten times the
length of `fib.mil`.
