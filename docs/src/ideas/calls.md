# Calls

**In short:** a function starts with an empty belt that has only its arguments on
it. When it returns, the caller's belt is as it was, with the results added.

## An example

`divmod` divides two numbers and returns the quotient and the remainder. Here it
divides 17 by 5:

```mil
    f   call divmod, b1, b0
```

```text
                          b0    b1    b2    b3    b4
belt of the caller      │  5  │ 17  │ 99  │

call divmod, b1, b0     b1 drops first, then b0

belt of divmod          │  5  │ 17  │                       only the arguments

    ... divmod computes ...

retn %quot, %rem        quot drops first, then rem

belt of the caller      │  2  │  3  │  5  │ 17  │ 99  │     results in front
```

In both directions, the last value in the list becomes `b0`.

A function says how many values go in and out:

```mil
.func divmod(2) -> 2
```

There can be up to three of each. For more, put them in memory and pass the
address.

## Nothing to save

On most processors, a function has to save the registers it wants to use, and
restore them before it returns. Here each call gets its own belt and its own
scratchpad. The two together are called a **frame**. A function cannot see or
change the values of its caller.

It cannot see where it will return to, either. So a program can never overwrite a
return address, by mistake or on purpose.

## A call takes no time for the caller

The bundles of the called function do not count for the caller. If the caller has
started an operation that lands "in 5 bundles", those are five of its own bundles,
however long a call in between takes. [Slow operations](slow.md) shows what this
is good for, and is the next page.

Exact rules: [Calls and returns](../reference/rules.md#calls-and-returns).
