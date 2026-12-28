+++
title = "Retire stations"
summary = "A load waits for memory on its own while bundles go on"
aka = ["deferred load", "hit under miss", "latency hiding", "MSHR", "cache miss"]
kind = "hw"
intent = "goal"
research = "outline"
milestone = "m1"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "docs/src/background/mill-notes.md#1c-loops-retire-stations-and-retire"]

[[feature]]
id = "one"
title = "Bundles go on during one miss, until the bundle where the load lands"
status = "done"
note = "A load with a delay under 8 still stops the core if it misses"

[[feature]]
id = "several"
title = "Several misses under way at once"
status = "todo"
note = "Eight loads of a frame can wait at once, but the cache fetches one line after the other, about 25 clocks each"
needs = ["#one"]

[[feature]]
id = "long"
title = "Load delays of up to 63 bundles"
status = "done"

[[needs]]
on = "/mem/dram#cache"
why = "Until there is DRAM, no load is ever late"

[[needs]]
on = "/isa/latency#loads"
why = "The program says when it needs the value"

[[needs]]
on = "/mem/load-as-landing#rule"
soft = true
why = "It decides when a waiting load looks at memory. Today that is when it is issued, so the queue is worked through in order"
+++

The other half of t8y:/isa/latency. The program starts a load early and says
"I need it in 10 bundles". If the data arrives by then, the miss cost nothing.
If not, the core waits only for the rest.

In Millet's core, an access the cache cannot answer goes into a queue, and the
bundles go on. Only the bundle the load lands in waits for it.

On the Mill each load gets a retire station: a small buffer that holds the
address, counts down, asks the memory and keeps the answer until it is due.
The talk's claim is that this hides about the same misses as a CPU that
reorders instructions, with much less hardware.

A call helps too. A load started before it has the whole call's time to
arrive, because the callee's bundles do not count.
