+++
title = "Members"
summary = "A source file says which machine it is for: slots, belt, scratchpad"
aka = ["family", "Tin", "Gold", ".member"]
kind = "isa"
intent = "goal"
research = "done"
refs = ["docs/src/reference/rules.md#the-machine", "README.md"]

[[feature]]
id = "declare"
title = "The .member line, checked by the assembler"
status = "done"
+++

There is one member today: 2 ALU slots, 1 memory slot, 1 flow slot and 16
belt positions. `mspec` can schedule for others, but nothing can assemble or
run that yet (t8y:/isa/wide-encoding, t8y:/core/wide).
