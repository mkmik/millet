//! A proto specializer: member-independent source in, bundles for one member
//! of the family out. `mspec` is its command line.
//!
//! On the Mill, compilers do not write code for one machine. They write a
//! member-independent form, and a specializer schedules it for the member it
//! will run on. This is the smallest version of that for Millet.
//!
//! The input (`.gm`) is `.mil` without what depends on the member: no slot
//! tags, no bundles, no `nop`s, no belt positions, no `rescue`. Each EBB is a
//! list of ops, one per line, that read values as `%name`. Two things that
//! `.mil` leaves to belt positions are written out: `sys` lists the values it
//! reads, b0 first (`sys 1, %fd, %buf, %len`), and an edge into an EBB that
//! takes values needs a `conform` before it, which says which ones go. That
//! is checked, except for `bri`, whose target is known only at run time.
//! Everything outside EBBs passes through unchanged, and the output starts
//! with the `.member` line of the member it was made for. A `.gm` file has
//! none of its own.
//!
//! For a member (ALU slots, memory slots, belt length) each op is placed as
//! early as its operands, a free slot and these rules allow:
//! - an ALU op or a load goes in a later bundle than its operands land in, or
//!   the same one if they are constants; a store, a spill and a flow op go in
//!   the same one (the phases of a bundle, PRD §5.3);
//! - a flow op (branch, call, `sys`, `conform`, `retn`) waits until all ops
//!   before it have retired, so nothing is in flight across an edge (PRD §4),
//!   and the ops after it go in later bundles;
//! - a load waits a bundle after the last store, a fill after the last spill
//!   to its slot, and a `call` or `sys` after the last store;
//! - an EBB that falls through ends once its last op has retired.
//!
//! That is done twice, with the ops in the order they are written, and with
//! those between two flow ops in the order that finishes first if the belt is
//! long enough. The one that takes fewer bundles in the end is the output.
//!
//! After placing the ops it looks for a read whose value has fallen off the
//! belt, adds an op that brings the value back, and places everything again: a
//! `con` is issued again, a value that is in a scratchpad slot already is
//! filled from there, and anything else is spilled to a slot its function does
//! not use and filled before the read. The values a `sys` reads are copied to
//! the front of the belt just before it.
//!
//! On a short belt, or a wide member with a belt of 16, every value it brings
//! back can push another one off. Then it gives up with an error; writing the
//! ops in another order often helps.
//!
//! ponytail: the reordering does not look at the belt, so on a wide member it
//! often loses to the written order; a real specializer weighs the two for each
//! op.

use std::collections::{HashMap, HashSet};

use millet_core::{AluOp, Config, MAX_ARGS, Op};

use crate::asm::{parse_imm, split_commas, split_first_word, strip_comment};

/// One member of the family: ALU slots, memory slots, belt positions. There
/// is always one flow slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    pub alu: usize,
    pub mem: usize,
    pub belt: usize,
}

impl Default for Member {
    /// The member the assembler, the simulator and the FPGA core implement.
    fn default() -> Self {
        Member {
            alu: 2,
            mem: 1,
            belt: Config::default().belt,
        }
    }
}

pub struct Specialized {
    /// The `.mil` text.
    pub text: String,
    /// Each EBB's name and length in bundles, in source order.
    pub ebbs: Vec<(String, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    A,
    M,
    F,
}

#[derive(Clone, Debug, PartialEq)]
enum Arg {
    Val(usize),
    Lit(String),
}

#[derive(Clone, Debug)]
struct GOp {
    mnem: String,
    args: Vec<Arg>,
    /// Values it drops, in drop order, named or not.
    res: Vec<usize>,
    class: Class,
    lat: usize,
    /// What a `sys` reads, b0 first.
    sys: Vec<usize>,
    /// Waits until everything before it has retired.
    fence: bool,
    /// Copies a `sys` operand to the front of the belt.
    copy: bool,
    /// Nothing runs after it in this EBB.
    ends: bool,
    /// The scratchpad slot of a `spill` or `fill`.
    slot: Option<usize>,
    comment: String,
    /// Comment lines written above it.
    pre: Vec<String>,
    line: usize,
}

impl GOp {
    fn new(mnem: &str, args: Vec<Arg>, class: Class, lat: usize, line: usize) -> GOp {
        GOp {
            mnem: mnem.into(),
            args,
            res: Vec::new(),
            class,
            lat,
            sys: Vec::new(),
            fence: class == Class::F,
            copy: false,
            ends: matches!(mnem, "br" | "bri" | "retn" | "halt"),
            slot: None,
            comment: String::new(),
            pre: Vec::new(),
            line,
        }
    }

    fn reads(&self) -> impl Iterator<Item = usize> + '_ {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Val(v) => Some(*v),
                Arg::Lit(_) => None,
            })
            .chain(self.sys.iter().copied())
    }

    /// `con` or `none`: the ALU ops and loads of its bundle see it.
    fn is_const(&self) -> bool {
        matches!(self.mnem.as_str(), "con" | "none")
    }

    /// It sees everything that lands in its bundle, as `Op::is_writer`.
    fn is_writer(&self) -> bool {
        self.class == Class::F || matches!(self.mnem.as_str(), "store" | "spill")
    }

    /// How many bundles after this op `reader` can go, if it reads the result.
    fn gap(&self, reader: &GOp) -> usize {
        self.lat - usize::from(self.is_const() || reader.is_writer())
    }

    /// A branch whose target is written in it.
    fn is_branch(&self) -> bool {
        matches!(self.mnem.as_str(), "br" | "brt" | "brf")
    }

    fn rename(&mut self, from: usize, to: usize) {
        for a in &mut self.args {
            if *a == Arg::Val(from) {
                *a = Arg::Val(to);
            }
        }
    }
}

struct Ebb {
    head: String,
    name: String,
    /// Which `.func` it belongs to, counting from 1.
    func: usize,
    /// Value names by id; `None` for one nothing can name.
    names: Vec<Option<String>>,
    /// The values on the belt at entry, b0 first.
    entry: Vec<usize>,
    ops: Vec<GOp>,
}

enum Item {
    Text(String),
    Ebb(Ebb),
}

/// Specialize `src` for `m`.
pub fn specialize(src: &str, m: Member) -> Result<Specialized, String> {
    let items = parse(src)?;
    check_edges(&items)?;
    // Spills the specializer adds go to slots the function does not use.
    let mut used: HashMap<usize, HashSet<usize>> = HashMap::new();
    for it in &items {
        if let Item::Ebb(e) = it {
            used.entry(e.func)
                .or_default()
                .extend(e.ops.iter().filter_map(|o| o.slot));
        }
    }
    let mut text = format!(
        "; Generated by mspec for {} ALU slots, {} memory slot{} and {} belt positions.\n\
         ; Edit the .gm source, not this file.\n\
         .member alu={} mem={} flow=1 belt={} scratch={}\n\n",
        m.alu,
        m.mem,
        if m.mem == 1 { "" } else { "s" },
        m.belt,
        m.alu,
        m.mem,
        m.belt,
        Config::default().scratch
    );
    let mut ebbs = Vec::new();
    for it in items {
        match it {
            Item::Text(t) => {
                text += &t;
                text.push('\n');
            }
            Item::Ebb(e) => {
                let (ops, names, pl) = schedule(&e, m, &used[&e.func])
                    .map_err(|err| format!("in `{}`: {err}", e.name))?;
                ebbs.push((e.name.clone(), pl.len));
                text += &render(&e, &ops, &names, &pl, m);
            }
        }
    }
    Ok(Specialized { text, ebbs })
}

/// How many bundles one EBB takes on a range of members, as a table.
pub fn table(src: &str, ebb: &str) -> Result<String, String> {
    let bundles = |alu, mem, belt| -> Result<usize, String> {
        let s = specialize(src, Member { alu, mem, belt })?;
        s.ebbs
            .into_iter()
            .find(|(n, _)| n == ebb)
            .map(|(_, b)| b)
            .ok_or(format!("no EBB named `{ebb}`"))
    };
    let base = bundles(2, 1, 16)? as f64;
    let mut s = format!(
        "bundles for one pass through `{ebb}`, and the speedup over 2 ALU + 1 memory slot with 16 belt positions\n\
         \x20ALU mem      belt 16        belt 32        belt 64\n"
    );
    let mut failed: Vec<String> = Vec::new();
    for (alu, mem) in [
        (2, 1),
        (2, 2),
        (3, 2),
        (4, 1),
        (4, 2),
        (6, 2),
        (8, 2),
        (8, 4),
    ] {
        s += &format!("{alu:>4} {mem:>3}");
        for belt in [16, 32, 64] {
            s += &match bundles(alu, mem, belt) {
                Ok(b) => format!("  {b:>6} {:>5.2}x", base / b as f64),
                Err(e) => {
                    failed.push(format!("- {alu} ALU, {mem} memory, belt {belt}: {e}\n"));
                    format!("  {:>13}", "-")
                }
            };
        }
        s.push('\n');
    }
    Ok(s + &failed.concat())
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

fn parse(src: &str) -> Result<Vec<Item>, String> {
    // `.def`s and result counts first: an op may use them above where they
    // are written.
    let mut defs = HashMap::new();
    let mut nres = HashMap::new();
    for l in src.lines() {
        let (w, rest) = split_first_word(strip_comment(l).trim());
        match w {
            ".def" => {
                let (n, v) = split_first_word(rest);
                if let Some(v) = parse_imm(v, &defs) {
                    defs.insert(n.to_string(), v);
                }
            }
            ".func" => {
                if let Some((h, r)) = rest.split_once("->") {
                    let name = h.split('(').next().unwrap_or("").trim();
                    if let Some(n) = parse_imm(r, &defs) {
                        nres.insert(name.to_string(), n as usize);
                    }
                }
            }
            _ => {}
        }
    }

    let mut items = Vec::new();
    let mut cur: Option<Ebb> = None;
    let mut pending: Vec<String> = Vec::new();
    let mut func = 0;
    for (i, raw) in src.lines().enumerate() {
        let line = i + 1;
        let err = |e: String| format!("line {line}: {e}");
        let code = strip_comment(raw).trim();
        if split_first_word(code).0 == ".def" {
            // before the EBB it is in, which goes on
            items.push(Item::Text(raw.to_string()));
            continue;
        }
        if code.starts_with('.') {
            items.extend(cur.take().map(Item::Ebb));
            items.extend(pending.drain(..).map(Item::Text));
            let (w, rest) = split_first_word(code);
            if w == ".member" {
                return Err(err(
                    "a .gm file is for every member, so it has no `.member`: mspec writes one"
                        .into(),
                ));
            }
            if w == ".func" || w == ".ebb" {
                func += usize::from(w == ".func");
                cur = Some(head(raw, rest, func, &defs).map_err(err)?);
            } else {
                items.push(Item::Text(raw.to_string()));
            }
            continue;
        }
        let Some(e) = cur.as_mut() else {
            items.push(Item::Text(raw.to_string()));
            continue;
        };
        if code.is_empty() {
            if !raw.trim().is_empty() {
                pending.push(raw.trim_end().to_string());
            }
            continue;
        }
        if let Some(mut o) = parse_op(e, code, line, &defs, &nres).map_err(err)? {
            o.comment = raw[strip_comment(raw).len()..]
                .trim_start_matches(';')
                .trim()
                .to_string();
            o.pre = std::mem::take(&mut pending);
            e.ops.push(o);
        }
    }
    items.extend(cur.map(Item::Ebb));
    items.extend(pending.into_iter().map(Item::Text));
    Ok(items)
}

/// `.func name(a, b) -> n` or `.ebb name(a, b)`; a count for the arity
/// leaves the entry values unnamed.
fn head(raw: &str, rest: &str, func: usize, defs: &HashMap<String, i64>) -> Result<Ebb, String> {
    let decl = rest.split("->").next().unwrap_or("").trim();
    let Some((name, inner)) = decl.strip_suffix(')').and_then(|d| d.split_once('(')) else {
        return Err(format!("expected `name(arity)`, found `{decl}`"));
    };
    let names: Vec<Option<String>> = match parse_imm(inner, defs) {
        Some(n) if !(0..=Config::default().belt as i64).contains(&n) => {
            return Err(format!("arity {n} outside 0..{}", Config::default().belt));
        }
        Some(n) => vec![None; n as usize],
        None => inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| Some(s.to_string()))
            .collect(),
    };
    Ok(Ebb {
        head: raw.trim_end().to_string(),
        name: name.trim().to_string(),
        func,
        entry: (0..names.len()).collect(),
        names,
        ops: Vec::new(),
    })
}

fn parse_op(
    e: &mut Ebb,
    code: &str,
    line: usize,
    defs: &HashMap<String, i64>,
    nres: &HashMap<String, usize>,
) -> Result<Option<GOp>, String> {
    let (mnem, rest) = split_first_word(code);
    let (rest, mut results): (&str, Vec<&str>) = match rest.split_once("->") {
        Some((h, r)) => (
            h,
            r.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect(),
        ),
        None => (rest, Vec::new()),
    };
    let mut args = Vec::new();
    for s in split_commas(rest).into_iter().filter(|s| !s.is_empty()) {
        if let Some(n) = s.strip_prefix('%') {
            let v = e
                .names
                .iter()
                .rposition(|x| x.as_deref() == Some(n))
                .ok_or(format!("no value named `%{n}` before this"))?;
            args.push(Arg::Val(v));
        } else if s
            .strip_prefix('b')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err(format!(
                "`{s}` is a belt position, and positions depend on the member: name the value and read it as `%name`"
            ));
        } else {
            args.push(Arg::Lit(s.to_string()));
        }
    }
    let imm = |i: usize| match args.get(i) {
        Some(Arg::Lit(s)) => parse_imm(s, defs),
        _ => None,
    };
    let mut sys = Vec::new();
    let mut ends = false;
    let (class, lat, drops) = if AluOp::from_mnemonic(mnem).is_some_and(|a| a.is_div()) {
        match imm(2) {
            Some(d @ 4..=63) => (Class::A, d as usize, 1),
            _ => return Err(format!("`{mnem}` needs a delay from 4 to 63")),
        }
    } else if let Some(a) = AluOp::from_mnemonic(mnem) {
        (Class::A, a.latency() as usize, 1)
    } else {
        match mnem {
            "nop" => return Ok(None),
            "pick" | "con" | "none" | "isnar" | "isnone" => (Class::A, 1, 1),
            "load" => (
                Class::M,
                match imm(4) {
                    Some(d @ 3..=63) => d as usize,
                    _ => return Err("`load` needs a delay from 3 to 63".into()),
                },
                1,
            ),
            "fill" => (Class::M, 3, 1),
            "store" | "spill" => (Class::M, 1, 0),
            "call" => {
                let n = match args.first() {
                    Some(Arg::Lit(f)) => nres.get(f).copied().unwrap_or(0),
                    _ => return Err("`call` needs a function".into()),
                };
                (Class::F, 1, n)
            }
            // `-> n` is a count, `-> a, b` names the results
            "calli" => match results.as_slice() {
                [r] if parse_imm(r, defs).is_some() => {
                    let n = parse_imm(r, defs).unwrap_or(0).max(0) as usize;
                    if n > MAX_ARGS {
                        return Err(format!("`calli` returns {n} values; {MAX_ARGS} at most"));
                    }
                    results.clear();
                    (Class::F, 1, n)
                }
                _ => (Class::F, 1, results.len()),
            },
            "sys" => {
                let code = match imm(0) {
                    Some(c @ 0..=6) => c as u8,
                    _ => return Err("`sys` needs a code from 0 to 6".into()),
                };
                let op = Op::Sys(code);
                ends = op.ends_flow();
                for a in args.drain(1..) {
                    match a {
                        Arg::Val(v) => sys.push(v),
                        Arg::Lit(s) => {
                            return Err(format!("`sys` reads values, `%name`, not `{s}`"));
                        }
                    }
                }
                let want = op.belt_reads().len();
                if sys.len() != want {
                    return Err(format!(
                        "`sys {code}` reads {want} value(s): list them, b0 first, as in `sys 1, %fd, %buf, %len`"
                    ));
                }
                (Class::F, 1, op.n_results(None))
            }
            "br" | "brt" | "brf" | "bri" | "retn" | "conform" | "halt" => (Class::F, 1, 0),
            "rescue" => {
                return Err(
                    "`rescue` picks belt positions, which depend on the member: use `conform`"
                        .into(),
                );
            }
            "retire" => {
                return Err(
                    "`retire` counts results in flight, which depend on the member: mspec does not overlap iterations yet"
                        .into(),
                );
            }
            _ => return Err(format!("unknown mnemonic `{mnem}`")),
        }
    };
    if !results.is_empty() && results.len() != drops {
        return Err(format!(
            "`{mnem}` drops {drops} value(s), but {} are named",
            results.len()
        ));
    }
    let mut o = GOp::new(mnem, args, class, lat, line);
    o.sys = sys;
    o.ends |= ends;
    if matches!(mnem, "spill" | "fill") {
        let s = match o.args.first() {
            Some(Arg::Lit(s)) => s.strip_prefix('s').and_then(|n| parse_imm(n, defs)),
            _ => None,
        };
        o.slot = Some(s.ok_or("expected a scratchpad slot sN")? as usize);
    }
    o.res = (0..drops)
        .map(|i| {
            e.names.push(results.get(i).map(|s| s.to_string()));
            e.names.len() - 1
        })
        .collect();
    Ok(Some(o))
}

/// An edge into an EBB that takes values needs a `conform` right before it:
/// without one, which values go depends on the schedule.
fn check_edges(items: &[Item]) -> Result<(), String> {
    let ebbs: Vec<&Ebb> = items
        .iter()
        .filter_map(|i| match i {
            Item::Ebb(e) => Some(e),
            Item::Text(_) => None,
        })
        .collect();
    for (i, e) in ebbs.iter().enumerate() {
        // each edge: how many of the ops come before it, and where it goes
        let mut edges: Vec<(usize, &Ebb)> = Vec::new();
        for (k, o) in e.ops.iter().enumerate().filter(|(_, o)| o.is_branch()) {
            if let Some(Arg::Lit(l)) = o.args.last() {
                let to = ebbs.iter().find(|t| t.name == *l);
                edges.extend(to.map(|t| (k, *t)));
            }
        }
        let falls = e.ops.last().is_none_or(|o| !o.ends);
        if falls && let Some(t) = ebbs.get(i + 1) {
            edges.push((e.ops.len(), t));
        }
        for (k, t) in edges {
            let want = t.entry.len();
            let last = e.ops[..k].iter().rfind(|o| !o.is_branch());
            let have = match last {
                Some(o) if o.mnem == "conform" => o.args.len(),
                _ => 0,
            };
            if have < want {
                return Err(format!(
                    "in `{}`: `{}` takes {want} value(s), so the edge to it needs a `conform` right before it that lists them",
                    e.name, t.name
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Scheduling
// ---------------------------------------------------------------------------

struct Placement {
    /// Each op's bundle, and its slot among those of its class there.
    at: Vec<(usize, usize)>,
    len: usize,
}

type Scheduled = (Vec<GOp>, Vec<Option<String>>, Placement);

fn schedule(e: &Ebb, m: Member, used: &HashSet<usize>) -> Result<Scheduled, String> {
    let mut ops = e.ops.clone();
    let mut names = e.names.clone();
    // `.mil` reads the value of a name that dropped last, not the one written
    // last, and those differ when an older `mul` is still in flight. So a
    // name that is used again gets a new one.
    for v in 0..names.len() {
        if names[v].is_some() && names[..v].contains(&names[v]) {
            fresh(&mut names, v, "");
            names.swap_remove(v);
        }
    }
    copy_sys_operands(&mut ops, &mut names);
    // The order the ops are written in, or the one that overlaps more. That
    // one can lose: it needs more of the belt.
    let written = fit(e, ops.clone(), names.clone(), m, used);
    match (written, fit(e, reorder(&ops, m), names, m, used)) {
        (Ok(w), Ok(r)) => Ok(if r.2.len < w.2.len { r } else { w }),
        (Err(_), Ok(r)) => Ok(r),
        (w, _) => w,
    }
}

/// Places the ops, and brings back the values that are read too late.
fn fit(
    e: &Ebb,
    mut ops: Vec<GOp>,
    mut names: Vec<Option<String>>,
    m: Member,
    used: &HashSet<usize>,
) -> Result<Scheduled, String> {
    let mut spilled = HashSet::new();
    let mut free = (0..Config::default().scratch).filter(|s| !used.contains(s));
    for _ in 0..1_000 {
        let pl = place(&ops, m);
        let Some((k, v)) = deep_read(&ops, &names, &e.entry, &pl, m)? else {
            return Ok((ops, names, pl));
        };
        bring_back(&mut ops, &mut names, k, v, &pl, &mut spilled, &mut free)?;
    }
    Err("too many values fall off the belt".into())
}

/// List scheduling: between two flow ops, each bundle takes those of the ops
/// it could take that have the longest way to go. Loads and stores keep the
/// order `place` needs.
fn reorder(ops: &[GOp], m: Member) -> Vec<GOp> {
    let mut out = Vec::with_capacity(ops.len());
    for seg in ops.split_inclusive(|o| o.class == Class::F || o.copy) {
        let last = seg.last().is_some_and(|o| o.class == Class::F || o.copy);
        let (seg, end) = seg.split_at(seg.len() - last as usize);
        // after[i]: the ops that wait for op i, and how long
        let mut after: Vec<Vec<(usize, usize)>> = vec![Vec::new(); seg.len()];
        let mut waits = vec![0; seg.len()];
        for (j, b) in seg.iter().enumerate() {
            for (i, a) in seg[..j].iter().enumerate() {
                let is = |x: &str, y: &str| a.mnem == x && b.mnem == y;
                let same = a.slot.is_some() && a.slot == b.slot;
                let gap = if b.reads().any(|v| a.res.contains(&v)) {
                    a.gap(b)
                } else if is("store", "load") || same && is("spill", "fill") {
                    1
                } else if is("load", "store") || is("store", "store") || same {
                    0
                } else {
                    continue;
                };
                after[i].push((j, gap));
                waits[j] += 1;
            }
        }
        let mut far = vec![0; seg.len()];
        for i in (0..seg.len()).rev() {
            let next = after[i].iter().map(|&(j, gap)| gap + far[j]).max();
            far[i] = next.unwrap_or(0).max(seg[i].lat);
        }
        let mut ready = vec![0; seg.len()];
        let mut left: Vec<usize> = (0..seg.len()).collect();
        for t in 0.. {
            if left.is_empty() {
                break;
            }
            let mut room = [m.alu, m.mem, 1];
            while let Some(&i) = left
                .iter()
                .filter(|&&i| waits[i] == 0 && ready[i] <= t && room[seg[i].class as usize] > 0)
                .max_by_key(|&&i| (far[i], usize::MAX - i))
            {
                room[seg[i].class as usize] -= 1;
                left.retain(|&x| x != i);
                out.push(seg[i].clone());
                for &(j, gap) in &after[i] {
                    waits[j] -= 1;
                    ready[j] = ready[j].max(t + gap);
                }
            }
        }
        out.extend_from_slice(end);
    }
    out
}

/// Put copies of what each `sys` reads right before it, last-listed first, so
/// they land on b0.. in order. A `con` is copied by issuing it again.
fn copy_sys_operands(ops: &mut Vec<GOp>, names: &mut Vec<Option<String>>) {
    let mut i = 0;
    while i < ops.len() {
        if ops[i].mnem == "sys" && !ops[i].sys.is_empty() {
            let mut copies = Vec::new();
            for &v in ops[i].sys.iter().rev() {
                let mut c = match producer(&ops[..i], v) {
                    Some(p) if ops[p].mnem == "con" => ops[p].clone(),
                    _ => GOp::new(
                        "or",
                        vec![Arg::Val(v), Arg::Val(v)],
                        Class::A,
                        1,
                        ops[i].line,
                    ),
                };
                c.res = vec![fresh(names, v, "a")];
                c.copy = true;
                c.fence = copies.is_empty();
                c.comment.clear();
                c.pre.clear();
                copies.push(c);
            }
            ops[i].sys = copies.iter().rev().map(|c| c.res[0]).collect();
            copies[0].pre = std::mem::take(&mut ops[i].pre);
            let n = copies.len();
            ops.splice(i..i, copies);
            i += n;
        }
        i += 1;
    }
}

fn producer(ops: &[GOp], v: usize) -> Option<usize> {
    ops.iter().rposition(|o| o.res.contains(&v))
}

/// A new value named after `v`.
fn fresh(names: &mut Vec<Option<String>>, v: usize, tag: &str) -> usize {
    let base = names[v].clone().unwrap_or_else(|| "v".into());
    let name = (0..)
        .map(|n| format!("{base}_{tag}{n}"))
        .find(|c| !names.iter().any(|x| x.as_deref() == Some(c.as_str())))
        .unwrap();
    names.push(Some(name));
    names.len() - 1
}

fn place(ops: &[GOp], m: Member) -> Placement {
    let cap = [m.alu, m.mem, 1];
    let mut used: Vec<[usize; 3]> = Vec::new();
    let mut at = Vec::with_capacity(ops.len());
    // who makes each value, and in which bundle it does
    let mut made: HashMap<usize, (&GOp, usize)> = HashMap::new();
    // cur: no op goes before it; end: the bundle after everything retires
    let (mut cur, mut end) = (0, 0);
    let mut last_store: Option<usize> = None;
    let mut last_spill: HashMap<usize, usize> = HashMap::new();
    // by class and slot, the bundles its divisions and slow loads land in (E10)
    let mut lands: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for o in ops {
        let mut t = cur;
        for v in o.reads() {
            t = t.max(made.get(&v).map_or(0, |(p, at)| at + p.gap(o)));
        }
        if o.fence {
            t = t.max(end.max(1) - 1);
        }
        match o.mnem.as_str() {
            "load" | "call" | "calli" | "sys" => t = t.max(last_store.map_or(0, |s| s + 1)),
            "fill" => t = t.max(o.slot.and_then(|s| last_spill.get(&s)).map_or(0, |s| s + 1)),
            _ => {}
        }
        let c = o.class as usize;
        // as `Op::room`
        let room = match o.mnem.as_str() {
            "load" if o.lat > 3 => 8,
            m if AluOp::from_mnemonic(m).is_some_and(|a| a.is_div()) => 1,
            _ => usize::MAX,
        };
        loop {
            if used.len() <= t {
                used.resize(t + 1, [0; 3]);
            }
            // ponytail: it takes the bundle's next slot or waits, it does not
            // look for another slot that has room
            let busy = lands
                .get(&(c, used[t][c]))
                .map_or(0, |l| l.iter().filter(|&&l| l > t).count());
            if used[t][c] < cap[c] && busy < room {
                break;
            }
            t += 1;
        }
        if room != usize::MAX {
            lands
                .entry((c, used[t][c]))
                .or_default()
                .push(t + o.lat - 1);
        }
        at.push((t, used[t][c]));
        used[t][c] += 1;
        cur = if o.class == Class::F { t + 1 } else { t };
        for &v in &o.res {
            made.insert(v, (o, t));
        }
        end = end.max(t + o.lat);
        match o.mnem.as_str() {
            "store" => last_store = Some(t),
            "spill" => {
                last_spill.insert(o.slot.unwrap_or(0), t);
            }
            _ => {}
        }
    }
    Placement {
        at,
        len: end.max(1),
    }
}

/// Sort key of a belt event: the bundle it happens at the end of, the bundle
/// its op issued in, the slot (A0.., M.., F), the result's index.
type Key = (usize, usize, usize, usize);

enum Ev {
    Drop(usize),
    /// A `conform`: these values, b0 first, and nothing else.
    Reset(Vec<usize>),
}

/// The first read, in program order, of a value that has fallen off the belt.
fn deep_read(
    ops: &[GOp],
    names: &[Option<String>],
    entry: &[usize],
    pl: &Placement,
    m: Member,
) -> Result<Option<(usize, usize)>, String> {
    let mut ev: Vec<(Key, Ev)> = Vec::new();
    for (o, &(t, s)) in ops.iter().zip(&pl.at) {
        let slot = match o.class {
            Class::A => s,
            Class::M => m.alu + s,
            Class::F => m.alu + m.mem,
        };
        for (j, &v) in o.res.iter().enumerate() {
            ev.push(((t + o.lat - 1, t, slot, j), Ev::Drop(v)));
        }
        if o.mnem == "conform" {
            ev.push(((t, usize::MAX, 0, 0), Ev::Reset(o.reads().collect())));
        }
    }
    ev.sort_by_key(|e| e.0);
    // each bundle's constants, in the order they drop
    let mut consts = vec![Vec::new(); pl.len];
    for (o, &(t, s)) in ops.iter().zip(&pl.at).filter(|(o, _)| o.is_const()) {
        consts[t].push((s, o.res[0]));
    }
    consts.iter_mut().for_each(|c| c.sort());
    for (k, (o, &(t, _))) in ops.iter().zip(&pl.at).enumerate() {
        // its copies put what it reads on b0.. by construction
        if o.mnem == "sys" {
            continue;
        }
        // which drops it sees: all but slot F's own, or the constants on top of
        // what there was at the bundle's entry
        let (before, top) = match o.is_writer() {
            true => ((t, t, m.alu + m.mem, 0), &[][..]),
            false => ((t, 0, 0, 0), &consts[t][..]),
        };
        for v in o.reads() {
            let own = top.iter().rev().position(|c| c.1 == v);
            match own.or_else(|| Some(top.len() + position(&ev, entry, v, before)?)) {
                Some(p) if p >= m.belt => return Ok(Some((k, v))),
                Some(_) => {}
                None => {
                    return Err(format!(
                        "line {}: `%{}` is not on the belt here; a `conform` before it left it out",
                        o.line,
                        names[v].as_deref().unwrap_or("?")
                    ));
                }
            }
        }
    }
    Ok(None)
}

/// Where `v` is on a belt long enough to hold everything, after the events
/// before `before`.
fn position(ev: &[(Key, Ev)], entry: &[usize], v: usize, before: Key) -> Option<usize> {
    let mut n = 0;
    for (_, e) in ev.iter().rev().filter(|(k, _)| *k < before) {
        match e {
            Ev::Drop(x) if *x == v => return Some(n),
            Ev::Drop(_) => n += 1,
            Ev::Reset(list) => return list.iter().position(|&x| x == v).map(|i| n + i),
        }
    }
    entry.iter().position(|&x| x == v).map(|i| n + i)
}

/// Op `k` reads `v` after it fell off: add an op that brings it back.
fn bring_back(
    ops: &mut Vec<GOp>,
    names: &mut Vec<Option<String>>,
    k: usize,
    v: usize,
    pl: &Placement,
    spilled: &mut HashSet<usize>,
    free: &mut impl Iterator<Item = usize>,
) -> Result<(), String> {
    // A `sys`'s copies stay together: bring the value back before the first.
    let mut r = k;
    while r > 0 && ops[r].copy && ops[r - 1].copy {
        r -= 1;
    }
    // Nothing may go between a copy and the next one or its `sys`, nor
    // between a `conform` and the last of the branches after it: each of them
    // takes the belt as the `conform` left it.
    let gap = |ops: &[GOp], i: usize| {
        let first = ops[..i].iter().rposition(|o| !o.is_branch());
        let Some(p) = first else { return true };
        let edges = ops[p].mnem == "conform" && (p + 1 == i || ops[i].is_branch());
        !(edges || p + 1 == i && ops[p].copy)
    };
    let early = |v: usize, names: &[Option<String>]| {
        let name = names[v].as_deref().unwrap_or("?");
        format!("`%{name}` falls off the belt before it can be spilled")
    };
    let p = producer(&ops[..r], v);
    // op i's slot still holds what it held then
    let kept = |i: usize| {
        !ops[i + 1..r]
            .iter()
            .any(|o| o.mnem == "spill" && o.slot == ops[i].slot)
    };
    let refill = |p: usize| ops[p].mnem == "fill" && kept(p);
    // a slot that holds it already, from the source or from an earlier round
    let home = (0..r)
        .rev()
        .find(|&i| ops[i].mnem == "spill" && ops[i].args[1] == Arg::Val(v) && kept(i));
    let (mut new, from) = match (p, home) {
        (Some(p), _) if ops[p].mnem == "con" || refill(p) => (ops[p].clone(), p + 1),
        (_, Some(at)) => {
            let s = ops[at].slot.unwrap_or(0);
            let mut f = GOp::new(
                "fill",
                vec![Arg::Lit(format!("s{s}"))],
                Class::M,
                3,
                ops[r].line,
            );
            f.slot = Some(s);
            (f, at + 1)
        }
        _ => {
            // Spill it once it is ready, before anything that might drop it.
            if !spilled.insert(v) {
                return Err(early(v, names));
            }
            let s = free.next().ok_or("no free scratchpad slot to spill to")?;
            let ready = p.map_or(0, |p| pl.at[p].0 + ops[p].lat - 1);
            let at = (p.map_or(0, |p| p + 1)..=r)
                .find(|&i| {
                    gap(ops, i) && (i == r || pl.at[i].0 >= ready || ops[i].class == Class::F)
                })
                .ok_or_else(|| early(v, names))?;
            let mut sp = GOp::new(
                "spill",
                vec![Arg::Lit(format!("s{s}")), Arg::Val(v)],
                Class::M,
                1,
                ops[r].line,
            );
            sp.slot = Some(s);
            ops.insert(at, sp);
            return Ok(());
        }
    };
    let id = fresh(names, v, if new.mnem == "con" { "c" } else { "f" });
    new.res = vec![id];
    (new.copy, new.fence) = (false, false);
    new.comment.clear();
    new.pre.clear();
    // Early enough to hide its latency, and after the last `conform`, which
    // would drop it.
    let lo = (from..r)
        .rev()
        .find(|&i| ops[i].mnem == "conform")
        .map_or(from, |i| i + 1);
    let target = pl.at[r].0.saturating_sub(new.gap(&ops[r]));
    let at = (lo..=r)
        .find(|&i| gap(ops, i) && (i == r || pl.at[i].0 >= target))
        .ok_or_else(|| early(v, names))?;
    ops.insert(at, new);
    for o in &mut ops[r + 1..] {
        o.rename(v, id);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

fn render(e: &Ebb, ops: &[GOp], names: &[Option<String>], pl: &Placement, m: Member) -> String {
    let mut s = format!("{}\n", e.head);
    let mut bundles: Vec<Vec<usize>> = vec![Vec::new(); pl.len];
    for (i, &(t, _)) in pl.at.iter().enumerate() {
        bundles[t].push(i);
    }
    for b in &mut bundles {
        b.sort_by_key(|&i| (ops[i].class as usize, pl.at[i].1));
        for &i in b.iter() {
            for c in &ops[i].pre {
                s += c;
                s.push('\n');
            }
        }
        if b.is_empty() {
            s += "    a0  nop\n";
        }
        for &i in b.iter() {
            let o = &ops[i];
            let tag = match o.class {
                Class::A => format!("a{}", pl.at[i].1),
                Class::M if m.mem == 1 => "m".into(),
                Class::M => format!("m{}", pl.at[i].1),
                Class::F => "f".into(),
            };
            let mut line = format!("    {tag:<4}{}", text(o, names));
            if !o.comment.is_empty() {
                line = format!("{line:<40}; {}", o.comment);
            }
            s += &line;
            s.push('\n');
        }
        s.push('\n');
    }
    s
}

fn text(o: &GOp, names: &[Option<String>]) -> String {
    let name = |v: usize| names[v].clone().unwrap_or_default();
    let mut t = o.mnem.clone();
    let args: Vec<String> = o
        .args
        .iter()
        .map(|a| match a {
            Arg::Val(v) => format!("%{}", name(*v)),
            Arg::Lit(s) => s.clone(),
        })
        .collect();
    if !args.is_empty() {
        t += " ";
        t += &args.join(", ");
    }
    if !o.res.is_empty() && o.res.iter().all(|&v| names[v].is_some()) {
        let r: Vec<String> = o.res.iter().map(|&v| name(v)).collect();
        t += &format!(" -> {}", r.join(", "));
    } else if o.mnem == "calli" {
        t += &format!(" -> {}", o.res.len());
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assemble;

    fn spec(src: &str, m: Member) -> Specialized {
        specialize(src, m).unwrap_or_else(|e| panic!("{e}"))
    }

    fn assembles(text: &str) {
        let a =
            assemble(text, &Config::default()).unwrap_or_else(|e| panic!("{:?}\n{text}", e.diags));
        assert!(a.diags.is_empty(), "{:?}\n{text}", a.diags);
    }

    /// `x` is read after twenty other values have dropped.
    fn far(make_x: &str) -> String {
        let mut s = format!(".func main(0) -> 0\n{make_x}\n");
        for i in 0..20 {
            s += &format!("    con {i} -> v{i}\n");
        }
        s + "    add %x, %v19 -> y\n    sys 0, %y\n"
    }

    #[test]
    fn a_constant_is_issued_again() {
        let s = spec(&far("    con 77 -> x"), Member::default());
        assembles(&s.text);
        assert_eq!(s.text.matches("con 77").count(), 2, "{}", s.text);
        assert!(!s.text.contains("spill"), "{}", s.text);
    }

    #[test]
    fn anything_else_is_spilled_and_filled() {
        let s = spec(
            &far("    con 7 -> c\n    add %c, %c -> x"),
            Member::default(),
        );
        assembles(&s.text);
        assert!(s.text.contains("spill s0, %x"), "{}", s.text);
        assert!(s.text.contains("fill s0 -> x_f0"), "{}", s.text);
    }

    #[test]
    fn a_value_that_is_in_a_slot_is_filled_from_there() {
        let s = spec(
            &far("    con 7 -> c\n    add %c, %c -> x\n    spill s5, %x"),
            Member::default(),
        );
        assembles(&s.text);
        assert_eq!(s.text.matches("spill").count(), 1, "{}", s.text);
        assert!(s.text.contains("fill s5 -> x_f0"), "{}", s.text);
        // not if the slot holds something else by then
        let s = spec(
            &far("    con 7 -> c\n    add %c, %c -> x\n    spill s5, %x\n    spill s5, %c"),
            Member::default(),
        );
        assembles(&s.text);
        assert!(!s.text.contains("fill s5"), "{}", s.text);
    }

    #[test]
    fn ops_overlap_but_memory_keeps_its_order() {
        let s = spec(
            ".func main(0) -> 0\n    con 4096 -> p\n    load %p, 0, 8, zero, 3 -> a\n\
             \x20   add %a, %a -> x\n    store %p, 0, 8, %x\n    load %p, 0, 8, zero, 3 -> b\n\
             \x20   mul %p, %p -> c\n    mul %c, %c -> d\n    add %b, %d -> y\n    sys 0, %y\n",
            Member::default(),
        );
        assembles(&s.text);
        let at = |what| s.text.find(what).unwrap();
        // written last, but there is nothing it has to wait for
        assert!(at("mul") < at("add %a"), "{}", s.text);
        assert!(at("-> a") < at("store") && at("store") < at("-> b"));
    }

    #[test]
    fn a_wider_member_takes_fewer_bundles() {
        let src = far("    con 77 -> x");
        let n = |alu, mem| spec(&src, Member { alu, mem, belt: 16 }).ebbs[0].1;
        assert!(n(4, 2) < n(2, 1), "{} {}", n(4, 2), n(2, 1));
    }

    #[test]
    fn work_goes_on_behind_a_division() {
        let bundles = |divs: &str| {
            let mut s = format!(".func main(0) -> 0\n    con 7 -> x\n{divs}");
            for _ in 0..30 {
                s += "    add %x, %x -> x\n";
            }
            let out = spec(
                &(s + "    add %x, %q -> y\n    sys 0, %y\n"),
                Member::default(),
            );
            assembles(&out.text);
            out.ebbs[0].1
        };
        // the adds take 30 bundles anyway, so a long division is free
        let none = bundles("    con 1 -> q\n");
        assert!(bundles("    div %x, %x, 29 -> q\n") <= none);
        // a slot has one division at a time (E10), so the third one waits
        let three = "    div %x, %x, 20 -> a\n    div %x, %x, 20 -> b\n    div %x, %x, 4 -> q\n";
        assert!(bundles(three) > none + 15);
        // eight slow loads fit, and a ninth waits for the first of them
        let loads = |n| "    load %x, 0, 8, zero, 30 -> q\n".repeat(n);
        assert!(bundles(&loads(8)) <= none + 10);
        assert!(bundles(&loads(9)) > none + 25);
    }

    #[test]
    fn a_bundle_has_phases() {
        // constant, add, store; constant, compare, branch
        let s = spec(
            ".func main(0) -> 0\n    con 4096 -> p\n    load %p, 0, 8, zero, 3 -> v\n\
             \x20   add %v, %v -> w\n    store %p, 0, 8, %w\n    con 10 -> k\n    lt %w, %k -> c\n\
             \x20   brt %c, small\n    sys 0, %w\n.ebb small(0)\n    halt\n",
            Member::default(),
        );
        assembles(&s.text);
        // con and load, two to wait, add and store, con lt and brt
        let (main, _) = s.text.split_once("    f   brt").unwrap();
        assert_eq!(main.matches("\n\n").count() - 1, 4, "{}", s.text);
    }

    #[test]
    fn a_name_used_again_means_the_last_one_written() {
        // the `mul` drops after the `con` that is written after it
        let s = spec(
            ".func main(0) -> 0\n    con 3 -> a\n    mul %a, %a -> x\n    con 5 -> x\n    con 0 -> z\n\
             \x20   con 0 -> z\n    con 0 -> z\n    con 0 -> z\n    add %x, %z -> y\n    sys 0, %y\n",
            Member::default(),
        );
        assembles(&s.text);
        assert!(s.text.contains("con 5 -> x_0"), "{}", s.text);
        assert!(s.text.contains("add %x_0, "), "{}", s.text);
    }

    #[test]
    fn an_edge_that_carries_values_needs_a_conform() {
        let src = |edge: &str| {
            format!(".func main(0) -> 0\n    con 1 -> a\n{edge}\n.ebb next(v)\n    sys 0, %v\n")
        };
        let e = |edge| specialize(&src(edge), Member::default()).is_err();
        assert!(e(""));
        assert!(e("    br next\n"));
        assert!(e("    conform %a\n    con 2 -> b\n"));
        assert!(!e("    conform %a\n"));
        assert!(!e("    conform %a\n    brt %a, next\n"));
        // the same into another function, which the assembler allows
        let f = ".func main(0) -> 0\n    con 1 -> a\n    br f\n.func f(x) -> 0\n    sys 0, %x\n";
        assert!(specialize(f, Member::default()).is_err());
        // an exit is one however it is written
        let f = ".def EXIT 0\n.func main(0) -> 0\n    con 1 -> a\n    sys EXIT, %a\n\
                 .ebb other(v)\n    sys 0, %v\n";
        assert!(specialize(f, Member::default()).is_ok());
    }

    #[test]
    fn every_branch_after_a_conform_gets_its_belt() {
        // %x is read after the branches and falls off a belt of 8
        let s = spec(
            ".func three(0) -> 3\n    con 1 -> a\n    retn %a, %a, %a\n\
             .func main(0) -> 0\n    con 21 -> h\n    add %h, %h -> x\n    con 0 -> z\n\
             \x20   eq %z, %z -> b\n    ne %z, %z -> a\n    conform %a, %b, %a, %a, %a, %x\n\
             \x20   brt %a, L\n    brt %b, L\n    con 9 -> c1\n    con 9 -> c2\n\
             \x20   call three -> t1, t2, t3\n    add %x, %c1 -> y\n    sys 0, %y\n\
             .ebb L(p, q, r, s, t, v)\n    sys 0, %v\n",
            Member {
                alu: 2,
                mem: 1,
                belt: 8,
            },
        );
        let (_, after) = s.text.split_once("conform").unwrap();
        let (between, _) = after.rsplit_once("brt").unwrap();
        assert_eq!(between.matches("    m ").count(), 0, "{}", s.text);
        assert!(s.text.contains("fill"), "{}", s.text);
    }

    #[test]
    fn numbers_out_of_range_are_errors() {
        for body in [
            "(9223372036854775807) -> 0\n    halt",
            "(0) -> 0\n    con 1 -> a\n    load %a, 0, 8, zero, 99999999999 -> b",
            "(0) -> 0\n    sys 256",
        ] {
            let r = specialize(&format!(".func main{body}\n"), Member::default());
            assert!(r.is_err(), "{body}");
        }
    }

    #[test]
    fn a_def_does_not_end_the_ebb() {
        let s = spec(
            ".func main(0) -> 0\n    con 1 -> a\n.def N 2\n    con N -> b\n    add %a, %b -> c\n    sys 0, %c\n",
            Member::default(),
        );
        assembles(&s.text);
    }

    #[test]
    fn positions_are_refused() {
        let e = specialize(".func main(0) -> 0\n    add b0, b1\n", Member::default());
        assert!(e.is_err_and(|e| e.contains("belt position")));
    }
}
