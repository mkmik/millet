# Millet's map

What Millet is made of, what it left out of the Mill, and in which order it
could grow. One Markdown file per component, with TOML front matter, in the
[todography](https://github.com/mkmik/todography) format.

```
todography open            # the interactive page
todography next --all      # chosen work: what is ready, what waits for what
todography show loops/pipelined   # one component, its needs and who needs it
todography lint --strict   # is the map consistent?
```

In comments, commit messages and docs, refer to a component as
`t8y:/area/component`.

## Goals and ideas

- `intent = "goal"`: we want it. `next` lists only these, and what they need.
- `intent = "aspiration"`: an idea nobody has chosen yet. Its `milestone` says
  where it would fit. To choose it, change it to `goal`.

## The Mill and Millet

| The Mill has | Millet today | On the map |
|---|---|---|
| Belt, calls with a fresh belt, scratchpad | the same, at fixed sizes | `isa/belt`, `isa/calls`, `isa/scratchpad` |
| NaR and None | the same | `data/metadata` |
| Loads with a declared delay | the same, but a load misses stores made during its delay. Decided: take the Mill's rule, where it sees them | `isa/latency`, `mem/load-as-landing` |
| Retire stations: other work goes on during a cache miss | the same for one miss at a time | `mem/retire-stations` |
| Phasing: operations of one bundle use each other's results | the same for constants, computations, stores and branches; not for `fill`, `pick`, and a store of what a call returns | `isa/phasing` |
| Loops whose iterations overlap, without extra code | the same, in loops written by hand | `loops/pipelined` |
| Branches that reorder the belt | `conform` or `rescue` in the bundle before | `loops/carrying-branch` |
| Width and vectors in the value's tag | every value is 64 bits | `data/width`, `data/vectors` |
| Four overflow behaviours, floating point | wrap only, integers only | `data/overflow`, `data/float` |
| Ganged slots, several branches or calls per bundle | one of each | `data/gangs`, `isa/multiway`, `isa/cascaded-calls` |
| A family of members, and a specializer | one member; `mspec` schedules, but does not overlap loops | `isa/members`, `tools/mspec`, `core/wide` |
| Split-stream encoding, two instruction caches | fixed 16-byte bundles in block RAM | `isa/wide-encoding`, `core/split-stream`, `core/icache` |
| Exit prediction that runs ahead | ordinary branch prediction | `core/exit-prediction` |
| A spiller with all of memory behind it | the same idea, with a limit of 63 calls | `core/spiller`, `core/deep-calls` |
| Protection by address: turfs, regions, grants, portals | none | `sys/protection`, `sys/portals` |
| One address space, translated after the cache | no translation | `mem/translation` |
| Memory that exists only in the cache, stack frames that start as zero | none | `mem/backless`, `mem/zero-frames` |
| Stores that never miss, cores that see stores in order | one core | `mem/valid-bytes`, `mem/multicore` |
| Interrupts as calls, hardware threads | a fault ends the program | `sys/interrupts`, `sys/threads` |

Sources: `MILL-NOTES.md`, and the slides and patent summaries that each file
lists under `refs`. The slides are from 2013 to 2017 and simplify on purpose.
