//! The static belt model (docs: The belt is static) and the checks that use it
//! (docs: Checks and error codes).
//!
//! Belt occupancy is a static property of the instruction stream, so each EBB
//! can be checked independently starting from its declared entry arity. The
//! model never *invents* belt offsets — it only verifies the ones written.
//!
//! What is not declared is what is in flight when an EBB is entered, so that
//! is worked out first, from the EBBs before it (`flights`).
//!
//! Error codes:
//!
//! | code | check |
//! |------|-------|
//! | E1 | belt reference names a position holding no live value, or a `%name` \
//!        that is not on the belt here |
//! | E2 | EBB entry arity not satisfied on a predecessor edge |
//! | E3 | op not legal in its slot |
//! | E4 | read of a position no value has reached yet, with ops still in flight |
//! | E5 | `conform` > 6 positions / bad `rescue` mask |
//! | E6 | call/return arity disagrees with the declaration |
//! | E7 | scratchpad slot out of range |
//! | E8 | (warning) store overlaps an in-flight load's delay window |
//! | E9 | a result crosses an edge, and lands where not every way there brings \
//!        it, without a `retire`; or it is in flight at a `bri` |
//! | E10 | more under way in a slot than fit: one division in an ALU slot, \
//!         eight loads of a delay over 3 in M |
//! | E11 | `retire` with another count than the results that land there |

use std::collections::HashMap;

use millet_core::isa::{BrKind, Op, Slot};
use millet_core::{Config, Image};

use crate::asm::{NAMED, SrcOp, Target};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub code: &'static str,
    pub line: usize,
    pub msg: String,
    pub warning: bool,
}

impl Diag {
    pub fn err(code: &'static str, line: usize, msg: String) -> Diag {
        Diag {
            code,
            line,
            msg,
            warning: false,
        }
    }
    pub fn warn(code: &'static str, line: usize, msg: String) -> Diag {
        Diag {
            code,
            line,
            msg,
            warning: true,
        }
    }
    pub fn render(&self, path: &str) -> String {
        let kind = if self.warning { "warning" } else { "error" };
        if self.line == 0 {
            format!("{path}: {kind}[{}]: {}", self.code, self.msg)
        } else {
            format!("{path}:{}: {kind}[{}]: {}", self.line, self.code, self.msg)
        }
    }
}

/// The assembler's prediction of belt liveness at the entry of each bundle,
/// used for differential testing against the simulator's trace.
#[derive(Clone, Debug, Default)]
pub struct Prediction {
    pub live: Vec<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    id: u32,
    /// Index into `Ctx::names`, for a value written `-> name`.
    name: Option<u32>,
}

#[derive(Clone, Debug)]
struct Pend {
    retire_at: usize,
    /// Before the EBB's first bundle if it was in flight at the entry.
    issue: isize,
    slot: Slot,
    n: usize,
    /// How many come at least; fewer than `n` if a way into the EBB brings
    /// fewer.
    least: usize,
    line: usize,
    what: String,
    /// Names for the values this op will drop, in drop order.
    names: Vec<Option<u32>>,
    /// For loads: (address cell id, low byte offset, high byte offset).
    load_range: Option<(u32, i64, i64)>,
    /// How many places it takes in each slot's room (`Op::room`).
    far: [usize; 4],
}

/// Results in flight when control enters an EBB, landing together.
#[derive(Clone, Debug)]
struct Flight {
    /// The bundle they land in, counted from the EBB's first.
    at: usize,
    /// How many: at least and at most, over all the ways into the EBB.
    least: usize,
    most: usize,
    /// Names for them, in drop order. `most` of them.
    names: Vec<Option<u32>>,
    /// For messages: the oldest op among them, its line, how long ago it was.
    what: String,
    line: usize,
    age: isize,
    /// As in `Pend`: the most over all the ways.
    /// ponytail: ways that bring loads landing at different times are added up,
    /// so E10 may refuse a ninth load that would fit; no program needed it yet
    far: [usize; 4],
}

/// `into`, seen as what one more way into the EBB may also bring. Where two
/// ways bring different numbers, the oldest are the missing ones, because
/// `retire` puts its Nones there. True if that changed `into`.
fn merge(into: &mut Option<Vec<Flight>>, from: Vec<Flight>) -> bool {
    let Some(have) = into else {
        *into = Some(from);
        return true;
    };
    let mut changed = false;
    for h in have.iter_mut() {
        let other = from.iter().find(|f| f.at == h.at);
        let least = other.map_or(0, |f| f.least).min(h.least);
        changed |= least != h.least;
        h.least = least;
        let Some(f) = other else { continue };
        for (a, b) in h.far.iter_mut().zip(f.far) {
            changed |= b > *a;
            *a = b.max(*a);
        }
        if f.most > h.most {
            let mut names = f.names[..f.most - h.most].to_vec();
            names.append(&mut h.names);
            (h.names, h.most, changed) = (names, f.most, true);
            (h.what, h.line, h.age) = (f.what.clone(), f.line, f.age);
        }
        for (a, b) in h.names.iter_mut().rev().zip(f.names.iter().rev()) {
            if a.is_some() && a != b {
                (*a, changed) = (None, true);
            }
        }
    }
    for f in from {
        if have.iter().all(|h| h.at != f.at) {
            have.push(Flight { least: 0, ..f });
            changed = true;
        }
    }
    changed
}

struct Ctx<'a> {
    cfg: &'a Config,
    image: &'a Image,
    ebb_names: &'a [String],
    func_names: &'a [String],
    diags: Vec<Diag>,
    /// In `flights`: a name that does not resolve may stand for a result not
    /// known to be in flight yet, so the walk goes on to the EBB's end.
    looking: bool,
    next_id: u32,
    /// Interned value names; a `Cell` carries an index into this.
    names: Vec<String>,
    name_ids: HashMap<String, u32>,
}

impl Ctx<'_> {
    fn fresh(&mut self, name: Option<u32>) -> Cell {
        self.next_id += 1;
        Cell {
            id: self.next_id,
            name,
        }
    }
    fn intern(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.name_ids.get(s) {
            return i;
        }
        self.names.push(s.to_string());
        let i = self.names.len() as u32 - 1;
        self.name_ids.insert(s.to_string(), i);
        i
    }
    fn err(&mut self, code: &'static str, line: usize, msg: String) {
        self.diags.push(Diag::err(code, line, msg));
    }
    fn warn(&mut self, code: &'static str, line: usize, msg: String) {
        self.diags.push(Diag::warn(code, line, msg));
    }
}

type Belt = Vec<Option<Cell>>;

fn live_mask(belt: &Belt) -> u16 {
    let mut m = 0u16;
    for (i, c) in belt.iter().enumerate() {
        if c.is_some() {
            m |= 1 << i;
        }
    }
    m
}

/// Checks the belt discipline of every EBB, and — the same walk, since the
/// answer is the same one — rewrites `%name` operands in `bundles` to the
/// positions they stand for.
pub fn check(
    image: &Image,
    bundles: &mut [crate::asm::SrcBundle],
    ebb_names: &[String],
    ebb_args: &[Vec<String>],
    func_names: &[String],
    cfg: &Config,
) -> (Vec<Diag>, Prediction) {
    let mut ctx = Ctx {
        cfg,
        image,
        ebb_names,
        func_names,
        diags: Vec::new(),
        looking: false,
        next_id: 0,
        names: Vec::new(),
        name_ids: HashMap::new(),
    };
    let mut pred = Prediction {
        live: vec![0; bundles.len()],
    };

    // Which function each EBB belongs to: the most recent function entry.
    let mut func_of_ebb = vec![usize::MAX; image.ebbs.len()];
    let mut cur = usize::MAX;
    for e in 0..image.ebbs.len() {
        if let Some(f) = image.funcs.iter().position(|f| f.ebb as usize == e) {
            cur = f;
        }
        func_of_ebb[e] = cur;
    }

    let entry = flights(&mut ctx, bundles, ebb_args, &func_of_ebb, &mut pred);
    for (ei, entry) in entry.iter().enumerate() {
        check_ebb(
            &mut ctx,
            ei,
            bundles,
            ebb_args,
            &func_of_ebb,
            entry,
            &mut pred,
        );
    }

    (ctx.diags, pred)
}

/// What is in flight at the entry of every EBB. Each EBB is walked with what
/// is known so far, which says what it hands on; that goes on until nothing
/// changes. It ends: a result gets closer to landing with every edge.
fn flights(
    ctx: &mut Ctx,
    bundles: &[crate::asm::SrcBundle],
    ebb_args: &[Vec<String>],
    func_of_ebb: &[usize],
    pred: &mut Prediction,
) -> Vec<Vec<Flight>> {
    let n = ctx.image.ebbs.len();
    let mut entry: Vec<Option<Vec<Flight>>> = vec![None; n];
    // A call and a `bri` bring nothing.
    let mut todo: Vec<usize> = ctx.image.funcs.iter().map(|f| f.ebb as usize).collect();
    for so in bundles.iter().flat_map(|b| b.ops.iter().flatten()) {
        if let (Op::Con { imm }, Target::Ebb(_)) = (&so.op, &so.target) {
            todo.push(*imm as usize);
        }
    }
    for &e in &todo {
        entry[e] = Some(Vec::new());
    }
    // These walks are not the real one: they work on a copy, and what they
    // complain about is dropped.
    let diags = std::mem::take(&mut ctx.diags);
    ctx.looking = true;
    let mut copy = bundles.to_vec();
    let mut unreached = 0..n;
    loop {
        while let Some(e) = todo.pop() {
            let (start, end) = extent(ctx.image, e, bundles.len());
            copy[start..end].clone_from_slice(&bundles[start..end]);
            let known = entry[e].clone().unwrap_or_default();
            for (to, f) in check_ebb(ctx, e, &mut copy, ebb_args, func_of_ebb, &known, pred) {
                if merge(&mut entry[to], f) && !todo.contains(&to) {
                    todo.push(to);
                }
            }
        }
        match unreached.find(|&e| entry[e].is_none()) {
            Some(e) => {
                entry[e] = Some(Vec::new());
                todo.push(e);
            }
            None => break,
        }
    }
    ctx.diags = diags;
    ctx.looking = false;
    entry.into_iter().map(Option::unwrap_or_default).collect()
}

/// An EBB's bundles: from its first up to the next EBB's.
fn extent(image: &Image, ei: usize, bundles: usize) -> (usize, usize) {
    let start = image.ebbs[ei].bundle as usize;
    let next = image.ebbs.iter().map(|e| e.bundle as usize);
    (start, next.filter(|b| *b > start).min().unwrap_or(bundles))
}

/// Returns the EBBs control can go to from here, and what is in flight then.
fn check_ebb(
    ctx: &mut Ctx,
    ei: usize,
    bundles: &mut [crate::asm::SrcBundle],
    ebb_args: &[Vec<String>],
    func_of_ebb: &[usize],
    entry: &[Flight],
    pred: &mut Prediction,
) -> Vec<(usize, Vec<Flight>)> {
    let cfg = *ctx.cfg;
    let (start, end) = extent(ctx.image, ei, bundles.len());
    let args = ebb_args.get(ei).map(Vec::as_slice).unwrap_or(&[]);
    let mut edges = Vec::new();
    let arity = ctx.image.ebbs[ei].arity as usize;
    let mut belt: Belt = vec![None; cfg.belt];
    for i in 0..arity.min(cfg.belt) {
        let name = args.get(i).map(|n| ctx.intern(n));
        belt[i] = Some(ctx.fresh(name));
    }
    let mut pending: Vec<Pend> = entry
        .iter()
        .map(|f| Pend {
            retire_at: start + f.at,
            issue: start as isize - f.age,
            slot: Slot::A0, // no other entry lands with it
            n: f.most,
            least: f.least,
            line: f.line,
            what: f.what.clone(),
            names: f.names.clone(),
            load_range: None,
            far: f.far,
        })
        .collect();
    let ebb_name = ctx.ebb_names[ei].clone();
    // Bundle in which each name was last shifted off the belt, so a read that
    // just missed it can say by how much.
    let mut gone: HashMap<u32, usize> = HashMap::new();

    for t in start..end {
        pred.live[t] = live_mask(&belt);
        let entry_names = live_names(&belt);
        // Named by an op in *this* bundle: where a read cannot see those,
        // saying that beats "no such name".
        let dropped_here: Vec<u32> = bundles[t]
            .ops
            .iter()
            .flatten()
            .flat_map(|so| so.results.iter())
            .map(|n| ctx.intern(n))
            .collect();

        // The belt as the bundle's phases see it (docs: Phases). For ALU ops and a
        // load, `ready`: its constants are on it. For a store, a spill and
        // slot F, `belt` from here on: everything has dropped that lands at
        // the end of this bundle, but for what slot F itself returns. That is
        // in (issuing bundle, slot) order (docs: Drop order).
        let mut ready = belt.clone();
        pending.sort_by_key(|p| (p.issue, p.slot));
        for p in pending.iter().filter(|p| p.retire_at == t) {
            for name in &p.names {
                push(&mut belt, ctx.fresh(*name));
            }
        }
        for slot in [Slot::A0, Slot::A1] {
            if let Some(so) = &bundles[t].ops[slot.index()]
                && so.op.latency() == Some(1)
                && so.op.allowed_in(slot)
            {
                let name = so.results.first().map(|n| ctx.intern(n));
                let c = ctx.fresh(name);
                push(&mut belt, c);
                if so.op.is_const() {
                    push(&mut ready, c);
                }
            }
        }

        let left = |belt: &Belt, gone: &mut HashMap<u32, usize>| {
            for &id in &entry_names {
                if find_name(belt, id).is_none() {
                    gone.insert(id, t);
                }
            }
        };
        left(&belt, &mut gone);

        let mut shape_ok = true;
        for slot in Slot::ALL {
            let Some(so) = bundles[t].ops[slot.index()].as_mut() else {
                continue;
            };
            let writer = so.op.is_writer();
            let view = if writer { &belt } else { &ready };
            let named_ok = resolve_names(ctx, view, so, &gone, &dropped_here, t);
            let (op, line) = (&so.op, so.line);
            if op.is_reshape() {
                shape_ok = named_ok;
            }

            if !op.allowed_in(slot) {
                ctx.err(
                    "E3",
                    line,
                    format!("`{}` is not legal in slot {}", mnemonic(op), slot.tag()),
                );
            }

            if named_ok {
                let late = pending.iter().find(|p| !writer || p.retire_at > t);
                for r in op.belt_reads() {
                    read_check(ctx, view, late, r, line, op);
                }
            }

            // Op-specific static checks.
            let mut callee_nres = None;
            match op {
                Op::Spill { slot: s, .. } | Op::Fill { slot: s } => {
                    if *s as usize >= cfg.scratch {
                        ctx.err(
                            "E7",
                            line,
                            format!("scratchpad slot s{s} out of range (0..{})", cfg.scratch - 1),
                        );
                    }
                }
                Op::Call { target, args } => match ctx.image.funcs.get(*target as usize) {
                    Some(f) => {
                        if f.arity as usize != args.len() {
                            ctx.err(
                                "E6",
                                line,
                                format!(
                                    "`{}` declares arity {} but the call passes {} argument(s)",
                                    ctx.func_names[*target as usize],
                                    f.arity,
                                    args.len()
                                ),
                            );
                        }
                        callee_nres = Some(f.nres as usize);
                    }
                    None => ctx.err("E6", line, "call target index out of range".into()),
                },
                // The callee is unknown, so the arity/nres agreement is the
                // simulator's to enforce; statically, `nres` is simply taken
                // at its word so the belt stays predictable.
                Op::CallI { nres, args, .. } => {
                    if args.len() > millet_core::isa::MAX_ARGS
                        || *nres as usize > millet_core::isa::MAX_ARGS
                    {
                        ctx.err(
                            "E6",
                            line,
                            format!(
                                "`calli` passes {} argument(s) and takes {nres} result(s); max 3 each",
                                args.len()
                            ),
                        );
                    }
                    callee_nres = Some(*nres as usize);
                }
                Op::Retn { res } => {
                    let fi = func_of_ebb[ei];
                    if fi == usize::MAX {
                        ctx.err("E6", line, "`retn` outside any function".into());
                    } else {
                        let want = ctx.image.funcs[fi].nres as usize;
                        if want != res.len() {
                            ctx.err(
                                "E6",
                                line,
                                format!(
                                    "`{}` declares {} result(s) but this `retn` returns {}",
                                    ctx.func_names[fi],
                                    want,
                                    res.len()
                                ),
                            );
                        }
                    }
                }
                Op::Conform(list) => {
                    if list.is_empty() || list.len() > millet_core::isa::MAX_CONFORM {
                        ctx.err(
                            "E5",
                            line,
                            format!("conform takes 1..6 positions, found {}", list.len()),
                        );
                    }
                }
                Op::Rescue(mask) => {
                    if (*mask as u32) >> cfg.belt != 0 {
                        ctx.err(
                            "E5",
                            line,
                            format!(
                                "rescue mask {mask:#06x} selects positions beyond b{}",
                                cfg.belt - 1
                            ),
                        );
                    }
                }
                Op::Store {
                    addr,
                    offset,
                    width,
                    ..
                } => {
                    // E8: does this store land inside an in-flight load's window?
                    let sid = view.get(*addr as usize).and_then(|c| *c).map(|c| c.id);
                    if let Some(sid) = sid {
                        let (slo, shi) = (*offset as i64, *offset as i64 + *width as i64);
                        let hits: Vec<(usize, String)> = pending
                            .iter()
                            // one that lands here has done so before the store
                            .filter(|p| p.retire_at > t)
                            .filter_map(|p| {
                                let (lid, llo, lhi) = p.load_range?;
                                if lid == sid && slo < lhi && llo < shi {
                                    Some((p.line, p.what.clone()))
                                } else {
                                    None
                                }
                            })
                            .collect();
                        for (lline, what) in hits {
                            ctx.warn(
                                "E8",
                                line,
                                format!(
                                    "this store overlaps the delay window of the {what} issued at line {lline}; \
                                     that load sampled memory at issue and will not see it"
                                ),
                            );
                        }
                    }
                }
                _ => {}
            }

            // E10: a slot has room for so many slow ops at a time.
            if let Some(room) = op.room() {
                let busy = || {
                    pending
                        .iter()
                        .filter(|p| p.far[slot.index()] > 0 && p.retire_at > t)
                };
                if busy().map(|p| p.far[slot.index()]).sum::<usize>() >= room
                    && let Some(p) = busy().min_by_key(|p| p.retire_at)
                {
                    let (left, what, at) = (p.retire_at - t, &p.what, p.line);
                    let msg = if room == 1 {
                        format!(
                            "slot {} is still busy with the `{what}` of line {at}, which lands {left} \
                             bundle(s) later; use the other ALU slot, or issue this one once that has landed",
                            slot.tag()
                        )
                    } else {
                        format!(
                            "{room} loads with a delay over 3 are under way already, and no more fit; \
                             the next to land is that of line {at}, {left} bundle(s) later"
                        )
                    };
                    ctx.err("E10", line, msg);
                }
            }

            // Schedule the results.
            let n = op.n_results(callee_nres);
            let names: Vec<Option<u32>> = match so.results.len() {
                0 => vec![None; n],
                k if k == n => so.results.iter().map(|r| Some(ctx.intern(r))).collect(),
                k => {
                    ctx.err(
                        "E0",
                        line,
                        format!(
                            "`{}` drops {n} value(s) but {k} name(s) follow `->`",
                            mnemonic(op)
                        ),
                    );
                    vec![None; n]
                }
            };
            if n > 0 {
                let lat = op.latency().unwrap_or(1) as usize;
                let load_range = match op {
                    Op::Load {
                        addr,
                        offset,
                        width,
                        ..
                    } => view
                        .get(*addr as usize)
                        .and_then(|c| *c)
                        .map(|c| (c.id, *offset as i64, *offset as i64 + *width as i64)),
                    _ => None,
                };
                let mut far = [0; 4];
                far[slot.index()] = op.room().is_some() as usize;
                let p = Pend {
                    retire_at: t + lat - 1,
                    issue: t as isize,
                    slot,
                    n,
                    least: n,
                    line,
                    what: mnemonic(op).to_string(),
                    names,
                    load_range,
                    far,
                };
                if p.retire_at > t {
                    pending.push(p);
                } else if slot == Slot::F {
                    for name in p.names {
                        push(&mut belt, ctx.fresh(name));
                    }
                }
            }
        }

        // What landed from earlier bundles.
        let (mut least, mut most, mut unsure) = (0, 0, None);
        for p in pending.extract_if(.., |p| p.retire_at == t) {
            (least, most) = (least + p.least, most + p.n);
            if p.least < p.n {
                unsure = Some(format!("`{}` from line {}", p.what, p.line));
            }
        }
        let retires: Vec<(u8, usize)> = bundles[t]
            .ops
            .iter()
            .flatten()
            .filter_map(|so| match so.op {
                Op::Retire { n } => Some((n, so.line)),
                _ => None,
            })
            .collect();
        // After a `retn` nobody looks at this belt again.
        let last = matches!(
            &bundles[t].ops[Slot::F.index()],
            Some(so) if matches!(so.op, Op::Retn { .. })
        );
        match retires[..] {
            [] => {
                if let Some(what) = unsure.filter(|_| !last) {
                    ctx.err(
                        "E9",
                        bundles[t].line,
                        format!(
                            "{what} lands at the end of this bundle, but not on every way here: \
                             the belt would not always be the same. Add `retire {most}`, \
                             which drops a None for each missing result"
                        ),
                    );
                }
            }
            [(n, line)] if n as usize != most => {
                let least = if least < most {
                    format!("{least} to ")
                } else {
                    String::new()
                };
                ctx.err(
                    "E11",
                    line,
                    format!(
                        "`retire {n}`, but {least}{most} result(s) from earlier bundles land here"
                    ),
                );
            }
            [_] => {}
            [_, (_, line), ..] => {
                ctx.err("E11", line, "one `retire` per bundle".into());
            }
        }

        // Reshape, applied last against the post-drop belt (docs: Reshaping the belt).
        if !shape_ok && !ctx.looking {
            return edges;
        }
        if let Some(so) = &bundles[t].ops[Slot::F.index()] {
            match &so.op {
                Op::Conform(list) => {
                    let mut nb: Belt = vec![None; cfg.belt];
                    for (i, p) in list.iter().enumerate() {
                        match belt.get(*p as usize).and_then(|c| *c) {
                            Some(c) => nb[i] = Some(c),
                            None => ctx.err(
                                "E1",
                                so.line,
                                format!("conform names b{p}, which holds no live value after this bundle's drops"),
                            ),
                        }
                    }
                    belt = nb;
                }
                Op::Rescue(mask) => {
                    let mut nb: Belt = vec![None; cfg.belt];
                    let mut k = 0;
                    for i in 0..cfg.belt {
                        if mask & (1 << i) == 0 {
                            continue;
                        }
                        match belt[i] {
                            Some(c) => {
                                nb[k] = Some(c);
                                k += 1;
                            }
                            None => {
                                ctx.err(
                                    "E1",
                                    so.line,
                                    format!("rescue selects b{i}, which holds no live value after this bundle's drops"),
                                );
                                k += 1;
                            }
                        }
                    }
                    belt = nb;
                }
                _ => {}
            }
        }

        left(&belt, &mut gone);

        // Control transfer out of this EBB.
        let fop = bundles[t].ops[Slot::F.index()].as_ref();
        let is_last = t + 1 == end;
        let mut terminated = false;

        if let Some(so) = fop {
            match &so.op {
                Op::Br { kind, target, .. } => {
                    edges.extend(edge_check(
                        ctx,
                        &belt,
                        &pending,
                        *target as usize,
                        so.line,
                        t,
                    ));
                    terminated = *kind == BrKind::Always;
                }
                // The target set of a `bri` is not known statically, so E2
                // cannot run on this edge — the simulator enforces the entry
                // arity instead. And nobody there would expect a result.
                Op::BrI { .. } => {
                    if !pending.is_empty() {
                        let what = describe_pending(&pending);
                        ctx.err(
                            "E9",
                            so.line,
                            format!(
                                "`bri` leaves EBB `{ebb_name}` with {what} still in flight; \
                                 its target is not known, so every operation must retire before it"
                            ),
                        );
                    }
                    terminated = true;
                }
                Op::Retn { .. } => {
                    // What crossed an edge was started before anyone knew
                    // that this is where it ends: a loop's last iterations.
                    pending.retain(|p| p.issue >= start as isize);
                    if !pending.is_empty() {
                        let what = describe_pending(&pending);
                        ctx.warn(
                            "E9",
                            so.line,
                            format!(
                                "`retn` with {what} still in flight; their results are discarded"
                            ),
                        );
                    }
                    terminated = true;
                }
                Op::Halt => terminated = true,
                Op::Sys(0 | 6) => terminated = true,
                _ => {}
            }
        }

        if terminated {
            if !is_last {
                ctx.warn(
                    "E0",
                    bundles[t + 1].line,
                    "unreachable bundle: the previous bundle ends control flow".into(),
                );
            }
            return edges;
        }

        if is_last {
            // Fall-through into the next EBB is a real edge (docs: Blocks and edges).
            if t + 1 >= bundles.len() {
                ctx.err(
                    "E0",
                    bundles[t].line,
                    format!(
                        "EBB `{ebb_name}` runs off the end of the program without a terminator"
                    ),
                );
                return edges;
            }
            let target = ctx
                .image
                .ebb_at(t as u32 + 1)
                .expect("bundle after an EBB must start an EBB");
            let line = fop.map(|o| o.line).unwrap_or(bundles[t].line);
            edges.extend(edge_check(ctx, &belt, &pending, target, line, t));
            return edges;
        }
    }
    edges
}

fn push(belt: &mut Belt, c: Cell) {
    belt.rotate_right(1);
    belt[0] = Some(c);
}

fn live_names(belt: &Belt) -> Vec<u32> {
    belt.iter().flatten().filter_map(|c| c.name).collect()
}

/// The most recently dropped live value carrying `id`; a name written twice
/// shadows the earlier one.
fn find_name(belt: &Belt, id: u32) -> Option<usize> {
    belt.iter()
        .enumerate()
        .filter_map(|(i, c)| (*c).filter(|c| c.name == Some(id)).map(|c| (i, c.id)))
        .max_by_key(|(_, cid)| *cid)
        .map(|(i, _)| i)
}

/// Rewrite this op's `%name` operands into the positions they hold right now.
/// False if one of them did not resolve, in which case the caller skips the
/// position checks — they would be about a position nobody wrote.
fn resolve_names(
    ctx: &mut Ctx,
    belt: &Belt,
    so: &mut SrcOp,
    gone: &HashMap<u32, usize>,
    dropped_here: &[u32],
    t: usize,
) -> bool {
    if so.names.is_empty() {
        return true;
    }
    let (line, names, writer) = (so.line, &so.names, so.op.is_writer());
    let mut ok = true;
    each_read(&mut so.op, &mut |p: &mut u8| {
        if *p < NAMED {
            return;
        }
        let name = &names[(*p & !NAMED) as usize];
        let id = ctx.intern(name);
        if let Some(i) = find_name(belt, id) {
            *p = i as u8;
            return;
        }
        ok = false;
        let mut msg = if dropped_here.contains(&id) {
            let who = match writer {
                true => {
                    "stores, spills and slot F see what the other slots drop, not a call's results"
                }
                false => "ALU ops and loads see the bundle's constants, not its other results",
            };
            format!("`%{name}` is dropped by this same bundle, too late to be read here: {who}")
        } else if let Some(g) = gone.get(&id) {
            match t - g {
                0 => format!("`%{name}` falls off the belt in this bundle, before it is read here"),
                n => format!("`%{name}` fell off the belt {n} bundle(s) ago"),
            }
        } else {
            format!("no value named `%{name}` is in scope here")
        };
        let live: Vec<String> = live_names(belt)
            .iter()
            .map(|n| format!("%{}", ctx.names[*n as usize]))
            .collect();
        if !live.is_empty() {
            msg += &format!("; live here: {}", live.join(" "));
        }
        ctx.err("E1", line, msg);
    });
    ok
}

/// Every belt read operand, mutably. `conform`'s list counts as reads.
fn each_read(op: &mut Op, visit: &mut dyn FnMut(&mut u8)) {
    match op {
        Op::Alu { a, b, .. } | Op::Div { a, b, .. } => {
            visit(a);
            visit(b);
        }
        Op::Pick { c, t, f } => {
            visit(c);
            visit(t);
            visit(f);
        }
        Op::IsNar { a } | Op::IsNone { a } => visit(a),
        Op::Load { addr, .. } => visit(addr),
        Op::Store { addr, val, .. } => {
            visit(addr);
            visit(val);
        }
        Op::Spill { val, .. } => visit(val),
        Op::Br { cond, .. } => visit(cond),
        Op::BrI { target } => visit(target),
        Op::Call { args, .. } => {
            for a in args {
                visit(a);
            }
        }
        Op::CallI { target, args, .. } => {
            visit(target);
            for a in args {
                visit(a);
            }
        }
        Op::Retn { res } => {
            for r in res {
                visit(r);
            }
        }
        Op::Conform(list) => {
            for p in list {
                visit(p);
            }
        }
        _ => {}
    }
}

fn mnemonic(op: &Op) -> String {
    millet_core::isa::format_op(op, &|i| format!("ebb{i}"), &|i| format!("fn{i}"))
        .split_whitespace()
        .next()
        .unwrap_or("?")
        .to_string()
}

fn describe_pending(pending: &[Pend]) -> String {
    let names: Vec<String> = pending
        .iter()
        .map(|p| format!("`{}` from line {}", p.what, p.line))
        .collect();
    names.join(", ")
}

fn read_check(ctx: &mut Ctx, belt: &Belt, late: Option<&Pend>, pos: u8, line: usize, op: &Op) {
    let p = pos as usize;
    if p >= belt.len() {
        ctx.err(
            "E1",
            line,
            format!("b{p} is beyond this machine's {}-position belt", belt.len()),
        );
        return;
    }
    if belt[p].is_some() {
        return;
    }
    if let Some(pend) = late {
        ctx.err(
            "E4",
            line,
            format!(
                "`{}` reads b{p}, which holds no value yet — `{}` from line {} is still in flight \
                 and retires at the end of bundle +{}",
                mnemonic(op),
                pend.what,
                pend.line,
                pend.retire_at as isize - pend.issue
            ),
        );
    } else {
        ctx.err(
            "E1",
            line,
            format!(
                "`{}` reads b{p}, which holds no live value (never dropped since this EBB's entry, \
                 or truncated away by the entry arity)",
                mnemonic(op)
            ),
        );
    }
}

/// The edge out of bundle `t`: the target, and what is in flight on arrival.
fn edge_check(
    ctx: &mut Ctx,
    belt: &Belt,
    pending: &[Pend],
    target: usize,
    line: usize,
    t: usize,
) -> Option<(usize, Vec<Flight>)> {
    let Some(te) = ctx.image.ebbs.get(target) else {
        ctx.err("E2", line, "branch target index out of range".into());
        return None;
    };
    let mut flying: Vec<&Pend> = pending.iter().collect();
    flying.sort_by_key(|p| (p.retire_at, p.issue, p.slot));
    let mut out: Vec<Flight> = Vec::new();
    for p in flying {
        let at = p.retire_at - (t + 1);
        if out.last().is_none_or(|f| f.at != at) {
            out.push(Flight {
                at,
                least: 0,
                most: 0,
                names: Vec::new(),
                what: p.what.clone(),
                line: p.line,
                age: t as isize + 1 - p.issue,
                far: [0; 4],
            });
        }
        let f = out.last_mut().expect("just pushed");
        f.least += p.least;
        f.most += p.n;
        f.names.extend(&p.names);
        for (a, b) in f.far.iter_mut().zip(p.far) {
            *a += b;
        }
    }
    let k = te.arity as usize;
    let name = ctx.ebb_names[target].clone();
    for i in 0..k.min(belt.len()) {
        if belt[i].is_none() {
            ctx.err(
                "E2",
                line,
                format!(
                    "edge to `{name}` must deliver {k} value(s) in b0..b{}, but b{i} holds no live value",
                    k - 1
                ),
            );
            break;
        }
    }
    // Values above the arity are *not* an error: truncation is
    // machine-enforced (docs: Blocks and edges), and the standard loop idiom deliberately
    // leaves the branch condition sitting just above the carried set —
    // the reshape has to happen in the bundle before the branch, so the
    // condition cannot be anywhere else.
    Some((target, out))
}
