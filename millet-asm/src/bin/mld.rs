//! `mld` — the linker: `.gm` files to one `.gm` program for `mspec`. See
//! `millet_asm::link`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut paths: Vec<String> = std::env::args().skip(1).collect();
    let library = paths.iter().position(|p| p == "-l");
    if let Some(l) = library {
        paths.remove(l);
    }
    let library = library.unwrap_or(paths.len());
    if library == 0 {
        eprintln!("usage: mld <file.gm>... [-l <library.gm>...]    the program on stdout");
        return ExitCode::from(2);
    }
    let read = |p: String| match std::fs::read_to_string(&p) {
        Ok(s) => Ok((p, s)),
        Err(e) => Err(format!("{p}: {e}")),
    };
    let files: Result<Vec<_>, String> = paths.into_iter().map(read).collect();
    match files.and_then(|f| millet_asm::link::link(&f, library)) {
        Ok(s) => {
            print!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("mld: {e}");
            ExitCode::from(1)
        }
    }
}
