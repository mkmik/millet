+++
title = "The retire operation"
summary = "Fills missing results with Nones, so the first iterations look like the later ones"
aka = ["retire", "Dave's Device", "prologue"]
kind = "isa"
intent = "induced"
research = "outline"
milestone = "m2"
status = "todo"
refs = ["https://millcomputing.com/pptx/pipelining.06.pptx", "MILL-NOTES.md 1c", "https://millcomputing.com/patents/"]

[[needs]]
on = "/data/metadata#none"
why = "The results it makes up are Nones"
+++

`retire(3)` says that three results land in this bundle. If only two do, it
drops one None as well. The positions on the belt are then the same in the
first pass through a loop as in the hundredth.

Results drop in a fixed order, oldest first. In the first passes the missing
ones are the oldest: they belong to iterations from before the loop began. So
the Nones drop first, and the real results after them. (The Mill puts its
Nones in front, at b0: it drops results in another order.)
