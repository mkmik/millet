+++
title = "Loops of one bundle"
summary = "memcpy at one bundle per byte, on a member with two memory slots"
aka = ["II=1", "single-bundle loop"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["https://millcomputing.com/pptx/pipelining.06.pptx"]

[[needs]]
on = "/loops/pipelined#by-hand"
why = "The same loop, with two bundles made into one"

[[needs]]
on = "/core/wide"
why = "A load and a store in one bundle"

[[needs]]
on = "/loops/carrying-branch"
why = "The branch and the new order of the belt in one bundle. But the list takes a memory slot, and here the load and the store need both"

[[needs]]
on = "/isa/phasing#writer"
soft = true
why = "The count and the branch on it in one bundle"
+++

What the Mill's talk shows: the whole loop is one bundle, and every clock
finishes an iteration.
