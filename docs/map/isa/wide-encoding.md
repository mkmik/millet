+++
title = "Encoding for wider members"
summary = "Bundles with more slots, that store only the slots they use"
aka = ["variable length", "code density"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
refs = ["docs/src/background/decisions.md"]

[[feature]]
id = "slots"
title = "More ALU, memory and flow slots"
status = "todo"

[[feature]]
id = "dense"
title = "A header that says which slots are there, so empty ones take no space"
status = "todo"
note = "In a run of fib.mil three of four slots are empty"

[[feature]]
id = "belt-32"
title = "5-bit belt positions"
status = "todo"
note = "Only if belt-stats show that 16 is too short"
needs = ["/tools/msim#belt-stats"]

[[needs]]
on = "/isa/members"
why = "The .member line picks the encoding"
+++

A bundle is always 16 bytes: four slots of 32 bits. That format cannot say
"three ALU ops". Which wider member is worth building is in t8y:/core/wide.
