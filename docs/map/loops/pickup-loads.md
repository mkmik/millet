+++
title = "Pickup loads"
summary = "A load with a name instead of a delay; pickup says when it lands"
aka = ["pickup", "refuse", "tagged load"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m2"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "docs/src/background/mill-notes.md#1a-they-land-in-the-next-block-but-not-across-a-branch-that-carries-arguments", "docs/src/background/decisions.md"]

[[feature]]
id = "pickup"
title = "load with a name, and pickup of that name"
status = "todo"

[[feature]]
id = "refuse"
title = "refuse: the result is not wanted after all"
status = "todo"
needs = ["#pickup"]

[[needs]]
on = "/mem/retire-stations"
why = "Something has to hold the value until it is picked up"
+++

A delay has to be the same on every path. If one side of an `if` takes 3
bundles and the other 6, no number is right. With a pickup load, the code
after the `if` says "now".
