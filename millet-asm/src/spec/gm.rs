//! The `.gm` language: what `mspec` reads, and the functions it makes of it.

use std::collections::{HashMap, HashSet};

use millet_core::{AluOp, Config, MAX_ARGS, Op as MilOp};

use super::flow;
use crate::asm::{parse_imm, split_commas, split_first_word, strip_comment};

/// A value of a function: an index into `Func::vals`.
pub type Val = usize;

pub enum Item {
    /// Lines outside of functions, for the output as they are.
    Text(String),
    Func(Func),
}

#[derive(Clone)]
pub struct Func {
    /// The first one is the function's entry.
    pub ebbs: Vec<Ebb>,
    pub vals: Vec<Value>,
    /// How many results it has, and the comment after that, as written.
    pub tail: String,
    /// The address of the stack pointer.
    pub stack: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct Value {
    /// No other value of the function has it.
    pub name: String,
    pub con: Option<Con>,
    /// It is only needed for a short time: to have it wait in memory is of no
    /// use.
    pub stays: bool,
}

/// What `con` or `none` makes. It does not have to travel: every EBB can make
/// its own.
#[derive(Clone, Debug)]
pub struct Con {
    /// The operation.
    pub text: String,
    pub num: Option<i64>,
    pub comment: String,
}

#[derive(Clone, Debug)]
pub struct Ebb {
    pub name: String,
    /// The comments above it.
    pub head: Vec<String>,
    /// What an edge brings, for a function b0 first.
    pub params: Vec<Val>,
    pub ops: Vec<Op>,
    /// Something can branch here with `bri`.
    pub taken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    A,
    M,
    F,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Val(Val),
    Text(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The source says which.
    Fixed(usize),
    /// The one that holds this value, wherever that is.
    Home(Val),
}

/// Where a branch goes, and what it brings: one value for each parameter.
#[derive(Clone, Debug)]
pub struct Edge {
    pub to: usize,
    pub args: Vec<Val>,
}

#[derive(Clone, Debug)]
pub struct Op {
    pub mnem: String,
    /// As they are written, without a scratchpad slot and a label.
    pub args: Vec<Arg>,
    /// Values it drops, in drop order.
    pub res: Vec<Val>,
    pub class: Class,
    pub lat: usize,
    pub edge: Option<Edge>,
    pub slot: Option<Slot>,
    pub comment: String,
    /// Comment lines written above it.
    pub above: Vec<String>,
    pub line: usize,
}

impl Op {
    pub fn new(mnem: &str, args: Vec<Arg>, class: Class, lat: usize) -> Op {
        Op {
            mnem: mnem.into(),
            args,
            res: Vec::new(),
            class,
            lat,
            edge: None,
            slot: None,
            comment: String::new(),
            above: Vec::new(),
            line: 0,
        }
    }

    pub fn is(&self, mnem: &str) -> bool {
        self.mnem == mnem
    }

    /// The values it reads itself; its edge may bring more.
    pub fn reads(&self) -> impl Iterator<Item = Val> + '_ {
        self.args.iter().filter_map(|a| match a {
            Arg::Val(v) => Some(*v),
            Arg::Text(_) => None,
        })
    }

    pub fn reads_mut(&mut self) -> impl Iterator<Item = &mut Val> {
        let edge = self.edge.iter_mut().flat_map(|e| e.args.iter_mut());
        let args = self.args.iter_mut().filter_map(|a| match a {
            Arg::Val(v) => Some(v),
            Arg::Text(_) => None,
        });
        args.chain(edge)
    }

    /// It sees everything that lands in its bundle, as `millet_core::Op::is_writer`.
    pub fn is_writer(&self) -> bool {
        self.class == Class::F || self.is("store") || self.is("spill")
    }

    /// How many bundles after this op `reader` can go, if it reads the result.
    pub fn gap(&self, reader: &Op) -> usize {
        self.lat - usize::from(reader.is_writer())
    }

    pub fn is_div(&self) -> bool {
        AluOp::from_mnemonic(&self.mnem).is_some_and(|a| a.is_div())
    }

    /// `brt` or `brf`.
    pub fn is_cond(&self) -> bool {
        self.is("brt") || self.is("brf")
    }

    /// `call`, `calli` or `sys`: other code runs there.
    pub fn is_call(&self) -> bool {
        self.class == Class::F && matches!(self.mnem.as_str(), "call" | "calli" | "sys")
    }

    /// Nothing runs after it in its EBB.
    pub fn ends(&self) -> bool {
        match self.mnem.as_str() {
            "br" | "bri" | "retn" | "halt" => true,
            "sys" => self.sys_op().is_some_and(|o| o.ends_flow()),
            _ => false,
        }
    }

    fn sys_op(&self) -> Option<MilOp> {
        match self.args.first() {
            Some(Arg::Text(s)) => s.parse().ok().map(MilOp::Sys),
            _ => None,
        }
    }

    /// It does something else than to make its results.
    pub fn acts(&self) -> bool {
        self.class == Class::F || self.is_writer() || self.is("frame")
    }
}

/// The name of the stack pointer's address.
const STACK: &str = "__sp";

pub fn parse(src: &str) -> Result<Vec<Item>, String> {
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

    // names of functions and EBBs
    let mut used: HashSet<String> = nres.keys().cloned().collect();
    let mut items = Vec::new();
    let mut cur: Option<Reader> = None;
    // comments that belong to what comes next
    let mut above: Vec<String> = Vec::new();
    for (i, raw) in src.lines().enumerate() {
        let line = i + 1;
        let err = |e: String| format!("line {line}: {e}");
        let code = strip_comment(raw).trim();
        let (w, rest) = split_first_word(code);
        match w {
            // before the function it is in, which goes on
            ".def" => items.push(Item::Text(raw.to_string())),
            ".ebb" => {
                let Some(r) = cur.as_mut() else {
                    return Err(err("an `.ebb` before the first `.func`".into()));
                };
                r.ebb(rest, std::mem::take(&mut above)).map_err(err)?;
                // A label is known in its own function only. In `.mil` that is
                // not so.
                let name = &mut r.ebbs.last_mut().unwrap().name;
                *name = (1..)
                    .map(|n| match n {
                        1 => name.clone(),
                        _ => format!("{name}_{n}"),
                    })
                    .find(|n| used.insert(n.clone()))
                    .unwrap();
            }
            ".member" => {
                return Err(err(
                    "a .gm file is for every member, so it has no `.member`: mspec writes one"
                        .into(),
                ));
            }
            ".func" => {
                if let Some(r) = cur.take() {
                    items.push(Item::Func(r.finish()?));
                }
                let tail = raw.split_once(')').map_or("", |(_, t)| t);
                let mut r = Reader::new(&defs, &nres, tail);
                r.ebb(rest, std::mem::take(&mut above)).map_err(err)?;
                cur = Some(r);
            }
            "" => match cur.as_mut() {
                Some(_) if raw.trim().is_empty() => {}
                Some(_) => above.push(raw.trim_end().to_string()),
                None => items.push(Item::Text(raw.to_string())),
            },
            _ if w.starts_with('.') => {
                if let Some(r) = cur.take() {
                    items.push(Item::Func(r.finish()?));
                }
                items.extend(above.drain(..).map(Item::Text));
                items.push(Item::Text(raw.to_string()));
            }
            _ => match cur.as_mut() {
                Some(r) => {
                    let comment = raw[strip_comment(raw).len()..]
                        .trim_start_matches(';')
                        .trim();
                    r.op(code, comment, line, &mut above).map_err(err)?;
                }
                None => items.push(Item::Text(raw.to_string())),
            },
        }
    }
    if let Some(r) = cur {
        items.push(Item::Func(r.finish()?));
    }
    items.extend(above.into_iter().map(Item::Text));
    Ok(items)
}

/// Reads one function. Until `finish`, a `Val` is a name, or a result without
/// one, and an `Edge::to` is a label.
struct Reader<'a> {
    defs: &'a HashMap<String, i64>,
    nres: &'a HashMap<String, usize>,
    tail: String,
    ebbs: Vec<Ebb>,
    /// What the source calls them.
    marks: Vec<String>,
    names: Vec<String>,
    ids: HashMap<String, usize>,
    labels: Vec<String>,
    /// The line each EBB starts in is not known, that of an op is.
    cons: HashMap<(usize, usize), Con>,
}

impl<'a> Reader<'a> {
    fn new(defs: &'a HashMap<String, i64>, nres: &'a HashMap<String, usize>, tail: &str) -> Self {
        Reader {
            defs,
            nres,
            tail: tail.trim_end().to_string(),
            ebbs: Vec::new(),
            marks: Vec::new(),
            names: Vec::new(),
            ids: HashMap::new(),
            labels: Vec::new(),
            cons: HashMap::new(),
        }
    }

    fn name(&mut self, n: &str) -> usize {
        *self.ids.entry(n.to_string()).or_insert_with(|| {
            self.names.push(n.to_string());
            self.names.len() - 1
        })
    }

    fn unnamed(&mut self) -> usize {
        self.names.push(String::new());
        self.names.len() - 1
    }

    fn label(&mut self, l: &str) -> usize {
        let at = self.labels.iter().position(|x| x == l);
        at.unwrap_or_else(|| {
            self.labels.push(l.to_string());
            self.labels.len() - 1
        })
    }

    /// `name(a, b)`, for a function with `-> n` after it. A count for the
    /// values leaves them unnamed.
    fn ebb(&mut self, rest: &str, head: Vec<String>) -> Result<(), String> {
        let decl = rest.split("->").next().unwrap_or("").trim();
        let Some((name, inner)) = decl.strip_suffix(')').and_then(|d| d.split_once('(')) else {
            return Err(format!("expected `name(values)`, found `{decl}`"));
        };
        let name = name.trim().to_string();
        if self.marks.contains(&name) {
            return Err(format!("the function has two EBBs named `{name}`"));
        }
        self.marks.push(name.clone());
        let params: Vec<usize> = match parse_imm(inner, self.defs) {
            Some(n) if !(0..=MAX_ARGS as i64).contains(&n) => {
                return Err(format!("{n} values without a name: give them names"));
            }
            Some(n) => (0..n).map(|_| self.unnamed()).collect(),
            None => inner
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| self.name(s))
                .collect(),
        };
        self.ebbs.push(Ebb {
            name,
            head,
            params,
            ops: Vec::new(),
            taken: false,
        });
        Ok(())
    }

    fn value(&mut self, s: &str) -> Result<usize, String> {
        match s.strip_prefix('%') {
            Some(n) => Ok(self.name(n.trim())),
            None => Err(format!("expected a value, `%name`, found `{s}`")),
        }
    }

    /// `label(%a, %b)`, or `label`.
    fn edge(&mut self, s: &str) -> Result<Edge, String> {
        let (label, inner) = match s.split_once('(') {
            None => (s, ""),
            Some((l, r)) => (l, r.strip_suffix(')').ok_or("a `)` is missing")?),
        };
        let mut args = Vec::new();
        for a in split_commas(inner).into_iter().filter(|a| !a.is_empty()) {
            args.push(self.value(a)?);
        }
        Ok(Edge {
            to: self.label(label.trim()),
            args,
        })
    }

    fn op(
        &mut self,
        code: &str,
        comment: &str,
        line: usize,
        above: &mut Vec<String>,
    ) -> Result<(), String> {
        let (mnem, rest) = split_first_word(code);
        let (rest, mut results): (&str, Vec<&str>) = match rest.split_once("->") {
            Some((h, r)) => (
                h.trim(),
                r.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect(),
            ),
            None => (rest.trim(), Vec::new()),
        };
        let here = self.ebbs.last().expect("a function has an EBB");
        if here.ops.last().is_some_and(Op::ends) {
            return Err(format!(
                "nothing gets here: `{mnem}` is after the EBB's end"
            ));
        }
        let mut o = Op::new(mnem, Vec::new(), Class::F, 1);
        o.line = line;
        o.comment = comment.to_string();

        // what is before the label, and the label
        let mut operands = rest;
        if matches!(mnem, "br" | "brt" | "brf") {
            let label = match mnem {
                "br" => std::mem::take(&mut operands),
                _ => match operands.split_once(',') {
                    Some((c, l)) => {
                        operands = c;
                        l.trim()
                    }
                    None => return Err(format!("`{mnem}` needs a condition and a label")),
                },
            };
            o.edge = Some(self.edge(label)?);
        }
        for s in split_commas(operands).into_iter().filter(|s| !s.is_empty()) {
            if s.starts_with('%') {
                o.args.push(Arg::Val(self.value(s)?));
            } else if s
                .strip_prefix('b')
                .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
            {
                return Err(format!(
                    "`{s}` is a belt position, and positions depend on the member: name the value and read it as `%name`"
                ));
            } else {
                o.args.push(Arg::Text(s.to_string()));
            }
        }
        let imm = |i: usize| match o.args.get(i) {
            Some(Arg::Text(s)) => parse_imm(s, self.defs),
            _ => None,
        };

        let mut con = None;
        let drops = if AluOp::from_mnemonic(mnem).is_some_and(|a| a.is_div()) {
            o.class = Class::A;
            o.lat = match imm(2) {
                Some(d @ 4..=63) => d as usize,
                _ => return Err(format!("`{mnem}` needs a delay from 4 to 63")),
            };
            1
        } else if let Some(a) = AluOp::from_mnemonic(mnem) {
            (o.class, o.lat) = (Class::A, a.latency() as usize);
            1
        } else {
            match mnem {
                "nop" => return Ok(()),
                "con" | "none" => {
                    con = Some(Con {
                        text: code.split("->").next().unwrap_or("").trim().to_string(),
                        num: imm(0),
                        comment: comment.to_string(),
                    });
                    if let Some(Arg::Text(l)) = o.args.first()
                        && let Some(l) = l.strip_prefix('&')
                    {
                        // `finish` marks the EBB
                        let l = l.trim().to_string();
                        o.edge = Some(self.edge(&l)?);
                    }
                    o.class = Class::A;
                    1
                }
                "frame" => {
                    if self.ebbs.len() > 1 || !self.ebbs[0].ops.is_empty() {
                        return Err("`frame` is the first operation of a function".into());
                    }
                    let Some(n @ 0..) = imm(0) else {
                        return Err("`frame` needs a number of bytes".into());
                    };
                    if !self.defs.contains_key(STACK) {
                        return Err(
                            "where is the stack? `.def __sp` says where its pointer is".into()
                        );
                    }
                    o.args = vec![Arg::Text(n.to_string())];
                    o.class = Class::A;
                    results.push("");
                    results.truncate(2);
                    2
                }
                "pick" | "isnar" | "isnone" => {
                    o.class = Class::A;
                    1
                }
                "load" => {
                    o.class = Class::M;
                    o.lat = match imm(4) {
                        Some(d @ 3..=63) => d as usize,
                        _ => return Err("`load` needs a delay from 3 to 63".into()),
                    };
                    1
                }
                "fill" => {
                    (o.class, o.lat) = (Class::M, 3);
                    1
                }
                "store" | "spill" => {
                    o.class = Class::M;
                    0
                }
                "call" => match o.args.first() {
                    Some(Arg::Text(f)) => self.nres.get(f).copied().unwrap_or(0),
                    _ => return Err("`call` needs a function".into()),
                },
                // `-> n` is a count, `-> a, b` names the results
                "calli" => match results.as_slice() {
                    [r] if parse_imm(r, self.defs).is_some() => {
                        let n = parse_imm(r, self.defs).unwrap_or(0).max(0) as usize;
                        if n > MAX_ARGS {
                            return Err(format!("`calli` returns {n} values; {MAX_ARGS} at most"));
                        }
                        results.clear();
                        n
                    }
                    _ => results.len(),
                },
                "sys" => {
                    let sys = match imm(0) {
                        Some(c @ 0..=6) => MilOp::Sys(c as u8),
                        _ => return Err("`sys` needs a code from 0 to 6".into()),
                    };
                    let want = sys.belt_reads().len();
                    if o.args.len() - 1 != want || o.reads().count() != want {
                        return Err(format!(
                            "this `sys` reads {want} value(s): list them, b0 first, as in `sys 1, %fd, %buf, %len`"
                        ));
                    }
                    if let MilOp::Sys(c) = sys {
                        o.args[0] = Arg::Text(c.to_string());
                    }
                    sys.n_results(None)
                }
                "br" | "brt" | "brf" | "bri" | "retn" | "halt" => 0,
                "conform" | "rescue" => {
                    return Err(format!(
                        "`{mnem}` is for mspec to write: a branch says which values it brings, as in `br next(%a, %b)`"
                    ));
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
        if matches!(mnem, "spill" | "fill") {
            let n = match o.args.first() {
                Some(Arg::Text(s)) => s.strip_prefix('s').and_then(|n| parse_imm(n, self.defs)),
                _ => None,
            };
            let n = n.filter(|n| (0..Config::default().scratch as i64).contains(n));
            o.slot = Some(Slot::Fixed(
                n.ok_or("expected a scratchpad slot sN")? as usize
            ));
            o.args.remove(0);
        }
        for i in 0..drops {
            let v = match results.get(i) {
                Some(r) if !r.is_empty() => self.name(r),
                _ => self.unnamed(),
            };
            o.res.push(v);
        }
        let ebb = self.ebbs.len() - 1;
        if let Some(c) = con {
            self.cons.insert((ebb, self.ebbs[ebb].ops.len()), c);
        }
        o.above = std::mem::take(above);
        self.ebbs[ebb].ops.push(o);
        Ok(())
    }

    /// Finds out which value each name stands for.
    fn finish(mut self) -> Result<Func, String> {
        let find = |l: usize| self.marks.iter().position(|m| *m == self.labels[l]);
        // labels, and the ways from one EBB to the next that are not written
        let to: Vec<Option<usize>> = (0..self.labels.len()).map(find).collect();
        let arity: Vec<usize> = self.ebbs.iter().map(|e| e.params.len()).collect();
        let labels = &self.labels;
        for e in 0..self.ebbs.len() {
            let name = self.marks[e].clone();
            let mut taken = Vec::new();
            for (k, o) in self.ebbs[e].ops.iter_mut().enumerate() {
                let (line, is_con) = (o.line, o.is("con"));
                let Some(edge) = &mut o.edge else { continue };
                let label = &labels[edge.to];
                let Some(t) = to[edge.to] else {
                    return Err(format!("line {line}: no EBB `{label}` in this function"));
                };
                edge.to = t;
                if is_con {
                    if arity[t] != 0 {
                        return Err(format!(
                            "line {line}: `{label}` takes values, and a `bri` cannot bring any"
                        ));
                    }
                    taken.push((t, k));
                    o.edge = None;
                } else if edge.args.len() != arity[t] {
                    return Err(format!(
                        "line {line}: `{label}` takes {} value(s), and this branch brings {}",
                        arity[t],
                        edge.args.len()
                    ));
                }
            }
            for (t, k) in taken {
                self.ebbs[t].taken = true;
                let con = self.cons.get_mut(&(e, k)).unwrap();
                con.text = format!("con &{}", self.ebbs[t].name);
            }
            if !self.ebbs[e].ops.last().is_some_and(Op::ends) {
                match arity.get(e + 1) {
                    Some(0) => {}
                    Some(n) => {
                        return Err(format!(
                            "`{name}` goes on into `{}`, which takes {n} value(s): end it with a `br` that brings them",
                            self.marks[e + 1]
                        ));
                    }
                    None => return Err(format!("`{name}` has no end: the function stops there")),
                }
                let mut br = Op::new("br", Vec::new(), Class::F, 1);
                br.edge = Some(Edge {
                    to: e + 1,
                    args: Vec::new(),
                });
                self.ebbs[e].ops.push(br);
            }
        }

        // An EBB sees the names of those that every way to it goes through.
        let order = flow::order(&self.ebbs);
        let above = flow::dominators(&self.ebbs, &order);
        let mut vals: Vec<Value> = Vec::new();
        let mut used: HashMap<String, usize> = HashMap::new();
        let mut make = |name: &str, con: Option<Con>| {
            let base = if name.is_empty() { "v" } else { name };
            let n = used.entry(base.to_string()).or_insert(0);
            *n += 1;
            let mut unique = base.to_string();
            if *n > 1 || name.is_empty() {
                // ids has the names of the source
                unique = (*n..)
                    .map(|i| format!("{base}_{i}"))
                    .find(|c| !self.ids.contains_key(c))
                    .unwrap();
            }
            vals.push(Value {
                name: unique,
                con,
                stays: false,
            });
            vals.len() - 1
        };
        let mut known: Vec<HashMap<usize, Val>> = vec![HashMap::new(); self.ebbs.len()];
        for &e in &order {
            let ebb = &mut self.ebbs[e];
            let mut mine = HashMap::new();
            for p in &mut ebb.params {
                let v = make(&self.names[*p], None);
                mine.insert(*p, v);
                *p = v;
            }
            for (k, o) in ebb.ops.iter_mut().enumerate() {
                let line = o.line;
                for r in o.reads_mut() {
                    let mut at = e;
                    let mut v = mine.get(r);
                    while v.is_none() && above[at] != at {
                        at = above[at];
                        v = known[at].get(r);
                    }
                    *r = *v.ok_or_else(|| {
                        format!(
                            "line {line}: no value named `%{}` before this, on every way here",
                            self.names[*r]
                        )
                    })?;
                }
                let con = self.cons.remove(&(e, k));
                for r in &mut o.res {
                    let v = make(&self.names[*r], con.clone());
                    mine.insert(*r, v);
                    *r = v;
                }
            }
            known[e] = mine;
        }
        // those that nothing gets to are not named
        let mut seen = vec![false; self.ebbs.len()];
        order.iter().for_each(|&e| seen[e] = true);
        if self.ebbs[0].ops[0].is("frame") && flow::ways_in(&self.ebbs)[0] > 1 {
            return Err("a function with a `frame` cannot branch to its start".into());
        }
        let mut f = Func {
            stack: self.defs.get(STACK).copied(),
            tail: self.tail,
            ebbs: self.ebbs,
            vals,
        };
        flow::keep(&mut f, &seen);
        // what is in use at the start was not made on some way
        let live = flow::live(&f);
        match live[0].iter().find(|v| !f.ebbs[0].params.contains(v)) {
            Some(v) => Err(format!(
                "`%{}` is not made on every way to where it is read",
                f.vals[v].name
            )),
            None => Ok(f),
        }
    }
}
