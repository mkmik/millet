+++
title = "Assembler (mas)"
summary = "Turns .mil source into an image, and checks every belt position"
aka = ["mas", "disassembler"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["millet-asm/src/asm.rs", "millet-asm/src/check.rs"]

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

[[feature]]
id = "annotate"
title = "`mas --annotate` writes the belt comments for you"
status = "todo"
note = "Easier after #diagnostics; both print the belt"

[[feature]]
id = "source-map"
title = "A bundle to source line map in the image"
status = "todo"

[[feature]]
id = "roundtrip-fuzz"
title = "Random bundles through encode, decode, disassemble, assemble"
status = "todo"
note = "Worth it the next time the encoding changes"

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

## Details of what is missing

`#diagnostics`: today an error has the line number and what is wrong. The checker
also knows what is on the belt, so it could say

```
bad.mil:5: error[E1]: `add` reads b7, which holds no live value
  5 |     a0  add b0, b7
    |                 ^^
    = belt here: b0=7 (con, line 3)  b1=5 (con, line 2);  b2..b15 unreached
```

It takes about 60 lines: carry the source text into `AsmError`, and the column
into `Diag`.

`#annotate`: rewrites the belt comments of a file in place. It uses the names
where a bundle has them, and the line that made the value (`b0=@37`) where not.
It would also work on what `mas -d` prints. Nothing checks the comments that
people write, so they can be wrong. About 80 lines.

`#source-map`: one optional `u32` for each bundle in the image, about 40 lines in
`image.rs`. Then `msim` could name lines and not bundles in a fault, and `mview`
could show the source with its comments.

`#roundtrip-fuzz`: `millet-asm/tests/roundtrip.rs` only covers the examples.
Random legal bundles from a fixed seed would cover much more. About 50 lines, and
no new dependency.
