+++
title = "Stores that never miss"
summary = "Each byte in the cache has a valid bit, so a store needs no line from memory"
aka = ["valid bits", "store miss", "write allocate"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m5"
status = "todo"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "https://millcomputing.com/patents/"]

[[needs]]
on = "/mem/dram#cache"
why = "It changes that cache"
+++

Usually a cache that does not have a line reads it from memory before it
stores one byte into it. The Mill writes the byte, marks it as valid, and
merges the rest if a load asks for it. With several cores, two of them can
also write to different bytes of one line without getting in each other's way.
