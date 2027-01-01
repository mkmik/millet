//! `msim` — the Millet simulator.

use std::io::Write;
use std::process::ExitCode;

use millet_core::Config;
use millet_sim::clock::Memory;
use millet_sim::{Machine, Options, Stop};

const USAGE: &str = "\
msim — Millet simulator

usage:
  msim [options] <image.mimg | source.mil>

options:
  --trace              per-bundle belt state, drops and memory effects (stderr)
  --trace-json         same, machine-readable, one JSON object per line (stderr)
  --stats              what the run did: bundles, ops per clock, an estimate of the
                       clocks on the FPGA core and where they went (stderr)
  --cache <size[,ways[,line]]>
                       --stats with a data cache in front of a slow memory, and
                       how often it missed; 32k is the board's: 32k,4,64
  --mem-latency <n>    clocks a miss takes (default 25). Without --cache every
                       load and store takes that long
  --ilp                how many bundles the same work needs on wider members (stderr)
  --max-bundles <n>    stop after n bundles (default 100000000, 0 = unlimited)
  -h, --help           this message
";

/// Room for 200,000 calls, touched only as far as they go.
const STACK: usize = 1 << 30;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut path = None;
    let mut opts = Options {
        max_bundles: 100_000_000,
        ..Default::default()
    };
    let mut stats = false;
    let mut ilp = false;
    let mut cache = None;
    let mut latency = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--trace" => opts.trace = true,
            "--trace-json" => opts.trace_json = true,
            "--stats" => stats = true,
            "--ilp" => {
                ilp = true;
                opts.ilp = true;
            }
            "--cache" => {
                i += 1;
                cache = args.get(i).and_then(|v| parse_cache(v));
                if cache.is_none() {
                    eprintln!("msim: --cache needs size[,ways[,line]], like 32k or 16k,1,64");
                    return ExitCode::from(2);
                }
            }
            "--mem-latency" => {
                i += 1;
                latency = args.get(i).and_then(|v| v.parse::<u32>().ok());
                if latency.is_none() {
                    eprintln!("msim: --mem-latency needs a number of clocks");
                    return ExitCode::from(2);
                }
            }
            "--max-bundles" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse().ok()) {
                    Some(n) => opts.max_bundles = n,
                    None => {
                        eprintln!("msim: --max-bundles needs a number");
                        return ExitCode::from(2);
                    }
                }
            }
            a if a.starts_with('-') && a.len() > 1 => {
                eprintln!("msim: unknown option `{a}`\n{USAGE}");
                return ExitCode::from(2);
            }
            a => path = Some(a.to_string()),
        }
        i += 1;
    }

    let Some(path) = path else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };

    if cache.is_some() || latency.is_some() {
        stats = true;
        let mut m = cache.unwrap_or(Memory {
            size: 0,
            ..Memory::default()
        });
        m.latency = latency.map_or(m.latency, u64::from);
        if let Err(e) = m.check() {
            eprintln!("msim: --cache: {e}");
            return ExitCode::from(2);
        }
        opts.mem = Some(m);
    }

    let img = match millet_asm::load(&path) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };

    let run = || {
        let mut out = std::io::stdout();
        let mut log = std::io::stderr();
        let mut m = Machine::new(&img, Config::default(), opts, &mut out, &mut log);
        let stop = m.run();
        (
            stop,
            m.stats.clone(),
            std::mem::take(&mut m.ilp_ops),
            m.pc(),
        )
    };
    // A call in the program is a call in the simulator, so the deepest one
    // allowed needs far more stack than the main thread has.
    let (stop, s, ops, pc) = std::thread::scope(|t| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(t, run)
            .expect("no memory for the simulator's stack")
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    });
    let _ = std::io::stdout().flush();

    if stats {
        eprint!("{}", s.report());
    }

    if ilp {
        eprint!("{}", millet_sim::ilp::report(&ops, s.bundles));
    }

    match stop {
        Stop::Exit(c) => ExitCode::from(c as u8),
        Stop::Halt => {
            eprintln!("msim: halted");
            ExitCode::from(3)
        }
        Stop::Fault(m) => {
            eprintln!("msim: fault in bundle {pc}: {m}");
            ExitCode::from(70)
        }
    }
}

/// `size[,ways[,line]]`, with `k` and `m` for the powers of 1024.
fn parse_cache(s: &str) -> Option<Memory> {
    let num = |s: &str| {
        let (digits, unit) = match s.strip_suffix(['k', 'K']) {
            Some(d) => (d, 1 << 10),
            None => match s.strip_suffix(['m', 'M']) {
                Some(d) => (d, 1 << 20),
                None => (s, 1),
            },
        };
        digits.parse::<u64>().ok()?.checked_mul(unit)
    };
    let mut parts = s.split(',');
    let mut m = Memory {
        size: num(parts.next()?).filter(|&n| n != 0)?,
        ..Memory::default()
    };
    if let Some(p) = parts.next() {
        m.ways = num(p)?;
    }
    if let Some(p) = parts.next() {
        m.line = num(p)?;
    }
    parts.next().is_none().then_some(m)
}
