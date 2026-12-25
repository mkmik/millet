#!/usr/bin/env bash
# run_ddr.sh <tb_ddr simulation> <seed>
# Fails on a wrong load, and on any command the DDR3 model calls an error.
log=$1.$2.log
mkdir -p "$1.$2"                       # the model keeps the DRAM's contents in files there
vvp -n "$1" "+seed=$2" "+model_data+$1.$2" > "$log" 2>&1
r=$?
if grep 'ERROR:\|VIOLATION' "$log" | head -5 | grep .; then r=1; fi
echo "seed $2: $(tail -n 1 "$log")"
exit $r
