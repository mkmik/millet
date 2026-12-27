+++
title = "Alchitry Au"
summary = "The bitstream for an XC7A35T board, at 50 MHz"
aka = ["FPGA", "openXC7", "Artix-7"]
kind = "hw"
intent = "goal"
research = "done"
refs = ["hw/README.md", "hw/Makefile"]

[[feature]]
id = "bitstream"
title = "make bit: place, route and write the bitstream"
status = "done"
note = "Placed and routed: 50 MHz by the tool's estimate, with little to spare. The last step, writing the file, has not been run for this core. Place and route has not been repeated since t8y:/isa/phasing"

[[feature]]
id = "real"
title = "Runs on a real board"
status = "todo"
milestone = "m1"
note = "Everything so far ran in simulation. CLKDIV=2 builds for 25 MHz, if 50 is too fast"

[[needs]]
on = "/core/pipeline"
why = "What it puts on the board"

[[needs]]
on = "/board/monitor"
why = "How programs get there"
+++

The design uses 26.7k LUTs, and the chip is sold with 20.8k. It fits because the
chip is the same silicon as the larger XC7A50T, and nextpnr uses all of it.
