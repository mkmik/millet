+++
title = "Comparison with a RISC-V core"
summary = "The same C programs on Millet and on a RISC-V core for the same FPGA, clock by clock"
aka = ["benchmark", "RISC-V", "VexiiRiscv", "Embench", "CoreMark"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["bench/README.md", "https://github.com/SpinalHDL/VexiiRiscv"]

[[feature]]
id = "clocks"
title = "Both cores' Verilog runs the programs, with the real DRAM controller behind it"
status = "done"
note = "make -C bench. The DRAM keeps its own clock, so a faster core waits more clocks for it"

[[feature]]
id = "compilers"
title = "RISC-V twice: with Millet's compiler, and with clang -O2"
status = "done"
note = "The first compares the processors, the second also the compilers"

[[feature]]
id = "fit"
title = "Size and clock rate of both on the board's FPGA"
status = "done"
note = "make -C bench fit, by nextpnr's estimate"

[[feature]]
id = "board"
title = "The same times on a real board"
status = "todo"
needs = ["/board/au#real"]

[[needs]]
on = "/tools/cc"
why = "It compiles the programs"

[[needs]]
on = "/core/pipeline"
why = "What is measured"

[[needs]]
on = "/mem/dram"
why = "The programs' data is in there, for both cores"
+++

With the same compiler and at the same 50 MHz, Millet is 12% faster on Embench.
With clang for the RISC-V core, Millet is 0.4 times as fast. So what helps
most now is t8y:/tools/cc, and then a second way in t8y:/mem/dram.
