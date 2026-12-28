# Quick start

You need [Rust](https://rustup.rs), and nothing else for the first steps.

```
git clone https://github.com/mkmik/millet
cd millet
cargo build --release
```

## Run a program

```
$ target/release/msim examples/hello.mil
hello, millet
```

`msim` is the simulator: it runs Millet programs on your computer. `hello.mil` is
assembly source, and `msim` assembles it first.

## See what it did

```
$ target/release/msim --trace examples/arraysum.mil
[     0] frame 0 bundle 0 in main
       a0  con 5
       a1  con 4096
       drop <- 5  (slot a0 issued at +0)
       drop <- 4096  (slot a1 issued at +0)
       f   call sum, b1, b0
...
```

Or step through it with the arrow keys, forwards and backwards:

```
target/release/mview examples/arraysum.mil
```

`q` quits, `?` lists the keys.

## Assemble it first

`mas` is the assembler. It turns source into an image, the program in bits:

```
target/release/mas examples/fib.mil -o fib.mimg
target/release/msim fib.mimg
```

It also checks the program. For example, reading a belt position that holds
nothing is an error.

## Compile C

This needs LLVM 22, too:

```
brew install llvm@22        # Ubuntu: clang-22 and llvm-22-dev, from apt.llvm.org
make -C cc                  # once
cc/mcc -o sort.mimg cc/tests/sort.c
target/release/msim sort.mimg
```

[C programs](guide/c.md) has the rest.

## Next

Read [The belt](ideas/belt.md). It is short, and everything else builds on it.
