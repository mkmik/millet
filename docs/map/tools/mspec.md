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
title = "Picks the order of the ops itself"
status = "todo"
milestone = "m3"
note = "Today the source order decides how much a wider member can overlap"

[[needs]]
on = "/tools/mas"
why = "mspec's output is .mil, and mas checks it"
+++

The Mill has a family of CPUs with different numbers of slots and belt
positions, so its compilers do not write code for one of them. They write
genAsm, which says only what to compute. The specializer then schedules it for
the CPU it will run on.

`mspec` is a small version of that. Its biggest gap is the order of the ops.
On the Mandelbrot loop, another order in the source needs 39 bundles where the
checked-in one needs 65, on 4 ALUs, 2 memory slots and a belt of 16.
