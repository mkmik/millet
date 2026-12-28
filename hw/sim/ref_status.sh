# Sourced by run_tests.sh and run_top.sh: how msim stopped, in the words
# sim/tb_core.sv uses for the hardware: "exit 42", "halt", "fault 3 at 7".
#
#   ref_status <msim's exit code> <its stderr>
ref_status() {
    local line n
    if grep -q '^msim: halted' "$2"; then echo halt; return; fi
    line=$(grep '^msim: fault' "$2") || { echo "exit $1"; return; }
    case $line in                       # F_* in rtl/millet_core.v
        *"ran off the end"*)                               n=1 ;;
        *"is not legal there"*|*illegal*|*"unknown opcode"*|*"bad list of a branch"*|*"has the list of a branch"*) n=2 ;;
        *" consumed "*)                                    n=3 ;;
        *"branch target out of range"*)                    n=4 ;;
        *"calli target"*|*"call target out of range"*)     n=5 ;;
        *"call passes"*)                                   n=6 ;;
        *"calli declares"*|*"callee returned"*)            n=7 ;;
        *"call depth"*)                                    n=8 ;;
        *"unsupported fd"*|*"sys 6 "*|*"unknown sys code"*) n=11 ;;
        *"unbacked address"*)                              n=12 ;;
        *"indirect branch to"*)                            n=13 ;;
        *)                                                 n="? ($line)" ;;
    esac
    echo "fault $n at $(sed -n 's/^msim: fault in bundle \([0-9]*\):.*/\1/p' "$2")"
}
