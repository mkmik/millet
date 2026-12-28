+++
title = "None and NaR"
summary = "A failed or missing result is a value, and faults only when it is used for real"
aka = ["NaR", "None", "not a result", "speculation", "metadata"]
kind = "isa"
intent = "goal"
research = "done"
refs = ["docs/src/reference/rules.md#none-and-nar", "docs/src/background/mill-notes.md#q3-what-a-value-carries-besides-its-bits", "https://millcomputing.com/pptx/metadata.021.pptx"]

[[feature]]
id = "nar"
title = "NaR: a bad load or a division by zero, with where it happened"
status = "done"

[[feature]]
id = "none"
title = "None: a value that is not there; storing one does nothing"
status = "done"

[[feature]]
id = "pick"
title = "pick keeps only the chosen value, good or bad"
status = "done"
+++

This is what makes it safe to start work before knowing if it is needed. Load
`*p` and `*q`, then pick one; if the other was a null pointer, nothing
happens. `examples/speculate.mil` shows it.
