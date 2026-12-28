# A first program

This page writes a program from nothing, runs it, breaks it, and then prints
something.

## Add two numbers

Put this into `add.mil`:

```mil
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.func main(0) -> 0
    a0  con 2
    a1  con 3

    a0  add b0, b1
    f   sys 0
```

Line by line:

- `.member` says which machine the program is for: how many slots of each kind,
  how long the belt is, how large the scratchpad. There is only one machine so
  far, so this line is always the same.
- `.func main(0) -> 0` starts the function `main`, with no arguments and no
  results. The program starts there.
- The first bundle makes two constants.
- The second bundle adds them. `sys 0` ends the program, with `b0` as its exit
  code. It is in slot `f`, so it already sees the sum.

Run it:

```
$ target/release/msim add.mil; echo $?
5
```

## See the belt

```
$ target/release/msim --trace add.mil
[     0] frame 0 bundle 0 in main
       a0  con 2
       a1  con 3
       drop <- 2  (slot a0 issued at +0)
       drop <- 3  (slot a1 issued at +0)
       belt b0=3 b1=2
[     1] frame 0 bundle 1 in main
       a0  add b0, b1
       drop <- 5  (slot a0 issued at +0)
       f   sys 0
       belt b0=5 b1=3 b2=2
```

`a0` drops first, so the 3 from `a1` is `b0`.

## Make a mistake

Write `add b0, b2` instead. There are only two values on the belt, so `b2` holds
nothing:

```
$ target/release/mas --check add.mil
add.mil:6: error[E1]: `add` reads b2, which holds no live value (never dropped
since this EBB's entry, or truncated away by the entry arity)
```

The assembler knows the belt at every bundle, so it finds this without running
the program. It cannot find everything. If `b2` held some *other* value, the
program would add the wrong number, and nobody would complain.

## Use names

So let the assembler count:

```mil
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.func main(0) -> 0
    a0  con 2 -> two
    a1  con 3 -> three

    a0  add %two, %three
    f   sys 0
```

`-> two` names what an operation drops. `%two` reads it, wherever it is by then.
This makes exactly the same bits as before. A name is known until the end of its
block.

## Print something

This is `examples/hello.mil`:

```mil
.member alu=2 mem=1 flow=1 belt=16 scratch=64

.data 0x1000
.ascii "hello, millet\n"

.func main(0) -> 0
    a0  con 14                  ; how many bytes
    a1  con 0x1000              ; where they are

    a0  con 1                   ; 1 is the standard output
    f   sys 1                   ; write

    f   retn
```

`.data` puts bytes into memory before the program starts, and `sys 1` writes
them. `sys` does not name what it reads. It always takes `b0`, `b1` and `b2`:
where to write to, the address, and the length. So the values are made in the
opposite order, with the length first.

A program also ends when `main` returns.

Next: [Loops](loops.md).

All that can be in a `.mil` file is in
[Assembly language](../reference/assembly.md), and all operations are in
[Operations](../reference/operations.md).
