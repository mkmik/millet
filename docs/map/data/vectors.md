+++
title = "Vectors"
summary = "One operation on several elements, also in loops that end at a value they find"
aka = ["SIMD", "smear", "smearx", "remaining", "while loops"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m3"
refs = ["https://millcomputing.com/pptx/metadata.021.pptx", "https://millcomputing.com/patents/"]

[[feature]]
id = "simd"
title = "Element-wise arithmetic, 8 bytes at first"
status = "todo"
note = "8 one-byte elements fit in today's 64-bit values"

[[feature]]
id = "tags"
title = "A None or NaR per element"
status = "todo"
needs = ["#simd"]

[[feature]]
id = "smear"
title = "smear: everything after the first true becomes true"
status = "todo"
needs = ["#tags"]

[[feature]]
id = "remaining"
title = "remaining: a mask for the last, partly filled vector of a counting loop"
status = "todo"
needs = ["#tags"]

[[needs]]
on = "/data/width"
why = "A vector is a width plus a number of elements"
+++

Copying a string with vectors is hard on most CPUs, because the last vector
goes past the end of the string, perhaps into memory that may not be read. On
the Mill the bytes that cannot be read are NaRs. `smear` marks everything after
the zero byte, `pick` turns those into Nones, and the store skips them. So
also a loop that ends when it finds something can use vectors.
