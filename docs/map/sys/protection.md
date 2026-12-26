+++
title = "Turfs and regions"
summary = "Each program has a list of address ranges it may read, write or run"
aka = ["turf", "PLB", "region table", "grant", "well-known regions", "memory protection"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m4"
refs = ["https://millcomputing.com/pptx/2014-03-21-security.04.pptx", "https://millcomputing.com/patents/"]

[[feature]]
id = "well-known"
title = "Code, data, constants, stack and thread regions, held in registers"
status = "todo"
note = "Covers nearly all accesses, so a first version can stop here"

[[feature]]
id = "plb"
title = "All other regions: a table in memory and a small cache of it, the PLB"
status = "todo"
needs = ["#well-known"]

[[feature]]
id = "grant"
title = "Give another turf a part of your region, and take it back"
status = "todo"
needs = ["#plb"]

[[needs]]
on = "/data/metadata#nar"
why = "A load that is not allowed gives a NaR, so starting it early stays safe"
+++

A turf is a set of regions, and a region is a byte range plus rights. A thread
runs in one turf at a time. The check runs at the same time as the cache
lookup, so it does not make loads slower.

New grants stay in the PLB and are written to the table only if they are
pushed out. Most grants last for one call, so they never get there.
