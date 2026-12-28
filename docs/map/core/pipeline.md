+++
title = "Pipeline"
summary = "Six stages, one bundle per clock, all four slots at once"
aka = ["bypass", "belt renaming"]
kind = "hw"
intent = "goal"
research = "done"
refs = ["hw/rtl/millet_core.v", "docs/src/inside/core.md"]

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
title = "One free register number per bundle, for all its results. The search looks at four per clock"
status = "done"
note = "Waits are 0.15% of the clocks on average over the programs in bench/. With one number per slot, and two looked at per clock, it was 0.6%. Registers stay empty when a bundle makes one result only, so deep calls spill earlier: fib takes 5% more clocks"

[[feature]]
id = "dense-frames"
title = "A frame starts at any register number, not only at every fourth"
status = "todo"
note = "Frames would be one or two numbers smaller on average, so deep calls would spill later. The search then has to leave out a part of the first and the last four"
needs = ["#free-registers"]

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

Clocks per bundle: `fib` 1.93, `life` 1.08, `mandel` 1.01. `fib` was at 1.12
before t8y:/isa/phasing, but then it needed 2.7 times as many bundles. The aim is to be
faster than the open486 core. The estimate says yes, but clearly only for
`life`, and nobody has run that core to check. t8y:/tools/bench has measured times
next to a RISC-V core.
