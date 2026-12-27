//! A limit study: how many bundles would a program need on a member with more
//! slots, if every EBB visit were scheduled again?
//!
//! `msim --ilp` records every op the program executes, with the op that
//! produced each operand. This module places those ops again, visit by visit,
//! into bundles of a given width: each as early as its operands, memory order
//! and the free slots allow, in program order. Then ops are moved as late as
//! their readers allow, so a value does not sit on the belt longer than it has
//! to. It is a schedule a programmer could write for that member without
//! changing the algorithm, if its belt is long enough; not always the best one.
//!
//! The rules it keeps:
//! - latencies are the ISA's; an op can issue once its operands have dropped,
//!   and in the bundle they drop in if it is a store, a spill or an F op, or
//!   if the operand is a constant (the phases of a bundle);
//! - one F op per bundle, in program order; a branch, `retn` or exit waits
//!   until everything issued before it has retired (no value is in flight
//!   across an edge, E9), and nothing issued after it may be in flight at it;
//! - a `conform` or `rescue` waits until everything before it has dropped, and
//!   what comes after it goes in later bundles;
//! - a store, `call` or `sys` stays after the branches before it; loads and
//!   ALU ops may move above a branch that was not taken (they are speculable);
//! - memory and scratchpad: a load after a store to an overlapping address
//!   waits a bundle; a store waits for earlier loads and stores it overlaps.
//!   Addresses are the ones the run used, so this is perfect disambiguation;
//! - `call` and `sys` touch all of memory.
//!
//! Spills and fills exist because values fall off the end of the belt, and
//! how far a value travels depends on the schedule. So there are two answers:
//! with every spill and fill the program has (`spills: true`), and with none
//! of them, a fill's reader reading the spilled value itself, as on a belt
//! long enough to need no scratchpad. Neither schedule is held to a belt
//! length: `Result::reach` says how long a belt each one needs. That is a
//! property of these simple schedules, not a lower bound: another order, or a
//! few more spills, can give the same speed on a shorter belt. To see what a
//! member does with a fixed belt length, use `mspec --table`.
//!
//! What it does not do: move ops between EBB visits (no software pipelining),
//! or add spills a wider schedule would need.

use std::collections::HashMap;

/// Scratchpad slot `s` is ordered as memory address `SCRATCH + 8 s`.
pub const SCRATCH: u64 = 0xfff0_0000_0000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    A,
    M,
    F,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctl {
    None,
    /// A branch, taken or not, `retn`, `halt`, `sys 0`.
    Transfer,
    Call,
    Sys,
}

/// An operand: the recorded op that dropped it (1-based; 0 if it came from
/// outside the frame), and where it sat on the belt when the visit began.
#[derive(Clone, Copy, Debug)]
pub struct Dep {
    pub id: u32,
    pub pos: u8,
}

#[derive(Clone, Debug)]
pub struct IlpOp {
    /// The EBB visit it ran in; every visit has its own number.
    pub region: u32,
    pub class: Class,
    pub lat: u8,
    /// Values it drops: 1 for most ops, the result count for a call.
    pub drops: u8,
    pub deps: Vec<Dep>,
    /// Address, length, store.
    pub mem: Option<(u64, u32, bool)>,
    pub ctl: Ctl,
    /// mul, div, divu, rem, remu.
    pub mul: bool,
    pub spill: bool,
    /// For a fill: the operand the slot was last spilled from, and the spill
    /// that put it there (1-based, 0 if none).
    pub alias: Option<Dep>,
    pub spilled_by: u32,
}

/// One member: ALU slots, memory slots. There is always one F slot.
/// `spills`: keep the program's spills and fills.
#[derive(Clone, Copy, Debug)]
pub struct Width {
    pub alu: usize,
    pub mem: usize,
    pub spills: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Result {
    pub bundles: u64,
    /// The deepest belt position any operand is read from, plus one.
    pub reach: usize,
}

/// The recorded ops of each EBB visit, in program order.
pub fn visits(ops: &[IlpOp]) -> Vec<Vec<usize>> {
    let n = ops.iter().map(|o| o.region as usize).max().unwrap_or(0) + 1;
    let mut v = vec![Vec::new(); n];
    for (i, o) in ops.iter().enumerate() {
        v[o.region as usize].push(i);
    }
    v.retain(|x: &Vec<usize>| !x.is_empty());
    v
}

/// Schedule every visit for width `w`.
pub fn schedule(ops: &[IlpOp], visits: &[Vec<usize>], w: Width) -> Result {
    let mut res = Result::default();
    let mut issue = vec![0usize; ops.len()];
    // free[i]: spill or fill i is left out
    let free: Vec<bool> = ops
        .iter()
        .map(|o| !w.spills && (o.spill || o.alias.is_some()))
        .collect();
    for idx in visits {
        let bundles = place(ops, idx, w, &mut issue, &free);
        res.bundles += bundles as u64;
        res.reach = res.reach.max(reach(ops, idx, &issue, bundles, &free));
    }
    res
}

type Src = std::result::Result<usize, usize>;

/// Where an operand comes from: `Ok(op)` for an op of this visit, `Err(pos)`
/// for a value on the belt at entry. Fills that are left out are looked
/// through. A value that reaches the visit through the scratchpad is taken
/// to be an entry value at b0.
fn source(ops: &[IlpOp], mut d: Dep, region: u32, free: &[bool]) -> Src {
    let mut through = false;
    while d.id != 0 {
        let p = d.id as usize - 1;
        if ops[p].region != region || !free[p] {
            break;
        }
        match ops[p].alias {
            Some(a) => {
                through = true;
                d = a;
            }
            None => break,
        }
    }
    if d.id != 0 && ops[d.id as usize - 1].region == region {
        Ok(d.id as usize - 1)
    } else if through {
        Err(0)
    } else {
        Err(d.pos as usize)
    }
}

/// Place the ops of one visit; returns its length in bundles.
fn place(ops: &[IlpOp], idx: &[usize], w: Width, issue: &mut [usize], free: &[bool]) -> usize {
    let region = ops[idx[0]].region;
    let placed: Vec<usize> = idx.iter().copied().filter(|&i| !free[i]).collect();
    if placed.is_empty() {
        return 0;
    }
    let mut used: Vec<[usize; 3]> = Vec::new();
    let cap = [w.alu, w.mem, 1];
    let mut last_f: Option<usize> = None;
    let mut retire_max = 0usize; // last bundle anything placed so far retires in
    let mut branches: Vec<usize> = Vec::new();
    let mut last_branch: Option<usize> = None;
    let mut mems: Vec<(usize, usize)> = Vec::new(); // placed memory ops: op, issue
    let mut barrier: Option<usize> = None; // last call or sys
    let mut any = false;
    let mut after = 0; // what follows a `conform` comes in a later bundle
    // A constant is placed together with its first reader, in the latest free
    // slot up to it: where it would be written, rather than at the top where
    // it would ride the belt down.
    let lazy = |i: usize| is_const(&ops[i]);
    let mut waiting: std::collections::HashSet<usize> =
        placed.iter().copied().filter(|&i| lazy(i)).collect();

    for &i in &placed {
        if lazy(i) {
            continue;
        }
        let o = &ops[i];
        let conform = is_conform(o);
        let mut t = after;
        let mut consts = Vec::new();
        for d in &o.deps {
            if let Ok(p) = source(ops, *d, region, free) {
                if waiting.contains(&p) {
                    if !consts.contains(&p) {
                        consts.push(p);
                    }
                } else {
                    t = t.max(issue[p] + gap(&ops[p], o));
                }
            }
        }
        if o.class == Class::F {
            if let Some(f) = last_f {
                t = t.max(f + 1);
            }
            if (o.ctl == Ctl::Transfer || conform) && any {
                t = t.max(retire_max);
            }
        }
        let barrier_op = matches!(o.ctl, Ctl::Call | Ctl::Sys);
        let is_store = o.mem.is_some_and(|m| m.2);
        if (is_store || barrier_op)
            && let Some(b) = last_branch
        {
            t = t.max(b + 1);
        }
        if let Some(b) = barrier
            && (o.mem.is_some() || barrier_op)
        {
            t = t.max(b + 1);
        }
        if barrier_op {
            for &(_, e) in &mems {
                t = t.max(e);
            }
        }
        if let Some(m) = o.mem {
            for &(j, e) in &mems {
                let em = ops[j].mem.unwrap();
                if overlap(m, em) && (m.2 || em.2) {
                    // a load sees stores from earlier bundles only; a store
                    // must not be seen by an earlier load
                    t = t.max(if em.2 { e + 1 } else { e });
                }
            }
        }
        // Find a bundle with a free slot, where it is not in flight at a
        // branch, and with room for its constants before it.
        let c = o.class as usize;
        let lat = o.lat as usize;
        loop {
            if used.len() <= t {
                used.resize(t + 1, [0; 3]);
            }
            if used[t][c] >= cap[c] {
                t += 1;
                continue;
            }
            if let Some(&b) = branches.iter().find(|&&b| b >= t && t + lat - 1 > b) {
                t = b + 1;
                continue;
            }
            let mut put = Vec::new();
            for &p in &consts {
                match (0..=t).rev().find(|&s| used[s][0] < cap[0]) {
                    Some(s) => {
                        used[s][0] += 1;
                        put.push((p, s));
                    }
                    None => break,
                }
            }
            if put.len() < consts.len() {
                for (_, s) in put {
                    used[s][0] -= 1;
                }
                t += 1;
                continue;
            }
            for (p, s) in put {
                issue[p] = s;
                waiting.remove(&p);
            }
            break;
        }
        used[t][c] += 1;
        issue[i] = t;
        any = true;
        retire_max = retire_max.max(t + lat - 1);
        if o.class == Class::F {
            last_f = Some(t);
        }
        if conform {
            after = t + 1;
        }
        if o.ctl == Ctl::Transfer {
            branches.push(t);
            last_branch = Some(t);
        }
        if barrier_op {
            barrier = Some(t);
        }
        if o.mem.is_some() {
            mems.push((i, t));
        }
    }
    // Constants nothing here reads: they leave the visit on the belt.
    for &p in placed.iter().filter(|p| waiting.contains(p)) {
        let mut t = 0;
        while used.get(t).is_some_and(|u| u[0] >= cap[0]) {
            t += 1;
        }
        if used.len() <= t {
            used.resize(t + 1, [0; 3]);
        }
        used[t][0] += 1;
        issue[p] = t;
        retire_max = retire_max.max(t);
    }
    let bundles = retire_max.max(last_f.unwrap_or(0)) + 1;
    sink(ops, &placed, issue, &mut used, cap, &branches, free);
    bundles
}

/// An ALU op without operands: `con` or `none`.
fn is_const(o: &IlpOp) -> bool {
    o.class == Class::A && o.deps.is_empty() && o.lat == 1
}

/// Reads the belt after its own bundle's drops: F ops, stores and spills.
fn is_writer(o: &IlpOp) -> bool {
    o.class == Class::F || o.mem.is_some_and(|m| m.2)
}

/// How many bundles after `from` the op `to` can issue, if it reads its result.
fn gap(from: &IlpOp, to: &IlpOp) -> usize {
    from.lat as usize - usize::from(is_const(from) || is_writer(to))
}

/// A `conform` or `rescue`: drops from the belt whatever it does not list.
fn is_conform(o: &IlpOp) -> bool {
    o.class == Class::F && o.ctl == Ctl::None
}

fn overlap(a: (u64, u32, bool), b: (u64, u32, bool)) -> bool {
    a.0 < b.0.wrapping_add(b.1 as u64) && b.0 < a.0.wrapping_add(a.1 as u64)
}

/// Move ALU ops and fills as late as their readers allow, latest first, so
/// that a `con` hoisted to the top of a visit does not hold a belt position
/// all the way down. Ops nothing in the visit reads stay where they are.
fn sink(
    ops: &[IlpOp],
    placed: &[usize],
    issue: &mut [usize],
    used: &mut [[usize; 3]],
    cap: [usize; 3],
    branches: &[usize],
    free: &[bool],
) {
    let region = ops[placed[0]].region;
    let mut readers: HashMap<usize, Vec<usize>> = HashMap::new();
    for &i in placed {
        for d in &ops[i].deps {
            if let Ok(p) = source(ops, *d, region, free) {
                readers.entry(p).or_default().push(i);
            }
        }
    }
    let mut next_transfer = usize::MAX; // the first transfer after, in program order
    for (k, &i) in placed.iter().enumerate().rev() {
        let o = &ops[i];
        if o.ctl == Ctl::Transfer {
            next_transfer = issue[i];
            continue;
        }
        let fill = o.alias.is_some();
        if !(o.class == Class::A || fill) {
            continue;
        }
        // readers come later in program order, so they have already moved
        let Some(rs) = readers.get(&i) else { continue };
        let last = |&r: &usize| issue[r] - gap(o, &ops[r]);
        let mut deadline = rs.iter().map(last).min().unwrap();
        let lat = o.lat as usize;
        if next_transfer != usize::MAX {
            deadline = deadline.min(next_transfer + 1 - lat);
        }
        if fill {
            // a later spill to the slot must come no earlier than the fill
            for &j in &placed[k + 1..] {
                if ops[j].spill && ops[j].mem.unwrap().0 == o.mem.unwrap().0 {
                    deadline = deadline.min(issue[j]);
                }
            }
        }
        let c = o.class as usize;
        for t in (issue[i] + 1..=deadline).rev() {
            let at_branch = branches.iter().any(|&b| b >= t && t + lat - 1 > b);
            if used[t][c] < cap[c] && !at_branch {
                used[issue[i]][c] -= 1;
                used[t][c] += 1;
                issue[i] = t;
                break;
            }
        }
    }
}

/// How deep into the belt the visit reads, plus one. Drops at a bundle's end
/// are ordered by issue bundle, then class (A, M, F), then program order.
fn reach(ops: &[IlpOp], idx: &[usize], issue: &[usize], bundles: usize, free: &[bool]) -> usize {
    let region = ops[idx[0]].region;
    let placed: Vec<usize> = idx.iter().copied().filter(|&i| !free[i]).collect();
    let mut drops: Vec<(usize, usize, Class, usize)> = placed
        .iter()
        .filter(|&&i| ops[i].drops > 0)
        .map(|&i| {
            (
                issue[i] + ops[i].lat as usize - 1,
                issue[i],
                ops[i].class,
                i,
            )
        })
        .collect();
    drops.sort();
    // before[u]: drops at the ends of bundles 0..u; last[i]: index of op i's
    // last drop in that order.
    let mut before = vec![0usize; bundles + 1];
    let mut last = HashMap::new();
    let mut n = 0usize;
    for &(r, _, _, i) in &drops {
        n += ops[i].drops as usize;
        last.insert(i, n - 1);
        before[r + 1] = n;
    }
    for u in 1..=bundles {
        before[u] = before[u].max(before[u - 1]);
    }
    // What the F op and the constants of each bundle drop. The F op's results
    // come after everything its own bundle reads.
    let mut late = vec![0usize; bundles];
    let mut consts = vec![Vec::new(); bundles];
    for &i in &placed {
        if ops[i].class == Class::F {
            late[issue[i]] += ops[i].drops as usize;
        } else if is_const(&ops[i]) {
            consts[issue[i]].push(i);
        }
    }
    // A `conform` leaves what it lists at the front: a later read of an older
    // value is a shallow one.
    let conform = |i: usize| is_conform(&ops[i]);
    let tidied = placed.iter().filter(|&&i| conform(i)).map(|&i| issue[i]);
    let tidied = tidied.max();
    let mut reach = 0;
    for &i in &placed {
        let u = issue[i];
        let own = &consts[u];
        // how many values have dropped by the time it reads
        let seen = match is_writer(&ops[i]) {
            true => before[u + 1] - late[u],
            false => before[u] + own.len(),
        };
        for d in &ops[i].deps {
            let src = source(ops, *d, region, free);
            let dropped = src.map_or(0, |p| issue[p] + ops[p].lat as usize - 1);
            if tidied.is_some_and(|c| issue[i] > c && dropped <= c) {
                continue;
            }
            let pos = match src {
                Ok(p) if own.contains(&p) && !is_writer(&ops[i]) => {
                    own.iter().filter(|&&c| c > p).count()
                }
                Ok(p) => seen - last[&p] - 1,
                Err(pos) => pos + seen,
            };
            reach = reach.max(pos + 1);
        }
    }
    reach
}

/// The table `msim --ilp` prints.
pub fn report(ops: &[IlpOp], ran: u64) -> String {
    let count = |c: Class| ops.iter().filter(|o| o.class == c).count();
    let muls = ops.iter().filter(|o| o.mul).count();
    let spills = ops.iter().filter(|o| o.spill || o.alias.is_some()).count();
    let mut s = format!(
        "ILP: {} ops ({} ALU, {} of them mul/div; {} memory, {} of them spill/fill; {} flow), \
         {} bundles as written\n\
         bundles for the same work on other members; speedup over 2 ALU + 1 memory slot\n\
         \x20ALU mem    with the spills (belt it needs)   with no spills (belt it needs)\n",
        ops.len(),
        count(Class::A),
        muls,
        count(Class::M),
        spills,
        count(Class::F),
        ran
    );
    let v = visits(ops);
    let w = |alu, mem, spills| Width { alu, mem, spills };
    let base = schedule(ops, &v, w(2, 1, true)).bundles.max(1) as f64;
    for (alu, mem) in [
        (2, 1),
        (2, 2),
        (3, 1),
        (3, 2),
        (4, 1),
        (4, 2),
        (6, 2),
        (8, 2),
        (8, 4),
        (64, 64),
    ] {
        s += &if alu == 64 {
            "  ∞   ∞".to_string()
        } else {
            format!("{alu:>3} {mem:>3}")
        };
        for spills in [true, false] {
            let r = schedule(ops, &v, w(alu, mem, spills));
            s += &format!(
                "  {:>9} {:>5.2}x {:>5}",
                r.bundles,
                base / r.bundles.max(1) as f64,
                format!("({})", r.reach)
            );
        }
        s += "\n";
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ops: &[IlpOp], alu: usize, spills: bool) -> Result {
        schedule(
            ops,
            &visits(ops),
            Width {
                alu,
                mem: 1,
                spills,
            },
        )
    }

    fn alu(region: u32, deps: &[u32]) -> IlpOp {
        IlpOp {
            region,
            class: Class::A,
            lat: 1,
            drops: 1,
            deps: deps.iter().map(|&id| Dep { id, pos: 0 }).collect(),
            mem: None,
            ctl: Ctl::None,
            mul: false,
            spill: false,
            alias: None,
            spilled_by: 0,
        }
    }

    #[test]
    fn independent_ops_fill_the_slots() {
        let ops: Vec<IlpOp> = (0..8).map(|_| alu(1, &[])).collect();
        assert_eq!(run(&ops, 2, true).bundles, 4);
        assert_eq!(run(&ops, 8, true).bundles, 1);
    }

    #[test]
    fn a_chain_does_not_get_faster() {
        // op i reads op i-1 (1-based id i)
        let ops: Vec<IlpOp> = (0..8u32)
            .map(|i| alu(1, &[i][..(i > 0) as usize]))
            .collect();
        // the first is a constant, which the second reads in its own bundle
        assert_eq!(run(&ops, 8, true).bundles, 7);
    }

    #[test]
    fn a_bundle_has_phases() {
        // con, add, brt: each reads the one before
        let mut ops = vec![alu(1, &[]), alu(1, &[1]), alu(1, &[2])];
        (ops[2].class, ops[2].ctl, ops[2].drops) = (Class::F, Ctl::Transfer, 0);
        let r = run(&ops, 2, true);
        assert_eq!((r.bundles, r.reach), (1, 1));
    }

    #[test]
    fn a_branch_waits_for_a_multiply() {
        let mut ops = vec![alu(1, &[])];
        ops[0].lat = 3;
        let mut br = alu(1, &[]);
        br.class = Class::F;
        br.ctl = Ctl::Transfer;
        br.drops = 0;
        ops.push(br);
        assert_eq!(run(&ops, 2, true).bundles, 3);
    }

    #[test]
    fn a_conform_waits_for_what_it_lists() {
        // a chain of three in two bundles, a `conform` of the last in the
        // second of them, then a branch
        let mut ops = vec![alu(1, &[]), alu(1, &[1]), alu(1, &[2])];
        for ctl in [Ctl::None, Ctl::Transfer] {
            let mut f = alu(1, &[3]);
            (f.class, f.ctl, f.drops) = (Class::F, ctl, 0);
            ops.push(f);
        }
        let r = run(&ops, 2, true);
        assert_eq!((r.bundles, r.reach), (3, 1));
    }

    #[test]
    fn visits_are_scheduled_apart() {
        let ops = vec![alu(1, &[]), alu(2, &[]), alu(2, &[])];
        assert_eq!(run(&ops, 2, true).bundles, 2);
    }

    /// load v; spill v; a chain of twenty ops; fill; read the fill and the
    /// chain's end. Without the spill and fill v is read from deep down.
    fn spilled() -> Vec<IlpOp> {
        let mut v = alu(1, &[]);
        v.class = Class::M;
        v.lat = 3;
        v.mem = Some((0x100, 8, false));
        let mut ops = vec![v];
        let mut sp = alu(1, &[1]);
        sp.class = Class::M;
        sp.drops = 0;
        sp.spill = true;
        sp.mem = Some((SCRATCH, 8, true));
        ops.push(sp);
        for i in 0..20u32 {
            ops.push(alu(1, &[i + 2][..(i > 0) as usize]));
        }
        let mut fill = alu(1, &[]);
        fill.class = Class::M;
        fill.lat = 3;
        fill.mem = Some((SCRATCH, 8, false));
        fill.alias = Some(Dep { id: 1, pos: 0 });
        fill.spilled_by = 2;
        ops.push(fill);
        let n = ops.len() as u32;
        ops.push(alu(1, &[n, n - 1]));
        ops
    }

    #[test]
    fn spills_save_belt() {
        let with = run(&spilled(), 64, true);
        let without = run(&spilled(), 64, false);
        assert!(with.reach < 16, "reach {}", with.reach);
        assert!(without.reach > 16, "reach {}", without.reach);
        assert!(without.bundles <= with.bundles);
    }
}
