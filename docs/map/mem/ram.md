+++
title = "On-chip RAM"
summary = "32 KB of block RAM at address 0 that always answers in time"
aka = ["block RAM"]
kind = "hw"
intent = "induced"
research = "done"
status = "done"
refs = ["docs/src/inside/memory.md"]
+++

A 4 KB page exists once `.data` covers it or something was stored to it. A
load from any other page gives a NaR.
