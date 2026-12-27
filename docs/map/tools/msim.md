+++
title = "Simulator (msim)"
summary = "Runs an image on your computer; the reference the hardware is compared with"
aka = ["msim", "trace", "ilp"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["millet-sim/src/lib.rs", "millet-sim/src/ilp.rs", "millet-sim/src/clock.rs", "BACKLOG.md"]

[[feature]]
id = "run"
title = "Runs every program, with --trace and --trace-json"
status = "done"

[[feature]]
id = "machine"
title = "The JSON trace starts with the machine it is from: slots, belt, scratchpad"
status = "done"

[[feature]]
id = "stats"
title = "--stats: bundles, calls, how full the slots are"
status = "done"

[[feature]]
id = "ilp"
title = "--ilp: bundles the same run would need on wider members"
status = "done"

[[feature]]
id = "clocks"
title = "--stats: an estimate of the clocks, ops per clock, and what the core waited for"
status = "done"
note = "Mostly within 3% of the Verilog simulation, at most 11% off"

[[feature]]
id = "cache"
title = "--cache, --mem-latency: a data cache and a slow memory, with hits and misses"
status = "done"
needs = ["#clocks"]

[[feature]]
id = "trace-on-fault"
title = "Show only the last n bundles before a fault"
status = "todo"
refs = ["BACKLOG.md item 4"]

[[feature]]
id = "belt-stats"
title = "How far back reads reach, how full belt and scratchpad get"
status = "todo"
note = "These numbers decide the belt length of other members"
refs = ["BACKLOG.md item 5"]

[[feature]]
id = "expect"
title = "Expected output inside each example, instead of a Rust test per example"
status = "todo"
refs = ["BACKLOG.md item 6"]

[[feature]]
id = "debugger"
title = "Breakpoints in msim"
status = "dropped"
note = "mview already steps through the whole run, forwards and backwards"
+++

It counts bundles, and estimates the clocks they take on the FPGA core. The
exact number comes from the Verilog simulation (`make -C hw test`, and t8y:/tools/bench for C programs).

There is no instruction cache in the estimate, as there is none in the core:
t8y:/core/icache.
