# None and NaR

**In short:** a value can also be "missing" or "failed". So a program can start
work before it knows whether that work is allowed.

## Three kinds of values

Besides its 64 bits, every value has a tag:

| tag | meaning | comes from |
|---|---|---|
| plain | an ordinary number | most operations |
| **NaR** | "not a result": something failed | a load from an address that has no memory, a division by zero |
| **None** | there is no value | `none`, or a place that nothing has been written to |

## A failure does not stop the program

On most processors, a load from a bad address stops the program at once. Here the
load drops a NaR, and the program goes on. What is computed from a NaR is a NaR,
too.

The program only stops when a NaR would have an effect:

```mermaid
flowchart LR
    L["load from<br/>a bad address"] -->|NaR| A["add"]
    A -->|NaR| P["pick takes the<br/>other value"] --> OK["the program goes on"]
    A -->|NaR| S["store, branch<br/>or system call"] --> F["fault, which says<br/>where the NaR came from"]
```

A None behaves the same way, except in a store. Storing a None does nothing:
memory stays as it was, and the program goes on.

## What it is good for

Take `p ? *p : 0` in C: read what `p` points to, but only if `p` is not null.
Normally this needs a branch, because the load must not run with a null pointer.
Here it can:

```mil
    a1  ne %p, %zero -> ok
    m   load %p, 0, 8, zero, 3 -> x     ; a NaR if p is null
    ...
    a0  pick %ok, %x, %zero -> r        ; if ok then x, else zero
```

`pick` takes one of two values. If the NaR is the other one, it is forgotten. There
is no branch, so the processor cannot guess wrong at it, and the load starts
early. Doing work before knowing if it is needed is called **speculation**.

[`examples/speculate.mil`](https://github.com/mkmik/millet/blob/main/examples/speculate.mil)
is a whole program that does this.

## Memory has no tags

The belt and the scratchpad keep the tag of a value. Memory holds only bytes. That
is why a store cannot pass a NaR on, and has to fault.

`isnar` and `isnone` look at a tag without a fault. They drop 1 or 0.

That was the last idea. Next: [A first program](../guide/first-program.md).

Exact rules: [None and NaR](../reference/rules.md#none-and-nar).
