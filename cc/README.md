# C on Millet

`mcc` compiles C programs to Millet programs, with clang and LLVM 22.

```
brew install llvm@22                  # Ubuntu: clang-22 and llvm-22-dev, from apt.llvm.org
make -C cc                            # once
cc/mcc -o hello.mimg hello.c
target/release/msim hello.mimg
```

The rest is in the book:

- [C programs](../docs/src/guide/c.md): options, what works and what does not, other languages, the
  small compiler
- [The compiler](../docs/src/inside/compiler.md): how it works, and its tests

| directory | what |
|---|---|
| `llvm/` | the part of LLVM that knows Millet |
| `qbe/` | the same for QBE, the small compiler |
| `lib/` | the C library |
| `tests/` | small programs that check the compiler |
| `bench/` | larger ones that show how fast its code is |
