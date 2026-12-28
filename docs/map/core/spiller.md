+++
title = "Spiller"
summary = "Moves the registers of old calls to block RAM and back, by itself"
aka = ["spill", "call stack", "belt save"]
kind = "hw"
intent = "induced"
research = "done"
status = "done"
refs = ["docs/src/inside/core.md#calls", "docs/src/background/mill-notes.md#q2-results-in-flight-calls-and-returns"]
+++

A call saves 16 names in one clock and leaves the values where they are. When
the registers run out, the oldest call's values go to block RAM. They come
back when a return reaches that call.

Two differences from the Mill. Returning to a spilled call waits until the
pipeline is empty, where the Mill does this in the background. And it stops at
63 nested calls or 2048 saved values; see t8y:/core/deep-calls.
