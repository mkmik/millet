//! One test per static check of "Checks and error codes" in the docs, plus the encoding guards.

use millet_asm::asm;
use millet_core::Config;

/// The snippets below are each about one check; this says which machine.
fn assemble(src: &str) -> Result<asm::Assembled, asm::AsmError> {
    let cfg = Config::default();
    asm::assemble(&format!("{}\n{src}", asm::member_line(&cfg)), &cfg)
}

/// Assemble and return (error codes, warning codes).
fn codes(src: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    match assemble(src) {
        Ok(a) => (vec![], a.diags.iter().map(|d| d.code).collect()),
        Err(e) => (
            e.diags
                .iter()
                .filter(|d| !d.warning)
                .map(|d| d.code)
                .collect(),
            e.diags
                .iter()
                .filter(|d| d.warning)
                .map(|d| d.code)
                .collect(),
        ),
    }
}

fn assert_error(src: &str, code: &str) {
    let (errs, warns) = codes(src);
    assert!(
        errs.contains(&code),
        "expected error {code}, got errors {errs:?} warnings {warns:?}"
    );
}

fn assert_warning(src: &str, code: &str) {
    let (errs, warns) = codes(src);
    assert!(errs.is_empty(), "expected no errors, got {errs:?}");
    assert!(
        warns.contains(&code),
        "expected warning {code}, got {warns:?}"
    );
}

fn assert_clean(src: &str) {
    let (errs, warns) = codes(src);
    assert!(
        errs.is_empty() && warns.is_empty(),
        "expected a clean assembly, got errors {errs:?} warnings {warns:?}"
    );
}

#[test]
fn e1_reads_a_position_with_no_live_value() {
    assert_error(
        "
.func main(0) -> 0
    a0  add b0, b1
    f   retn
",
        "E1",
    );
}

#[test]
fn e1_a_branch_lists_a_dead_position() {
    for list in ["b5", "%x"] {
        let src = format!(
            "
.func main(0) -> 0
    a0  con 1

    f   br next, b0, {list}

.ebb next(1)
    f   retn
"
        );
        assert_error(&src, "E1");
    }
}

#[test]
fn e2_edge_does_not_deliver_the_entry_arity() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1
    f   br target

.ebb target(3)
    f   retn
",
        "E2",
    );
}

/// What a branch lists is all that its target gets, and the code behind it does
/// not notice.
#[test]
fn e2_counts_what_a_branch_lists() {
    let src = |list: &str| {
        format!(
            "
.func main(0) -> 0
    a0  con 1 -> x
    a1  con 2 -> y
    f   brt %x, two{list}

    f   br two, %x, %x

.ebb two(2)
    f   retn
"
        )
    };
    assert_clean(&src(""));
    assert_clean(&src(", %y, %y, %y"));
    assert_error(&src(", %y"), "E2");
}

#[test]
fn e2_fall_through_is_an_edge_too() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1

.ebb next(2)
    f   retn
",
        "E2",
    );
}

#[test]
fn e3_op_in_the_wrong_slot() {
    assert_error(
        "
.func main(0) -> 0
    a0  halt
    f   retn
",
        "E3",
    );
}

#[test]
fn e3_a_list_takes_the_place_of_slot_m() {
    let src = |m: &str| {
        format!(
            "
.func main(0) -> 0
    a0  con 1
    m   {m}
    f   br next, b0

.ebb next(1)
    f   retn
"
        )
    };
    assert_clean(&src("nop"));
    assert_error(&src("spill s0, b0"), "E3");
    // also where nobody gets
    assert_error(
        "
.func main(0) -> 0
    a0  con 3
    f   sys 0

    m   spill s0, b0
    f   br main, b0
",
        "E3",
    );
}

#[test]
fn e4_reads_a_result_that_is_still_in_flight() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 0x1000

    m   load b0, 0, 8, zero, 4

    a0  add b1, b1
    f   retn
",
        "E4",
    );
}

#[test]
fn e5_a_branch_lists_more_than_seven_positions() {
    let src = |n: usize| {
        format!(
            "
.func main(0) -> 0
    a0  con 1
    f   br next{}

.ebb next({n})
    f   retn
",
            ", b0".repeat(n)
        )
    };
    assert_clean(&src(7));
    assert_error(&src(8), "E5");
}

#[test]
fn a_wrong_name_in_a_list_does_not_hide_what_is_wrong_behind_the_branch() {
    let src = "
.func main(0) -> 0
    a0  con 0
    f   brt b0, out, %missing

    a0  add b7, b0

.ebb out(0)
    f   retn
";
    assert_eq!(codes(src).0, ["E1", "E1"]);
}

#[test]
fn what_has_no_name_cannot_be_read_by_name() {
    let src = |x: &str| format!(".func main(_) -> 0\n    a0  add {x}, {x}\n    f   retn\n");
    assert_clean(&src("b0"));
    assert_error(&src("%_"), "E0");
}

#[test]
fn code_before_the_first_function_is_an_error() {
    assert_error("    a0  con 1\n\n.func main(0) -> 0\n    f   retn\n", "E0");
}

#[test]
fn e6_call_arity_disagrees_with_the_declaration() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1

    f   call callee, b0

.func callee(0) -> 0
    f   retn
",
        "E6",
    );
}

#[test]
fn e6_retn_count_disagrees_with_the_declaration() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1

    f   retn b0
",
        "E6",
    );
}

#[test]
fn e7_scratchpad_slot_out_of_range() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1

    m   spill s99, b0
    f   retn
",
        "E7",
    );
}

#[test]
fn e8_store_lands_inside_a_deferred_load_window() {
    assert_warning(
        "
.func main(0) -> 0
    a0  con 0x1000
    a1  con 99

    m   load b1, 0, 8, zero, 5

    m   store b1, 4, 8, b0

    a0  nop

    a0  nop

    a0  nop

    f   retn
",
        "E8",
    );
}

#[test]
fn e8_is_quiet_when_the_ranges_do_not_overlap() {
    assert_clean(
        "
.func main(0) -> 0
    a0  con 0x1000
    a1  con 99

    m   load b1, 0, 8, zero, 5

    m   store b1, 64, 8, b0

    a0  nop

    a0  nop

    a0  nop

    f   retn
",
    );
}

/// A load that lands in the loop's own next pass; `RETIRE` marks where.
const OVERLAPPED: &str = "
.func main(0) -> 0
    a0  con 0x1000 -> p
    a1  con 3 -> n

    f   br loop, %n, %p

.ebb loop(n, p)
    a0  con 1 -> one
    a1  RETIRE
    m   load %p, 0, 8, zero, 3 -> v

    a0  sub %n, %one -> n1
    m   store %p, 64, 8, %v

    a0  nop

    f   brt %n1, loop, %n1, %p

.ebb done(0)
    f   retn
";

#[test]
fn e9_a_result_that_only_some_ways_bring_needs_a_retire() {
    // Four bundles a pass, so with a delay of 5 it lands in the next pass's
    // first bundle, which the first pass enters with nothing in flight.
    let src = OVERLAPPED.replace("zero, 3", "zero, 5");
    assert_error(&src.replace("RETIRE", "nop"), "E9");
    assert_clean(&src.replace("RETIRE", "retire 1"));
}

#[test]
fn e9_also_beside_a_retn_if_something_reads_that_belt() {
    // The product lands in the last bundle, if this way was taken.
    let src = |last: &str| {
        format!(
            "
.func main(0) -> 0
    a0  con 42
    a1  con 17

    f   call f, b0, b1

    f   halt

.func f(x, y) -> 0
    a0  con 1
    f   brt b0, out, %x, %y

    a0  mul %x, %x

    f   br out, %x, %y

.ebb out(x, y)
    {last}
"
        )
    };
    assert_clean(&src("f retn"));
    let store = "m store %y, 0, 1, %x\n    f retn";
    assert_error(&src(store), "E9");
    assert_clean(&src(&format!("a0 retire 1\n    {store}")));
    // these two are on top of the product, if there is one
    assert_clean(&src("a0 con 1\n a1 con 2\n m store b0, 0, 1, b1\n f retn"));
    assert_error(
        &src("a0 con 1\n a1 con 2\n m store b0, 0, 1, b2\n f retn"),
        "E9",
    );
    let one = |last| src(last).replace("f(x, y) -> 0", "f(x, y) -> 1");
    assert_error(&one("f retn %x"), "E9");
    assert_clean(&one("a0 retire 1\n    f retn %x"));
}

#[test]
fn e11_retire_says_how_many_results_land() {
    let src = OVERLAPPED.replace("zero, 3", "zero, 5");
    assert_error(&src.replace("RETIRE", "retire 2"), "E11");
    // Here nothing lands at all.
    assert_error(&OVERLAPPED.replace("RETIRE", "retire 1"), "E11");
    assert_error(
        "
.func main(0) -> 0
    a0  retire 1
    a1  retire 1
    f   retn
",
        "E11",
    );
}

#[test]
fn a_result_in_flight_over_more_than_one_edge() {
    // One bundle a pass, so a load of 3 crosses two edges. The loop is the
    // function's entry, which is one more way in, and brings nothing.
    let src = "
.func main(0) -> 0
    a0  con 1
    a1  con 0x1000

    f   call poll, b0, b1

    f   retn

.func poll(2) -> 0
    a0  or b0, b0
    a1  retire 1
    m   load b0, 0, 8, zero, 3
    f   brt b1, poll

.ebb out(0)
    a0  retire 1

    f   retn
";
    assert_clean(src);
    assert_error(&src.replacen("retire 1", "nop", 1), "E9");
    // The last load does land in `out`, the one before it perhaps not.
    assert_error(
        &src.replace("    a0  retire 1\n\n", "    a0  nop\n\n"),
        "E9",
    );
}

#[test]
fn e9_nothing_may_be_in_flight_at_a_bri() {
    assert_error(
        "
.func main(0) -> 0
    a0  con &target
    a1  con 0x1000

    m   load b0, 0, 8, zero, 5
    f   bri b1

.ebb target(0)
    f   retn
",
        "E9",
    );
}

#[test]
fn e9_warns_on_retn_with_operations_in_flight() {
    assert_warning(
        "
.func main(0) -> 0
    a0  con 0x1000

    m   load b0, 0, 8, zero, 5
    f   retn
",
        "E9",
    );
}

#[test]
fn load_delay_below_three_is_rejected() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 0x1000

    m   load b0, 0, 8, zero, 2
    f   retn
",
        "E0",
    );
}

/// A division without a delay is an old program, or one that forgot it.
#[test]
fn a_division_needs_a_delay_from_4_to_63() {
    for delay in ["", ", 3", ", 64"] {
        assert_error(
            &format!(
                ".func main(0) -> 0\n    a0  con 1\n\n    a0  div b0, b0{delay}\n    f   retn\n"
            ),
            "E0",
        );
    }
}

fn two_divisions(second: &str) -> String {
    format!(
        "
.func main(0) -> 0
    a0  con 1

    a0  div b0, b0, 5

    a0  nop

    a0  nop

    a0  nop

{second}

    a0  nop

    a0  nop

    a0  nop

    a0  nop

    f   halt
"
    )
}

#[test]
fn e10_one_division_per_slot() {
    // the first lands at the end of the bundle the second is issued in
    assert_clean(&two_divisions("    a0  div b0, b0, 4"));
    let early =
        two_divisions("    a0  div b0, b0, 4").replace("    a0  nop\n\n    a0  div", "    a0  div");
    assert_error(&early, "E10");
    assert_clean(&early.replace("div b0, b0, 4", "nop\n    a1  div b0, b0, 4"));
}

#[test]
fn e10_counts_what_the_last_pass_started() {
    // Four bundles a pass, and a division in each.
    let src = |delay: u32| {
        format!(
            "
.func main(0) -> 0
    a0  con 3 -> n
    a1  con 1 -> one

.ebb loop(one, n)
    a0  div %n, %one, {delay}
    a1  retire 1

    a0  sub %n, %one -> n1

    a0  nop

    f   brt %n1, loop, %one, %n1

.ebb done(0)
    f   retn
"
        )
    };
    // it lands in the bundle the next one is issued in
    assert_clean(&src(5));
    assert_error(&src(6).replace("retire 1", "nop"), "E10");
}

#[test]
fn e10_eight_slow_loads() {
    let loads = |n: usize, delay: u32, last: u32| {
        let mut s = String::from(".func main(0) -> 0\n    a0  con 0x1000\n\n");
        s += &format!("    m   load b0, 0, 8, zero, {delay}\n\n").repeat(n);
        s += &format!("    m   load b0, 0, 8, zero, {last}\n\n");
        s + &"    a0  nop\n\n".repeat(63) + "    f   halt\n"
    };
    assert_clean(&loads(7, 9, 63));
    assert_error(&loads(8, 10, 4), "E10");
    // the first lands at the end of the bundle the ninth is issued in
    assert_clean(&loads(8, 9, 63));
    // a delay of 3 takes no place
    assert_clean(&loads(8, 10, 3));
}

#[test]
fn function_arity_above_three_is_rejected() {
    assert_error(
        "
.func main(0) -> 0
    f   retn

.func wide(4) -> 0
    f   retn
",
        "E6",
    );
}

#[test]
fn calli_result_count_above_three_is_rejected() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 0

    f   calli b0 -> 4

    f   sys 0
",
        "E6",
    );
}

/// E2 cannot see an indirect edge, but E9 does not depend on the target.
#[test]
fn in_flight_ops_still_caught_at_an_indirect_branch() {
    assert_error(
        "
.func main(0) -> 0
    a0  con &tgt

    a0  mul b0, b0
    a1  con 0

    f   bri b1

.ebb tgt(0)
    f   halt
",
        "E9",
    );
}

#[test]
fn a_bundle_may_not_reuse_a_slot() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1
    a0  con 2
    f   retn
",
        "E0",
    );
}

// ---------------------------------------------------------------------------
// Named belt values — notation over the same positions, resolved by the belt
// model in `check.rs`.

/// Every error message, joined; for the checks that are about the wording.
fn message(src: &str) -> String {
    match assemble(src) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diags
            .iter()
            .map(|d| d.msg.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn image(src: &str) -> Vec<u8> {
    assemble(src)
        .unwrap_or_else(|e| {
            let m: Vec<String> = e.diags.iter().map(|d| d.render("<test>")).collect();
            panic!("{}", m.join("\n"))
        })
        .image
        .to_bytes()
}

/// The whole point: names are notation. The same program written both ways
/// has to encode to the same bytes.
#[test]
fn names_encode_exactly_like_the_positions_they_stand_for() {
    let positional = "
.func main(0) -> 0
    a0  con 20

    f   call fib, b0

    f   retn

.func fib(1) -> 1
    a0  con 2

    a0  lt  b1, b0
    f   brt b0, fib_base, b2       ; and this one's result

    a0  con 1

    a0  sub b4, b1                 ; this bundle's constant is b0
    a1  con 2

    a0  sub b5, b0

    f   call fib, b2

    f   call fib, b1

    a0  add b0, b1

    f   retn b0

.ebb fib_base(1)
    f   retn b0
";
    let named = "
.func main(0) -> 0
    a0  con 20 -> n

    f   call fib, b0 -> r          ; names mix freely with raw positions

    f   retn

.func fib(n) -> 1
    a0  con 2 -> two

    a0  lt  %n, %two -> cond
    f   brt %cond, fib_base, %n

    a0  con 1 -> one

    a0  sub %n, %one -> nm1
    a1  con 2 -> two

    a0  sub %n, %two -> nm2

    f   call fib, %nm1 -> r1

    f   call fib, %nm2 -> r2

    a0  add %r2, %r1 -> sum

    f   retn %sum

.ebb fib_base(n)
    f   retn %n
";
    assert_eq!(image(positional), image(named));
}

/// `calli` writes its result count at the call site; a name list counts itself.
#[test]
fn calli_result_names_are_the_result_count() {
    let positional = "
.func main(0) -> 0
    a0  con @two

    f   calli b0 -> 2

    a0  add b1, b0

    f   retn

.func two(0) -> 2
    a0  con 1
    a1  con 2

    f   retn b0, b1
";
    let named = "
.func main(0) -> 0
    a0  con @two -> f

    f   calli %f -> x, y

    a0  add %x, %y

    f   retn

.func two(0) -> 2
    a0  con 1
    a1  con 2

    f   retn b0, b1
";
    assert_eq!(image(positional), image(named));
}

#[test]
fn a_name_that_was_never_dropped_is_not_in_scope() {
    let m = message(
        "
.func main(0) -> 0
    a0  con 1 -> x

    a0  add %x, %nope

    f   retn
",
    );
    assert!(m.contains("no value named `%nope`"), "{m}");
    assert!(m.contains("live here: %x"), "{m}");
}

/// The name outlives the value, and the error says by how much.
#[test]
fn a_name_that_fell_off_the_belt_says_when() {
    let m = message(
        "
.func main(0) -> 0
    a0  con 1 -> x
    a1  con 2 -> y

    f   rescue 0b01

    a0  add %x, b0

    f   retn
",
    );
    assert!(m.contains("`%x` fell off the belt 1 bundle(s) ago"), "{m}");
}

/// The phases of a bundle: constants, then the ALU ops and a load, then
/// stores, spills and slot F.
#[test]
fn a_name_is_readable_in_the_later_phases_of_its_bundle() {
    let bundle = |ops: &str| {
        format!(
            "\n.func main(0) -> 0\n    a0  con 1 -> x\n\n{ops}\n\n    f   retn\n\n.func f(1) -> 1\n    f   retn b0\n"
        )
    };
    assert_clean(&bundle(
        "    a0  con 2 -> y\n    a1  add %y, %x -> z\n    m   store %y, 0, 8, %z\n    f   call f, %z -> r",
    ));
    assert_clean(&bundle(
        "    a0  none -> y\n    m   load %y, 0, 8, zero, 3 -> z\n    f   call f, %y -> r\n\n    a0  nop\n\n    m   spill s0, %z",
    ));
    assert_clean(&bundle(
        "    a0  con 2 -> y\n    a1  add %y, %x -> z\n    f   br next, %z, %y\n\n.ebb next(2)\n    a0  nop",
    ));
    for (ops, sees) in [
        (
            "    a0  add %x, %x -> y\n    a1  add %y, %x",
            "ALU ops and loads see the bundle's constants",
        ),
        (
            "    a0  add %x, %x -> y\n    m   load %y, 0, 8, zero, 3",
            "ALU ops and loads see",
        ),
        (
            "    m   spill s0, %r\n    f   call f, %x -> r",
            "not a call's results",
        ),
    ] {
        let m = message(&bundle(ops));
        assert!(
            m.contains("dropped by this same bundle") && m.contains(sees),
            "{m}"
        );
    }
}

/// An ALU op cannot read a result in the bundle it lands in, a store can.
#[test]
fn e4_in_the_bundle_a_load_lands_in() {
    let src = |op: &str| {
        format!(
            "\n.func main(0) -> 0\n    a0  con 0x1000 -> p\n    m   load %p, 0, 8, zero, 3\n\n    f   rescue 0b1\n\n{op}\n\n    f   retn\n"
        )
    };
    assert_error(&src("    a0  add b0, b1"), "E4");
    assert_clean(&src("    m   store b1, 0, 8, b0"));
}

#[test]
fn a_constant_can_push_an_old_value_out_of_reach() {
    let m = message(
        "
.func main(0) -> 0
    a0  con 0 -> x

    f   rescue 1

    a0  con 1
    a1  con 2

    f   br full

.ebb full(x, a, b, c, d, e, f, g, h, i, j, k, l, m, n, old)
    a0  con 1
    a1  add %old, %x

    f   retn
",
    );
    assert!(
        m.contains("`%old` falls off the belt in this bundle"),
        "{m}"
    );
}

#[test]
fn a_comment_does_not_end_a_bundle() {
    let src = "\n.func main(0) -> 0\n    a0  con 1\n    ; and\n    f   sys 0\n";
    assert_eq!(assemble(src).unwrap().image.bundles.len(), 1);
}

#[test]
fn the_number_of_result_names_has_to_match() {
    let m = message(
        "
.func main(0) -> 0
    a0  con 1 -> x, y

    f   retn
",
    );
    assert!(m.contains("drops 1 value(s) but 2 name(s)"), "{m}");
}

/// A loop rewrites the same name every iteration, so the newest one wins.
#[test]
fn a_name_written_twice_shadows_the_older_value() {
    let positional = "
.func main(0) -> 0
    a0  con 1

    a0  con 2

    a0  add b0, b1

    f   retn
";
    let named = "
.func main(0) -> 0
    a0  con 1 -> x

    a0  con 2 -> x

    a0  add %x, b1

    f   retn
";
    assert_eq!(image(positional), image(named));
}

#[test]
fn names_are_scoped_to_their_ebb() {
    assert_error(
        "
.func main(0) -> 0
    a0  con 1 -> x

    f   br next

.ebb next(1)
    a0  add %x, b0

    f   retn
",
        "E1",
    );
}

// ---------------------------------------------------------------------------
// `.member`: what the file means depends on the machine, so it says which.

fn member_error(src: &str) -> String {
    match asm::assemble(src, &Config::default()) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diags
            .iter()
            .map(|d| d.msg.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[test]
fn a_file_says_which_machine_it_is_for() {
    let m = member_error("; no .member\n.func main(0) -> 0\n    f   retn\n");
    assert!(m.contains("starts by saying which machine"), "{m}");
}

#[test]
fn a_file_for_another_machine_is_refused() {
    let m = member_error(
        ".member alu=4 mem=2 flow=1 belt=32 scratch=64\n.func main(0) -> 0\n    f   retn\n",
    );
    assert!(m.contains("this assembler implements"), "{m}");
    let m = member_error(".member alu=2 mem=1 flow=1 belt=16\n.func main(0) -> 0\n    f   retn\n");
    assert!(m.contains("in that order"), "{m}");
}

/// `;` and `,` can be characters, and a `.u64` can use its top bit.
#[test]
fn literals() {
    let a = assemble(
        "
.data 0x1000
.u8 ';', ',' ; and a comment
.u64 0xffffffffffffffff, 9223372036854775808

.func main(0) -> 0
    a0  con ';'     ; a comment; still one
    a1  con ','

    f   retn
",
    )
    .unwrap_or_else(|e| panic!("{:?}", e.diags));
    let mut want = b";,".to_vec();
    want.extend(u64::MAX.to_le_bytes());
    want.extend((1u64 << 63).to_le_bytes());
    assert_eq!(a.image.data[0].bytes, want);
    assert_eq!(a.image.bundles[0][0] & 0xffffff, b';' as u32);
    assert_eq!(a.image.bundles[0][1] & 0xffffff, b',' as u32);
}

#[test]
fn e6_a_result_count_that_does_not_fit() {
    assert_error("\n.func main(0) -> 256\n    f   retn\n", "E6");
}

/// The simulator backs no page for a `.data` with no bytes, so the hardware's
/// files must not either.
#[test]
fn an_empty_data_section_backs_no_page() {
    let a = assemble("\n.data 0x1800\n\n.func main(0) -> 0\n    f   retn\n").unwrap();
    let l = millet_asm::board::layout(&a.image, false).unwrap();
    let pages = &l.hex.iter().find(|(n, _)| *n == "pages").unwrap().1;
    assert!(!pages.contains('1'), "{pages}");
}

/// Data below the DRAM goes there anyway for the core that has its DRAM at 0.
#[test]
fn low_puts_all_data_in_the_dram() {
    let a = assemble("\n.data 0x20000\n.u64 7\n\n.func main(0) -> 0\n    f   retn\n").unwrap();
    assert!(millet_asm::board::layout(&a.image, false).is_err());
    let l = millet_asm::board::layout(&a.image, true).unwrap();
    let file = |name| &l.hex.iter().find(|(n, _)| *n == name).unwrap().1;
    assert!(file("dram").contains("00000000000000000000000000000007"));
    assert!(file("dpages").contains('1') && !file("pages").contains('1'));
}
