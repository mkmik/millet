# The commands

`cargo build --release` puts all of them into `target/release/`, except `mcc`, which
is a script in `cc/`.

| command | takes | does |
|---|---|---|
| `mcc` | `.c` | compiles C ([C programs](../guide/c.md)) |
| `mld` | `.gm` files | puts them together to one ([Several files](../guide/gm.md#several-files)) |
| `mspec` | `.gm` | makes the bundles, and writes `.mil` ([Without slots and belt](../guide/gm.md)) |
| `mas` | `.mil` | checks and assembles, and writes `.mimg` |
| `msim` | `.mil` or `.mimg` | runs the program on your computer |
| `mview` | `.mil` or `.mimg` | shows the run ([Watching a program run](watching.md)) |
| `mdb` | `.mil` or `.mimg` | runs the program on the FPGA board ([On the board](../board/running.md)) |
| `mhex` | `.mil` or `.mimg` | writes the files that the hardware simulation loads |

```mermaid
flowchart LR
    c[".c"] -->|mcc| gm[".gm"]
    gm -->|"mld, mspec"| mil[".mil"]
    mil -->|mas| img[".mimg"]
    img --> msim & mview & mdb & mhex
```

`mcc` calls `mld`, `mspec` and `mas` by itself. `msim`, `mview`, `mdb` and `mhex` call
the assembler by themselves if you give them a `.mil` file.

## `mas`: the assembler

```
mas prog.mil -o prog.mimg    assemble
mas --check prog.mil         only check, write nothing
mas -Werror prog.mil         a warning is an error, too
mas -d prog.mimg             turn an image back into source
mas --predict p.json prog.mil    also write down what is on the belt at every bundle
```

`mas -d` and `mas` are exact opposites. The source that comes out of an image makes
the same image again, byte for byte. Its comments and value names are gone.

## `msim`: the simulator

```
msim prog.mil                run it
msim --trace prog.mil        print every bundle: operations, drops, the belt after it
msim --trace-json prog.mil   the same, one line of JSON per bundle
msim --stats prog.mil        how long it would take on the FPGA, and why
msim --cache 32k prog.mil    the same with a data cache and slow memory
msim --ilp prog.mil          how many bundles a larger machine would need
msim --max-bundles 1000 prog.mil    stop after 1000 bundles; 0 is never
```

What the program prints goes to the standard output. Traces and numbers go to the
standard error output. The exit code is the program's. A fault or a `halt` is
different: `msim` says what happened, and `halt` exits with 3.

[Watching a program run](watching.md) explains the traces, and
[Where the time goes](speed.md) explains `--stats` and `--cache`.

## `mview`: the viewer

```
mview prog.mil               step through the run in the terminal
mview --web prog.mil         show it as a web page
mview --html prog.mil > page.html     write that page to a file
mview prog.mimg trace.jsonl  show a trace that msim has written before
```
