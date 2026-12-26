+++
title = "Floating point"
summary = "float and double, with the error flags inside the value"
aka = ["FPU", "IEEE 754", "metafloat", "fma"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
refs = ["https://millcomputing.com/pptx/metadata.021.pptx"]

[[feature]]
id = "ops"
title = "Add, multiply, compare, convert; divide with a declared delay"
status = "todo"

[[feature]]
id = "flags"
title = "Overflow, inexact and so on travel with the value until it is stored"
status = "todo"
needs = ["#ops"]

[[feature]]
id = "fma"
title = "Fused multiply-add"
status = "todo"
needs = ["#ops"]

[[needs]]
on = "/isa/latency"
why = "All of these take several clocks"

[[needs]]
on = "/board/bigger-fpga"
why = "The core already uses as many LUTs as the XC7A35T is sold with"

[[needs]]
fuzzy = "an open floating-point unit to start from"
why = "Writing one from nothing is a project of its own"
+++

On most CPUs a floating-point operation sets flags in a global register, so it
cannot run before it is known to be needed. On the Mill the flags are part of
the value's tag, and only a `store` adds them to the global register.
