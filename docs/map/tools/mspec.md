+++
title = "Specializer (mspec)"
summary = "Turns member-independent .gm source into bundles for one member"
aka = ["genAsm", "conAsm", "gm"]
kind = "tool"
intent = "goal"
research = "outline"
refs = ["millet-asm/src/spec/mod.rs", "https://millcomputing.com/docs/compiler/"]

[[feature]]
id = "place"
title = "Places ops in bundles, and adds spills and fills"
status = "done"

[[feature]]
id = "values"
title = "A value can be read in the whole function; EBB parameters say what differs where ways meet"
status = "done"
note = "mspec picks what goes along on the belt, and in which order. The rest waits in the scratchpad"

[[feature]]
id = "frame"
title = "Stack frames, also for values that the scratchpad has no room for"
status = "done"

[[feature]]
id = "check"
title = "Follows every value through the finished bundles, to find its own mistakes"
status = "done"

[[feature]]
id = "table"
title = "--table: bundles per EBB on a range of members"
status = "done"

[[feature]]
id = "reorder"
title = "Picks the order of the ops"
status = "done"

[[feature]]
id = "belt-aware"
title = "Looks at the belt when it picks the order"
status = "done"
milestone = "m3"
note = "It goes from bundle to bundle and knows what is on the belt at each. An op only starts early if what is still needed fits with it"
needs = ["#reorder"]

[[feature]]
id = "overlap"
title = "Overlaps the iterations of a loop"
status = "todo"
milestone = "m3"
note = "Until then only loops written by hand overlap. Every flow op waits until all results have landed"
needs = ["#reorder", "/loops/pipelined#by-hand"]

[[feature]]
id = "list-on-exit"
title = "A conditional branch into a block with several ways in lists its values itself"
status = "todo"
note = "Today it does so only if all the values are on the belt at that time, and slot M is free. Otherwise it goes to a block of its own that lists them. Making the values earlier, everywhere, made about half of the C programs slower. It has to pick"
needs = ["/loops/carrying-branch"]

[[needs]]
on = "/tools/mas"
why = "mspec's output is .mil, and mas checks it"

[[needs]]
on = "/core/pipeline#free-registers"
soft = true
why = "Without it, values that stay on the belt for a whole loop would cost clocks that no order of the ops saves"
+++

The Mill has a family of CPUs with different numbers of slots and belt
positions, so its compilers do not write code for one of them. They write
genAsm, which says only what to compute. The specializer then schedules it for
the CPU it will run on.

`mspec` does the same. Everything that depends on the member is in it: the
bundles, the belt, the scratchpad, and which values wait on the stack. The
compilers of t8y:/tools/cc know nothing about them.

Its biggest gap is loops: it never lets two iterations overlap.
