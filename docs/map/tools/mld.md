+++
title = "Linker (mld)"
summary = "Puts .gm files that name functions and data by symbols together to one"
aka = ["link", "library", "symbols"]
kind = "tool"
intent = "induced"
research = "done"
refs = ["millet-asm/src/link.rs"]

[[feature]]
id = "link"
title = "Symbols, data at addresses it picks, local and weak names, aliases, numbers for functions, functions that run before main"
status = "done"

[[feature]]
id = "library"
title = "-l: takes from a library only what the program uses"
status = "done"

[[needs]]
on = "/tools/mspec"
why = "Its output is .gm, too, and mspec goes on with it"
+++

A compiler works on one file at a time. It cannot know at which address the
data of another file is, or how the functions there are called. `mld` can.

It runs before `mspec`, so it works on text and knows nothing about bundles.
