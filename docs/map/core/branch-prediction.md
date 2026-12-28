+++
title = "Branch prediction"
summary = "Guesses each conditional branch from what it did before"
aka = ["predictor", "mispredict"]
kind = "hw"
intent = "induced"
research = "done"
status = "done"
refs = ["docs/src/inside/core.md#branches"]
+++

1024 two-bit counters, chosen by the address and the last eight branches. A
wrong guess costs 5 clocks. Jumps, calls and returns that are fetched right
cost none; `bri` and `calli` cost 6.

This is the ordinary method. The Mill's own is t8y:/core/exit-prediction.
