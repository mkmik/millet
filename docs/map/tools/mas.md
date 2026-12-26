+++
title = "Assembler (mas)"
summary = "Turns .mil source into an image, and checks every belt position"
aka = ["mas", "disassembler"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["millet-asm/src/asm.rs", "millet-asm/src/check.rs", "BACKLOG.md"]

[[feature]]
id = "assemble"
title = "Assemble and disassemble, byte for byte the same both ways"
status = "done"

[[feature]]
id = "checks"
title = "Static checks E1 to E11"
status = "done"

[[feature]]
id = "names"
title = "Named belt values: `-> name` and `%name`"
status = "done"

[[feature]]
id = "diagnostics"
title = "Errors that show the source line and what is on the belt"
status = "todo"
refs = ["BACKLOG.md item 2"]

[[feature]]
id = "annotate"
title = "`mas --annotate` writes the belt comments for you"
status = "todo"
note = "Easier after #diagnostics; both print the belt"
refs = ["BACKLOG.md item 1"]

[[feature]]
id = "source-map"
title = "A bundle to source line map in the image"
status = "todo"
refs = ["BACKLOG.md item 3"]

[[feature]]
id = "roundtrip-fuzz"
title = "Random bundles through encode, decode, disassemble, assemble"
status = "todo"
note = "Worth it the next time the encoding changes"
refs = ["BACKLOG.md item 7"]

[[feature]]
id = "macros"
title = "A macro or include preprocessor"
status = "dropped"
note = "cpp exists; pipe it"

[[needs]]
on = "/isa/belt"
why = "It follows the belt bundle by bundle to check each position"
+++

The assembler checks belt positions but never picks them, and it never moves
an operation. Picking and moving is the specializer's job
(t8y:/tools/mspec).
