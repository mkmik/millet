# Millet

Millet is a small processor without registers, together with the tools to write programs for
it. Its main ideas come from the [Mill](https://millcomputing.com/). It is made for learning how such a machine
works.

Instead of registers there is a **belt**: a list of the last 16 results. A new result goes to
the front, and the oldest one falls off the end.

```text
                b0    b1    b2    b3
before        │  3  │  4  │ 10  │  7  │
add b0, b1
after         │  7  │  3  │  4  │ 10  │  7  │
```

A program is made of **bundles** of up to four operations that run together. The program
decides which ones, not the processor.

## Try it

You need [Rust](https://rustup.rs).

```
cargo build --release
target/release/msim examples/hello.mil         # run a program
target/release/mview examples/arraysum.mil     # step through one, with the arrow keys
```

## Read about it

**The book** is at **<https://mkmik.github.io/millet/>**. Its source is in
[`docs/src/`](docs/src/introduction.md).

| if you want to | start here |
|---|---|
| understand the idea | [The belt](docs/src/ideas/belt.md) |
| write a program | [A first program](docs/src/guide/first-program.md) |
| compile C | [C programs](docs/src/guide/c.md) |
| run it on an FPGA | [Millet on an FPGA](docs/src/board/overview.md) |
| look up a rule | [How a program runs](docs/src/reference/rules.md) |
| change something | [Working on Millet](docs/src/contributing.md) |
| see what is planned | [The map](docs/map/README.md) |
