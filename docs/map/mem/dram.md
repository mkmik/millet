+++
title = "DRAM"
summary = "The board's 256 MB, behind a 16 KB cache"
aka = ["DDR3", "UberDDR3", "data cache"]
kind = "hw"
intent = "goal"
research = "done"
milestone = "m1"
refs = ["https://github.com/mkmik/millet/pull/14", "https://github.com/AngeloJacobo/UberDDR3"]

[[feature]]
id = "cache"
title = "Loads and stores at 0x10000000, through a write-back cache"
status = "wip"
note = "PR 14, in review. The core's clock stops during a miss, about 30 clocks"

[[feature]]
id = "controller"
title = "The open-source UberDDR3 drives the chip, so no Vivado"
status = "wip"
note = "PR 14"

[[needs]]
on = "/core/pipeline"
why = "The cache answers in the same stage as the core's block RAM"
+++

The first version stops the whole core during a miss. That is simple and
correct, but it is what the Mill avoids: see t8y:/mem/retire-stations.
