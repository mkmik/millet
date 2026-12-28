# Bits and files

How a program is stored. You need this only to write a tool, or hardware. The
[web page of a run](../tools/watching.md#as-a-web-page) shows the bits of each bundle, and what they
mean.

## A bundle

16 bytes, four words of 32 bits. In each word, the lowest byte comes first.

```text
byte     0 ─── 3   4 ─── 7   8 ── 11   12 ── 15
       │   A0    │   A1    │    M    │    F    │
```

The highest 8 bits of a word say which operation it is. What the rest means depends on that.
A word of zeros is `nop`.

```text
bit      31      24 23   20 19   16 15                 0
add    │   0x01    │  b_a  │  b_b  │   unused, zero     │
```

Unused bits must be zero. The disassembler and `msim` refuse a word where they are not. The core does
not look at them.

## Fields

From bit 31 down. The number behind each name is its size in bits.

| operation | fields |
|---|---|
| most ALU operations | `op:8  b_a:4  b_b:4  unused:16` |
| `div`, `divu`, `rem`, `remu` | `op:8  b_a:4  b_b:4  delay:6  unused:10` |
| `pick` | `op:8  b_c:4  b_t:4  b_f:4  unused:12` |
| `con` | `op:8  number:24`, signed |
| `none`, `halt` | `op:8  unused:24` |
| `isnar`, `isnone` | `op:8  b_a:4  unused:20` |
| `retire` | `op:8  n:4  unused:20` |
| `load` | `op:8  b_addr:4  delay:6  w:2  ext:1  offset:11` |
| `store` | `op:8  b_addr:4  b_val:4  w:2  offset:13  zero:1` |
| `spill`, `fill` | `op:8  place:6  b_val:4  unused:14`; in a `fill`, `b_val` is zero |
| `br`, `brt`, `brf` | `op:8  b_cond:4  block:20`; in a `br`, `b_cond` is zero |
| `bri` | `op:8  b_target:4  unused:20` |
| the list of a branch, in slot M | `1:1  n:3  b0:4  b1:4  b2:4  b3:4  b4:4  b5:4  b6:4` |
| `call` | `op:8  nargs:2  b_a:4  b_b:4  b_c:4  function:10` |
| `calli` | `op:8  nargs:2  nres:2  b_a:4  b_b:4  b_c:4  b_target:4  unused:4` |
| `retn` | `op:8  nres:2  b_x:4  b_y:4  b_z:4  unused:10` |
| `rescue` | `op:8  mask:16  unused:8` |
| `sys` | `op:8  code:8  unused:16` |

- `w` is the width: 0, 1, 2 and 3 for 1, 2, 4 and 8 bytes.
- `ext` is 1 if the sign is extended.
- `offset` is signed. A load has fewer bits for it, because its delay needs them.
- A `delay` of 0 to 2 in a load, or 0 to 3 in a division, is not allowed.
- `block` and `function` are numbers in the tables of the image.

**The list of a branch** is the only word that does not start with the number of an operation. Its
highest bit is 1, which no operation has. `n` is how many positions there are, 1 to 7, and those behind
them are zero. The word is allowed only next to a `br`, `brt`, `brf` or `bri`. A branch without a list
leaves slot M free for something else.

## Numbers of the operations

| slot A | | slot A | | slot M | | slot F | |
|---|---|---|---|---|---|---|---|
| `0x01` | `add` | `0x0e` | `eq` | `0x20` | `load` | `0x30` | `br` |
| `0x02` | `sub` | `0x0f` | `ne` | `0x21` | `store` | `0x31` | `brt` |
| `0x03` | `and` | `0x10` | `lt` | `0x22` | `spill` | `0x32` | `brf` |
| `0x04` | `or` | `0x11` | `le` | `0x23` | `fill` | `0x33` | `call` |
| `0x05` | `xor` | `0x12` | `ltu` | | | `0x34` | `retn` |
| `0x06` | `shl` | `0x13` | `leu` | | | `0x35` to `0x3a` | nothing. They were `conform` before version 4 |
| `0x07` | `shr` | `0x14` | `pick` | | | `0x3b` | `rescue` |
| `0x08` | `sar` | `0x15` | `con` | | | `0x3c` | `sys` |
| `0x09` | `mul` | `0x16` | `none` | | | `0x3d` | `halt` |
| `0x0a` | `div` | `0x17` | `isnar` | | | `0x3e` | `bri` |
| `0x0b` | `divu` | `0x18` | `isnone` | | | `0x3f` | `calli` |
| `0x0c` | `rem` | `0x19` | `retire` | | | | |
| `0x0d` | `remu` | | | | | | |

`0x00` is `nop`, in every slot.

## The image

What is in a `.mimg` file. All numbers have the lowest byte first.

| part | content |
|---|---|
| magic | the four letters `MILT` |
| version | u32, now 4 |
| counts | 4 × u32: bundles, blocks, functions, pieces of data |
| entry | u32: the number of the function where the program starts |
| code | 16 bytes for each bundle |
| blocks | for each: u32 first bundle, u32 arity, u32 length of the name, the name |
| functions | for each: u32 block, u32 arity, u32 number of results, and the name as above |
| data | for each: u64 address, u32 length, the bytes |

The names are only for traces and the disassembler. They can be empty.

The tools refuse an image of another version. Then assemble the program again. Version 2 gave the load a longer `delay`
and a shorter `offset`. Version 3 brought the [phases](rules.md#phases), so the same belt positions mean
other values. Version 4 gave branches [a list](rules.md#reshaping-the-belt), and took out the operation
`conform`, which did the same in a bundle of its own.
