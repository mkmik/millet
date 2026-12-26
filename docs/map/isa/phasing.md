+++
title = "Phasing"
summary = "Constant, add and store in one bundle, each using the one before"
aka = ["reader phase", "op phase", "writer phase", "pick phase", "call phase"]
kind = "isa"
intent = "goal"
research = "outline"
milestone = "m2"
refs = ["https://millcomputing.com/pptx/execution.02.pptx", "PRD.md section 11"]

[[feature]]
id = "reader"
title = "con and fill are visible to the ALU ops of their own bundle"
status = "todo"

[[feature]]
id = "writer"
title = "store, spill and branches see the ALU results of their own bundle"
status = "todo"

[[feature]]
id = "pick"
title = "pick takes no time: it sits between the ALU ops and the store or branch"
status = "todo"
needs = ["#writer"]

[[feature]]
id = "call"
title = "A call sees its bundle's results, and the bundle's store sees the call's"
status = "todo"
needs = ["#writer"]

[[needs]]
on = "/core/pipeline"
why = "The phases of one bundle run in different clocks, so they become pipeline stages"

[[needs]]
fuzzy = "how many clocks a wrong branch guess costs once branches run a stage later"
why = "It may eat part of the gain on code with many branches"
+++

Today no operation can see a result of its own bundle, so `a = b + 5` needs
three bundles: `con`, `add`, `store`.

On the Mill one bundle has phases, in this order: read constants and
scratchpad; compute; call; pick; store and branch. Each phase sees what the
phases before it produced. The clock does not get longer, because the phases
of one bundle run in clocks that follow each other, while the bundle behind it
is one phase back.

The talk (slides 27 to 29) says where this helps: next to branches and calls,
where a scheduler cannot fill the gaps with other work. In long straight code
it gains nothing.

`PRD.md` names this as the next extension. It changes what every program
means, so it is cheaper to do before there is a lot of code.
