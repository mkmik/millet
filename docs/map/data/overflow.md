+++
title = "Overflow choices"
summary = "Wrap, saturate, turn into a NaR, or give a result twice as wide"
aka = ["saturating", "excepting", "addx", "adds", "addw", "carry"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["https://millcomputing.com/pptx/metadata.021.pptx"]

[[needs]]
on = "/data/metadata#nar"
why = "An overflow that must not go unnoticed becomes a NaR"

[[needs]]
on = "/data/width"
soft = true
why = "Overflow at 8, 16 or 32 bits needs to know the width"
+++

On the Mill every operation that can overflow comes in these four forms.
Millet's always wrap. The NaR form is the interesting one: overflow checks
without a branch. The wide form would also give the upper half of `mul`, which
Millet has no instruction for.
