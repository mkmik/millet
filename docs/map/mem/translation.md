+++
title = "Virtual memory"
summary = "One address space for all programs, translated after the cache"
aka = ["MMU", "TLB", "single address space", "SAS", "page table"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m4"
status = "todo"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "https://millcomputing.com/pptx/2014-03-21-security.04.pptx"]

[[needs]]
on = "/mem/dram#cache"
why = "Translation happens between this cache and the DRAM"

[[needs]]
on = "/sys/protection"
soft = true
why = "Translation no longer keeps programs apart, so protection has to be a check of its own"

[[needs]]
fuzzy = "how fork works when both processes see the same addresses"
why = "A Unix-like system would need an answer"
+++

On most CPUs one unit, the MMU, does two jobs on every memory access: it
translates the address, and it checks if the program may use it. That has to
be fast, so it is small and uses a lot of power.

The Mill splits them. All programs share one 60-bit address space, so the
cache can use the program's addresses directly, and translation is needed only
on a miss. There it can be slow and big. The check happens next to the cache
(t8y:/sys/protection).

On Millet the DRAM cache already uses the program's addresses, so translation
fits behind it without slowing hits.
