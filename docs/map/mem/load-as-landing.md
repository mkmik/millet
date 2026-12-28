+++
title = "Loads that see later stores"
summary = "A load returns what memory holds when it lands, not when it starts"
aka = ["alias immunity", "aliasing", "store snooping"]
kind = "isa"
intent = "goal"
research = "done"
milestone = "m1"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "docs/src/background/mill-notes.md#1d-branches-that-were-guessed-wrong", "docs/src/reference/rules.md#loads-and-stores"]

[[feature]]
id = "rule"
title = "The new rule in msim, mas and the documents"
status = "todo"
note = "E8 turns around: it warns about a store that a load on its way will now see"

[[feature]]
id = "mspec"
title = "mspec starts loads above stores, and keeps later stores below the landing"
status = "todo"
note = "Today it is the other way round: a load waits for the last store"
needs = ["#rule"]

[[feature]]
id = "core"
title = "The core reads memory when the load is about to land"
status = "todo"
note = "CI compares the core with msim, so this lands together with #rule"
needs = ["#rule"]

[[needs]]
on = "/isa/latency#loads"
why = "It changes what the delay of a load means"

[[needs]]
on = "/mem/retire-stations#one"
why = "Loads that wait for the DRAM have to follow the new rule too"
+++

**Decided on 2026-12-25: Millet takes the Mill's rule.** The value a program
can read in a bundle is what memory holds when that bundle starts. So a load
sees every store from before its landing, also a store in the bundle it lands
in.

**To settle when this is built:** since t8y:/isa/phasing, a store or a branch
can use a loaded value already in the bundle it lands in. That store may write
the loaded value itself, so the load cannot also see that store. The first
sentence of the rule still works. "Also a store in the bundle it lands in" does
not: the load would see the stores up to the bundle before.

Today Millet does the opposite. A load sees only the stores from before it
started, and one made during its delay is missed. The assembler warns when it
can tell (E8).

Why: a load can then start early even if a store in between might write to the
same address. A compiler often cannot tell. With today's rule it has to keep
the load below the store, and loses that head start. A loop with overlapped
iterations (t8y:/loops/pipelined) has loads on their way during the stores of
earlier iterations all the time, and with the new rule it reads the same
values as the plain loop.

It changes what existing programs mean, so it goes first, before there is much
C code. Until then, write code that does not depend on it: no store to an
address that a load on its way is reading.

An idea for the core: keep the address in the register the load will fill, and
read the block RAM three clocks before the value is needed, whatever the
delay. Two loads never want the memory in the same clock, unless they land in
the same bundle, and that already takes extra clocks. The two stores right
behind the read still have to be compared with its address.

That is not enough for the DRAM. A load that misses has to start early, so
the stores made while it waits must change its value on the way.
