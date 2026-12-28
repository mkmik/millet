+++
title = "Phasing"
summary = "Constant, add and store in one bundle, each using the one before"
aka = ["reader phase", "op phase", "writer phase", "pick phase", "call phase"]
kind = "isa"
intent = "goal"
research = "done"
milestone = "m2"
refs = ["docs/src/reference/rules.md#phases", "https://millcomputing.com/pptx/execution.02.pptx", "docs/src/background/mill-notes.md#q4-phasing-or-how-the-operations-of-one-instruction-use-each-others-results", "hw/tests/phases.mil"]

[[feature]]
id = "reader"
title = "con and none are visible to the ALU ops and loads of their own bundle"
status = "done"

[[feature]]
id = "writer"
title = "Stores, spills and slot F see everything that lands in their own bundle"
status = "done"
note = "Slot F is branches and what they list, calls, returns, rescue and sys"

[[feature]]
id = "fill"
title = "fill is visible to the ALU ops of its own bundle"
status = "todo"
note = "On the Mill the scratchpad is read before the ALU ops. Here a fill lands 3 bundles later"

[[feature]]
id = "pick"
title = "pick takes no time: it sits between the ALU ops and the store or branch"
status = "todo"
needs = ["#writer"]
note = "Today a pick takes an ALU slot, and what it picks from has to be there the bundle before"

[[feature]]
id = "call"
title = "The store of a bundle sees what the call of the bundle returns"
status = "todo"
needs = ["#writer"]
note = "Today the store is done before the called function starts"

[[needs]]
on = "/core/pipeline"
why = "The phases of one bundle run in different clocks, so they are pipeline stages"
+++

A bundle has phases, and each sees what the ones before it made. First come
the bundle's constants, then the ALU ops and loads, then stores, spills and
slot F. So `a = b + 5` is one bundle, and so is "subtract, and branch on the
result". The rule is in the
book, under [Phases](../../src/reference/rules.md#phases).

The clock does not get longer, because the phases of one bundle run in clocks
that follow each other, while the bundle behind it is one phase back.

The Mill has five phases: read constants and scratchpad; compute; call; pick;
store and branch. The features that are still `todo` are what is missing.

**What it brings.** `fib` needs 65,727 bundles instead of 175,188, and 38%
fewer clocks. The C programs in `cc/tests` take 2 to 11% fewer clocks. The
Mill's talk (slides 27 to 29) says why it is not more: it helps next to
branches and calls, where a scheduler cannot fill the gaps with other work. In
long straight code it gains nothing.

**What it costs.** A branch finds out one stage later if it was guessed right,
so a wrong guess costs 5 clocks instead of 4. A store whose *address* is made
in its own bundle takes one clock more, and so does a call that passes on such a
result.
