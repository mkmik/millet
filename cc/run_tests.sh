#!/bin/sh
# Compiles every program in tests/ and bench/ twice, for this computer and for Millet:
# both have to print the same and return the same. `make test` runs it.
#
#   run_tests.sh [option of mcc ...] [program ...]
set -eu
here=$(dirname "$0")
options='' both='' more=$here/llvm/test.c
while :; do
	case ${1-} in
	--qbe) more="$here/tests/*.ssa" ;;
	-I|-D) both="$both $1 $2" options="$options $1"; shift ;;
	-I*|-D*) both="$both $1" ;;
	--member) options="$options $1"; shift ;;
	-*) ;;
	*) break ;;
	esac
	options="$options $1"
	shift
done
# shellcheck disable=SC2086 # $more is a pattern
[ $# -gt 0 ] || set -- "$here"/tests/*.c "$here"/bench/*.c $more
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
	# shellcheck disable=SC2086 # $both and $options are more than one
	cc -w -funsigned-char $both -o "$2/native" "$native"
	run "$2/want" "$2/native"
	# shellcheck disable=SC2086
	"$here/mcc" $options -o "$2/prog.mimg" "$1"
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
