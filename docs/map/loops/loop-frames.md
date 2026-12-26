+++
title = "Loops as calls (inner, leave)"
summary = "A loop gets its own belt, returns values, and drops what is in flight when it ends"
aka = ["inner", "leave", "epilogue", "nested loops"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m2"
refs = ["https://millcomputing.com/pptx/pipelining.06.pptx", "https://millcomputing.com/patents/"]

[[feature]]
id = "inner"
title = "inner starts a loop with a fresh belt and the values it is given"
status = "todo"

[[feature]]
id = "leave"
title = "leave ends it: back to the old belt, plus the loop's results"
status = "todo"
needs = ["#inner"]

[[feature]]
id = "none-exit"
title = "A leave whose condition is a None does nothing, so the loop goes on"
status = "todo"
note = "Millet's brt and brf fault on a None. On the Mill a None makes them do nothing"
needs = ["#leave"]

[[needs]]
on = "/isa/calls"
why = "It is a call without a new function: the same saving of belt and results in flight"
+++

This gives three things. A loop inside a loop does not push the outer loop's
values off the belt. The outer loop's slow operations land after the inner
loop is done, as they do for a call. And `leave` throws away what is still in
flight, so there is no code to finish the last iterations.

Much of the hardware is there: a call already saves the 16 names and the
results in flight in one clock.
