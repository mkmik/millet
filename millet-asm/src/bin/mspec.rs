//! `mspec` — the specializer: member-independent source (`.gm`) to `.mil` for
//! one member of the family. See `millet_asm::spec`.

use std::process::ExitCode;

use millet_asm::spec::{self, Member};
use millet_core::Config;

const USAGE: &str =
    "usage: mspec [--member ALU,MEM,BELT] <source.gm>    .mil on stdout (default 2,1,16)
       mspec --table <ebb> <source.gm>                 bundles of one EBB on a range of members";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [src] => run(src, Member::default()),
        ["--member", m, src] => match m
            .split(',')
            .map(str::parse)
            .collect::<Result<Vec<usize>, _>>()
        {
            Ok(v) if v.len() == 3 && v.iter().all(|&x| x > 0) && v[2] > 3 => run(
                src,
                Member {
                    alu: v[0],
                    mem: v[1],
                    belt: v[2],
                },
            ),
            _ => Err(format!(
                "--member wants ALU,MEM,BELT, and a belt of at least 4, found `{m}`"
            )),
        },
        ["--table", ebb, src] => read(src)
            .and_then(|s| spec::table(&s, ebb))
            .map(|t| print!("{t}")),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mspec: {e}");
            ExitCode::from(1)
        }
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

/// Prints the `.mil`; where the assembler implements the member, also checks
/// that it assembles.
fn run(path: &str, m: Member) -> Result<(), String> {
    let s = spec::specialize(&read(path)?, m).map_err(|e| format!("{path}: {e}"))?;
    print!("{}", s.text);
    if (m.alu, m.mem) != (2, 1) || m.belt > Config::default().belt {
        return Ok(());
    }
    let cfg = Config {
        belt: m.belt,
        ..Config::default()
    };
    // the assembler's warnings are for people who write the code by hand
    let Err(e) = millet_asm::assemble(&s.text, &cfg) else {
        return Ok(());
    };
    for d in e.diags.iter().filter(|d| !d.warning) {
        eprintln!("{}", d.render(&format!("{path} (specialized)")));
    }
    Err("the specialized code does not assemble".into())
}
