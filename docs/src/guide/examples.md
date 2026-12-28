# Example programs

These are in
[`examples/`](https://github.com/mkmik/millet/tree/main/examples), each with
comments that explain it. In every group, the easy ones come first.

## First steps

| file | what it shows |
|---|---|
| `hello.mil` | printing, and values in the order that `sys` wants |
| `pick.mil` | one of two values, without a branch |
| `scratch.mil` | the scratchpad, and a `mul` that lands later |
| `sum_unrolled.mil` | four loads in flight at once, without a loop |

## Loops

| file | what it shows |
|---|---|
| `strlen.mil` | a loop whose values land in the right order |
| `arraysum.mil` | a loop whose branch puts the belt in order |
| `memcpy.mil` | a load with a delay of 4 in a round of 4 bundles; the round leaves the belt in the right order |
| `memcpy_pipelined.mil` | the same copy with 2 bundles per byte, because its rounds overlap; it uses `rescue` |

## Functions

| file | what it shows |
|---|---|
| `divmod.mil` | a function with two results |
| `fib.mil` | a function that calls itself, and printing a number by hand |
| `ackermann.mil` | a function that calls itself in three places |
| `dispatch.mil` | a jump table with `bri`, and a function pointer with `calli` |

## Several things at once

| file | what it shows |
|---|---|
| `latency.mil` | a division in the background of loads and additions |
| `miss.mil` | loads from the slow DRAM in the background of a call |
| `speculate.mil` | a load that runs before the test that guards it |

## Larger programs, written as `.gm`

| file | what it shows |
|---|---|
| `ilp/life.gm` | the Game of Life, with a whole row of cells in one number |
| `ilp/mandel.gm` | the Mandelbrot set |

The `.mil` files next to these two are what `mspec` makes of them. The `.expected`
files are what they print.
