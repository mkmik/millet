+++
title = "Memory that exists only in the cache"
summary = "New memory gets a place in DRAM only when a line has to leave the cache"
aka = ["backless memory", "page fault", "allocation"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m4"
status = "todo"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "https://millcomputing.com/patents/"]

[[needs]]
on = "/mem/translation"
why = "A missing page table entry is how the hardware knows that nothing is there"
+++

On most systems the first store to a new page stops the program, and the
operating system finds a page and clears it. On the Mill, a load that misses
everywhere and finds no page table entry returns zero. Only when such a line
is pushed out of the cache does the hardware pick real memory for it, without
the operating system.

Millet does a little of this: the cache in PR 14 clears a 4 KB page at the
first store to it. But a load from a page nobody stored to gives a NaR, not
zero.
