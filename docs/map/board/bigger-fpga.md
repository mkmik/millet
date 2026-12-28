+++
title = "A bigger FPGA"
summary = "A board with an XC7A100T, about three times the logic"
aka = ["XC7A100T", "Artix-7 100T"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m3"
status = "todo"
refs = ["docs/src/inside/size.md"]

[[needs]]
on = "/board/au#real"
why = "First see the present core run on the board it was made for"

[[needs]]
fuzzy = "which board, with which DRAM and which pins"
why = "The pins, the DRAM and the clocks are set for the Au"
+++

A wider core, a floating-point unit or a second core needs this. The open486
core that Millet is compared with also runs on an XC7A100T.
