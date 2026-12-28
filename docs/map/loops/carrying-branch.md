+++
title = "Branches that carry values"
summary = "The branch reorders the belt itself, so conform needs no bundle before it"
aka = ["long F", "fused reshape and branch"]
kind = "isa"
intent = "aspiration"
research = "done"
milestone = "m2"
status = "todo"
refs = ["docs/src/background/decisions.md", "docs/src/background/mill-notes.md#1b-where-ways-meet-conform-rescue-and-branches-with-arguments"]

[[needs]]
on = "/isa/ebb#reshape"
why = "It does what conform does, inside the branch"
+++

The Mill had `conform` too, and later moved it into the branch. For Millet the
plan is a branch that uses the memory slot's 32 bits as well. That saves a
bundle on most trips around a loop, and lets a `conform` list more than 6
values. The price is that such a bundle has no memory operation.
