+++
title = "DRAM"
summary = "The board's 256 MB, behind a 32 KB cache"
aka = ["DDR3", "UberDDR3", "data cache"]
kind = "hw"
intent = "goal"
research = "done"
milestone = "m1"
refs = ["docs/src/inside/memory.md", "https://github.com/AngeloJacobo/UberDDR3"]

[[feature]]
id = "cache"
title = "Loads and stores at 0x10000000, through a write-back cache"
status = "done"
note = "A miss takes about 25 clocks"

[[feature]]
id = "controller"
title = "The open-source UberDDR3 drives the chip, so no Vivado"
status = "done"

[[feature]]
id = "ways"
title = "A cache with more than one place for each address"
status = "done"
note = "Four places. With one, three arrays 128 KB apart pushed each other out at every access, which cost a factor of four (clash in t8y:/tools/bench)"
needs = ["#cache"]

[[needs]]
on = "/core/pipeline"
why = "The cache answers in the same stage as the core's block RAM"
+++

What the core does while a line is on its way is in t8y:/mem/retire-stations.
