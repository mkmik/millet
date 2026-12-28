# Millet and the Mill

The [Mill](https://millcomputing.com/) is a processor design by Mill Computing. It has been
presented in talks and patents since 2013. It is large: a family of processors, a way to
protect programs from each other, its own kind of virtual memory, and much more.

Millet takes a few of its ideas and makes them small enough to write by hand. It is not a copy, and it
has nothing to do with the company.

## What Millet kept

- The belt, and the fixed order in which results drop.
- Bundles, where the program decides what runs together.
- Phases inside a bundle.
- Calls with a fresh belt and scratchpad.
- Delays that the program chooses, for loads and divisions.
- None and NaR, so that work can start early.
- `retire`, for loops whose rounds overlap.
- A form of the program that is the same for all machines, and a specializer.

## What is different

The last column leads to the file on the [map](https://github.com/mkmik/millet/blob/main/docs/map/README.md)
that says more, and whether it is planned.

| the Mill has | Millet has | map |
|---|---|---|
| a family of machines | one machine. `mspec` can make bundles for others, but nothing can run them | [members], [wide] |
| a load sees the stores that happen while it is in flight | it does not see them. It is decided to change this | [load-as-landing] |
| other work goes on during several cache misses | during one at a time | [retire-stations] |
| five phases: `fill`, `pick` and `call` have their own place in a bundle | three | [phasing] |
| branches that put the belt in order | `conform` or `rescue` in the bundle before | [carrying-branch] |
| a specializer that overlaps loops | only by hand | [loop-scheduler] |
| width and number of elements in the tag of a value | every value is one number of 64 bits | [width], [vectors] |
| four ways to handle overflow, floating point | numbers wrap around, and are whole | [overflow], [float] |
| several branches or calls in a bundle, two slots that work as one | one branch or call | [multiway], [cascaded-calls], [gangs] |
| code in two streams, each with its own cache | bundles of 16 bytes, in block RAM | [wide-encoding], [split-stream], [icache] |
| prediction that runs ahead of the program | ordinary branch prediction | [exit-prediction] |
| calls as deep as memory allows | 63 deep on the board | [spiller], [deep-calls] |
| protection between programs, by address | none | [protection], [portals] |
| virtual memory, translated behind the cache | none | [translation] |
| data that is only in the cache, stack frames that start as zero | none | [backless], [zero-frames] |
| stores that never miss, several cores | one core | [valid-bytes], [multicore] |
| interrupts that are like calls, threads in hardware | a fault ends the program | [interrupts], [threads] |

[members]: https://github.com/mkmik/millet/blob/main/docs/map/isa/members.md
[wide]: https://github.com/mkmik/millet/blob/main/docs/map/core/wide.md
[load-as-landing]: https://github.com/mkmik/millet/blob/main/docs/map/mem/load-as-landing.md
[retire-stations]: https://github.com/mkmik/millet/blob/main/docs/map/mem/retire-stations.md
[phasing]: https://github.com/mkmik/millet/blob/main/docs/map/isa/phasing.md
[carrying-branch]: https://github.com/mkmik/millet/blob/main/docs/map/loops/carrying-branch.md
[loop-scheduler]: https://github.com/mkmik/millet/blob/main/docs/map/tools/loop-scheduler.md
[width]: https://github.com/mkmik/millet/blob/main/docs/map/data/width.md
[vectors]: https://github.com/mkmik/millet/blob/main/docs/map/data/vectors.md
[overflow]: https://github.com/mkmik/millet/blob/main/docs/map/data/overflow.md
[float]: https://github.com/mkmik/millet/blob/main/docs/map/data/float.md
[multiway]: https://github.com/mkmik/millet/blob/main/docs/map/isa/multiway.md
[cascaded-calls]: https://github.com/mkmik/millet/blob/main/docs/map/isa/cascaded-calls.md
[gangs]: https://github.com/mkmik/millet/blob/main/docs/map/data/gangs.md
[wide-encoding]: https://github.com/mkmik/millet/blob/main/docs/map/isa/wide-encoding.md
[split-stream]: https://github.com/mkmik/millet/blob/main/docs/map/core/split-stream.md
[icache]: https://github.com/mkmik/millet/blob/main/docs/map/core/icache.md
[exit-prediction]: https://github.com/mkmik/millet/blob/main/docs/map/core/exit-prediction.md
[spiller]: https://github.com/mkmik/millet/blob/main/docs/map/core/spiller.md
[deep-calls]: https://github.com/mkmik/millet/blob/main/docs/map/core/deep-calls.md
[protection]: https://github.com/mkmik/millet/blob/main/docs/map/sys/protection.md
[portals]: https://github.com/mkmik/millet/blob/main/docs/map/sys/portals.md
[translation]: https://github.com/mkmik/millet/blob/main/docs/map/mem/translation.md
[backless]: https://github.com/mkmik/millet/blob/main/docs/map/mem/backless.md
[zero-frames]: https://github.com/mkmik/millet/blob/main/docs/map/mem/zero-frames.md
[valid-bytes]: https://github.com/mkmik/millet/blob/main/docs/map/mem/valid-bytes.md
[multicore]: https://github.com/mkmik/millet/blob/main/docs/map/mem/multicore.md
[interrupts]: https://github.com/mkmik/millet/blob/main/docs/map/sys/interrupts.md
[threads]: https://github.com/mkmik/millet/blob/main/docs/map/sys/threads.md

Why Millet does some things in another way is in [Design decisions](decisions.md). What the Mill does exactly, with
quotes from its designers, is in [the notes](mill-notes.md).
