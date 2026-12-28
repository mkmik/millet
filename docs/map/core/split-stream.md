+++
title = "Split-stream encoding"
summary = "Two instruction streams that grow away from a block's entry, each with its own cache"
aka = ["two instruction caches", "bidirectional encoding"]
kind = "isa"
intent = "aspiration"
research = "outline"
milestone = "m5"
status = "todo"
refs = ["https://millcomputing.com/docs/encoding/", "https://millcomputing.com/pdf/mill_cpu_split-stream_encoding.pdf", "docs/src/background/mill.md"]

[[needs]]
on = "/isa/wide-encoding#dense"
why = "It solves a problem that only bundles of varying length have"

[[needs]]
on = "/core/icache"
why = "It splits the instruction cache in two"
+++

With bundles of varying length, decoding many slots per clock is hard, because
the start of one depends on the length of the one before. The Mill puts flow
and memory operations in one stream and arithmetic in another. One is read
forwards from the block's entry and the other backwards, so each decoder has
half the work and its own cache.

With four fixed slots Millet has no such problem. This is for members that are
much wider.
