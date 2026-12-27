//! An image laid out for the hardware in `hw/`: the `$readmemh` files the
//! core preloads (the testbench's program, or the bitstream's monitor,
//! `hw/mon.mil`), and the GDB remote-protocol packets that load the program
//! through the monitor over the serial port. The limits and addresses below
//! must match `hw/rtl/millet_core.v`.

use millet_core::{FuncEntry, Image};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const CODE_MAX: usize = 1 << 10; // CODE_AW
const EBB_MAX: usize = 1 << 10; // EBB_AW
const FUNC_MAX: usize = 1 << 10; // FUNC_AW
const MEM_BYTES: usize = 1 << 15; // MEM_AW
const PAGE: usize = 4096;
const DRAM: u64 = 1 << 28; // where the DRAM starts, and how big it is
const LOW_CODE_MAX: usize = 1 << 11; // CODE_AW of the core with its DRAM at 0

pub struct Layout {
    /// Each `$readmemh` file: its name without `.hex`, and its contents.
    pub hex: [(&'static str, String); 9],
    /// Packets, one per line: free all of RAM, write the program where the
    /// monitor's address map puts it, run it.
    pub rsp: String,
}

/// `low`: for the core that has its DRAM at 0, no block RAM for data, and room
/// for more bundles (`LOW=1` in `hw/sim/tb_core.sv`). No monitor loads that one.
pub fn layout(img: &Image, low: bool) -> Result<Layout, String> {
    let (code_max, dram_at) = if low {
        (LOW_CODE_MAX, 0)
    } else {
        (CODE_MAX, DRAM)
    };
    for (what, n, max) in [
        ("bundles", img.bundles.len(), code_max),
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
    let fbundle = |f: &FuncEntry| img.ebbs[f.ebb as usize].bundle;

    // code.hex: {F, M, A1, A0}
    let mut code = String::new();
    for b in &img.bundles {
        writeln!(code, "{:08x}{:08x}{:08x}{:08x}", b[3], b[2], b[1], b[0]).unwrap();
    }
    // link.hex: what the core's fetch needs to know about a bundle before it
    // has decoded it, one word each (hw/rtl/millet_core.v says which bits)
    let linkw: Vec<u32> = (0..img.bundles.len()).map(|i| link(img, i)).collect();
    let ebbw: Vec<u32> = img
        .ebbs
        .iter()
        .map(|e| (e.arity as u32) << 16 | e.bundle)
        .collect();
    let funcw: Vec<u32> = img
        .funcs
        .iter()
        .map(|f| (f.nres as u32) << 20 | (f.arity as u32) << 16 | fbundle(f))
        .collect();
    let hex = |ws: &[u32]| ws.iter().map(|w| format!("{w:08x}\n")).collect::<String>();
    let (link, ebb, func) = (hex(&linkw), hex(&ebbw), hex(&funcw));
    let cfgw = [
        img.bundles.len() as u16,
        img.ebbs.len() as u16,
        img.funcs.len() as u16,
        fbundle(entry) as u16,
    ];
    let cfg: String = cfgw.iter().map(|w| format!("{w:04x}\n")).collect();

    // The simulator backs a page when a .data section touches it; the
    // hardware keeps one bit per page of its memory window.
    let mut mem = vec![0u8; MEM_BYTES];
    let mut backed = [false; MEM_BYTES / PAGE];
    let mut dram: BTreeMap<u64, Vec<u8>> = BTreeMap::new(); // whole pages, by number
    for d in img.data.iter().filter(|d| !d.bytes.is_empty()) {
        let len = d.bytes.len() as u64;
        if d.addr >= dram_at && d.addr.saturating_add(len) <= dram_at + DRAM {
            for (a, &b) in (d.addr - dram_at..).zip(&d.bytes) {
                let page = dram.entry(a / PAGE as u64).or_insert_with(|| vec![0; PAGE]);
                page[a as usize % PAGE] = b;
            }
            continue;
        }
        let end = (d.addr as usize).saturating_add(d.bytes.len());
        if end > MEM_BYTES {
            return Err(format!(
                ".data at {:#x} lies outside the hardware's memory: {MEM_BYTES:#x} bytes at 0, {DRAM:#x} at {DRAM:#x}",
                d.addr
            ));
        }
        mem[d.addr as usize..end].copy_from_slice(&d.bytes);
        backed[d.addr as usize / PAGE..end.div_ceil(PAGE)].fill(true);
    }
    let mem: String = mem.iter().map(|b| format!("{b:02x}\n")).collect();
    let pages: String = backed.iter().map(|&b| format!("{}\n", b as u8)).collect();

    // dram.hex: 16 bytes a word; dpages.hex: a bit per page, 32 to a word
    let (mut dramh, mut dbits) = (String::from("// DRAM\n"), BTreeMap::new());
    for (p, bytes) in &dram {
        writeln!(dramh, "@{:x}", p * PAGE as u64 / 16).unwrap();
        for w in bytes.chunks(16) {
            writeln!(dramh, "{:032x}", u128::from_le_bytes(w.try_into().unwrap())).unwrap();
        }
        *dbits.entry(p / 32).or_insert(0u32) |= 1 << (p % 32);
    }
    let mut dpages = String::from("// used DRAM pages\n");
    for (i, w) in dbits {
        writeln!(dpages, "@{i:x} {w:08x}").unwrap();
    }

    let le = |ws: &[u32]| ws.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let codeb = le(&img.bundles.concat());
    let cfgb: Vec<u8> = cfgw.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut rsp = packet("M50008,1:00");
    for d in &img.data {
        write_mem(&mut rsp, d.addr, &d.bytes);
    }
    write_mem(&mut rsp, 0x10000, &codeb);
    write_mem(&mut rsp, 0x20000, &le(&linkw));
    write_mem(&mut rsp, 0x30000, &le(&ebbw));
    write_mem(&mut rsp, 0x40000, &le(&funcw));
    write_mem(&mut rsp, 0x50000, &cfgb);
    rsp += &packet("c");

    Ok(Layout {
        hex: [
            ("code", code),
            ("link", link),
            ("ebb", ebb),
            ("func", func),
            ("cfg", cfg),
            ("mem", mem),
            ("pages", pages),
            ("dram", dramh),
            ("dpages", dpages),
        ],
        rsp,
    })
}

/// A bundle's link word: 0x20 | arity if an EBB starts there, and where its
/// direct branch or call goes (bits 16-31), what is wrong with that (bits
/// 6-7: 1 no such target, 2 argument count) and the callee's result count
/// (bits 8-9).
fn link(img: &Image, i: usize) -> u32 {
    let start = img
        .ebb_at(i as u32)
        .map_or(0, |e| 0x20 | img.ebbs[e].arity as u32);
    let f = img.bundles[i][3];
    let to = match f >> 24 {
        0x30..=0x32 => (img.ebbs.get(f as usize & 0xf_ffff)).map(|e| e.bundle << 16),
        0x33 => (img.funcs.get(f as usize & 0x3ff)).map(|c| {
            let args_wrong = (f >> 22 & 3) != c.arity as u32;
            img.ebbs[c.ebb as usize].bundle << 16 | (c.nres as u32) << 8 | (args_wrong as u32) << 7
        }),
        _ => Some(0),
    };
    start | to.unwrap_or(1 << 6)
}

/// One GDB remote-protocol packet, and a newline after it.
pub fn packet(body: &str) -> String {
    let sum = body.bytes().fold(0u8, |a, b| a.wrapping_add(b));
    format!("${body}#{sum:02x}\n")
}

/// `M` packets that write `bytes` at `addr`, 256 bytes to a packet.
fn write_mem(out: &mut String, addr: u64, bytes: &[u8]) {
    for (i, chunk) in bytes.chunks(256).enumerate() {
        let hex: String = chunk.iter().map(|b| format!("{b:02x}")).collect();
        let a = addr + 256 * i as u64;
        *out += &packet(&format!("M{a:x},{:x}:{hex}", chunk.len()));
    }
}
