+++
title = "Scratchpad"
summary = "64 slots per call for values that would fall off the belt"
aka = ["spill", "fill"]
kind = "isa"
intent = "goal"
research = "done"
status = "done"
refs = ["docs/src/reference/rules.md#scratchpad"]
+++

`spill` and `fill` move whole values, with their None or NaR tag. Each call
gets a fresh scratchpad.

On the Mill a function says how much scratchpad it wants (`scratchf`), and a
loop can have a part of it whose addresses move on with each iteration
(t8y:/loops/rotator). Millet always gives 64 slots at fixed addresses.
