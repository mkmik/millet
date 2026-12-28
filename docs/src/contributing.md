# Working on Millet

## Where things are

| directory | what |
|---|---|
| `millet-core/` | what an operation is, its bits, and the image file |
| `millet-asm/` | the assembler `mas`, the specializer `mspec`, the linker `mld`, and `mdb` and `mhex` for the board |
| `millet-sim/` | the simulator `msim` |
| `millet-view/` | the viewer `mview`, and the web page |
| `examples/` | programs |
| `cc/` | the C compiler |
| `hw/` | the core in Verilog, and the FPGA board |
| `bench/` | the comparison with a RISC-V core |
| `tests/golden/` | traces that must not change |
| `docs/src/` | this book |
| `docs/map/` | what is done, and what is planned |

```mermaid
flowchart BT
    asm["millet-asm"] --> core["millet-core"]
    sim["millet-sim"] --> asm
    view["millet-view"] --> sim
    cc["cc/ uses mld, mspec, mas"] -.-> asm
    hw["hw/ is compared with msim"] -.-> sim
```

## Tests

| command | checks | needs |
|---|---|---|
| `cargo test` | the tools, see below | Rust |
| `make -C hw test` | [the hardware](board/building.md#the-tests-step-by-step) against `msim` | Verilator, Node.js |
| `make -C hw fuzz` | the same with random programs | Verilator, Python |
| `make -C cc test` | [the C compiler](inside/compiler.md#tests) against the one of your computer | LLVM 22 |
| `make -C cc test-qbe` | the small C compiler | |

`cargo test` does this:

- Every operation goes to bits and back, and every example to an image and back to source.
- Each [check of the assembler](reference/checks.md) has a test.
- Every example runs, and must print the right thing.
- The assembler says beforehand what will be on the belt at each bundle. That is compared with what the simulator really had
  there. The two were written separately, so a mistake in one shows up.
- `millet-sim/tests/semantics.rs` has a test for each rule that is easy to get wrong.
- A few traces are compared with the ones in `tests/golden/`. If they are supposed to change,
  `MILLET_BLESS=1 cargo test` writes them again.

## The map

[`docs/map/`](https://github.com/mkmik/millet/blob/main/docs/map/README.md) has one file for each part of Millet: what it does, what it needs, and
what is still missing. When you finish a feature, set it to `done` there in the same pull request.

## This book

```
cargo install mdbook        # or: brew install mdbook
mdbook serve docs --open
```

What is on `main` is published at <https://mkmik.github.io/millet/>.

The pages are in `docs/src/`, and `SUMMARY.md` there is the list of chapters. Diagrams are
[Mermaid](https://mermaid.js.org) blocks, or drawn with characters. The browser loads Mermaid from the network. Without it, you see
the text of the diagram.

How to write here:

- Short sentences, plain words. Explain a word when it comes up first.
- Start with one or two sentences that say it all. Details come after.
- Each thing has one place. Other pages link to it.
- The exact rules are in [How a program runs](reference/rules.md). Comments in the code refer to its headings, as in `(docs: Drop order)`. If you rename a
  heading, search for it.
