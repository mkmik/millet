+++
title = "C compiler"
summary = "C to QBE's intermediate code, to .gm, to bundles, to an image"
aka = ["cproc", "qbe", "C"]
refs = ["cc/README.md"]
kind = "tool"
intent = "goal"
research = "outline"
milestone = "m1"

[[feature]]
id = "qbe"
title = "A Millet backend for QBE, which writes .gm"
status = "done"

[[feature]]
id = "c"
title = "C programs through cproc, with a small C library"
status = "done"
note = "No float or double"
needs = ["#qbe"]

[[feature]]
id = "optimize"
title = "Functions put into their callers, cheaper array addresses, sums kept out of memory"
status = "todo"
note = "On a RISC-V core, clang -O2 makes the same programs 2.8 times as fast as qbe (t8y:/tools/bench)"
needs = ["#c"]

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
