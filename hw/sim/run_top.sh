#!/usr/bin/env bash
# Board-level check: load one program through the monitor into tb_top (RTL
# or gate-level netlist), run it, and compare what the program wrote with
# msim's stdout, and the monitor's stop reply with msim's exit status.
#
#   run_top.sh <tb_top-binary> <prog.mil> [plusargs...]
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
. "$here/ref_status.sh"
sim=$1 prog=$2; shift 2
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT

"$root/target/release/msim" "$prog" < /dev/null > "$d/ref.out" 2> "$d/ref.err"
ref=$(ref_status $? "$d/ref.err")

"$root/target/release/mhex" "$prog" "$d/prog" || exit 1
"$sim" +verilator+quiet +img="$d/prog/prog.rsp" +out="$d/hw.out" "$@" > /dev/null \
    || { echo "FAIL $(basename "$prog" .mil): the hardware simulation did not run"; exit 1; }
# the stop reply: $W2a;pc:0003#xx (exit 0x2a), $X00... (halt), $X03... (fault 3)
tail=$(tail -c 15 "$d/hw.out")
n=$(( $(wc -c < "$d/hw.out") - 15 ))
if [ $n -gt 0 ]; then head -c $n "$d/hw.out" > "$d/hw.body"; else : > "$d/hw.body"; fi
case $tail in
    '$W'*)   got="exit $((16#${tail:2:2}))" ;;
    '$X00'*) got=halt ;;
    '$X'*)   got="fault $((16#${tail:2:2})) at $((16#${tail:8:4}))" ;;
    *)       got="?" ;;
esac

name=$(basename "$prog" .mil)
if [ "$got" = "$ref" ] && cmp -s "$d/ref.out" "$d/hw.body"; then
    echo "ok   $name ($ref)"
else
    echo "FAIL $name: msim '$ref', board '$tail'"
    cmp "$d/ref.out" "$d/hw.body"
    exit 1
fi
