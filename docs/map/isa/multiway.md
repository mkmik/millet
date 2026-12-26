+++
title = "Several branches in one bundle"
summary = "A switch in one bundle: the first branch that is taken wins"
aka = ["first winner rule", "multi-way branch", "switch"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["https://millcomputing.com/pptx/execution.02.pptx"]

[[needs]]
on = "/isa/wide-encoding#slots"
why = "It takes more than one flow slot"

[[needs]]
on = "/isa/phasing#writer"
soft = true
why = "So the compares can be in the same bundle as the branches"
+++

The Mill allows several branches per bundle and takes the first true one in
slot order. The whole switch then needs one prediction and can be guessed
wrong only once. Millet has one flow slot. `bri` with a table covers dense
switches.
