+++
title = "Several cores"
summary = "More than one core on the same memory, with stores seen in order by all"
aka = ["sequential consistency", "cache coherence", "memory barrier"]
kind = "hw"
intent = "aspiration"
research = "deferred"
milestone = "m5"
status = "todo"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "https://millcomputing.com/patents/"]

[[needs]]
on = "/mem/valid-bytes"
soft = true
why = "Two cores can then write to different bytes of one line"

[[needs]]
on = "/board/bigger-fpga"
why = "Two cores do not fit on the XC7A35T"

[[needs]]
fuzzy = "a protocol that keeps the caches of the cores the same"
why = "The memory talk leaves it to a later talk"

[[needs]]
fuzzy = "instructions for locks"
why = "The memory talk does not cover them"
+++

The Mill promises that all cores see loads and stores in program order, so
programs need no barrier instructions. Keeping that promise is easier on a
machine that never reorders them.
