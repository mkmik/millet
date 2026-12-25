+++
title = "Results that land after a branch"
summary = "Allow a result to be in flight when a block ends"
aka = ["E9", "in-flight", "argless branch"]
kind = "isa"
intent = "induced"
research = "outline"
milestone = "m2"
status = "todo"
refs = ["PRD.md section 4", "PRD.md section 12", "MILL-NOTES.md Q1"]

[[needs]]
on = "/isa/ebb"
why = "It changes the rule for edges between blocks"

[[needs]]
fuzzy = "how a block declares what is in flight at its entry, so that mas can check every edge"
why = "All edges into a block must bring the same results at the same distance"
+++

Millet took the strictest reading of the Mill's rule: nothing may be in flight
at any edge. On the Mill that holds only for branches that carry values, and
loads are excused even there. On a branch that carries nothing, results keep
counting down and land in the next block.

The core already copes. `make fuzz` runs programs with results that land after
a branch, and it matches `msim`. What is missing is a way to write it down and
have the assembler check it.
