//! What `mspec` makes of a program does what the program says, on every member
//! that `msim` can run. The unit tests in `millet_asm::spec` are about how good
//! the code is.

use millet_asm::spec::{Member, specialize};
use millet_core::Config;
use millet_sim::{Options, Stop, run_capture};

/// The program ends with `sys 0, %x`, and `x` has to be `want`.
fn check(src: &str, want: i32) {
    for belt in [16, 12, 9] {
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
        let r = run_capture(&a.image, Options::default());
        let ok = matches!(r.stop, Stop::Exit(c) if c == want);
        assert!(ok, "belt {belt}: {:?}, not {want}\n{}", r.stop, mil.text);
    }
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
    let e = specialize(&many(100), Member::default()).err().unwrap();
    assert!(
        e.contains("in `f`: more values") && e.contains("__sp"),
        "{e}"
    );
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

/// Loops that hand on a lot of values, in any order: here the belt, the
/// scratchpad and memory all have to be right on both ways into the loop.
#[test]
fn random_loops() {
    for seed in 1..=10 {
        random_loop(seed);
    }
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
        let op = ["add", "sub", "xor", "mul"][pick(4)];
        body.push((op, pick(n + i), pick(n + i)));
    }
    let on: Vec<usize> = (0..n).map(|_| pick(n + ops)).collect();
    for round in 0..rounds {
        for &(op, x, y) in &body {
            let (x, y) = (now[x], now[y]);
            now.push(match op {
                "add" => x.wrapping_add(y),
                "sub" => x.wrapping_sub(y),
                "xor" => x ^ y,
                _ => x.wrapping_mul(y),
            });
        }
        if round + 1 < rounds {
            now = on.iter().map(|&i| now[i]).collect();
        }
    }
    let hash = now.iter().fold(0, |h: u64, &x| h.wrapping_mul(31) ^ x);
    let src = format!(
        "{STACK}.func main(0) -> 0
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
",
        list(n, |i| format!("%a{i}")),
        list(n, |i| format!("v{i}")),
        lines(ops, |i| format!(
            "{} %v{}, %v{} -> v{}",
            body[i].0,
            body[i].1,
            body[i].2,
            n + i
        )),
        list(n, |i| format!("%v{}", on[i])),
        lines(n + ops, |i| format!(
            "mul %h{i}, %k -> g{i}\n    xor %g{i}, %v{i} -> h{}",
            i + 1
        )),
        n + ops,
    );
    check(&src, (hash & 127) as i32);
}
