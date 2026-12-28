//! End-to-end: assemble every example, run it, check what it produced.
//!
//! Also the check that `docs/src/contributing.md` describes — the assembler's statically
//! predicted belt liveness for each bundle against what the simulator
//! actually had live when it executed that bundle.

use std::path::PathBuf;

use millet_asm::asm;
use millet_core::Config;
use millet_sim::clock::Memory;
use millet_sim::{Machine, Options, Stop, ilp, run_capture};

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("examples")
}

struct Outcome {
    stop: Stop,
    out: String,
}

fn run(name: &str) -> Outcome {
    let src = std::fs::read_to_string(examples_dir().join(format!("{name}.mil")))
        .unwrap_or_else(|e| panic!("{name}.mil: {e}"));
    let cfg = Config::default();
    let a = match asm::assemble(&src, &cfg) {
        Ok(a) => a,
        Err(e) => {
            let msgs: Vec<String> = e.diags.iter().map(|d| d.render(name)).collect();
            panic!("{name}.mil failed to assemble:\n{}", msgs.join("\n"));
        }
    };
    assert!(
        a.diags.is_empty(),
        "{name}.mil assembled with warnings:\n{}",
        a.diags
            .iter()
            .map(|d| d.render(name))
            .collect::<Vec<_>>()
            .join("\n")
    );

    let r = run_capture(
        &a.image,
        Options {
            max_bundles: 50_000_000,
            ..Default::default()
        },
    );

    // Differential: predicted liveness vs. actual, for every executed bundle.
    for p in &r.points {
        assert_eq!(
            a.prediction.live[p.bundle], p.live,
            "{name}.mil: bundle {} entered with live mask {:#06x}, assembler predicted {:#06x}",
            p.bundle, p.live, a.prediction.live[p.bundle]
        );
    }

    Outcome {
        stop: r.stop,
        out: String::from_utf8_lossy(&r.out).into_owned(),
    }
}

fn expect_exit(name: &str, code: i32) -> String {
    let o = run(name);
    assert_eq!(o.stop, Stop::Exit(code), "{name}.mil exit status");
    o.out
}

#[test]
fn hello_writes_a_string() {
    assert_eq!(expect_exit("hello", 0), "hello, millet\n");
}

#[test]
fn unrolled_sum_with_four_loads_in_flight() {
    expect_exit("sum_unrolled", 10);
}

#[test]
fn a_division_behind_a_sum() {
    expect_exit("latency", 241);
}

#[test]
fn loads_that_land_behind_a_call() {
    expect_exit("miss", 96);
}

#[test]
fn scratchpad_round_trip_and_mul_latency() {
    expect_exit("scratch", 91);
}

#[test]
fn pick_is_a_conditional_move() {
    expect_exit("pick", 91);
}

#[test]
fn strlen_loop() {
    expect_exit("strlen", 13);
}

#[test]
fn arraysum_lists_what_its_loop_carries() {
    expect_exit("arraysum", 150);
}

#[test]
fn memcpy_defers_its_load_four_bundles() {
    assert_eq!(
        expect_exit("memcpy", 0),
        "millet: copied across a back edge\n"
    );
}

#[test]
fn memcpy_pipelined_starts_a_byte_before_the_last_has_landed() {
    assert_eq!(
        expect_exit("memcpy_pipelined", 0),
        "millet: a new byte every two bundles\n"
    );
}

#[test]
fn recursive_fib_20() {
    assert_eq!(expect_exit("fib", 0), "6765\n");
}

#[test]
fn ackermann_2_3() {
    expect_exit("ackermann", 9);
}

#[test]
fn divmod_returns_two_results() {
    expect_exit("divmod", 142);
}

/// 42 only if the speculative load's NaR died in the `pick` and the None
/// suppressed the store; a plain zero there would come back as 0.
#[test]
fn speculation_survives_a_null_dereference() {
    expect_exit("speculate", 42);
}

#[test]
fn dispatch_computes_its_targets() {
    expect_exit("dispatch", 13);
}

#[test]
fn mandelbrot_four_pixels_at_a_time() {
    assert_eq!(
        expect_exit("ilp/mandel", 0),
        include_str!("../../examples/ilp/mandel.expected")
    );
}

#[test]
fn life_two_rows_at_a_time() {
    assert_eq!(
        expect_exit("ilp/life", 0),
        include_str!("../../examples/ilp/life.expected")
    );
}

/// The clocks the Verilog core takes for these are in `docs/src/inside/size.md`; the
/// estimate has to stay close to them. `fib` calls so deep that the core has to save
/// registers, which the estimate leaves out.
#[test]
fn estimated_clocks_are_close_to_the_hardware() {
    for (name, hw, most_off) in [
        ("fib", 127_169, 0.08),
        ("ilp/life", 43_246, 0.01),
        ("ilp/mandel", 591_102, 0.01),
    ] {
        let img = millet_asm::load(examples_dir().join(format!("{name}.mil")).to_str().unwrap());
        let r = run_capture(&img.unwrap(), Options::default());
        let off = r.stats.clocks as f64 / hw as f64 - 1.0;
        assert!(
            off.abs() < most_off,
            "{name}: {} clocks, {hw} in hardware",
            r.stats.clocks
        );
        assert_eq!(
            r.stats.clocks,
            r.stats.bundles + r.stats.stalls.iter().sum::<u64>()
        );
    }
}

/// A memory that takes time changes the clocks and nothing else.
#[test]
fn a_cache_changes_only_the_clocks() {
    let path = examples_dir().join("ilp/life.mil");
    let img = millet_asm::load(path.to_str().unwrap()).unwrap();
    let run = |mem| {
        run_capture(
            &img,
            Options {
                mem,
                ..Default::default()
            },
        )
    };
    let (fast, slow) = (run(None), run(Some(Memory::default())));
    assert_eq!(fast.out, slow.out);
    assert_eq!(fast.stats.bundles, slow.stats.bundles);
    assert!(fast.stats.clocks < slow.stats.clocks);
    let (_, c) = slow.stats.cache.unwrap();
    assert!(c.load_misses + c.store_misses > 0 && c.load_misses < c.loads);
}

/// The kernels are written once, member-independent, in `.gm`; the `.mil`
/// beside each is what `mspec` makes of it for the member everything else
/// implements.
#[test]
fn the_kernels_are_specialized_from_their_gm() {
    for name in ["mandel", "life"] {
        let dir = examples_dir().join("ilp");
        let gm = std::fs::read_to_string(dir.join(format!("{name}.gm"))).unwrap();
        let mil = std::fs::read_to_string(dir.join(format!("{name}.mil"))).unwrap();
        let s = millet_asm::spec::specialize(&gm, Default::default()).unwrap();
        assert!(
            s.text == mil,
            "examples/ilp/{name}.mil is stale: mspec examples/ilp/{name}.gm > examples/ilp/{name}.mil"
        );
    }
}

/// How long a belt `msim --ilp` says that a program needs: with its spills, and
/// with none.
#[test]
fn the_limit_study_knows_every_value_on_the_belt() {
    let reach = |body: &str| {
        let src =
            format!(".member alu=2 mem=1 flow=1 belt=16 scratch=64\n.func main(0) -> 0\n{body}\n");
        let a = millet_asm::assemble(&src, &Config::default()).unwrap();
        let (mut out, mut log) = (Vec::new(), Vec::new());
        let opts = Options {
            ilp: true,
            ..Options::default()
        };
        let mut m = Machine::new(&a.image, Config::default(), opts, &mut out, &mut log);
        assert!(matches!(m.run(), Stop::Exit(_)), "{src}");
        let ops = &m.ilp_ops;
        [true, false].map(|spills| {
            let w = ilp::Width {
                alu: 2,
                mem: 1,
                spills,
            };
            ilp::schedule(ops, &ilp::visits(ops), w).reach
        })
    };
    // a value from before the block is read again after a `rescue` moved it
    let entry = "a0 con 1\n a1 con 2\n f br b\n\n.ebb b(2)\n
        f rescue 2\n\n f sys 5\n\n f rescue 2\n\n f sys 0";
    assert_eq!(reach(entry), [2, 2]);
    // the older one of the two results of a call
    let call = "f call two\n\n f sys 5\n\n f rescue 4\n\n f sys 0\n
        .func two(0) -> 2\n a0 con 3\n a1 con 4\n f retn b1, b0";
    assert_eq!(reach(call), [3, 3]);
    // two values that wait in the scratchpad while three others drop
    let spills = "f sys 5\n\n m spill s0, b0\n f sys 5\n\n m spill s1, b0\n f rescue 0\n
        f sys 5\n\n f sys 5\n\n f sys 5\n\n m fill s0\n\n m fill s1\n\n a0 nop\n\n a0 nop\n
        f br end, b0, b1\n\n.ebb end(2)\n a0 sub b0, b1\n f sys 0";
    assert_eq!(reach(spills), [2, 5]);
}
