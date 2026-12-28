# Slow operations

**In short:** a slow operation runs in the background. The program says when it
wants the result, and does other work until then.

## Saying when

The result of an addition is ready at once. A load from memory takes longer, and
a division much longer. So a load says how many bundles it has:

```mil
    m   load %p, 0, 8, zero, 4 -> x     ; the last number: 4 bundles

    a0  add ...                         ; other work

    a0  add ...                         ; other work

    a0  add ...                         ; x lands at the end of this one
```

```text
bundle          0       1       2       3       4
load            ├───────────────────────────────┤
other work             add     add     add      │
                                                └ from here on, an add can use x
```

**Landing** means that the result drops onto the belt. Until then it is **in
flight**, and takes up no belt position.

| operation | lands after |
|---|---|
| `add`, `sub`, compare and most others | 1 bundle |
| `mul`, `fill` | 3 bundles |
| `load` | what the program says, 3 to 63 |
| `div`, `rem` | what the program says, 4 to 63 |

## If the result is late

How long a load really takes depends on where the data is. If it is not there in
time, the machine waits in the bundle where it should land. The program cannot
tell: the values are the same, it only takes longer.

So a program that has enough other work never waits. A load that takes 30 clocks
costs nothing if there is work for 30 clocks.

## Across calls and branches

The bundles of a called function do not count. So a load that starts before a call
has the whole call to finish:

```text
caller      load, delay 10 │ call │                       │ 8 more bundles │ x lands
function                          │ hundreds of bundles   │
memory      ├────── fetches the data ──────┤
```

A branch does not stop a result in flight, either. It can land in the block that
runs next. That makes [loops that overlap](../guide/overlapped-loops.md) possible.

## One thing to watch

A load reads memory **when it starts**. If the program stores to the same address
while the load is in flight, the load does not see it. The assembler warns when
it can tell (`E8`).

Next: [None and NaR](metadata.md).

Exact rules: [Latency](../reference/rules.md#latency),
[Loads and stores](../reference/rules.md#loads-and-stores).
