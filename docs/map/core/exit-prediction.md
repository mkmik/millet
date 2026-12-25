+++
title = "Exit prediction"
summary = "Predicts where a block is left, and runs ahead to fetch code before it is needed"
aka = ["exit table", "transfer prediction", "prefetch"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m5"
refs = ["https://millcomputing.com/pptx/2013-11-12_prediction.02.pptx", "https://millcomputing.com/patents/"]

[[feature]]
id = "exits"
title = "One prediction per block instead of one per branch"
status = "todo"

[[feature]]
id = "chain"
title = "Follow predictions from block to block, and fetch their code ahead of time"
status = "todo"
needs = ["#exits", "/core/icache"]

[[feature]]
id = "image"
title = "Start with predictions stored in the program's image"
status = "todo"
needs = ["#exits"]

[[needs]]
on = "/isa/ebb"
why = "It works because blocks have one entry"
+++

A block can have many branches, but control leaves it only once. So the Mill
stores, for each block, how much of it will run and where it goes next. It can
follow that chain without looking at the code, and load code from memory
before it is needed, even code that never ran before.

While all code fits in block RAM this gains little. It pays once code comes
from DRAM.
