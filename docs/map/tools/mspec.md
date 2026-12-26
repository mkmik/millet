+++
title = "Specializer (mspec)"
summary = "Turns member-independent .gm source into bundles for one member"
aka = ["genAsm", "conAsm", "gm", "proto specializer"]
kind = "tool"
intent = "goal"
research = "outline"
refs = ["millet-asm/src/spec.rs", "https://millcomputing.com/docs/compiler/"]

[[feature]]
id = "place"
title = "Places ops in bundles in the order they are written, adds spills and fills"
status = "done"

[[feature]]
id = "table"
title = "--table: bundles per EBB on a range of members"
status = "done"

[[feature]]
id = "reorder"
title = "Tries a second order of the ops, and keeps the shorter result"
status = "done"

[[feature]]
id = "overlap"
title = "Overlaps the iterations of a loop"
status = "todo"
milestone = "m3"
note = "Until then only loops written by hand overlap. Every flow op waits until all results have landed"
needs = ["#reorder", "/loops/pipelined#by-hand"]

[[feature]]
id = "belt-aware"
title = "Looks at the belt when it picks the order"
status = "todo"
milestone = "m3"
note = "The second order takes what the longest chain waits for. On a wide member that often pushes values off the belt, and the written order wins"
needs = ["#reorder"]

[[needs]]
on = "/tools/mas"
why = "mspec's output is .mil, and mas checks it"
+++

The Mill has a family of CPUs with different numbers of slots and belt
positions, so its compilers do not write code for one of them. They write
genAsm, which says only what to compute. The specializer then schedules it for
the CPU it will run on.

`mspec` is a small version of that. Its biggest gaps are the order of the ops
on wide members, and loops: it never lets two iterations overlap.
