//! What `mspec` makes of a program does what the program says, on every member
//! that `msim` can run. The unit tests in `millet_asm::spec` are about how good
//! the code is.

use millet_asm::link::link;
use millet_asm::spec::{Member, specialize};
use millet_core::Config;
use millet_sim::{Options, Stop, run_capture};

/// The program ends with `sys 0, %x`, and `x` has to be `want`.
fn check(src: &str, want: i32) {
    std::thread::scope(|s| {
        for belt in [16, 12, 8, 6] {
            s.spawn(move || check_belt(src, belt, want));
        }
    });
}

fn check_belt(src: &str, belt: usize, want: i32) {
    let m = Member {
        belt,
        ..Member::default()
    };
    let mil = specialize(src, m).unwrap_or_else(|e| panic!("belt {belt}: {e}"));
    let cfg = Config {
        belt,
        ..Config::default()
    };
    let a = millet_asm::assemble(&mil.text, &cfg);
    let a = a.unwrap_or_else(|e| panic!("belt {belt}: {:?}\n{}", e.diags, mil.text));
    let options = Options {
        max_bundles: 1_000_000,
        ..Options::default()
    };
    let r = run_capture(&a.image, options);
    let ok = matches!(r.stop, Stop::Exit(c) if c == want);
    assert!(ok, "belt {belt}: {:?}, not {want}\n{}", r.stop, mil.text);
}

/// The same for files that the linker puts together: two of the program, and
/// then the library. `want` is what `main` returns.
fn check_linked(files: &[&str], want: i32) {
    let files = files.iter().enumerate();
    let files: Vec<_> = files
        .map(|(i, s)| (format!("{i}.gm"), s.to_string()))
        .collect();
    check(&link(&files, 2).unwrap(), want);
}

/// A function that returns `n`.
fn returns(name: &str, n: i32) -> String {
    format!(".func {name}(0) -> 1\n    con {n} -> x\n    retn %x\n")
}

/// `n` lines, one for each number from 0 on.
fn lines(n: usize, line: impl Fn(usize) -> String) -> String {
    (0..n).map(|i| format!("    {}\n", line(i))).collect()
}

fn list(n: usize, item: impl Fn(usize) -> String) -> String {
    (0..n).map(item).collect::<Vec<_>>().join(", ")
}

const STACK: &str = ".def __sp 0x1000\n.data 0x1000\n    .u64 0x4000\n.data 0x2000\n    .u8 0\n.data 0x3000\n    .u8 0\n";

#[test]
fn two_values_change_places_in_a_loop() {
    check(
        ".func main(0) -> 0
    con 7 -> a
    con 1 -> b
    con 5 -> n
    br loop(%a, %b, %n)
.ebb loop(x, y, i)
    con 1 -> one
    sub %i, %one -> j
    brt %j, loop(%y, %x, %j)
    con 10 -> ten
    mul %x, %ten -> x10
    add %x10, %y -> r
    sys 0, %r
",
        71,
    );
}

/// The branch lists a constant from its own bundle. On the way out `k` is still there.
#[test]
fn a_loop_hands_on_a_constant() {
    let src = ".func main(0) -> 0
    con 3 -> n
    con 0 -> z
    br loop(%n, %z, %z)
.ebb loop(i, sum, k)
    con 1 -> one
    con 7 -> seven
    add %sum, %k -> sum2
    sub %i, %one -> j
    brt %j, loop(%j, %sum2, %seven)
    add %sum2, %k -> r
    sys 0, %r
";
    check(src, 21);
}

#[test]
fn a_function_can_start_with_a_loop() {
    // and one with an EBB that has nothing to do
    check(
        ".func half(n, k) -> 1
    con 2 -> two
    sub %n, %two -> m
    con 1 -> one
    add %k, %one -> l
    brt %m, half(%m, %l)
    retn %l
.func same(n) -> 1
    br go(%n)
.ebb go(x)
    con 3 -> d
    remu %x, %d, 4 -> r
    con 1 -> one
    sub %x, %one -> y
    brt %r, go(%y)
    retn %x
.func main(0) -> 0
    con 20 -> n
    con 0 -> z
    call half, %z, %n -> h
    call same, %h -> r
    add %h, %r -> s
    sys 0, %s
",
        19,
    );
}

/// One way to `join` is a conditional branch, and the other one has the values in
/// another order.
#[test]
fn a_conditional_branch_brings_its_own_order() {
    let src = ".func f(n, a, b) -> 1
    brt %n, join(%b, %a)
    br join(%a, %b)
.ebb join(x, y)
    sub %x, %y -> d
    retn %d
.func main(0) -> 0
    con 1 -> n
    con 0 -> z
    con 30 -> a
    con 7 -> b
    call f, %b, %a, %n -> r
    call f, %b, %a, %z -> s
    sub %s, %r -> t
    sys 0, %t
";
    check(src, 46);
    // it goes there directly
    let mil = specialize(src, Member::default()).unwrap().text;
    assert!(mil.contains("brt %n, join, b0, %b, %a"), "{mil}");
}

/// The first block does nothing but go on to the loop, except that `x`, which
/// has no room on the belt, has to be put away.
#[test]
fn a_function_starts_by_putting_its_parameter_away() {
    let src = ".func f(x, y) -> 1
    con 0 -> zero
    con 98 -> n
    br outer(%x)
.ebb outer(i)
    xor %y, %i -> a
    con 63 -> k
    eq %k, %x -> b
.ebb inner(0)
    eq %zero, %y -> c
    con 1 -> one
    or %b, %one -> d
    remu %c, %d, 4 -> e
    and %e, %y -> again
    brt %again, inner
    sub %a, %n -> g
    and %g, %y -> more
    brt %more, outer(%y)
    retn %b
.func main(0) -> 0
    con 63 -> x
    con 1 -> y
    call f, %y, %x -> r
    sys 0, %r
";
    check(src, 1);
}

/// The arguments, which are still needed, and the results take up a belt of 6.
#[test]
fn a_call_can_fill_the_whole_belt() {
    let src = ".func swap(u, v, w) -> 3
    retn %u, %v, %w
.func f(n, a, b) -> 1
    con @swap -> target
    br loop(%b, %a)
.ebb loop(i, previous)
    calli %target, %previous, %i, %n -> first, second, third
    sub %third, %b -> delta
    xor %first, %a -> mix
    sub %i, %n -> left
    brt %left, loop(%left, %i)
    sub %second, %mix -> offset
    sub %delta, %offset -> result
    retn %result
.func main(0) -> 0
    con 4 -> n
    con 176 -> a
    con 8 -> b
    call f, %b, %a, %n -> r
    sys 0, %r
";
    check(src, 176);
}

#[test]
fn code_goes_on_through_an_ebb_with_nothing_in_it() {
    let src = |n: u32| {
        format!(
            ".func main(0) -> 0
    con {n} -> n
    con 1 -> one
    and %n, %one -> odd
    brt %odd, big(%n)
    br mid(%n)
.ebb mid(m)
    br end(%m)
.ebb big(b)
    con 10 -> ten
    add %b, %ten -> c
    lt %b, %ten -> small
    brt %small, big(%c)
    br end(%c)
.ebb end(e)
    sys 0, %e
"
        )
    };
    check(&src(4), 4);
    check(&src(5), 25);
}

#[test]
fn bri_goes_where_the_value_says() {
    let src = |n: u32| {
        format!(
            ".func main(0) -> 0
    con {n} -> n
    con 40 -> far
    con &one -> a
    con &two -> b
    pick %n, %a, %b -> to
    bri %to
.ebb one(0)
    con 1 -> r
    br end(%r)
.ebb two(0)
    con 2 -> r
    br end(%r)
.ebb end(r)
    add %r, %far -> s
    sys 0, %s
"
        )
    };
    check(&src(1), 41);
    check(&src(0), 42);
}

#[test]
fn a_frame_is_the_functions_own() {
    // The third argument of sum() is on the stack. It calls itself, so each
    // call has to find its own local variable and its own argument.
    let src = "
.func sum(n, a) -> 1
    frame 32 -> sp, old
    load %old, 0, 8, zero, 3 -> c
    store %sp, 16, 8, %n
    con 1 -> one
    brf %n, done
    sub %n, %one -> m
    add %c, %one -> d
    store %sp, 0, 8, %d
    call sum, %a, %m -> rest
    load %sp, 16, 8, zero, 3 -> k
    mul %k, %c -> p
    add %p, %rest -> r
    retn %r
.ebb done(0)
    retn %a
.func main(0) -> 0
    frame 16 -> sp
    con 1 -> one
    store %sp, 0, 8, %one
    con 4 -> n
    con 9 -> a
    call sum, %a, %n -> r
    con 0x1000 -> cell
    load %cell, 0, 8, zero, 3 -> now
    sub %sp, %now -> same
    add %r, %same -> s
    sys 0, %s
";
    // 4*1 + 3*2 + 2*3 + 1*4 + 9
    check(&format!("{STACK}{src}"), 29);
}

/// More values at the same time than the scratchpad has room for.
fn many(n: usize) -> String {
    let made = lines(n, |i| format!("add %x, %k{} -> v{i}", i % 3));
    let used = lines(n, |i| format!("sub %v{}, %s{i} -> s{}", n - 1 - i, i + 1));
    format!(
        ".func f(x) -> 1
    con 1 -> k0
    con 2 -> k1
    con 3 -> k2
{made}    con 0 -> s0
{used}    retn %s{n}
.func main(0) -> 0
    con 5 -> x
    call f, %x -> r
    con 100 -> c
    add %r, %c -> s
    sys 0, %s
"
    )
}

#[test]
fn values_wait_in_memory_if_there_is_no_other_place() {
    // v0 - (v1 - (v2 - ...)): 6 7 8 6 7 8 ...
    let want = |n: i32| (0..n).rev().fold(0, |s, i| 6 + i % 3 - s);
    let turned = |n: i32| (0..n).fold(0, |s, i| 6 + (n - 1 - i) % 3 - s);
    assert_eq!(want(4), turned(4));
    for n in [30, 100, 300] {
        check(&format!("{STACK}{}", many(n)), 100 + turned(n as i32));
    }
    let error = |src: &str| specialize(src, Member::default()).err().unwrap();
    let e = error(&many(100));
    assert!(
        e.contains("in `f`: more values") && e.contains("__sp"),
        "{e}"
    );
    let e = error(&format!(
        "{STACK}{}",
        many(100).replace("con 0 -> s0", "isnar %x -> s0")
    ));
    assert!(e.contains("memory cannot hold a None or a NaR"), "{e}");
}

#[test]
fn so_can_those_that_a_loop_hands_on() {
    // each time around, every value goes to the place of the next one
    let n = 80;
    let src = format!(
        "{STACK}.func main(0) -> 0
    con 7 -> count
    con 1 -> one
    add %count, %one -> v0
{}    br loop(%count, {})
.ebb loop(i, {})
    con 1 -> one
    sub %i, %one -> j
    brt %j, loop(%j, {})
    con 0 -> s0
{}    con 255 -> mask
    and %s{n}, %mask -> r
    sys 0, %r
",
        lines(n - 1, |i| format!("add %v{i}, %one -> v{}", i + 1)),
        list(n, |i| format!("%v{i}")),
        list(n, |i| format!("p{i}")),
        list(n, |i| format!("%p{}", (i + 1) % n)),
        lines(n, |i| format!(
            "add %s{i}, %s{i} -> d{i}\n    xor %d{i}, %p{i} -> s{}",
            i + 1
        )),
    );
    let sum = (0..n as u64).fold(0u64, |s, i| s << 1 ^ (8 + (i + 6) % n as u64));
    check(&src, (sum & 255) as i32);
}

#[test]
fn loads_and_stores_of_the_same_place_keep_their_order() {
    check(
        ".data 0x1000
    .u64 3
.func main(0) -> 0
    con 0x1000 -> p
    load %p, 0, 8, zero, 3 -> a
    add %a, %a -> x
    store %p, 0, 8, %x
    load %p, 0, 8, zero, 3 -> b
    con 100 -> c
    store %p, 0, 8, %c
    mul %a, %b -> y
    div %c, %y, 4 -> z
    load %p, 0, 1, zero, 3 -> d
    add %d, %z -> r
    sys 0, %r
",
        105,
    );
}

#[test]
fn an_argument_that_nobody_reads_still_has_its_place() {
    check(
        ".func f(a, unused) -> 1
    mul %a, %a -> c
    con 1 -> one
    sub %a, %one -> b
    brt %b, f(%b, %c)
    retn %a
.func main(0) -> 0
    con 3 -> x
    call f, %x, %x -> r
    sys 0, %r
",
        1,
    );
}

#[test]
fn names_belong_to_a_file_and_labels_to_a_function() {
    let file = |main: &str, n: i32, more: &str| {
        format!(
            ".local helper
.func {main}(0) -> 1
    con {n} -> n
    call helper, %n -> a
{more}    retn %a
.func helper(n) -> 1
    con &big -> to
    brf %n, small
    bri %to
.ebb big(0)
    con {n} -> k
    add %n, %k -> r
    retn %r
.ebb small(0)
    retn %n
"
        )
    };
    let a = file("main", 1, "    call other -> b\n    add %a, %b -> a\n");
    check_linked(&[&a, &file("other", 10, "")], 22);
    // also if a function has the name of a label, or of one that mspec makes
    check(
        ".func main(0) -> 0
    con 1 -> one
    brt %one, b
    br c
.ebb b(0)
    brf %one, c
    sys 0, %one
.ebb c(0)
    halt
.func b(0)
    halt
.func main_to_c(0)
    halt
",
        1,
    );
}

#[test]
fn the_library_uses_what_the_program_defines() {
    let main = ".func main(0) -> 1\n    call g -> x\n    retn %x\n";
    let library = returns("f", 1) + ".func g(0) -> 1\n    call f -> x\n    retn %x\n";
    check_linked(&[main, "", &library], 1);
    check_linked(&[main, &returns("f", 2), &library], 2);
}

#[test]
fn a_weak_definition_is_a_spare() {
    // @g is 0 if there is no g
    let main = ".weak f
.weak g
.func main(0) -> 1
    con @g -> g
    call f -> x
    add %x, %g -> x
    retn %x
";
    let strong = returns("f", 2);
    let weak = format!(".weak f\n{}", returns("f", 1));
    let with = |f: &str| format!("{main}{f}");
    check_linked(&[main, &weak], 1);
    check_linked(&[&with(&strong), &weak], 2);
    check_linked(&[&with(&weak), &strong], 2);
    check_linked(&[&with(&weak), &weak], 1);
    // the library's is not better than the program's
    check_linked(&[&with(&weak), "", &strong], 1);
    check_linked(&[main, "", &weak, &strong], 2);
}

#[test]
fn an_alias_is_one_more_name() {
    let main = "
.init second 200
.init last
.init first 101
.func main(0) -> 1
    con @x -> p
    load %p, 0, 8, zero, 3 -> x
    call h -> y
    add %x, %y -> x
    retn %x
";
    let init = |name: &str, op: &str, n: i32| {
        format!(
            ".func {name}(0) -> 0
    con @x -> p
    load %p, 0, 8, zero, 3 -> a
    con {n} -> n
    {op} %a, %n -> a
    store %p, 0, 8, %a
    retn
"
        )
    };
    let more = init("last", "mul", 3) + &init("first", "add", 1) + &init("second", "mul", 3);
    let other = ".init third 150
.local real
.alias g real
.alias h g
.data @x 8
    .zero 8
"
    .to_string()
        + &returns("real", 5)
        + &init("third", "add", 4);
    // ((0 + 1) + 4) * 3 * 3 + 5
    check_linked(&[&format!("{main}{more}"), &other], 50);
    // it stands for what is in its own file
    let main = returns("f", 3)
        + ".func main(0) -> 1\n    call f -> x\n    call g -> y\n    sub %y, %x -> x\n    retn %x\n";
    let library = format!(".alias g f\n{}", returns("f", 10));
    check_linked(&[&main, "", &library], 7);
}

#[test]
fn an_offset_is_a_number() {
    let at = |to: &str, want| {
        let main = ".func main(0) -> 1
    con TO -> x
    con @d -> d
    sub %x, %d -> x
    retn %x
.data @d 8
    .u64 7
";
        check_linked(&[&main.replace("TO", to), ""], want);
    };
    at("@d+16", 16);
    at("@d+0x10", 16);
    at("@d-3", 253);
}

/// Loops that hand on a lot of values, in any order: here the belt, the
/// scratchpad and memory all have to be right on both ways into the loop, and
/// on the ways out of its middle.
#[test]
fn random_loops() {
    // the last six hardly fit on the shortest belt
    std::thread::scope(|s| {
        for seed in (1..=10).chain([49, 57, 125, 146, 161, 212]) {
            s.spawn(move || random_loop(seed));
        }
    });
}

fn random_loop(seed: u64) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut pick = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 20) as usize % n
    };
    let n = 1 + pick(if seed == 1 { 90 } else { 20 });
    let rounds = 1 + pick(5) as u64;
    // `now` has the values, `body` how the loop makes more of them
    let mut now: Vec<u64> = (0..n).map(|_| pick(1000) as u64).collect();
    let start = lines(n, |i| {
        format!("con {} -> c{i}\n    or %c{i}, %c{i} -> a{i}", now[i])
    });
    let ops = 1 + pick(20);
    let mut body: Vec<(&str, usize, usize)> = Vec::new();
    for i in 0..ops {
        // "out": leaves the loop with `y` if the last three bits of `x` are 0
        let ops = [
            "add", "sub", "xor", "mul", "out", "call", "load", "pick", "remu",
        ];
        let op = ops[pick(if seed < 100 { 5 } else { 9 })];
        body.push((op, pick(n + i), pick(n + i)));
    }
    let on: Vec<usize> = (0..n).map(|_| pick(n + ops)).collect();
    let mut out = None;
    for round in 0..rounds {
        for &(op, x, y) in &body {
            let (x, y) = (now[x], now[y]);
            if op == "out" && x & 7 == 0 {
                out = out.or(Some(y));
            }
            now.push(match op {
                "out" => x & 7,
                "add" => x.wrapping_add(y),
                "sub" => x.wrapping_sub(y),
                "xor" => x ^ y,
                "call" => 9,
                "load" => 0x4000,
                "pick" => [y, x][(x != 0) as usize],
                "remu" => x % (y | 1),
                _ => x.wrapping_mul(y),
            });
        }
        if round + 1 < rounds {
            now = on.iter().map(|&i| now[i]).collect();
        }
    }
    let hash = now.iter().fold(0, |h: u64, &x| h.wrapping_mul(31) ^ x);
    let hash = out.unwrap_or(hash);
    let src = format!(
        "{STACK}.func nine(0) -> 1
    con 9 -> x
    retn %x
.func main(0) -> 0
{start}    con {rounds} -> count
    br loop({}, %count)
.ebb loop({}, i)
{}    con 1 -> one
    sub %i, %one -> j
    brt %j, loop({}, %j)
    con 31 -> k
    con 0 -> h0
{}    con 127 -> mask
    and %h{}, %mask -> r
    sys 0, %r
{}",
        list(n, |i| format!("%a{i}")),
        list(n, |i| format!("v{i}")),
        lines(ops, |i| {
            let ((op, x, y), r) = (body[i], n + i);
            match op {
                "out" => format!(
                    "con 7 -> k{i}\n    and %v{x}, %k{i} -> v{r}\n    brf %v{r}, out{i}(%v{y})"
                ),
                "call" => format!("call nine -> v{r}"),
                "load" => format!("con 0x1000 -> k{i}\n    load %k{i}, 0, 8, zero, 3 -> v{r}"),
                "pick" => format!("pick %v{x}, %v{x}, %v{y} -> v{r}"),
                "remu" => format!(
                    "con 1 -> k{i}\n    or %v{y}, %k{i} -> d{i}\n    remu %v{x}, %d{i}, 4 -> v{r}"
                ),
                _ => format!("{op} %v{x}, %v{y} -> v{r}"),
            }
        }),
        list(n, |i| format!("%v{}", on[i])),
        lines(n + ops, |i| format!(
            "mul %h{i}, %k -> g{i}\n    xor %g{i}, %v{i} -> h{}",
            i + 1
        )),
        n + ops,
        (0..ops)
            .filter(|&i| body[i].0 == "out")
            .map(|i| format!(
                ".ebb out{i}(p)\n    con 127 -> mask\n    and %p, %mask -> r\n    sys 0, %r\n"
            ))
            .collect::<String>(),
    );
    check(&src, (hash & 127) as i32);
}
