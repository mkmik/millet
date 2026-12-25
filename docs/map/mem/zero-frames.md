+++
title = "Stack frames that start as zero"
summary = "New stack memory reads as zero without being written, and is dropped on return"
aka = ["implicit zero", "stackf", "stack pointer", "stack cutback"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m4"
refs = ["https://millcomputing.com/pptx/2013-10-16_mill_cpu_hierarchy_08.pptx", "https://millcomputing.com/patents/"]

[[feature]]
id = "frame-pointer"
title = "stackf makes a stack frame, and loads and stores can address it directly"
status = "todo"
note = "Useful by itself: the C compiler keeps its stack pointer in memory"

[[feature]]
id = "zero"
title = "Lines nobody wrote yet read as zero, without going to memory"
status = "todo"
needs = ["#frame-pointer"]

[[feature]]
id = "drop"
title = "A return throws the frame's cache lines away instead of writing them back"
status = "todo"
needs = ["#zero", "/mem/dram#cache"]

[[needs]]
on = "/isa/calls"
why = "Return removes the frame"
+++

Millet has no stack in memory at all: a program that needs one builds it. On
the Mill the hardware knows the frame. One bit per cache line says "still
zero". That saves the stores that clear variables and the writes to memory of
data nobody will read again. It also means that a function can never see what
an earlier one left behind.
