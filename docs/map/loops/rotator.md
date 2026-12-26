+++
title = "Rotating scratchpad"
summary = "Scratchpad addresses that move on by one iteration, for values needed much later"
aka = ["rotate", "scratchf", "loop-carried values"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m2"
status = "todo"
refs = ["https://millcomputing.com/pptx/pipelining.06.pptx", "https://millcomputing.com/patents/"]

[[needs]]
on = "/isa/scratchpad"
why = "It adds a moving start address to it"

[[needs]]
on = "/loops/loop-frames"
soft = true
why = "On the Mill, leaving a loop also drops its rotating part"
+++

`A[i] + A[i+1]` needs a value from one iteration ago, and the belt still has
it. `A[i] + A[i+20]` needs one from 20 iterations ago, which has fallen off.
Spilling it to a fixed slot does not work, because the next iteration would
overwrite it. `rotate` moves the start address once per iteration, so slot 0
is a new slot each time, and older iterations' values stay at fixed distances
from it.
