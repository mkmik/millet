# Notes for coding agents

## The book

`docs/src/` is the documentation, an [mdbook](https://rust-lang.github.io/mdBook/). Each thing is explained in one place, and the READMEs only link to it. `docs/src/contributing.md` says how to write there.

- When a change makes a page wrong, fix the page in the same PR.
- `(docs: Drop order)` in a comment means the heading "Drop order" in `docs/src/`, mostly in `reference/`. If you rename a heading, search for it.
- Run `mdbook build docs` after changing it.

## The map

`docs/map/` is Millet's [todography](docs/map/README.md) map: one Markdown file per component, with TOML front matter. The format is at https://mkmik.github.io/todography/reference/format.html.

A feature is `done` when it is on `main`. When you change code:

- When a feature lands, set its `status = "done"` in its map file, in the same PR. A PR or worktree that only starts one sets `wip`, with a `note`.
- If you find something missing in another component, add a `[[feature]]` with `status = "todo"` there, and a need on it from the component you're working on.
- If you add a new piece because something needed it, add a component with `intent = "induced"` and the needs that pulled it in.
- New ideas go in as `intent = "aspiration"`. Only the user turns one into a `goal`.
- Refer to components in comments and commit messages as `t8y:/area/component`.
- Run `todography lint --strict` after changing the map.
