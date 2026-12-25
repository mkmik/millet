+++
title = "C compiler"
summary = "C to QBE's intermediate code, to .gm, to bundles, to an image"
aka = ["cproc", "qbe", "C"]
kind = "tool"
intent = "goal"
research = "outline"
milestone = "m1"

[[feature]]
id = "qbe"
title = "A Millet backend for QBE, which writes .gm"
status = "wip"
note = "In progress in a worktree of its own, not on main"

[[feature]]
id = "c"
title = "C programs through cproc, with a small C library"
status = "wip"
note = "In progress together with #qbe. No float or double"
needs = ["#qbe"]

[[needs]]
on = "/tools/mspec"
why = "It does the scheduling, and keeps values within reach on the belt"

[[needs]]
on = "/mem/dram"
soft = true
why = "32 KB is little for a C program's data, stack and heap"

[[needs]]
on = "/core/icache"
soft = true
why = "The board holds 1024 bundles; bigger C programs run only in msim"

[[needs]]
on = "/mem/zero-frames"
soft = true
why = "There is no stack pointer register, so the stack pointer lives in memory"

[[needs]]
on = "/data/width"
soft = true
why = "Extending a 32-bit int to 64 bits takes two shifts"

[[needs]]
on = "/data/float"
soft = true
why = "float and double"
+++

This is where Millet meets code nobody wrote for it. The soft needs are what
the compiler has to work around today, so they say which ISA changes would
help ordinary programs most.
