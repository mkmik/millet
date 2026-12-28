# Operations

All operations, by the slot they go into. An operation in the wrong slot is an error (`E3`).

The *latency* says when the result lands. 1 is the end of the same bundle.
See [Latency](rules.md#latency).

## Slots A0 and A1: compute

| operation | latency | result |
|---|---|---|
| `add b_a, b_b` | 1 | a + b |
| `sub b_a, b_b` | 1 | a − b |
| `mul b_a, b_b` | 3 | a × b, the low 64 bits |
| `and`, `or`, `xor b_a, b_b` | 1 | bit by bit |
| `shl b_a, b_b` | 1 | a shifted left by b |
| `shr b_a, b_b` | 1 | a shifted right by b, zeros come in |
| `sar b_a, b_b` | 1 | a shifted right by b, copies of the sign come in |
| `div`, `rem b_a, b_b, delay` | `delay` | quotient, remainder; signed |
| `divu`, `remu b_a, b_b, delay` | `delay` | the same, unsigned |
| `eq`, `ne b_a, b_b` | 1 | 1 if equal / not equal, else 0 |
| `lt`, `le b_a, b_b` | 1 | 1 if a < b / a ≤ b, else 0; signed |
| `ltu`, `leu b_a, b_b` | 1 | the same, unsigned |
| `pick b_c, b_t, b_f` | 1 | `b_t` if `b_c` is not zero, else `b_f` |
| `con number` | 1 | a constant of 24 bits, with a sign |
| `none` | 1 | a None |
| `isnar`, `isnone b_a` | 1 | 1 if it is one, else 0 |
| `retire n` | | [a None for each of `n` results that does not come](rules.md#results-that-land-after-a-branch); 1 to 15 |

- `add`, `sub`, `mul` and `shl` throw away what does not fit into 64 bits.
- Shifts use only the low 6 bits of b.
- A division by zero gives a [NaR](rules.md#none-and-nar), and so does the smallest signed number
  divided by −1.
- A constant is −8,388,608 to 8,388,607. For a larger one, use `con`, `shl` and `or`, or put it into
  `.data` and load it.

## Slot M: memory

| operation | latency | does |
|---|---|---|
| `load b_addr, offset, width, zero\|sign, delay` | `delay` | reads 1, 2, 4 or 8 bytes |
| `store b_addr, offset, width, b_val` | | writes them |
| `spill sN, b_val` | | writes to the scratchpad |
| `fill sN` | 3 | reads from the scratchpad |

See [Loads and stores](rules.md#loads-and-stores) and [Scratchpad](rules.md#scratchpad).

## Slot F: flow

| operation | latency | does |
|---|---|---|
| `br label, ...` | | goes to the block |
| `brt b_cond, label, ...` | | goes there if `b_cond` is not zero |
| `brf b_cond, label, ...` | | goes there if `b_cond` is zero |
| `bri b_target, ...` | | goes to the block with this number (`con &label`) |
| `call func, ...` | 1 | calls the function, 0 to 3 arguments |
| `calli b_target, ... -> n` | 1 | calls the function with this number (`con @func`), which has `n` results |
| `retn ...` | | returns 0 to 3 results |
| `rescue mask` | | keeps the positions whose bits are set |
| `sys code` | 1 | [a system call](rules.md#system-calls) |
| `halt` | | stops with an error |

The `...` behind a branch is a list of up to 7 positions, and can be left out. If the branch is
taken, they are the new belt, [in this order](rules.md#reshaping-the-belt). A branch with a list needs
slot M, too.

`nop` does nothing, and can be in any slot. An empty slot is the same.

The number for each operation, and what its bits are, is in [Bits and files](encoding.md).
