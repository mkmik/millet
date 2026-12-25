+++
title = "Portal calls"
summary = "Call a function in another turf, at about the cost of a call"
aka = ["portal", "IPC", "system call", "pass", "stacklet", "service"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m4"
refs = ["https://millcomputing.com/pptx/2014-03-21-security.04.pptx", "https://millcomputing.com/pptx/2017-10-04-IPC.4.pptx", "https://millcomputing.com/patents/"]

[[feature]]
id = "call"
title = "A call through a portal switches the turf, and the return switches back"
status = "todo"

[[feature]]
id = "pass"
title = "pass: the callee may use this buffer until it returns"
status = "todo"
needs = ["#call", "/sys/protection#grant"]

[[feature]]
id = "stacklets"
title = "Each thread has a stack of its own in every turf it enters"
status = "todo"
needs = ["#call", "/mem/zero-frames#frame-pointer"]

[[needs]]
on = "/sys/protection"
why = "There has to be a border to cross"

[[needs]]
on = "/isa/calls"
why = "It is an ordinary call plus a change of turf"
+++

A portal is a small block of memory that says which function to call and in
which turf. The caller cannot jump to any other place in there. The same
thread goes on running, so there is no switch to another process. The Mill's
cost is two extra loads.

System calls and calls to device drivers become portal calls. Millet's `sys 1`
and `sys 2`, which are hardware today, could become software.
