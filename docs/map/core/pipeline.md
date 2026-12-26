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

Clocks per bundle: `fib` 1.12, `life` 1.05, `mandel` 1.005. The aim is to be
faster than the open486 core. The estimate says yes, but clearly only for
`life`, and nobody has run that core to check.
