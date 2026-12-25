+++
title = "Ganged slots"
summary = "Two slots work as one, for operations with more inputs or an extra result"
aka = ["ganging", "args", "condition codes"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
refs = ["https://millcomputing.com/pptx/execution.02.pptx"]

[[feature]]
id = "conditions"
title = "Subtract and test in one bundle: the next slot turns the flags into a value"
status = "todo"

[[feature]]
id = "inputs"
title = "The second slot brings a third and fourth input"
status = "todo"

[[needs]]
on = "/isa/phasing#writer"
soft = true
why = "Then `if (--i > 0)` is one bundle: subtract, test, branch"
+++

On the Mill a slot has two inputs, because that is what most operations need.
For the rest, a slot lends its inputs to its neighbour. The same idea gives
condition codes without a global flags register.

A Millet slot has room for three inputs already, and `pick` uses them. So the
first feature is the useful one here.
