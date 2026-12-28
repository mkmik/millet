+++
title = "Results that land after a branch"
summary = "A result may be in flight when a block ends, and lands in a later one"
aka = ["E9", "in-flight", "argless branch"]
kind = "isa"
intent = "induced"
research = "done"
milestone = "m2"
status = "done"
refs = ["docs/src/reference/rules.md#blocks-and-edges", "docs/src/reference/rules.md#results-that-land-after-a-branch", "millet-asm/src/check.rs", "docs/src/background/mill-notes.md#q1-results-in-flight-and-branches"]

[[needs]]
on = "/isa/ebb"
why = "It changes the rule for edges between blocks"
+++

Results in flight keep counting down over a branch. `msim` and the core always
did that; `mas` used to forbid it.

A block does not have to declare what it expects. `mas` follows all branches
and works out what is in flight at the start of each block. Where a result
lands that only some ways into the block bring, it asks for a `retire` (check
E9), because the belt would otherwise differ from one way to the other.

Nothing may be in flight at a `bri`: `mas` does not know where it goes.
