+++
title = "Simulator (msim)"
summary = "Runs an image on your computer; the reference the hardware is compared with"
aka = ["msim", "trace", "ilp"]
kind = "tool"
intent = "goal"
research = "done"
refs = ["millet-sim/src/lib.rs", "millet-sim/src/ilp.rs", "millet-sim/src/clock.rs"]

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
id = "ilp-in-flight"
title = "--ilp: results in flight over a branch or a rescue"
status = "todo"
note = "Now everything started before one has to land first, so --ilp says too many bundles for a pipelined loop: twice as many for mandel.mil"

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

[[feature]]
id = "belt-stats"
title = "How far back reads reach, how full belt and scratchpad get"
status = "todo"
note = "These numbers decide the belt length of other members"

[[feature]]
id = "expect"
title = "Expected output inside each example, instead of a Rust test per example"
status = "todo"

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

## Details of what is missing

`#trace-on-fault`: the trace of `fib.mil` is 29 MB, and what one wants to see are
the 30 bundles before the fault. So `--trace-on-fault <n>` would keep the last n
records and print them then. The same code could give `--trace-func fib` and
`--trace-from <cycle>`. About 25 lines.

`#belt-stats`: these are all counters in the loop that runs the bundles, about 60
lines:

- how far back each read reaches. This says if a belt of 8 could do for a program.
  It is not the whole answer, because a shorter belt also changes what is still
  there at a branch
- the most values on the belt, in the scratchpad and in flight
- bundles for each function and each block

`#expect`: lines like `; expect: exit 42` and `; expect-out: "6765\n"` in the
example itself. A test then runs all of `examples/*.mil`. That removes about 70
lines from `millet-sim/tests/programs.rs`, and a new example needs no Rust.
