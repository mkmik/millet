# The board RTL in Verilator, its serial port on a pseudo-terminal, and mdb
# loading and running each program through the monitor, one after another, as
# on the real board. Exits with the last program's exit code.
#
#   just run-sim examples/fib.mil
#   printf 'Hello, belt!\n' | just run-sim hw/tests/byteio.mil
#
# Run programs on the simulated board
[positional-arguments, no-exit-message]
run-sim +progs:
    #!/usr/bin/env bash
    set -euo pipefail
    root="{{justfile_directory()}}"
    make -s -C "$root/hw" tools build/mon/code.hex build/obj_top/Vtb_top >&2
    log=$(mktemp)
    (cd "$root/hw" && exec build/obj_top/Vtb_top +verilator+quiet +pty > "$log" 2>&1) &
    sim=$!
    trap 'kill $sim 2>/dev/null; rm -f "$log"' EXIT
    until port=$(awk '/serial port/ {print $NF}' "$log") && [ -n "$port" ]; do
        kill -0 $sim 2>/dev/null || { cat "$log" >&2; exit 1; }
        sleep 0.1
    done
    cd "{{invocation_directory()}}"
    status=0
    for p in "$@"; do
        status=0
        "$root/target/release/mdb" "$p" "$port" || status=$?
    done
    exit $status

# The hardware simulation runs the program and writes down every clock, and mview opens
# that as a web page. It serves the page until Ctrl-C. `low=1` runs the program on the
# core that has only DRAM and a small cache.
#
#   just page examples/fib.mil
#
# Show a run in the browser, clock by clock
[no-exit-message]
page prog low="":
    @make -s -C "{{justfile_directory()}}/hw" page PROG="$(cd "{{invocation_directory()}}" && realpath "{{prog}}")" LOW="{{trim_start_match(low, 'low=')}}"
