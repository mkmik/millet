+++
title = "Call depth without a limit"
summary = "The spiller goes on into DRAM when its block RAM is full"
aka = ["spillet", "recursion", "stack overflow"]
kind = "hw"
intent = "aspiration"
research = "outline"
milestone = "m4"
status = "todo"
refs = ["docs/src/background/mill-notes.md#2b-the-time-of-the-called-function-does-not-count-for-a-load", "https://millcomputing.com/pptx/threading.02.pptx"]

[[needs]]
on = "/core/spiller"
why = "It adds one more level behind it"

[[needs]]
on = "/mem/dram"
why = "Where the values go"

[[needs]]
on = "/sys/protection"
soft = true
why = "Programs must not be able to read or write the saved state"
+++

On the Mill the spiller has all of memory behind it, in an area per thread
that programs cannot reach. On the board, 63 nested calls is the end, and C
programs that call themselves can go deeper than that.
