#!/usr/bin/env bash
# run_ddr.sh <tb_ddr simulation> <seed>
# Fails on a wrong load, on a test that did not get to its end, and on any command the DDR3 model calls an error.
log=$1.$2.log
mkdir -p "$1.$2"                       # the model keeps the DRAM's contents in files there
vvp -N "$1" "+seed=$2" "+model_data+$1.$2" > "$log" 2>&1
r=$?
grep -Eq '^ddr: [0-9]+ accesses, [1-9][0-9]* resets, [1-9][0-9]* loads checked, 0 wrong' "$log" || r=1
if grep 'ERROR:\|VIOLATION' "$log" | head -5 | grep .; then r=1; fi
echo "seed $2: $(grep '^ddr:' "$log")"
exit $r
