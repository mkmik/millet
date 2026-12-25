+++
title = "Retire stations"
summary = "A load waits for memory on its own while bundles go on"
aka = ["deferred load", "hit under miss", "latency hiding", "MSHR", "cache miss"]
kind = "hw"
intent = "goal"
research = "outline"
milestone = "m1"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "MILL-NOTES.md 1c"]

[[feature]]
id = "one"
title = "Bundles go on during one miss, until the bundle where the load lands"
status = "todo"
note = "With PR 14 the core's clock stops as soon as a load misses"

[[feature]]
id = "several"
title = "Several misses under way at once"
status = "todo"
needs = ["#one"]

[[feature]]
id = "long"
title = "Load delays longer than 15 bundles"
status = "todo"
note = "A miss takes about 30 clocks, and the field has 4 bits"

[[needs]]
on = "/mem/dram#cache"
why = "Until there is DRAM, no load is ever late"

[[needs]]
on = "/isa/latency#loads"
why = "The program says when it needs the value"

[[needs]]
on = "/mem/load-as-landing#rule"
why = "It decides when a waiting load looks at memory, so it comes first"
+++

The other half of t8y:/isa/latency. The program starts a load early and says
"I need it in 10 bundles". If the data arrives by then, the miss cost nothing.
If not, the core waits only for the rest.

On the Mill each load gets a retire station: a small buffer that holds the
address, counts down, asks the memory and keeps the answer until it is due.
The talk's claim is that this hides about the same misses as a CPU that
reorders instructions, with much less hardware.

A call helps too. A load started before it has the whole call's time to
arrive, because the callee's bundles do not count.
