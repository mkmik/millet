+++
title = "The belt"
summary = "16 values, named by how recently they were produced; no registers"
aka = ["temporal addressing", "drop"]
kind = "isa"
intent = "goal"
research = "done"
status = "done"
refs = ["docs/src/reference/rules.md#the-belt", "https://millcomputing.com/docs/belt/"]
+++

Every result goes to the front of the belt, and the oldest value falls off the
end. An operation names its inputs by position and never names its output.
Results that land in the same bundle drop in a fixed order: oldest issue
first, then by slot.

This part is the same as on the Mill. There, the length depends on the member.
