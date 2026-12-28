//! Focused tests for the rules that are easy to get wrong.

use millet_asm::asm;
use millet_core::isa::{AluOp, BrKind, Op, encode};
use millet_core::{Config, EbbEntry, FuncEntry, Image};
use millet_sim::{Options, Stop, run_capture};

/// The snippets below are each about one rule; this says which machine.
fn build(src: &str) -> asm::Assembled {
    let cfg = Config::default();
    match asm::assemble(&format!("{}\n{src}", asm::member_line(&cfg)), &cfg) {
        Ok(a) => a,
        Err(e) => panic!(
            "assembly failed:\n{}",
            e.diags
                .iter()
                .map(|d| d.render("<test>"))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    }
}

fn exit_code(src: &str) -> i32 {
    let a = build(src);
    match run_capture(&a.image, Options::default()).stop {
        Stop::Exit(c) => c,
        other => panic!("expected an exit, got {other:?}"),
    }
}

fn stop_of(src: &str) -> Stop {
    let a = build(src);
    run_capture(&a.image, Options::default()).stop
}

/// Indirect targets are ordinary values, so they can be computed.
#[test]
fn calli_selects_its_target_at_run_time() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con @odd
    a1  con @even
                                ; belt: b0=@even b1=@odd

    a0  con 1                   ; the selector
                                ; belt: b0=1 b1=@even b2=@odd

    a0  pick b0, b1, b2

    f   calli b0 -> 1

    f   sys 0

.func odd(0) -> 1
    a0  con 3

    f   retn b0

.func even(0) -> 1
    a0  con 4

    f   retn b0
"
        ),
        4
    );
}

/// The callee of a `calli` is not known until it executes, so the belt's
/// renumbering comes from the count written at the call site (docs: The belt is static).
/// The machine is what enforces that the two agree.
#[test]
fn calli_result_count_must_match_the_callee() {
    match stop_of(
        "
.func main(0) -> 0
    a0  con @two

    f   calli b0 -> 1

    f   sys 0

.func two(0) -> 2
    a0  con 1
    a1  con 2

    f   retn b0, b1
",
    ) {
        Stop::Fault(m) => assert!(m.contains("calli declares 1 result"), "{m}"),
        other => panic!("expected a fault, got {other:?}"),
    }
}

/// A target is control flow, and control flow is not speculable (§8.6): a
/// poisoned one has to resolve where it is used or not at all.
#[test]
fn an_indirect_transfer_realizes_a_poisoned_target() {
    match stop_of(
        "
.func main(0) -> 0
    a0  none

    f   bri b0

.ebb tgt(0)
    f   halt
",
    ) {
        Stop::Fault(m) => assert!(m.contains("branch in bundle 1 consumed"), "{m}"),
        other => panic!("expected a fault, got {other:?}"),
    }
}

/// A `bri`'s successor set is unknown, so E2 cannot check the edge. The
/// machine checks the entry arity instead.
#[test]
fn indirect_branch_must_deliver_the_entry_arity() {
    match stop_of(
        "
.func main(0) -> 0
    a0  con &needs_two

    f   bri b0

.ebb needs_two(2)
    f   sys 0
",
    ) {
        Stop::Fault(m) => assert!(m.contains("needs 2 value(s)"), "{m}"),
        other => panic!("expected a fault, got {other:?}"),
    }
}

/// docs: Reshaping the belt — the easiest rule to get wrong. A value
/// computed in the same bundle as the reshape can be rescued, named by the
/// position it occupies *after* this bundle's drops.
#[test]
fn rescue_names_the_post_drop_belt() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 7
    a1  con 9
    f   rescue 0b01

    f   sys 0
"
        ),
        9
    );
}

#[test]
fn a_branch_lists_positions_of_the_post_drop_belt() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 7
    a1  con 9
    f   br next, b1

.ebb next(1)
    f   sys 0
"
        ),
        7
    );
}

/// docs: Reshaping the belt — what a branch lists first becomes b0, the opposite of
/// `call`/`retn`.
#[test]
fn a_branch_list_is_first_listed_to_b0() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 3
    a1  con 4
                ; a0 drops first, so b0=4 and b1=3

    f   br next, b1, b0
                ; first-listed b1 becomes b0

.ebb next(2)
    f   sys 0
"
        ),
        3
    );
}

/// docs: Reshaping the belt — `brt` is not taken the first time, and the belt
/// behind it is as if it listed nothing. The second time it is.
#[test]
fn a_branch_list_counts_only_if_it_is_taken() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 5 -> x
    a1  con 0 -> i

.ebb loop(i, x)
    a0  con 1 -> one
    a1  add %x, %x -> xx
    f   brt %i, out, %one, %xx
                ; the first time: b0=xx b1=one b2=i b3=x

    a0  add b3, b1 -> x1
    f   brf %i, loop, %one, %x1

.ebb out(one, xx)
    a0  sub %xx, %one -> r      ; 12 - 1
    f   sys 0
"
        ),
        11
    );
}

/// docs: Phases — a bundle's constants are on the belt when its ALU ops and its
/// load read it, and nothing else that it drops is.
#[test]
fn alu_ops_and_loads_see_the_constants_of_their_bundle() {
    assert_eq!(
        exit_code(
            "
.data 0x1000
.u64 10, 20

.func main(0) -> 0
    a0  con 1
    a1  con 0x1008
    m   load b0, 0, 8, zero, 3  ; 20: a1's constant is on top

    a0  con 0x1000
    m   load b0, 0, 8, zero, 3  ; 10

    a0  add b1, b2              ; 0x2008: b0 is the None, not the load that lands
    a1  none

    a0  add b0, b0              ; the second load lands
                                ; belt: 0 10 None 0x2008 20 0x1000 0x1008 1
    a1  isnone b0

    a0  pick b0, b2, b1         ; 10
    a1  or b5, b5               ; 20

    a0  add b0, b1

    a0  add b0, b11             ; 30 + 1

    f   sys 0
"
        ),
        31
    );
}

/// docs: Phases — stores, spills and slot F read the belt after everything has
/// dropped that lands at the end of their bundle, their own ALU ops' results
/// and older ones.
#[test]
fn stores_spills_and_slot_f_see_what_lands_in_their_bundle() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 5
    a1  mul b0, b0              ; reads the constant: 25

    a0  con 0x1000

    a0  add b0, b1              ; the product lands: belt 0x1005 25 0x1000 5
    m   store b2, 0, 8, b1

    a0  add b1, b3              ; 30
    m   spill s0, b0
    f   call inc, b0 -> r       ; 31

    m   fill s0

    m   load b3, 0, 8, zero, 3  ; 25, from 0x1000

    a0  con 31
    a1  eq b0, b1               ; b0 the constant, b1 the call's result
    f   brt b0, good

.ebb bad(0)
    f   halt

.ebb good(2)
    a0  con &on
    f   bri b0

.ebb on(2)
    a0  con @two
    f   calli b0, b0 -> 2

    a0  sub b1, b0              ; 1
    f   sys 0

.func inc(1) -> 1
    a0  con 1
    a1  add b0, b1
    f   retn b0

.func two(1) -> 2
    a0  con 2
    a1  con 1
    f   retn b1, b0
"
        ),
        1
    );
}

/// docs: Drop order — a load issued three bundles ago retires *before* an ALU result
/// computed in the current bundle.
#[test]
fn drops_sort_by_issuing_bundle_then_slot() {
    assert_eq!(
        exit_code(
            "
.data 0x1000
.u64 42

.func main(0) -> 0
    a0  con 0x1000

    m   load b0, 0, 8, zero, 3

    a0  nop

    a0  con 5

    f   rescue 0b10

    f   sys 0
"
        ),
        42
    );
}

/// `retire` stands in for the results that are missing, and those are the
/// oldest: their Nones drop first, so the real ones keep their positions.
#[test]
fn retire_puts_its_nones_behind_the_real_results() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 1 -> one
    a1  con 7 -> x

    a0  mul %x, %x
    f   brt %one, join

.ebb other(1)                   ; not run: this way brings two results
    a0  nop

    a0  mul b0, b0
    a1  mul b0, b0

.ebb join(1)
    a0  nop

    a0  retire 2                ; belt: b0=49 b1=None b2=7

    a0  add b0, b2

    f   sys 0
"
        ),
        56
    );
}

/// docs: Loads and stores — a load samples memory at issue, so a store inside its delay
/// window is invisible to it.
#[test]
fn a_load_does_not_see_a_store_issued_during_its_delay() {
    let src = "
.data 0x1000
.u64 7

.func main(0) -> 0
    a0  con 0x1000
    a1  con 99

    m   load b1, 0, 8, zero, 4

    m   store b1, 0, 8, b0

    a0  nop

    a0  nop

    f   sys 0
";
    // The assembler proves the overlap and says so.
    let a = build(src);
    assert!(a.diags.iter().any(|d| d.code == "E8" && d.warning));
    assert_eq!(exit_code(src), 7);
}

/// docs: Latency — a division lands when it says, behind any work issued since. A
/// second one in its slot takes its place, which only an image can ask for.
#[test]
fn a_division_lands_when_it_says_unless_another_takes_its_place() {
    let src = "
.func main(0) -> 0
    a0  con 84
    a1  con 2

    a0  div b1, b0, 6
    a1  add b1, b0

    a0  nop

    a0  add b0, b0

    a0  nop

    a0  nop

    a0  nop

    f   sys 0
";
    assert_eq!(exit_code(src), 42);
    let mut img = build(src).image;
    img.bundles[3][0] = encode(&Op::Div {
        op: AluOp::Rem,
        a: 1,
        b: 0,
        delay: 40,
    })
    .unwrap();
    // the 42 never drops, so the first add's 86 is still b0
    let stop = run_capture(&img, Options::default()).stop;
    assert_eq!(stop, Stop::Exit(86));
}

/// docs: Loads and stores — eight loads with a delay over 3 fit in a frame. A ninth takes
/// the place of the oldest, which only an image can ask for.
#[test]
fn a_ninth_slow_load_takes_the_place_of_the_oldest() {
    let mut src = String::from(
        ".data 0x1050\n.u64 1, 2, 3, 4, 5, 6, 7, 8, 9\n.func main(0) -> 0\n    a0  con 0x1050\n\n",
    );
    for i in 0..8 {
        src += &format!("    m   load b0, {}, 8, zero, 12\n\n", 8 * i);
    }
    src += &"    a0  nop\n\n".repeat(12);
    // behind the eight results, if there are eight
    src += "    f   rescue 0x100\n\n    f   sys 0\n";
    assert_eq!(exit_code(&src), 0x50);
    let mut img = build(&src).image;
    img.bundles[9][2] = encode(&Op::Load {
        addr: 0,
        offset: 64,
        width: 8,
        sext: false,
        delay: 12,
    })
    .unwrap();
    // 2 to 9 land, and the 1 does not
    let stop = run_capture(&img, Options::default()).stop;
    assert_eq!(stop, Stop::Exit(0x50));
    // one with a delay of 3 needs no place: all nine land, and it is first
    img.bundles[9][2] = encode(&Op::Load {
        addr: 0,
        offset: 64,
        width: 8,
        sext: false,
        delay: 3,
    })
    .unwrap();
    let stop = run_capture(&img, Options::default()).stop;
    assert_eq!(stop, Stop::Exit(9));
}

/// docs: Latency — latencies count bundles of the issuing frame only; a
/// callee's execution consumes none of them.
#[test]
fn call_latency_is_frame_local() {
    // The load is issued in bundle 1 with delay 3, so it retires at the end
    // of bundle 3 of *this* frame no matter how long the callee runs. Bundle
    // 2 therefore still sees the address at b0, not the loaded value.
    assert_eq!(
        exit_code(
            "
.data 0x1000
.u64 0x1234

.func main(0) -> 0
    a0  con 0x1000

    m   load b0, 0, 8, zero, 3
    f   call slow

    a0  or b0, b0

    a0  nop

    f   rescue 0b10

    f   sys 0

.func slow(0) -> 0
    a0  nop

    a0  nop

    a0  nop

    a0  nop

    f   retn
"
        ),
        0x00 // 0x1000 & 0xff — the address, not 0x1234
    );
}

/// docs: Blocks and edges — taking an edge truncates the belt to the target's arity; the
/// positions above it read as None (§8.6). The assembler will not let you read
/// them, so this one is built by hand.
#[test]
fn edges_truncate_the_belt_in_hardware() {
    let bundles = vec![
        [
            encode(&Op::Con { imm: 5 }).unwrap(),
            encode(&Op::Con { imm: 6 }).unwrap(),
            0,
            0,
        ],
        [
            0,
            0,
            0,
            encode(&Op::Br {
                kind: BrKind::Always,
                cond: 0,
                target: 1,
                list: vec![],
            })
            .unwrap(),
        ],
        [encode(&Op::IsNone { a: 1 }).unwrap(), 0, 0, 0],
        [0, 0, 0, encode(&Op::Sys(0)).unwrap()],
    ];
    let img = Image {
        bundles,
        ebbs: vec![EbbEntry::new(0, 0), EbbEntry::new(2, 1)],
        funcs: vec![FuncEntry::new(0, 0, 0)],
        data: vec![],
        entry: 0,
    };
    // b0=6 survives the edge; b1 (which held 5) is gone, and `isnone` is the
    // one way to see that without realizing it.
    assert_eq!(
        run_capture(&img, Options::default()).stop,
        Stop::Exit(1),
        "arity-1 entry should have truncated b1 away"
    );
}

/// Still a fault, but a deferred one: the `div` drops a NaR and the `sys`
/// realizes it (§8.6).
#[test]
fn division_by_zero_faults() {
    assert!(matches!(
        stop_of(
            "
.func main(0) -> 0
    a0  con 1
    a1  con 0

    a0  div b1, b0, 8

    a0  nop

    a0  nop

    a0  nop

    a0  nop

    a0  nop

    a0  nop

    a0  nop

    f   sys 0
"
        ),
        Stop::Fault(_)
    ));
}

/// Likewise deferred — the load itself is speculable, so the `sys` is where
/// this one lands.
#[test]
fn loading_from_an_unbacked_address_faults() {
    assert!(matches!(
        stop_of(
            "
.func main(0) -> 0
    a0  con 0x7f0000

    m   load b0, 0, 8, zero, 3

    a0  nop

    a0  nop

    f   sys 0
"
        ),
        Stop::Fault(_)
    ));
}

// -- operand metadata (docs: None and NaR) --------------------------------------------

/// A load that cannot be satisfied drops a NaR and carries on; the fault is
/// raised by the store that realizes it, and says where the NaR came from.
#[test]
fn a_store_realizes_a_nar_and_names_its_origin() {
    let Stop::Fault(msg) = stop_of(
        "
.func main(0) -> 0
    a0  con 0x7f0000            ; nothing is mapped there

    m   load b0, 0, 8, zero, 3

    a0  nop

    a0  nop
                                ; b0=NaR b1=addr

    m   store b1, 0, 8, b0

    f   sys 0
",
    ) else {
        panic!("the store should have realized the NaR");
    };
    assert!(
        msg.contains("store") && msg.contains("bundle 1") && msg.contains("unbacked"),
        "the diagnostic should point at the load that failed: {msg}"
    );
}

/// The point of the whole exercise: `pick` drops the path not taken, NaR and
/// all, so a load can be hoisted above the test that guards it.
#[test]
fn pick_discards_the_nar_it_did_not_select() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 0x7f0000
    a1  con 7
                                ; b0=7 b1=addr

    m   load b2, 0, 8, zero, 3  ; the con below is b0 already
    a0  con 0                   ; a false guard
                                ; b0=cond b1=7 b2=addr

    a0  nop

    a0  nop
                                ; b0=NaR b1=cond b2=7 b3=addr

    a0  pick b1, b0, b2

    f   sys 0
"
        ),
        7
    );
}

/// None wins over NaR — a None means the operation was never meant to happen,
/// so it must not report a fault. The store below is suppressed, not realized.
#[test]
fn none_beats_nar_and_suppresses_the_store() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 0x7f0000

    m   load b1, 0, 8, zero, 3  ; the None below is b0 already
    a0  none
                                ; b0=None b1=addr

    a0  nop

    a0  nop
                                ; b0=NaR b1=None b2=addr

    a0  add b0, b1              ; NaR + None = None

    m   store b2, 0, 8, b0      ; suppressed; a NaR here would fault

    a0  con 0

    f   sys 0
"
        ),
        0
    );
}

/// The scratchpad holds operands, not bytes: metadata survives a spill/fill
/// round trip. Memory does not — which is why a store realizes instead.
#[test]
fn the_scratchpad_preserves_metadata() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 0x7f0000

    m   load b0, 0, 8, zero, 3

    a0  nop

    a0  nop
                                ; b0=NaR

    m   spill s0, b0

    m   fill s0                 ; latency 3

    a0  nop

    a0  nop
                                ; b0=the same NaR

    a0  isnar b0

    f   sys 0
"
        ),
        1
    );
}

/// Control flow is not speculable either.
#[test]
fn a_branch_realizes_a_poisoned_condition() {
    let stop = stop_of(
        "
.func main(0) -> 0
    a0  con 0x7f0000

    m   load b0, 0, 8, zero, 3

    a0  nop

    a0  nop

    f   brt b0, done

.ebb done(0)
    f   halt
",
    );
    match stop {
        Stop::Fault(msg) => assert!(msg.contains("branch"), "{msg}"),
        other => panic!("a branch on a NaR should fault, got {other:?}"),
    }
}

#[test]
fn halt_is_an_abnormal_stop() {
    assert_eq!(
        stop_of(
            "
.func main(0) -> 0
    f   halt
"
        ),
        Stop::Halt
    );
}

/// docs: Frames — the callee's belt and scratchpad start empty; nothing of the
/// caller's leaks through. "Empty" is now a None rather than a zero (§8.6),
/// which is what lets the fill say so instead of inventing a value.
#[test]
fn a_callee_gets_a_fresh_belt_and_scratchpad() {
    assert_eq!(
        exit_code(
            "
.func main(0) -> 0
    a0  con 111

    m   spill s0, b0

    f   call probe

    f   sys 0

.func probe(0) -> 1
    m   fill s0

    a0  nop

    a0  nop

    a0  isnone b0

    f   retn b0
"
        ),
        1
    );
}

/// A length is a number the program computed, so it can be any number: the
/// write stops at the first address nothing backs.
#[test]
fn a_write_with_a_huge_length_faults() {
    let s = stop_of(
        "
.data 0x1000
.u8 65

.func main(0) -> 0
    a0  con -1                  ; the length

    a0  con 0x1000

    a0  con 1

    f   sys 1

    f   sys 0
",
    );
    assert!(
        matches!(&s, Stop::Fault(m) if m.contains("unbacked address")),
        "{s:?}"
    );
}

/// A `call` is written into the trace when it is done. If the program ends
/// before that, the trace still has it, and says so.
#[test]
fn the_trace_has_the_calls_the_program_ended_in() {
    let a = build(
        "
.func main(0) -> 0
    a0  con 1
    f   call leaf

    f   sys 0

.func leaf(0) -> 0
    a0  con 7
    f   sys 0
",
    );
    let r = run_capture(
        &a.image,
        Options {
            trace_json: true,
            ..Default::default()
        },
    );
    assert_eq!(r.stop, Stop::Exit(7));
    let log = String::from_utf8(r.log).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[0].starts_with("{\"machine\":"), "{log}");
    assert!(lines[1].starts_with("{\"cycle\":1,"), "{log}");
    assert!(lines[2].starts_with("{\"cycle\":0,"), "{log}");
    assert!(lines[2].ends_with(",\"stopped\":true}"), "{log}");
    assert_eq!(lines.len(), 3);
}
