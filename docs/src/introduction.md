# Introduction

Millet is a small processor, together with the tools to write programs for it.
It has no registers. That is its main idea, and most of this book follows from
it.

## What is different

A processor computes with numbers. Between two steps it has to keep them
somewhere.

Most processors have **registers**: a few places with fixed names, such as `r1`
and `r2`. An instruction says where to read and where to write: "add `r1` and
`r2`, and put the result in `r3`".

Millet has a **belt**: a list of the last 16 results. A new result goes to the
front, and the oldest one falls off the end. An instruction only says what to
read: "add the newest value and the one before it". The result always goes to the
same place, so nobody has to say where.

```text
              newest             oldest
                b0    b1    b2    b3
before        │  3  │  4  │ 10  │  7  │
add b0, b1
after         │  7  │  3  │  4  │ 10  │  7  │
                 ↑     └─ the others move by one
              the sum
```

The second idea: the program says **what runs at the same time**. An ordinary
fast processor finds out by itself which instructions do not depend on each
other. That takes a lot of hardware. A Millet program is made of groups of up to
four operations, and the processor can start one group per clock. The groups are
called **bundles**.

Both ideas come from the [Mill](https://millcomputing.com/), a much larger
processor design. Millet keeps the parts that make it interesting and leaves out
most of the rest. It is made for learning how such a machine works, by writing
programs for it and watching them run.

## What is here

```mermaid
flowchart LR
    C["C program"] -->|mcc| GM
    GM[".gm<br/>what to compute"] -->|mspec| MIL
    MIL[".mil<br/>assembly: bundles and belt"] -->|mas| IMG[".mimg<br/>the program in bits"]
    IMG -->|msim| SIM["simulator<br/>on your computer"]
    IMG -->|mview| VIEW["viewer<br/>step by step"]
    IMG -->|mdb| FPGA["FPGA board<br/>hardware"]
```

You can start at any of the first three boxes. In C you do not see the belt at
all. In `.mil` you decide everything yourself.

## How to read this book

Each part goes deeper than the one before it. Stop where you know enough.

| part | read it to |
|---|---|
| [Quick start](quickstart.md) | run something now |
| [The ideas](ideas/belt.md) | understand how the machine works: short pages, one idea each |
| [Writing programs](guide/first-program.md) | write assembly, or compile C |
| [Looking at a run](tools/commands.md) | see what a program does, and why it takes as long as it does |
| [The FPGA board](board/overview.md) | run programs on hardware |
| [How it works inside](inside/compiler.md) | know how the compiler and the core are built |
| [The exact rules](reference/rules.md) | look up a detail |
| [Background](background/mill.md) | know what the Mill does, and why Millet sometimes does something else |

What is done and what is planned is not in this book. It is in the
[map](https://github.com/mkmik/millet/blob/main/docs/map/README.md), which has
one short file for each part of Millet.
