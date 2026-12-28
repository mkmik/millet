+++
title = "Code from DRAM"
summary = "An instruction cache, so a program can be longer than 1024 bundles"
aka = ["instruction cache", "I-cache", "code size"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m5"
status = "todo"
refs = ["docs/src/board/overview.md"]

[[needs]]
on = "/mem/dram"
why = "Where the code lives"

[[needs]]
fuzzy = "the block and function tables and the link words, which also hold 1024 entries each"
why = "Fetch follows a branch with a link word per bundle, so that has to be cached too"
+++

The program memory is block RAM and holds 1024 bundles. C programs may reach
that quickly, and then this has to move to an earlier milestone.
