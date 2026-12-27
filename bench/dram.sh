#!/bin/sh
# dram.sh <dir> <seed>: 3000 random requests to both DRAMs; were they all taken and answered at the same clock?
d=$1 seed=$2
rm -f "$d/fast$seed" "$d/real$seed"          # never compare the results of an earlier run
"$d/Vtb_dram" +verilator+quiet "+seed=$seed" +n=3000 "+log=$d/fast$seed" > /dev/null
vvp -n "$d/real" "+seed=$seed" +n=3000 "+log=$d/real$seed" > /dev/null
if [ -s "$d/real$seed" ] && cmp "$d/fast$seed" "$d/real$seed"; then
	echo "ok   seed $seed: $(wc -l < "$d/real$seed") lines, the same clocks"
else
	echo "FAIL seed $seed"; exit 1
fi
