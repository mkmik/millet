+++
title = "C compiler"
summary = "C to the intermediate code of QBE or LLVM, to .gm, to bundles, to an image"
aka = ["cproc", "qbe", "C", "llvm", "clang"]
refs = ["docs/src/inside/compiler.md"]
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
status = "done"
note = "By LLVM. It makes Embench 1.75 times as fast as qbe does on Millet, and 2.8 times on a RISC-V core (t8y:/tools/bench)"
needs = ["#llvm"]

[[feature]]
id = "llvm"
title = "A Millet target for LLVM 22, as a plugin, which writes .gm"
status = "done"
note = "What mcc uses; --qbe is the small one. C through clang, other languages as .ll files; no library for float or double"

[[needs]]
on = "/tools/mspec"
why = "It does the scheduling, and keeps values within reach on the belt"

[[needs]]
on = "/tools/mld"
why = "The program and the C library are several files"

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
