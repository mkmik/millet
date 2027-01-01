+++
title = "Comparison with a RISC-V core"
summary = "The same C programs on Millet and on a RISC-V core for the same FPGA, clock by clock"
aka = ["benchmark", "RISC-V", "VexiiRiscv", "Embench", "CoreMark"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["docs/src/inside/riscv.md", "https://github.com/SpinalHDL/VexiiRiscv"]

[[feature]]
id = "clocks"
title = "Both cores' Verilog runs the programs, with the real DRAM controller behind it"
status = "done"
note = "make -C bench. The DRAM keeps its own clock, so a faster core waits more clocks for it"

[[feature]]
id = "compilers"
title = "Both cores with two compilers: qbe, and LLVM -O2"
status = "done"
note = "qbe optimizes little, LLVM a lot"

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

At the same 50 MHz and with qbe for both, Millet is 44% faster on Embench. With
LLVM for both, Millet is 0.93 times as fast: LLVM's code keeps more values in use
than the belt holds. The core's search for free registers costs 0.15% of the
clocks (t8y:/core/pipeline). In programs that use memory a lot, the
four places for each address in t8y:/mem/dram made Millet 1.37 times as fast.
