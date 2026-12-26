+++
title = "Loop scheduler"
summary = "Overlaps the iterations of a loop by itself, in mspec"
aka = ["software pipelining", "modulo scheduling"]
kind = "tool"
intent = "aspiration"
research = "outline"
milestone = "m2"
status = "todo"
refs = ["https://millcomputing.com/pptx/pipelining.06.pptx"]

[[needs]]
on = "/loops/pipelined"
why = "The instructions it would use"

[[needs]]
on = "/tools/mspec#reorder"
why = "Overlapping iterations is a harder form of choosing the order of ops"
+++

Overlapping iterations by hand is possible for a loop of six ops and painful
for one of forty. The known method is called modulo scheduling: pick a number
of bundles per iteration, try to fit all ops in that many, and try one more
bundle if they don't fit.
