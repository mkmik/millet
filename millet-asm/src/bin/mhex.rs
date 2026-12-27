//! `mhex` — lay a Millet image out for the hardware in `hw/`: the
//! `$readmemh` files the core preloads, and `prog.rsp`, the packets that load
//! the program through the board's monitor, one per line. See `board.rs`.
//! `--low` is for the simulated core that has its DRAM at address 0.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let low = args.first().is_some_and(|a| a == "--low");
    args.drain(..low as usize);
    let [src, dir] = args.as_slice() else {
        eprintln!("usage: mhex [--low] <image.mimg | source.mil> <outdir>");
        return ExitCode::from(2);
    };
    match run(src, dir, low) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mhex: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(src: &str, dir: &str, low: bool) -> Result<(), String> {
    let l = millet_asm::board::layout(&millet_asm::load(src)?, low)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    let abs = std::fs::canonicalize(dir).map_err(|e| format!("{dir}: {e}"))?;
    for (name, body) in &l.hex {
        let p = abs.join(format!("{name}.hex"));
        std::fs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(abs.join("prog.rsp"), l.rsp).map_err(|e| e.to_string())
}
