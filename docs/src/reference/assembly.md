# Assembly language

What can be in a `.mil` file. The assembler never moves an operation, and never picks a belt
position. It writes what is there, and [checks](checks.md) it.

## Bundles

One operation per line, with its slot in front: `a0`, `a1`, `m` or `f`.

```mil
    a0  con 14                  ; a comment
    m   load b0, 0, 8, zero, 3
                                ; this line does not end the bundle

    f   retn                    ; the next bundle
```

- An empty line ends a bundle. So does a line that starts with a dot. A line with only a comment
  does not.
- A slot that is not mentioned gets a `nop`.
- A bundle that does nothing is written `a0 nop`.
- A comment starts with `;`.

## Lines that start with a dot

| line | meaning |
|---|---|
| `.member alu=2 mem=1 flow=1 belt=16 scratch=64` | the machine that this file is for. It is the first line, and must match the machine that the assembler knows |
| `.func name(arity) -> results` | starts a function; up to 3 arguments and 3 results |
| `.ebb name(arity)` | starts a block that takes up to 16 values |
| `.data address` | what follows goes into memory, from this address on |
| `.u8`, `.u16`, `.u32`, `.u64` | numbers of this many bits, with commas between them |
| `.ascii "text"`, `.asciiz "text"` | text; the second one adds a zero byte |
| `.zero n` | `n` zero bytes |
| `.def NAME value` | a name for a number |
| `.entry name` | the program starts at this function, not at `main` |

Why the first line: which slots there are, which positions are valid, and when a value falls off
the belt all depend on the machine.

## Numbers

`42`, `-1`, `0x1000`, `0b10101`, `'c'`, or a name from `.def`. `_` between digits is ignored.

`con &label` is the number of a block, for `bri`. `con @func` is the number of a function, for `calli`.

## Belt positions and names

A value is written as its position, `b0` to `b15`, or by its name:

```mil
.ebb sl_loop(last, p, count)                ; names for the values at the entry
    a0  con   1 -> one
    a1  add   %count, %one -> count1        ; -> names the result, % reads it
    m   load  %p, 0, 1, zero, 3 -> byte
```

- Names are only another way to write positions. The bits are the same.
- You can use names and positions in the same block.
- A name is known until the end of its block. A result that lands in the next block takes its name along.
- With names in `.func f(lo, hi)` or `.ebb l(a, b)`, the arity is how many there are.
- `call f, %x -> lo, hi` names more than one result. In `calli b3 -> lo, hi`, the number of names is also the
  number of results.
- `brt %x, loop, %a, %b` goes to `loop` and brings `%a` and `%b`: [the list of a branch](rules.md#reshaping-the-belt).
- `rescue` always takes a mask.

If a name is not on the belt, the assembler says why:

```
bad.mil:9: error[E1]: `%count1` is dropped by this same bundle, too late to be
read here: ALU ops and loads see the bundle's constants, not its other results;
live here: %one %count %p
bad.mil:7: error[E1]: `%hi` fell off the belt 1 bundle(s) ago; live here: %lo
```

If you write positions, write down the belt after each bundle in a comment. The programs in `examples/` do
that:

```mil
    a0  con 8
                                ; belt: b0=8 b1=acc b2=n b3=p
    a1  add b3, b0              ; p+8
    m   load b3, 0, 8, zero, 3
                                ; belt: b0=p+8 b1=8 b2=acc b3=n b4=p
```

The first comment is the belt that the `add` and the `load` read, with the constant already on it. The second
is the belt after the bundle.
