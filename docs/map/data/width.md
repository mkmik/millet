+++
title = "Width in the value"
summary = "A value knows if it is 1, 2, 4 or 8 bytes, so add needs no width"
aka = ["width polymorphism", "widen", "narrow"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["https://millcomputing.com/pptx/metadata.021.pptx", "docs/src/reference/rules.md#none-and-nar"]

[[needs]]
on = "/data/metadata"
why = "The width is one more part of the tag"

[[needs]]
fuzzy = "the width of a con, and what happens when two widths meet"
why = "Today every value is 64 bits, so the question never comes up"
+++

On the Mill the load sets the width, the operations follow it, and the store
uses it. One `add` opcode does all sizes.

The first version left it out because no Millet operation would read it. The C compiler
changes that: extending a 32-bit `int` to 64 bits takes two shifts, and
compares, divisions and right shifts often need it.
