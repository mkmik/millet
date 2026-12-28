+++
title = "Cascaded and tail calls"
summary = "f(g(x)) in one bundle: g returns straight into f"
aka = ["tail call"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["https://millcomputing.com/pptx/execution.02.pptx", "docs/src/background/mill-notes.md#q2-results-in-flight-calls-and-returns"]

[[needs]]
on = "/isa/phasing#call"
why = "The second call has to see the first one's result"

[[needs]]
on = "/isa/wide-encoding#slots"
why = "It takes more than one flow slot"
+++

On the Mill a bundle can hold several calls. They run one after another in
slot order, and each return goes directly to the next function.

One trap to know about: if a tail call reuses its caller's frame number, a
slow result of the old function could land in the new one (2c in
[the notes](../../src/background/mill-notes.md)).
