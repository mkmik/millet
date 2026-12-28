# Running programs on the board

## Without a board

You can try all of this without one. This simulates the whole board, runs programs on
it, and stops it again:

```
just run-sim examples/fib.mil
printf 'Hello, belt!\n' | just run-sim hw/tests/byteio.mil
```

It needs [just](https://just.systems) and Verilator 5. It is slow, because it simulates the
serial port at its real speed: `hello.mil` takes about 2 seconds and `fib.mil` 8.

To keep the simulated board running, use two terminals:

```
make -C hw pty                                      # says: the serial port is /dev/ttys012
target/release/mdb examples/fib.mil /dev/ttys012    # as often as you like
```

Ctrl-C stops the simulated board.

## With a board

[Build the bitstream](building.md#the-bitstream), and put it on the board once:

```
make -C hw flash          # stays there, or `make -C hw load`: until the power goes off
```

Then run any program:

```
target/release/mdb examples/fib.mil /dev/cu.usbserial-XXXX2
```

`mdb` sends the program, prints what it writes, and exits with its exit code. What you type
goes to the program. After a fault or a `halt`, `mdb` says so and exits with 1.

- Loading takes less than a second.
- The board keeps up to 63 bytes of input that the program has not read yet.
- `mdb` works on macOS and Linux.
- It cannot stop a program and look inside yet. That is
  [planned](https://github.com/mkmik/millet/blob/main/docs/map/tools/mdb.md).

## The lights and the button

| LEDs | meaning |
|---|---|
| the middle two blink | the monitor waits for a program |
| a running light | a program runs |
| the outer two are lit | the DRAM is not ready yet |

The DRAM needs a moment after the power comes on. If the outer two never go off, it does not
work. The rest does, as long as the program does not use it.

The reset button stops a program that does not end by itself.
