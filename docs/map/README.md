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

The book has [a table](../src/background/mill.md) of what the Mill has and what
Millet has, with links to the files here.

Sources: [the notes on the Mill](../src/background/mill-notes.md), and the
slides and patent summaries that each file lists under `refs`. The slides are
from 2013 to 2017 and simplify on purpose.
