# Checks and error codes

The assembler follows the belt through every bundle and every block, and knows what is in
flight. So it finds many mistakes before the program runs. Each kind has a code.

| code | what is wrong | what to do |
|---|---|---|
| E0 | the line cannot be read, a number is too large, or a function or block is not complete | |
| E1 | an operation reads a position that holds nothing, or a name that is not on the belt there | count again, or use names |
| E2 | a way into a block does not bring enough values | list them behind the branch, or `rescue` in the bundle before it |
| E3 | the operation cannot be in this slot. Or slot M has something to do next to a branch with a list | [Operations](operations.md) |
| E4 | an operation reads a position that nothing has reached yet, while something is in flight | read it later: the result has not landed |
| E5 | a branch lists more than 7 positions, or `rescue` with a position the belt does not have | use the scratchpad for the others |
| E6 | the number of arguments or results is not the declared one | |
| E7 | a scratchpad place that does not exist | `s0` to `s63` |
| E8 | *warning:* a store hits an address that a load in flight is reading. The load [does not see it](rules.md#loads-and-stores) | move one of them |
| E9 | a result lands here, but not on every way to this place. Or something is in flight at a `bri` | add [`retire`](rules.md#results-that-land-after-a-branch), or wait before the `bri` |
| E9 | *warning:* at a `retn`: something from the same block is still in flight, and will be thrown away | leave it out, if nobody needs it |
| E10 | a division while the last one of its slot is in flight, or a ninth load with a delay over 3 | [the limits](rules.md#latency) |
| E11 | `retire` with another number than the results that land there, or two in one bundle | the message says the right number |

`mas -Werror` makes the warnings errors, too. There is a test for each check in
[`checks.rs`](https://github.com/mkmik/millet/blob/main/millet-asm/tests/checks.rs).

## What it does not find

- **The wrong value.** If `b3` holds something, but not what you wanted, the program is valid. The
  same goes for a block that gets the right number of values in the wrong order. Names
  help with the first, not with the second.
- **Reading too early, in some cases.** Say you start a `mul` and read `b0` in the next bundle. `b0` holds an older
  value, and nothing in the program says that you wanted the product. E4 only finds the case where the position
  is still empty.
- **Too many values.** A way into a block may bring more than the block takes. Loops often do that, and
  the machine removes the rest.
- **Indirect jumps and calls.** Where a `bri` or `calli` goes is known only when it runs. The simulator and
  the hardware check the number of values then, and a mistake is a fault. The assembler only expects a
  `bri` to go to blocks that a `con &name` names. If the program computes the number of a block in another
  way, E9 does not find what is in flight on that way.
- **None and NaR.** Whether a load fails is known only when it runs.
