#!/bin/sh
# Compiles every program in tests/ and bench/ twice, for this computer and for Millet:
# both have to print the same and return the same. `make test` runs it.
#
#   run_tests.sh [program ...]
set -eu
here=$(dirname "$0")
[ $# -gt 0 ] || set -- "$here"/tests/*.c "$here"/tests/*.ssa "$here"/bench/*.c
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

run() { # output command...
	to=$1; shift
	status=0
	"$@" < "$in" > "$to" 2> "$to.err" || status=$?
	echo "exit status $status" >> "$to"
}

check() { # test directory
	mkdir "$2"
	in=${1%.*}.in
	[ -f "$in" ] || in=/dev/null
	native=$1
	case $1 in
	*.ssa)
		native=$2/native.s
		"$here/build/qbe/qbe" -o "$native" "$1" ;;
	esac
	cc -w -funsigned-char -o "$2/native" "$native"
	run "$2/want" "$2/native"
	"$here/mcc" -o "$2/prog.mimg" "$1"
	run "$2/got" "$here/../target/release/msim" --stats --max-bundles 20000000 "$2/prog.mimg"
	diff "$2/want" "$2/got" || cat "$2/got.err"
	cmp -s "$2/want" "$2/got"
	echo "ok   ${1##*/}: $(sed -n 's/^msim: \([0-9]* bundles\).*/\1/p' "$2/got.err")"
}

n=0
for t; do
	n=$((n+1))
	check "$t" "$tmp/$n" > "$tmp/$n.log" 2>&1 &
done
wait
n=0 failed=0
for t; do
	n=$((n+1))
	cat "$tmp/$n.log"
	grep -q '^ok' "$tmp/$n.log" || { echo "FAIL $t"; failed=1; }
done
exit $failed
