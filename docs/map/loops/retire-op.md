+++
title = "The retire operation"
summary = "Fills missing results with Nones, so the first iterations look like the later ones"
aka = ["retire", "Dave's Device", "prologue"]
kind = "isa"
intent = "induced"
research = "done"
milestone = "m2"
status = "done"
refs = ["docs/src/reference/rules.md#results-that-land-after-a-branch", "https://millcomputing.com/pptx/pipelining.06.pptx", "docs/src/background/mill-notes.md#1c-loops-retire-stations-and-retire", "https://millcomputing.com/patents/"]

[[needs]]
on = "/data/metadata#none"
why = "The results it makes up are Nones"
+++

`retire 3` says that three results from earlier bundles land in this one. If
only two do, it drops one None as well. The positions on the belt are then the
same in the first pass through a loop as in the hundredth.

Results drop in a fixed order, oldest first. In the first passes the missing
ones are the oldest: they belong to iterations from before the loop began. So
the Nones drop first, and the real results after them. (The Mill puts its
Nones in front, at b0: it drops results in another order.)

`mas` checks the number (E11). In the core it costs no clock when nothing is
missing, so only the first passes are slower. The exception is a bundle where
two or more loads of delay 4 and up land: there it always costs 2 clocks.
