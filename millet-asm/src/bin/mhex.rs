//! `mhex` — lay a Millet image out as `$readmemh` files for the RTL core in
//! `hw/`. The limits below must match the parameters of `hw/rtl/millet_core.v`.

use std::fmt::Write as _;
use std::process::ExitCode;

const CODE_MAX: usize = 1 << 10; // CODE_AW
const EBB_MAX: usize = 1 << 10; // EBB_AW
const FUNC_MAX: usize = 1 << 10; // FUNC_AW
const MEM_BYTES: usize = 1 << 15; // MEM_AW
const PAGE: usize = 4096;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [src, dir] = args.as_slice() else {
        eprintln!("usage: mhex <image.mimg | source.mil> <outdir>");
        return ExitCode::from(2);
    };
    match run(src, dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mhex: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(src: &str, dir: &str) -> Result<(), String> {
    let img = millet_asm::load(src)?;
    for (what, n, max) in [
        ("bundles", img.bundles.len(), CODE_MAX),
        ("EBBs", img.ebbs.len(), EBB_MAX),
        ("functions", img.funcs.len(), FUNC_MAX),
    ] {
        if n > max {
            return Err(format!("{n} {what}, the hardware holds {max}"));
        }
    }
    let entry = &img.funcs[img.entry as usize];
    if entry.arity != 0 {
        return Err("entry function must take 0 arguments".into());
    }
    let fbundle = |f: &millet_core::FuncEntry| img.ebbs[f.ebb as usize].bundle;

    // code.hex: {2'b0, ebb_entry, arity[4:0], F, M, A1, A0} — 136 bits.
    let mut code = String::new();
    for (i, b) in img.bundles.iter().enumerate() {
        let meta = match img.ebb_at(i as u32) {
            Some(e) => 0x20 | img.ebbs[e].arity as u32,
            None => 0,
        };
        writeln!(
            code,
            "{meta:02x}{:08x}{:08x}{:08x}{:08x}",
            b[3], b[2], b[1], b[0]
        )
        .unwrap();
    }
    let mut ebb = String::new();
    for e in &img.ebbs {
        writeln!(ebb, "{:08x}", (e.arity as u32) << 16 | e.bundle).unwrap();
    }
    let mut func = String::new();
    for f in &img.funcs {
        let w = (f.nres as u32) << 20 | (f.arity as u32) << 16 | fbundle(f);
        writeln!(func, "{w:08x}").unwrap();
    }
    let cfg = format!(
        "{:08x}\n{:08x}\n{:08x}\n{:08x}\n",
        img.bundles.len(),
        img.ebbs.len(),
        img.funcs.len(),
        fbundle(entry)
    );

    // The simulator backs a page when a .data section touches it; the
    // hardware keeps one bit per page of its memory window.
    let mut mem = vec![0u8; MEM_BYTES];
    let mut backed = [false; MEM_BYTES / PAGE];
    for d in &img.data {
        let end = (d.addr as usize).saturating_add(d.bytes.len());
        if end > MEM_BYTES {
            return Err(format!(
                ".data at {:#x} lies outside the hardware's {MEM_BYTES:#x}-byte memory",
                d.addr
            ));
        }
        mem[d.addr as usize..end].copy_from_slice(&d.bytes);
        backed[d.addr as usize / PAGE..end.div_ceil(PAGE)].fill(true);
    }
    let mem: String = mem.iter().map(|b| format!("{b:02x}\n")).collect();
    let pages: String = backed.iter().map(|&b| format!("{}\n", b as u8)).collect();

    std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    let abs = std::fs::canonicalize(dir).map_err(|e| format!("{dir}: {e}"))?;
    let mut vh = String::new();
    for (name, body) in [
        ("code", &code),
        ("ebb", &ebb),
        ("func", &func),
        ("cfg", &cfg),
        ("mem", &mem),
        ("pages", &pages),
    ] {
        let p = abs.join(format!("{name}.hex"));
        std::fs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))?;
        writeln!(
            vh,
            "`define {}_HEX \"{}\"",
            name.to_uppercase(),
            p.display()
        )
        .unwrap();
    }
    std::fs::write(abs.join("prog.vh"), vh).map_err(|e| e.to_string())
}
