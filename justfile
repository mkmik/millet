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
