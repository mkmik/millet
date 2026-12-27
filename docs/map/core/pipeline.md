+++
title = "Pipeline"
summary = "Six stages, one bundle per clock, all four slots at once"
aka = ["bypass", "belt renaming"]
kind = "hw"
intent = "goal"
research = "done"
refs = ["hw/rtl/millet_core.v", "hw/README.md"]

[[feature]]
id = "issue"
title = "About one bundle per clock, two ALUs in parallel"
status = "done"

[[feature]]
id = "names"
title = "The belt is 16 register names; dropping moves names, not values"
status = "done"

[[feature]]
id = "same"
title = "The same belt as msim after every bundle, also on random programs"
status = "done"

[[feature]]
id = "compare"
title = "Run times measured next to the open486 core's"
status = "todo"
note = "So far an estimate from clocks per instruction, at 50 MHz against an assumed 90 MHz"

[[feature]]
id = "free-registers"
title = "Looks at two registers per slot and clock, an even one and the next, to find a free one"
status = "done"
note = "Waits are under 1% of the clocks on Embench, on average; with one per clock it was 4%. LLVM's matmult-int still waits in 10%. Going from 16 registers to 32 when 5 are in use, not 6, would make that 2%, but frames get larger (not done)"

[[needs]]
on = "/core/branch-prediction"
why = "Without it every branch would cost clocks"

[[needs]]
on = "/core/spiller"
why = "Calls take one clock because registers are saved later"

[[needs]]
on = "/mem/ram"
why = "Loads and stores"
+++

Clocks per bundle: `fib` 1.85, `life` 1.08, `mandel` 1.01. `fib` was at 1.12
before t8y:/isa/phasing, but then it needed 2.7 times as many bundles. The aim is to be
faster than the open486 core. The estimate says yes, but clearly only for
`life`, and nobody has run that core to check. t8y:/tools/bench has measured times
next to a RISC-V core.
