//! The linker: puts `.gm` files that name functions and data by symbols
//! together to one program. `mld` is its command line.
//!
//! It works on the text, so the output is `.gm`, too, and `mspec` goes on with
//! it. What it knows, on top of what `mspec` does:
//!
//! - `.data @name 8`: data at an address that the linker picks, a multiple of
//!   8. Without anything after it, all of it is zero: `.zero 100`.
//! - `@name`, `@name+16`: where that is, in a `con` or a `.u64`. For a function
//!   it is its index in the function table, which is what `calli` takes.
//! - `.def` is for all files: two cannot give the same name different values.
//! - `.local name`: other files do not see this one, and may have their own.
//! - `.weak name`: if another file defines this one, too, that one counts. If
//!   none does, its address is 0.
//! - `.alias name other`: one more name for something in this file.
//! - `.align name 2`: the address of this function is a multiple of 2.
//! - `.init name 101`: this function runs before `main`. Those with lower
//!   numbers run first, and those without one last.
//!
//! What `main` and those do not refer to, directly or not, is left out. If the
//! program defines something that the library has, too, its own one counts, also
//! for the rest of the library.
//!
//! The program gets this memory:
//!
//! | address  |                                                               |
//! |----------|---------------------------------------------------------------|
//! | `0x1000` | the stack pointer, `@__sp`                                    |
//! | `0x1008` | main's `argv`: an empty name and a null pointer               |
//! | `0x1018` | data                                                          |
//! | `@__heap` | what is free: the heap goes up, and the stack comes down     |

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::ops::RangeFrom;

use crate::asm::{parse_imm, parse_string, split_commas, split_first_word, strip_comment};

const SP: i64 = 0x1000;
const ARGV: i64 = 0x1008;
const DATA: i64 = 0x1018;
/// The board's block RAM ends here.
const RAM: i64 = 0x8000;
const PAGE: i64 = 0x1000;
/// Heap and stack of a program too big for that.
// ponytail: only msim has memory there. To run such a program on the board, put
// all of it into the DRAM, at 0x10000000.
const ARENA: i64 = 0x100000;
/// A `con` has 24 bits, one of them for the sign.
const FAR: i64 = 1 << 23;

/// A function, or data.
struct Object {
    name: String,
    file: usize,
    local: bool,
    weak: bool,
    is_func: bool,
    /// It is only another name for this.
    alias: Option<String>,
    /// Without the `.data` line.
    text: Vec<String>,
    align: i64,
    size: i64,
}

/// `files` are names and what is in there. From number `library` on they are the
/// library.
pub fn link(files: &[(String, String)], library: usize) -> Result<String, String> {
    let mut all: Vec<Object> = Vec::new();
    let mut inits: Vec<(i64, usize, String)> = Vec::new();
    let mut weak: HashSet<(usize, String)> = HashSet::new();
    let mut defs: HashMap<String, i64> = HashMap::from([("__sp".into(), SP)]);
    for (path, src) in files {
        for (i, line) in src.lines().enumerate() {
            define(line, &mut defs).map_err(|e| format!("{path}:{}: {e}", i + 1))?;
        }
    }
    for (file, (path, src)) in files.iter().enumerate() {
        read(file, src, &mut all, &mut inits, &mut weak, &defs)
            .map_err(|e| format!("{path}:{e}"))?;
    }
    inits.sort_by_key(|i| i.0);
    let mut roots: Vec<_> = inits.into_iter().map(|i| (i.1, i.2)).collect();

    // who sees what
    let mut seen: HashMap<(Option<usize>, &str), usize> = HashMap::new();
    for (i, o) in all.iter().enumerate() {
        let mut twice = seen.insert((Some(o.file), &o.name), i);
        if !o.local {
            let first = seen.entry((None, &o.name)).or_insert(i);
            let old = &all[*first];
            if *first != i && !o.weak && (o.file < library || old.file >= library) {
                if old.weak {
                    *first = i;
                } else if o.file < library {
                    twice = twice.or(Some(*first));
                }
            }
        }
        if let Some(j) = twice {
            let (a, b) = (&files[all[j].file].0, &files[o.file].0);
            return Err(format!("`{}` is defined in {a} and in {b}", o.name));
        }
    }
    let look = |file: usize, name: &str| {
        let own = seen.get(&(Some(file), name)).filter(|&&i| all[i].local);
        own.or_else(|| seen.get(&(None, name))).copied()
    };
    let find = |file: usize, name: &str| {
        let mut i = look(file, name)?;
        // an alias can lead to another one, but not back to itself
        for _ in &all {
            let Some(to) = &all[i].alias else {
                return Some(i);
            };
            i = *seen.get(&(Some(all[i].file), to))?;
        }
        None
    };

    // what the program needs
    let inits = roots.len();
    roots.push((0, "main".into()));
    let mut live = vec![false; all.len()];
    let mut missing: Vec<String> = Vec::new();
    let mut work = roots.clone();
    while let Some((file, name)) = work.pop() {
        match find(file, &name) {
            Some(i) if live[i] => {}
            Some(i) => {
                live[i] = true;
                for l in &all[i].text {
                    for r in refs(l, &defs) {
                        let to = find(all[i].file, r.name);
                        // functions are numbers, and have nothing inside
                        if r.plus
                            .is_none_or(|n| n != 0 && to.is_some_and(|t| all[t].is_func))
                        {
                            let what = &l[r.from..r.to];
                            return Err(format!("`{}` refers to `{what}`", all[i].name));
                        }
                        work.push((all[i].file, r.name.to_string()));
                    }
                }
            }
            None if name == "__heap" || name == "__sp" => {}
            None if weak.contains(&(file, name.clone())) => {}
            None => missing.push(name),
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(format!("nothing defines `{}`", missing.join("`, `")));
    }

    // Functions are numbered in the order they are written. `_start` is 0, so
    // that no other function's address is a null pointer.
    let mut used: HashSet<String> = HashSet::from(["_start".into()]);
    let mut label: Vec<String> = Vec::new();
    let (mut end, mut index) = (DATA, 1);
    let mut addr = vec![0; all.len()];
    for (i, o) in all.iter().enumerate() {
        let mut names = (1..).map(|n| match n {
            1 => o.name.clone(),
            _ => format!("{}.{n}", o.name),
        });
        // one that others see keeps its name
        let other = |&g: &usize| g != i;
        let taken = |n: &String| used.contains(n) || seen.get(&(None, n)).is_some_and(other);
        label.push(names.find(|n| !taken(n)).unwrap());
        if !live[i] {
            continue;
        }
        used.insert(label[i].clone());
        if o.is_func {
            addr[i] = round(index, o.align);
            index = addr[i] + 1;
        } else {
            addr[i] = round(end, o.align);
            end = addr[i] + o.size;
        }
    }
    let heap = round(end, 16);
    // what the largest function has on the stack
    let frames = all
        .iter()
        .zip(&live)
        .filter(|(o, live)| o.is_func && **live);
    let frames = frames.flat_map(|(o, _)| &o.text).filter_map(|l| {
        let n = strip_comment(l).trim().strip_prefix("frame ")?;
        parse_imm(n.split("->").next()?, &defs)
    });
    let frame = frames.max().unwrap_or(0);
    for (what, n) in [("data", heap), ("variables in one function", frame)] {
        if n >= FAR {
            return Err(format!(
                "the program has {n} bytes of {what}: only {FAR} have an address that a `con` can hold"
            ));
        }
    }
    let top = match heap + PAGE + frame <= RAM {
        true => RAM,
        false => round(heap + frame + ARENA, PAGE),
    };

    let mut known: Vec<String> = defs
        .iter()
        .map(|(n, v)| format!(".def {n} {v}\n"))
        .collect();
    known.sort();
    let known = known.concat();
    let mut out = format!(
        "; Linked by mld.\n\n.entry _start\n{known}\n\
         ; Memory up to {top:#x}: data, heap, stack. A byte in each page backs it.\n"
    );
    for a in (SP + PAGE..top).step_by(PAGE as usize) {
        let _ = writeln!(out, ".data {a:#x}\n    .u8 0");
    }
    // the first byte of the null pointer is the empty name
    let _ = writeln!(
        out,
        ".data {SP:#x} ; the stack pointer\n    .u64 {top:#x}\n\
         .data {ARGV:#x} ; argv\n    .u64 {:#x}\n    .u64 0",
        ARGV + 8
    );
    let print = |i: usize, out: &mut String| {
        let o = &all[i];
        for (k, l) in o.text.iter().enumerate() {
            let mut from = 0;
            if let Some(p) = l.find('(').filter(|_| o.is_func && k == 0) {
                *out += &format!(".func {}", label[i]);
                from = p;
            }
            for r in refs(l, &defs) {
                *out += &l[from..r.from];
                from = r.to;
                let plus = r.plus.unwrap();
                *out += &match find(o.file, r.name) {
                    None if r.name == "__sp" => (SP + plus).to_string(),
                    None if r.name == "__heap" => (heap + plus).to_string(),
                    None => plus.to_string(),
                    Some(i) if !all[i].is_func => (addr[i] + plus).to_string(),
                    Some(i) if !o.is_func => addr[i].to_string(),
                    Some(i) if r.is_call => label[i].clone(),
                    Some(i) => format!("@{}", label[i]),
                };
            }
            *out += &l[from..];
            out.push('\n');
        }
    };
    for (i, o) in all.iter().enumerate() {
        if live[i] && !o.is_func && !o.text.is_empty() {
            let _ = writeln!(out, ".data {} ; {}", addr[i], label[i]);
            print(i, &mut out);
        }
    }

    out += "\n.func _start(0) -> 0\n";
    for (file, name) in &roots[..inits] {
        let _ = writeln!(out, "    call {}", label[find(*file, name).unwrap()]);
    }
    let main = find(0, "main").unwrap();
    let head = strip_comment(&all[main].text[0]);
    let params = head.split_once('(').and_then(|x| x.1.split_once(')'));
    let params = params.map_or(0, |(p, _)| match parse_imm(p, &defs) {
        Some(n) => n as usize,
        None => split_commas(p).iter().filter(|s| !s.is_empty()).count(),
    });
    let args = [("argc", 1), ("argv", ARGV), ("envp", ARGV + 8)];
    for (name, v) in &args[..params.min(3)] {
        let _ = writeln!(out, "    con {v} -> {name}");
    }
    let _ = write!(out, "    call {}", label[main]);
    for (name, _) in args[..params.min(3)].iter().rev() {
        let _ = write!(out, ", %{name}");
    }
    let results = head
        .split_once("->")
        .and_then(|x| parse_imm(x.1.trim(), &defs));
    out += match results {
        Some(0) => "\n    con 0 -> status\n",
        _ => " -> status\n",
    };
    out += "    sys 0, %status\n";
    let mut index = 1;
    for (i, o) in all.iter().enumerate() {
        if live[i] && o.is_func {
            for n in index..addr[i] {
                let _ = writeln!(out, "\n.func $no.{n}(0) -> 0\n    halt");
            }
            index = addr[i] + 1;
            out.push('\n');
            print(i, &mut out);
        }
    }
    Ok(out)
}

fn round(n: i64, to: i64) -> i64 {
    (n + to - 1) / to * to
}

fn read(
    file: usize,
    src: &str,
    all: &mut Vec<Object>,
    inits: &mut Vec<(i64, usize, String)>,
    weak: &mut HashSet<(usize, String)>,
    defs: &HashMap<String, i64>,
) -> Result<(), String> {
    let first = all.len();
    let mut locals: HashSet<&str> = HashSet::new();
    let mut aligns: HashMap<&str, i64> = HashMap::new();
    for (i, raw) in src.lines().enumerate() {
        let err = |e: String| format!("{}: {e}", i + 1);
        let code = strip_comment(raw).trim();
        let (word, rest) = split_first_word(code);
        let rest = rest.trim();
        match word {
            ".local" => {
                locals.insert(rest);
            }
            ".def" => {} // see `define`
            ".align" => {
                let (name, n) = split_first_word(rest);
                aligns.insert(name, number(n, 1.., 1, defs).map_err(err)?);
            }
            ".weak" => {
                weak.insert((file, rest.into()));
            }
            ".init" => {
                let (name, order) = split_first_word(rest);
                let order = number(order, 0.., i64::MAX, defs).map_err(err)?;
                inits.push((order, file, name.into()));
            }
            ".func" | ".data" | ".alias" => {
                let is_func = word == ".func";
                let mut alias = None;
                let (name, align) = match rest.strip_prefix('@') {
                    _ if is_func => (rest.split('(').next().unwrap(), 1),
                    _ if word == ".alias" => {
                        let (name, to) = split_first_word(rest);
                        alias = Some(to.trim().to_string());
                        (name, 1)
                    }
                    Some(r) => {
                        let (name, n) = split_first_word(r);
                        (name, number(n, 1.., 1, defs).map_err(err)?)
                    }
                    None => return Err(err("the linker places the data: `.data @name 8`".into())),
                };
                all.push(Object {
                    name: name.trim().into(),
                    file,
                    local: false,
                    weak: false,
                    is_func,
                    alias,
                    text: if is_func {
                        vec![raw.into()]
                    } else {
                        Vec::new()
                    },
                    align,
                    size: 0,
                });
            }
            "" if all.len() == first => {}
            _ => {
                let Some(o) = all[first..].last_mut() else {
                    return Err(err(format!("`{word}` before the first `.func` or `.data`")));
                };
                if !o.is_func && !word.is_empty() {
                    o.size += size(word, rest, defs).map_err(err)?;
                }
                o.text.push(raw.into());
            }
        }
    }
    for o in &mut all[first..] {
        o.local = locals.contains(&*o.name);
        o.weak = weak.contains(&(file, o.name.clone()));
        o.align = *aligns.get(&*o.name).unwrap_or(&o.align);
        // memory is zero to begin with
        let ends = |l: &String| l.trim().is_empty() || l.trim().starts_with(".zero");
        while o.text.last().is_some_and(ends) {
            o.text.pop();
        }
    }
    Ok(())
}

/// `.def name 8`
fn define(line: &str, defs: &mut HashMap<String, i64>) -> Result<(), String> {
    if let (".def", rest) = split_first_word(strip_comment(line).trim()) {
        let (name, v) = split_first_word(rest.trim());
        let v = parse_imm(v, defs).ok_or("`.def` needs a number")?;
        if defs.insert(name.into(), v).is_some_and(|old| old != v) {
            return Err(format!("`{name}` has another value already"));
        }
    }
    Ok(())
}

/// The number at the end of a line, or `none` if there is nothing.
fn number(
    s: &str,
    can_be: RangeFrom<i64>,
    none: i64,
    defs: &HashMap<String, i64>,
) -> Result<i64, String> {
    match s.trim() {
        "" => Ok(none),
        s => {
            let n = parse_imm(s, defs).filter(|n| can_be.contains(n));
            n.ok_or(format!("`{s}` is not a number from {} on", can_be.start))
        }
    }
}

/// The bytes that a line of data takes.
fn size(word: &str, rest: &str, defs: &HashMap<String, i64>) -> Result<i64, String> {
    let n = |width: i64| Ok(split_commas(rest).len() as i64 * width);
    match word {
        ".u8" => n(1),
        ".u16" => n(2),
        ".u32" => n(4),
        ".u64" => n(8),
        ".ascii" => Ok(parse_string(rest)?.len() as i64),
        ".asciiz" => Ok(parse_string(rest)?.len() as i64 + 1),
        ".zero" => parse_imm(rest, defs).ok_or("`.zero` needs a number".into()),
        _ => Err(format!("`{word}` is not data")),
    }
}

/// Where a line names a symbol.
struct Ref<'a> {
    name: &'a str,
    /// Nothing if it is not a number.
    plus: Option<i64>,
    is_call: bool,
    from: usize,
    to: usize,
}

fn refs<'a>(line: &'a str, defs: &HashMap<String, i64>) -> Vec<Ref<'a>> {
    let code = strip_comment(line);
    let (word, rest) = split_first_word(code);
    let ends = |s: &str| {
        let part = |c: char| c.is_alphanumeric() || "_.$".contains(c);
        s.find(|c| !part(c)).unwrap_or(s.len())
    };
    let mut out = Vec::new();
    match word {
        "call" => {
            let from = code.len() - rest.trim_start().len();
            let to = from + ends(&code[from..]);
            out.push(Ref {
                name: &code[from..to],
                plus: Some(0),
                is_call: true,
                from,
                to,
            });
        }
        "con" | ".u64" => {
            let mut at = 0;
            while let Some(p) = code[at..].find('@') {
                let from = at + p;
                let name = from + 1..from + 1 + ends(&code[from + 1..]);
                at = name.end;
                let mut plus = Some(0);
                if code[at..].starts_with(['+', '-']) {
                    let n = 1 + ends(&code[at + 1..]);
                    let by = &code[at..at + n];
                    plus = parse_imm(by.trim_start_matches('+'), defs);
                    at += n;
                }
                out.push(Ref {
                    name: &code[name],
                    plus,
                    is_call: false,
                    from,
                    to: at,
                });
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::link;

    fn run(files: &[&str]) -> Result<Vec<u8>, String> {
        let files: Vec<(String, String)> = files
            .iter()
            .enumerate()
            .map(|(i, s)| (format!("{i}.gm"), s.to_string()))
            .collect();
        let gm = link(&files, 2)?;
        let mil = crate::spec::specialize(&gm, Default::default())?.text;
        let cfg = millet_core::Config::default();
        let a = crate::assemble(&mil, &cfg).map_err(|e| format!("{:?}\n{mil}", e.diags))?;
        Ok(a.image.data.iter().flat_map(|d| d.bytes.clone()).collect())
    }

    const MAIN: &str = "
.local text
.data @text 1
    .ascii \"one;\"      ; not a comment
.data @table 8
    .u64 @text+1, @f
.data @spare 8
    .u64 @nowhere
.init before 0
.func before(0) -> 0
    retn
.func main(argc, argv) -> 1
    con @table -> t
    load %t, 8, 8, zero, 3 -> g
    calli %g -> x
    call f -> y
    add %x, %y -> z
    retn %z
";
    const OTHER: &str = "
.local text
.data @text 8
    .zero 3
.func f(0) -> 1
    con @text -> t
    retn %t
.func unused(0) -> 1
    call nowhere -> x
    retn %x
";

    #[test]
    fn two_files_make_a_program() {
        let bytes = run(&[MAIN, OTHER]).unwrap();
        // `table` has the address of the first `text` + 1, and f is the third
        // function after `_start`
        let has = |bytes: Vec<u8>, f: u64| {
            let table = [0x1019u64.to_le_bytes(), f.to_le_bytes()].concat();
            assert!(bytes.windows(16).any(|w| w == table), "{bytes:?}");
        };
        has(bytes, 3);
        has(run(&[MAIN, &format!(".align f 8{OTHER}")]).unwrap(), 8);
    }

    #[test]
    fn what_does_not_fit_together() {
        assert!(run(&[MAIN]).unwrap_err().contains("nothing defines `f`"));
        assert!(
            run(&[OTHER, OTHER, MAIN])
                .unwrap_err()
                .contains("`f` is defined in")
        );
        let to = |what: &str| {
            let main =
                ".func main(0) -> 1\n    con WHAT -> x\n    retn %x\n.data @d 8\n    .u8 1\n";
            run(&[&main.replace("WHAT", what)]).err()
        };
        assert_eq!(to("@d+0x10"), None);
        for what in ["@d+1x", "@main+8"] {
            let e = format!("`main` refers to `{what}`");
            assert_eq!(to(what), Some(e));
        }
    }

    #[test]
    fn main_can_have_no_result() {
        let main = |more: &str| run(&[&format!(".func main(0) -> {more}\n")]).map(|_| ());
        main("0 ; no more\n    retn").unwrap();
        main("1\n    con 3 -> x\n    retn %x").unwrap();
    }

    #[test]
    fn too_much_data() {
        let main = |n: i64, frame: i64| {
            let main = format!(".func main(0) -> 1\n    frame {frame} -> sp, old\n    con @d -> x");
            run(&[&format!("{main}\n    retn %x\n.data @d 8\n    .zero {n}\n")]).map(|_| ())
        };
        main(8_000_000, 8_000_000).unwrap();
        assert!(main(9_000_000, 0).unwrap_err().contains("bytes of data"));
        assert!(main(0, 9_000_000).unwrap_err().contains("in one function"));
    }

    #[test]
    fn a_def_is_for_all_files() {
        let main = ".func main(2) -> 1\n    con @d+SIZE -> x\n    con N -> n\n    add %x, %n -> x\n    retn %x\n";
        let other = |n: i32| {
            format!(
                ".func unused(0) -> 1\n.def N {n}\n    halt\n.data @d SIZE\n    .zero SIZE\n.def SIZE 8\n"
            )
        };
        run(&[main, &other(3)]).unwrap();
        let e = run(&[main, &other(3), &other(4)]).unwrap_err();
        assert!(e.contains("2.gm:2: `N` has another value"), "{e}");
        let e = run(&[main, &other(3).replace("@d SIZE", "@d SIZES")]).unwrap_err();
        assert_eq!(e, "1.gm:4: `SIZES` is not a number from 1 on");
    }

    #[test]
    fn a_program_can_have_its_own_version() {
        let f = |files: &[&str]| run(files).unwrap().len();
        let library = OTHER
            .replace("nowhere", "unused")
            .replace(".zero 3", ".zero 99");
        assert_eq!(f(&[MAIN, OTHER, &library]), f(&[MAIN, OTHER]));
    }
}
