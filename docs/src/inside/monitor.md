# The monitor

**In short:** the monitor is a small Millet program that is always on the board. It gets programs over the
serial port, starts them, and says how they ended.

It is [`hw/mon.mil`](https://github.com/mkmik/millet/blob/main/hw/mon.mil): 213 bundles of assembly in
14 functions. It keeps its own values on the belt, and uses no block RAM.

## Loading and running

```mermaid
sequenceDiagram
    participant PC as your computer (mdb)
    participant M as monitor
    participant P as program
    PC->>M: M... write data, code and tables
    M-->>PC: OK, for each packet
    PC->>M: c (run it)
    M->>P: sys 6
    P-->>PC: what it prints
    PC->>P: its input
    P->>M: ends
    M-->>PC: how it ended, and in which bundle
```

While the program runs, the serial port belongs to it, and the monitor writes nothing. When
it has ended, its memory is still there, so the monitor can read it.

## Packets

The language is a small part of the one that the GDB debugger uses. A packet looks like this:

```text
$M1000,2:abcd#30
 └────┬─────┘ └┬┘
    the text   the sum of its bytes, mod 256, in hex
```

The monitor first answers `+`, or `-` if the sum is wrong. Then your computer sends the packet
again. A damaged packet changes nothing. After the `+` comes the reply:

| packet | does | reply |
|---|---|---|
| `m1000,10` | reads 16 bytes at `0x1000` | the bytes in hex, or `E01` if the first cannot be read |
| `M1000,2:abcd` | writes 2 bytes at `0x1000`; 256 at most | `OK`. Or `E01`, and nothing is written, if they do not fit there or are not 2 bytes |
| `c` | runs the program | when it ends, see below |
| anything else | nothing | an empty packet |

When the program has ended, the reply to `c` says how:

| reply to `c` | the program |
|---|---|
| `W2a;pc:0003` | ended with exit code `0x2a`, in bundle 3 |
| `X03;pc:0001` | stopped with fault 3, in bundle 1 |
| `X00;...` | stopped with `halt` |

GDB itself cannot use this. It does not know Millet, and the bundle number is an addition.

## Addresses

Everything that makes up a program can be written with `M`:

| address | what |
|---|---|
| `0` to `7fff` | block RAM |
| `10000000` to `1fffffff` | DRAM |
| `10000` + 16 × *i* | bundle *i*: the words of A0, A1, M and F, lowest byte first |
| `20000` + 4 × *i* | where the branch or call of bundle *i* goes, and the number of values if a block starts there (`link` in `millet-asm/src/board.rs`) |
| `30000` + 4 × *i* | block *i* |
| `40000` + 4 × *i* | function *i* |
| `50000` | the numbers of bundles, blocks and functions, and the first bundle, 2 bytes each |
| `50008` | which pages of block RAM are in use, one bit each. Writing 0 also clears the block RAM and frees the DRAM |
| `60000` | the monitor's buffer for packets. `M` cannot write it |

A program sees only the first two. Only the monitor can write the others.

To load a program: free the memory, write its data, its code and its tables, then `c`.
`mhex` writes exactly this list of packets into `prog.rsp`, and `mdb` sends the same one.
Each byte becomes two characters. The largest test program takes 5.7 KB.

## What a program prints

A program can print any bytes, also some that look like a reply of the monitor. So the board
changes two of them on the way. `$` becomes `}` `04`, and `}` becomes `}` `5d`. A `$` alone always
comes from the monitor. `mdb` changes them back. A terminal program shows them as they are.

What the program did not read of its input, the monitor gets when the program ends.
