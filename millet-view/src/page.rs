//! `mview --web`: a run as one HTML page, for people who want to see how a
//! processor works. The page (`page.html`) does all the drawing. This only puts
//! the data into it: the program, msim's trace, and, if there is one, what the
//! hardware did in every clock (`+clocks` in `hw/sim/trace.sv`).
//!
//! The page knows no machine of its own. How many slots, belt positions, cache
//! lines or pipeline stages it draws comes from the `{"machine":...}` lines at
//! the top of the two traces.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::Arc;

use millet_core::isa::{Op, Slot};
use millet_core::{Image, Tag};

use crate::{Rec, listing, ops_at, render_op};

const PAGE: &str = include_str!("page.html");
/// Above this a JavaScript number is not exact any more.
const EXACT: u64 = 1 << 53;

/// The program's text, and where each operation is in it.
pub struct Source {
    pub lines: Vec<String>,
    /// The line each bundle starts on.
    pub at: Vec<usize>,
    /// By bundle and slot: the line, and the names the results were given.
    pub ops: Vec<[Option<(usize, Vec<String>)>; 4]>,
}

impl Source {
    pub fn of_text(text: &str) -> Result<Source, String> {
        let a = millet_asm::assemble(text, &millet_core::Config::default())
            .map_err(|_| "the source does not assemble".to_string())?;
        let op = |o: &Option<millet_asm::asm::SrcOp>| {
            o.as_ref().map(|o| (o.line - 1, o.results.clone()))
        };
        Ok(Source {
            lines: text.lines().map(String::from).collect(),
            at: a.bundles.iter().map(|b| b.line - 1).collect(),
            ops: a.bundles.iter().map(|b| b.ops.each_ref().map(op)).collect(),
        })
    }

    /// An assembled image has no source: use the disassembly.
    pub fn of_image(img: &Image) -> Source {
        let (lines, first) = listing(img);
        let ops = (0..img.bundles.len()).map(|b| {
            let mut at = [const { None }; 4];
            for (n, (slot, _)) in ops_at(img, b).iter().enumerate() {
                at[slot.index()] = Some((first[b] + n, Vec::new()));
            }
            at
        });
        Source {
            ops: ops.collect(),
            at: first.clone(),
            lines: lines.into_iter().map(|l| l.2).collect(),
        }
    }
}

/// A JSON string that is also safe inside a `<script>`.
fn quote(s: &str) -> String {
    let mut q = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' | '<' | '\u{2028}' | '\u{2029}' => q += &format!("\\u{:04x}", c as u32),
            c if (c as u32) < 0x20 => q += &format!("\\u{:04x}", c as u32),
            c => q.push(c),
        }
    }
    q + "\""
}

fn num(v: u64) -> String {
    match v < EXACT {
        true => v.to_string(),
        false => format!("\"{v}\""),
    }
}

fn list<T>(items: impl IntoIterator<Item = T>, f: impl Fn(T) -> String) -> String {
    format!(
        "[{}]",
        items.into_iter().map(f).collect::<Vec<_>>().join(",")
    )
}

fn tag(t: Tag) -> u8 {
    match t {
        Tag::Val => 0,
        Tag::None => 1,
        Tag::Nar => 2,
    }
}

/// How the 32 bits of an operation are divided: name, highest bit, width. The
/// same positions as in `isa::encode`, which the test below holds it to.
fn fields(op: &Op) -> Vec<(&'static str, u8, u8)> {
    let args = |n: usize, first: u8| {
        let name = ["first value", "second value", "third value"];
        (0..n).map(move |i| (name[i], first - 4 * i as u8, 4))
    };
    let mut f = vec![("operation", 31, 8)];
    match op {
        Op::Nop | Op::NoneVal | Op::Halt => {}
        Op::Alu { .. } => f.extend([("left", 23, 4), ("right", 19, 4)]),
        Op::Div { .. } => f.extend([("left", 23, 4), ("right", 19, 4), ("lands after", 15, 6)]),
        Op::Pick { .. } => f.extend([("condition", 23, 4), ("if true", 19, 4), ("if not", 15, 4)]),
        Op::Con { .. } => f.push(("the number", 23, 24)),
        Op::IsNar { .. } | Op::IsNone { .. } => f.push(("value", 23, 4)),
        Op::Retire { .. } => f.push(("how many", 23, 4)),
        Op::Load { .. } => f.extend([
            ("address", 23, 4),
            ("lands after", 19, 6),
            ("size", 13, 2),
            ("signed", 11, 1),
            ("offset", 10, 11),
        ]),
        Op::Store { .. } => f.extend([
            ("address", 23, 4),
            ("value", 19, 4),
            ("size", 15, 2),
            ("offset", 13, 13),
        ]),
        Op::Spill { .. } => f.extend([("scratch slot", 23, 6), ("value", 17, 4)]),
        Op::Fill { .. } => f.push(("scratch slot", 23, 6)),
        Op::Br { .. } => f.extend([("condition", 23, 4), ("target", 19, 20)]),
        Op::BrI { .. } => f.push(("target", 23, 4)),
        Op::Call { args: a, .. } => {
            f.push(("how many", 23, 2));
            f.extend(args(a.len(), 21));
            f.push(("function", 9, 10));
        }
        Op::CallI { args: a, .. } => {
            f.extend([("how many", 23, 2), ("results", 21, 2)]);
            f.extend(args(a.len(), 19));
            f.push(("function", 7, 4));
        }
        Op::Retn { res } => {
            f.push(("how many", 23, 2));
            f.extend(args(res.len(), 21));
        }
        Op::Rescue(_) => f.push(("which to keep", 23, 16)),
        Op::Sys(_) => f.push(("service", 23, 8)),
    }
    f
}

/// The same for the word of slot M if it has the list of a branch.
fn list_fields(n: usize) -> Vec<(String, u8, u8)> {
    let to = (0..n).map(|i| (format!("new b{i}"), 27 - 4 * i as u8, 4));
    let first = [("is a list".into(), 31, 1), ("how many".into(), 30, 3)];
    first.into_iter().chain(to).collect()
}

/// Everything the page has to know about one operation, the one in `slot`.
fn op_json(
    img: &Image,
    words: &[u32; 4],
    slot: Slot,
    op: &Op,
    src: &Option<(usize, Vec<String>)>,
) -> String {
    let word = words[slot.index()];
    let text = render_op(img, op);
    let mut j = format!(
        "{{\"m\":{},\"t\":{},\"w\":{word},\"p\":{},\"r\":{},\"f\":{}",
        quote(text.split_whitespace().next().unwrap_or("")),
        quote(&text),
        // the phase of the bundle it runs in
        match op {
            o if o.is_const() => 0,
            o if o.is_writer() => 2,
            _ => 1,
        },
        list(op.belt_reads(), |r| r.to_string()),
        list(fields(op), |(n, hi, w)| format!("[\"{n}\",{hi},{w}]")),
    );
    let mut put = |k: &str, v: String| j += &format!(",\"{k}\":{v}");
    if let Some((line, names)) = src {
        put("l", line.to_string());
        if !names.is_empty() {
            put("n", list(names, |n| quote(n)));
        }
    }
    if let Some(l) = op.latency() {
        put("d", l.to_string());
    }
    match op {
        Op::Con { imm } => put("i", imm.to_string()),
        Op::Load { offset, width, .. } | Op::Store { offset, width, .. } => {
            put("o", offset.to_string());
            put("b", width.to_string());
        }
        Op::Spill { slot, .. } | Op::Fill { slot } => put("s", slot.to_string()),
        Op::Br { target, .. } => {
            if let Some(e) = img.ebbs.get(*target as usize) {
                put("g", e.bundle.to_string());
                put("to", quote(&img.ebb_label(*target as usize)));
            }
        }
        Op::Call { target, .. } => put("to", quote(&img.func_label(*target as usize))),
        Op::Rescue(m) => put(
            "keep",
            list((0..16).filter(|i| m >> i & 1 != 0), |p| p.to_string()),
        ),
        Op::Sys(c) => put("c", c.to_string()),
        Op::Retire { n } => put("i", n.to_string()),
        _ => {}
    }
    let l = op.list();
    if !l.is_empty() {
        put("keep", list(l, |p| p.to_string()));
        put("lw", words[Slot::M.index()].to_string());
        let f = |(n, hi, w)| format!("[\"{n}\",{hi},{w}]");
        put("lf", list(list_fields(l.len()), f));
    }
    j + "}"
}

/// One bundle that ran: when, frame, bundle, live, NaRs, Nones, the live part of
/// the belt before it, what dropped, what was stored and spilled, what is still
/// to land, what was printed.
fn rec_json(r: &Rec) -> String {
    let top = 16 - r.live_in.leading_zeros() as usize;
    format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        r.cycle,
        r.frame,
        r.bundle,
        r.live_in,
        r.tags_in.0,
        r.tags_in.1,
        list(&r.belt_in[..top], |v| num(*v)),
        list(&r.drops, |(v, s, age, t)| format!(
            "[{},{},{age},{}]",
            num(*v),
            s.index(),
            tag(*t)
        )),
        list(&r.mem, |(a, w, v)| format!("[{},{w},{}]", num(*a), num(*v))),
        list(&r.scr, |(s, v, t)| format!("[{s},{},{}]", num(*v), tag(*t))),
        list(&r.flight, |(i, s, n)| format!("[{i},{},{n}]", s.index())),
        quote(&r.out),
    )
}

/// The whole page. `machine` is msim's `{"machine":...}` line, `clocks` the
/// hardware's trace: without it the page counts bundles and has no pipeline.
pub fn html(
    title: &str,
    stop: &str,
    img: &Image,
    src: &Source,
    machine: &str,
    recs: &[Rec],
    clocks: &str,
) -> Result<String, String> {
    if machine.contains('<') || clocks.contains('<') {
        return Err("that is not a trace".into());
    }
    let bundles = list(0..img.bundles.len(), |b| {
        let ops = ops_at(img, b);
        list(Slot::ALL, |s| match ops.iter().find(|o| o.0 == s) {
            Some((_, op)) => op_json(img, &img.bundles[b], s, op, &src.ops[b][s.index()]),
            None => "0".into(),
        })
    });
    let data = format!(
        "{{\"title\":{},\"stop\":{},\"msim\":{machine},\n\"src\":{},\n\"at\":{},\n\"bundles\":{bundles},\n\"ebbs\":{},\n\"funcs\":{},\n\"data\":{},\n\"recs\":[\n{}\n]}}",
        quote(title),
        quote(stop),
        list(&src.lines, |l| quote(l)),
        list(&src.at, |l| l.to_string()),
        list(0..img.ebbs.len(), |i| {
            let e = &img.ebbs[i];
            format!("[{},{},{}]", e.bundle, e.arity, quote(&img.ebb_label(i)))
        }),
        list(0..img.funcs.len(), |i| {
            let f = &img.funcs[i];
            let at = img.ebbs[f.ebb as usize].bundle;
            format!(
                "[{at},{},{},{}]",
                f.arity,
                f.nres,
                quote(&img.func_label(i))
            )
        }),
        list(&img.data, |d| {
            let hex: String = d.bytes.iter().map(|b| format!("{b:02x}")).collect();
            format!("[{},\"{hex}\"]", num(d.addr))
        }),
        recs.iter().map(rec_json).collect::<Vec<_>>().join(",\n"),
    );
    let (head, rest) = PAGE.split_once("/*DATA*/").ok_or("page.html has no DATA")?;
    let (mid, tail) = rest
        .split_once("/*CLOCKS*/")
        .ok_or("page.html has no CLOCKS")?;
    Ok([head, &data, mid, clocks, tail].concat())
}

/// Serves the page to this computer only, opens it in a browser if there is one,
/// and stays until Ctrl-C.
pub fn show(page: String) -> Result<(), String> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("127.0.0.1: {e}"))?;
    let url = format!("http://{}/", l.local_addr().map_err(|e| e.to_string())?);
    eprintln!("{url}  (Ctrl-C stops it)");
    browse(&url);
    serve(l, page);
    Ok(())
}

/// Not finding a browser is no error: the address is on the screen.
fn browse(url: &str) {
    let has = |v| std::env::var_os(v).is_some_and(|s| !s.is_empty());
    let mut c = match std::env::var_os("BROWSER").filter(|b| !b.is_empty()) {
        Some(b) => Command::new(b),
        None if cfg!(target_os = "macos") => Command::new("open"),
        // without a screen xdg-open looks for a browser that runs in the terminal
        None if has("DISPLAY") || has("WAYLAND_DISPLAY") => Command::new("xdg-open"),
        None => return,
    };
    // Ctrl-C is for mview, not for a browser that it started
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let _ = c
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// A thread for each connection: browsers also open some that they do not use yet.
fn serve(l: TcpListener, page: String) {
    let page = Arc::new(page);
    for s in l.incoming().flatten() {
        let page = page.clone();
        std::thread::spawn(move || answer(s, &page));
    }
}

fn answer(mut s: TcpStream, page: &str) -> std::io::Result<()> {
    let mut head = BufReader::new(s.try_clone()?).take(1 << 16).lines();
    let first = head.next().unwrap_or(Ok(String::new()))?;
    // the rest is of no interest, but closing before it is read would cut off the answer
    for l in head {
        if l?.is_empty() {
            break;
        }
    }
    let (status, body) = match first.starts_with("GET / ") {
        true => ("200 OK", page),
        false => ("404 Not Found", ""),
    };
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{J, parse_json};
    use millet_core::isa::decode;

    /// The field an operand is said to be in is the one that holds it: nothing
    /// outside the fields matters, and every field does.
    #[test]
    fn fields_cover_every_bit_that_means_something() {
        for opcode in 0..=0x3fu32 {
            for ones in [0x0032_1c20, 0x0092_4c60, 0x00ff_ffff, 0x0041_0800u32] {
                let word = opcode << 24 | ones;
                // clear what no field has until it decodes
                let Some((w, op)) = (0..=24)
                    .map(|n| opcode << 24 | ones & !((1u32 << n) - 1))
                    .find_map(|w| decode(w).ok().map(|op| (w, op)))
                else {
                    continue;
                };
                let mask = fields(&op).iter().fold(0u32, |m, (_, hi, n)| {
                    let bits = ((1u64 << n) - 1) as u32;
                    assert_eq!(m & bits << (hi + 1 - n), 0, "{op:?}: fields overlap");
                    m | bits << (hi + 1 - n)
                });
                assert_eq!(w & !mask, 0, "{op:?} {word:#x}: a bit outside its fields");
            }
        }
        for n in 1..=millet_core::MAX_LIST {
            let list: Vec<u8> = (15 - n as u8..15).collect();
            let mut word = millet_core::isa::encode_list(&list).unwrap();
            let want = [1, n as u32]
                .into_iter()
                .chain(list.iter().map(|p| *p as u32));
            for ((name, hi, bits), want) in list_fields(n).into_iter().zip(want) {
                let low = hi + 1 - bits;
                assert_eq!(word >> low & ((1 << bits) - 1), want, "{name} of {n}");
                word &= !(want << low);
            }
            assert_eq!(word, 0, "a list of {n}: a bit outside its fields");
        }
    }

    #[test]
    fn the_page_is_served_also_while_another_connection_says_nothing() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(|| serve(l, "<p>\u{e9}".into()));
        let _quiet = TcpStream::connect(at).unwrap();
        let get = |path: &str| {
            let mut s = TcpStream::connect(at).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut all = String::new();
            s.read_to_string(&mut all).unwrap();
            all
        };
        let page = get("/");
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
        assert!(page.contains("Content-Length: 5\r\n"), "{page}");
        assert!(page.ends_with("\r\n\r\n<p>\u{e9}"), "{page}");
        assert!(get("/favicon.ico").starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn the_page_carries_the_run_and_the_machine_it_ran_on() {
        let text = std::fs::read_to_string("../examples/arraysum.mil").unwrap();
        let img = millet_asm::load("../examples/arraysum.mil").unwrap();
        let opts = millet_sim::Options {
            trace_json: true,
            ..Default::default()
        };
        let log = String::from_utf8(millet_sim::run_capture(&img, opts).log).unwrap();
        let (recs, errs) = crate::parse_trace(&log);
        assert!(errs.is_empty(), "{errs:?}");
        let machine = crate::machine_line(&log).expect("msim says what it is");
        for src in [Source::of_text(&text).unwrap(), Source::of_image(&img)] {
            let page = html("a </script> title", "exit", &img, &src, machine, &recs, "").unwrap();
            assert!(!page.contains("a </script>"));
            let from = page.find("{\"title\"").unwrap();
            let data = &page[from..from + page[from..].find("</script>").unwrap()];
            let j = parse_json(data).expect("the data is JSON");
            assert_eq!(j.at("recs").arr().len(), recs.len());
            assert_eq!(j.at("bundles").arr().len(), img.bundles.len());
            assert_eq!(j.at("msim").at("machine").at("belt"), &J::Num(16));
            assert_eq!(j.at("msim").at("machine").at("slots").arr().len(), 4);
        }
        assert_eq!(num(u64::MAX), "\"18446744073709551615\"");
    }
}
