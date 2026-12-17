#!/usr/bin/env bash
# Board-level check: run one program through tb_top (RTL or gate-level netlist)
# and compare the UART stream with msim's stdout plus the status line.
#
#   run_top.sh <tb_top-binary> <prog.mil> [plusargs...]
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
sim=$1 prog=$2; shift 2
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT

"$root/target/release/msim" "$prog" < /dev/null > "$d/ref.out" 2> "$d/ref.err"
rc=$?
if grep -q '^msim: halted' "$d/ref.err"; then ref=halt
elif grep -q '^msim: fault' "$d/ref.err"; then ref=fail
else ref=$(printf 'exit %02x' "$rc"); fi

"$sim" +verilator+quiet +out="$d/hw.out" "$@" > /dev/null
tail=$(tail -c 17 "$d/hw.out")
head -c $(( $(wc -c < "$d/hw.out") - 17 )) "$d/hw.out" > "$d/hw.body"
got=$(printf '%s' "$tail" | tr -d '\n' | sed 's/^\[\(....\) \(..\) .*/\1 \2/')
case $ref in exit*) ;; *) got=${got%% *} ;; esac

name=$(basename "$prog" .mil)
if [ "$got" = "$ref" ] && cmp -s "$d/ref.out" "$d/hw.body"; then
    echo "ok   $name ($ref)"
else
    echo "FAIL $name: msim '$ref', board '$(printf '%s' "$tail" | tr -d '\n')'"
    cmp "$d/ref.out" "$d/hw.body"
    exit 1
fi
