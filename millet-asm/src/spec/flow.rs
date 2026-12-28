//! What a function looks like as a graph: which EBB leads to which, where the
//! loops are, which values are in use where. And the changes that make it
//! simpler to schedule.

use super::gm::{Arg, Class, Ebb, Edge, Func, Op, Val};

/// The distance of a use that is only reached by leaving a loop.
pub const FAR: u32 = 1 << 20;
pub const NEVER: u32 = u32::MAX;

/// A set of small numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Set(Vec<u64>);

impl Set {
    pub fn has(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
    }
    pub fn add(&mut self, i: usize) -> bool {
        if self.0.len() <= i / 64 {
            self.0.resize(i / 64 + 1, 0);
        }
        let new = !self.has(i);
        self.0[i / 64] |= 1 << (i % 64);
        new
    }
    pub fn remove(&mut self, i: usize) {
        if let Some(w) = self.0.get_mut(i / 64) {
            *w &= !(1 << (i % 64));
        }
    }
    pub fn add_all(&mut self, other: &Set) {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a |= b;
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(i, &w)| {
            (0..64)
                .filter(move |b| w >> b & 1 != 0)
                .map(move |b| i * 64 + b)
        })
    }
}

impl Extend<usize> for Set {
    fn extend<T: IntoIterator<Item = usize>>(&mut self, all: T) {
        all.into_iter().for_each(|i| {
            self.add(i);
        });
    }
}

impl FromIterator<usize> for Set {
    fn from_iter<T: IntoIterator<Item = usize>>(all: T) -> Set {
        let mut s = Set::default();
        s.extend(all);
        s
    }
}

/// Where control can go from `e`. A `bri` can go to every EBB of the function
/// whose address is taken.
pub fn next(ebbs: &[Ebb], e: usize) -> Vec<usize> {
    let ops = ebbs[e].ops.iter();
    ops.flat_map(|o| targets(ebbs, o)).collect()
}

/// Where one operation can go.
pub fn targets(ebbs: &[Ebb], o: &Op) -> Vec<usize> {
    match &o.edge {
        Some(e) => vec![e.to],
        None if o.is("bri") => (0..ebbs.len()).filter(|&t| ebbs[t].taken).collect(),
        None => Vec::new(),
    }
}

/// How many ways lead into each EBB. The function's entry has one more.
pub fn ways_in(ebbs: &[Ebb]) -> Vec<usize> {
    let mut n = vec![0; ebbs.len()];
    n[0] = 1;
    for e in 0..ebbs.len() {
        for t in next(ebbs, e) {
            n[t] += 1;
        }
    }
    n
}

/// The EBBs that can be reached, each after those that lead to it, except
/// where a loop goes back.
pub fn order(ebbs: &[Ebb]) -> Vec<usize> {
    let to: Vec<Vec<usize>> = (0..ebbs.len()).map(|e| next(ebbs, e)).collect();
    let mut out = Vec::new();
    let mut seen = vec![false; ebbs.len()];
    let mut stack = vec![(0, 0)];
    seen[0] = true;
    while let Some((e, k)) = stack.last_mut() {
        match to[*e].get(*k) {
            Some(&t) => {
                *k += 1;
                if !seen[t] {
                    seen[t] = true;
                    stack.push((t, 0));
                }
            }
            None => {
                out.push(*e);
                stack.pop();
            }
        }
    }
    out.reverse();
    out
}

/// For each EBB the closest one that every way to it goes through; itself for
/// the entry, and for those that nothing leads to.
pub fn dominators(ebbs: &[Ebb], order: &[usize]) -> Vec<usize> {
    let mut at = vec![usize::MAX; ebbs.len()];
    order.iter().enumerate().for_each(|(i, &e)| at[e] = i);
    let mut from = vec![Vec::new(); ebbs.len()];
    for &e in order {
        next(ebbs, e).into_iter().for_each(|t| from[t].push(e));
    }
    let mut idom: Vec<Option<usize>> = vec![None; ebbs.len()];
    idom[0] = Some(0);
    loop {
        let mut changed = false;
        for &e in &order[1..] {
            let mut new: Option<usize> = None;
            for &p in &from[e] {
                if idom[p].is_none() {
                    continue;
                }
                let Some(mut a) = new else {
                    new = Some(p);
                    continue;
                };
                let mut b = p;
                while a != b {
                    if at[a] > at[b] {
                        a = idom[a].unwrap();
                    } else {
                        b = idom[b].unwrap();
                    }
                }
                new = Some(a);
            }
            changed |= idom[e] != new;
            idom[e] = new;
        }
        if !changed {
            break;
        }
    }
    let idom = idom.into_iter().enumerate();
    idom.map(|(e, d)| d.unwrap_or(e)).collect()
}

fn dominates(idom: &[usize], a: usize, mut b: usize) -> bool {
    while b != a && idom[b] != b {
        b = idom[b];
    }
    a == b
}

/// Removes the EBBs that are not in `keep`.
pub fn keep(f: &mut Func, keep: &[bool]) {
    let mut id = Vec::new();
    let mut n = 0;
    for k in keep {
        id.push(n);
        n += usize::from(*k);
    }
    let mut k = keep.iter();
    f.ebbs.retain(|_| *k.next().unwrap());
    for o in f.ebbs.iter_mut().flat_map(|e| &mut e.ops) {
        if let Some(e) = &mut o.edge {
            e.to = id[e.to];
        }
    }
}

fn keep_reached(f: &mut Func) {
    let mut seen = vec![false; f.ebbs.len()];
    order(&f.ebbs).into_iter().for_each(|e| seen[e] = true);
    keep(f, &seen);
}

/// The same program with fewer and longer EBBs, and nothing in it that nobody
/// needs.
pub fn simplify(f: &mut Func) {
    thread(f);
    remove_unused(f);
    thread(f);
    turn(f);
    join(f);
    remove_unused(f);
}

/// An EBB that does nothing but branch on: those that lead to it can go there
/// themselves.
fn thread(f: &mut Func) {
    let through = |f: &Func, e: usize| -> Option<Edge> {
        let x = &f.ebbs[e];
        let only = x.ops.len() == 1 && x.ops[0].is("br");
        (e != 0 && only && x.params.is_empty() && !x.taken).then(|| x.ops[0].edge.clone().unwrap())
    };
    for e in 0..f.ebbs.len() {
        for k in 0..f.ebbs[e].ops.len() {
            // a loop of nothing stays one
            for _ in 0..f.ebbs.len() {
                let Some(edge) = &f.ebbs[e].ops[k].edge else {
                    break;
                };
                let Some(on) = through(f, edge.to).filter(|on| on.to != edge.to) else {
                    break;
                };
                f.ebbs[e].ops[k].edge = Some(on);
            }
        }
    }
    keep_reached(f);
}

/// Of the two ways out at the end of an EBB, the code goes on with the last
/// one. That should be the one that stays in the loop; and a branch back to
/// the top of a loop should be the conditional one, as it takes one bundle.
fn turn(f: &mut Func) {
    let l = Loops::new(f);
    for e in 0..f.ebbs.len() {
        let ops = &f.ebbs[e].ops;
        let n = ops.len();
        if n < 2 || !ops[n - 2].is_cond() || !ops[n - 1].is("br") {
            continue;
        }
        let side = ops[n - 2].edge.as_ref().unwrap().to;
        let last = ops[n - 1].edge.as_ref().unwrap().to;
        let back = |t: usize| l.is_back(e, t);
        if back(side) || !back(last) && l.depth[side] <= l.depth[last] {
            continue;
        }
        let ops = &mut f.ebbs[e].ops;
        let edge = ops[n - 2].edge.take();
        ops[n - 2].edge = ops[n - 1].edge.take();
        ops[n - 1].edge = edge;
        ops[n - 2].mnem = if ops[n - 2].is("brt") { "brf" } else { "brt" }.into();
    }
}

/// An EBB with one way into it is a part of the one that leads there: it needs
/// no parameters, and if that is at the end the code just goes on. But what is
/// after a loop is not a part of the loop.
fn join(f: &mut Func) {
    let ways = ways_in(&f.ebbs);
    let mut is: Vec<Val> = (0..f.vals.len()).collect();
    for e in 0..f.ebbs.len() {
        for k in 0..f.ebbs[e].ops.len() {
            let Some(edge) = &f.ebbs[e].ops[k].edge else {
                continue;
            };
            let to = edge.to;
            if ways[to] != 1 || f.ebbs[to].taken {
                continue;
            }
            let params = std::mem::take(&mut f.ebbs[to].params);
            let args = std::mem::take(&mut f.ebbs[e].ops[k].edge.as_mut().unwrap().args);
            for (p, a) in params.into_iter().zip(args) {
                is[p] = a;
            }
        }
    }
    let find = |mut v: Val| {
        while is[v] != v {
            v = is[v];
        }
        v
    };
    for o in f.ebbs.iter_mut().flat_map(|e| &mut e.ops) {
        o.reads_mut().for_each(|v| *v = find(*v));
    }
    let mut gone = vec![false; f.ebbs.len()];
    let l = Loops::new(f);
    for e in 0..f.ebbs.len() {
        while let Some(o) = f.ebbs[e].ops.last() {
            let to = match &o.edge {
                Some(x) if o.is("br") => x.to,
                _ => break,
            };
            if gone[e] || ways[to] != 1 || f.ebbs[to].taken || to == e || l.leaves(e, to) {
                break;
            }
            gone[to] = true;
            f.ebbs[e].ops.pop();
            let mut rest = std::mem::take(&mut f.ebbs[to].ops);
            let mut head = std::mem::take(&mut f.ebbs[to].head);
            head.append(&mut rest[0].above);
            rest[0].above = head;
            f.ebbs[e].ops.append(&mut rest);
        }
    }
    let stay: Vec<bool> = gone.iter().map(|g| !g).collect();
    keep(f, &stay);
}

/// Removes the operations whose results nobody needs, and the parameters.
/// Constants go, too: they are made where they are needed.
fn remove_unused(f: &mut Func) {
    // value -> the operation that makes it, or the edges that bring it
    let mut made = vec![None; f.vals.len()];
    let mut param = vec![None; f.vals.len()];
    let mut brings: Vec<Vec<(usize, usize)>> = vec![Vec::new(); f.ebbs.len()];
    let mut work: Vec<Val> = Vec::new();
    for (e, x) in f.ebbs.iter().enumerate() {
        for (i, &p) in x.params.iter().enumerate() {
            param[p] = Some((e, i));
        }
        for (k, o) in x.ops.iter().enumerate() {
            o.res.iter().for_each(|&r| made[r] = Some((e, k)));
            if o.acts() {
                work.extend(o.reads());
            }
            if let Some(edge) = &o.edge {
                brings[edge.to].push((e, k));
                // the function's own arguments stay, also if nobody reads them
                if edge.to == 0 {
                    work.extend(&edge.args);
                }
            }
        }
    }
    let mut needed = Set::default();
    while let Some(v) = work.pop() {
        if !needed.add(v) {
            continue;
        }
        if let Some((e, k)) = made[v] {
            let o: &Op = &f.ebbs[e].ops[k];
            work.extend(o.reads());
        }
        if let Some((e, i)) = param[v] {
            for &(from, k) in &brings[e] {
                work.push(f.ebbs[from].ops[k].edge.as_ref().unwrap().args[i]);
            }
        }
    }
    let unused: Vec<Vec<bool>> = f
        .ebbs
        .iter()
        .enumerate()
        .map(|(e, x)| x.params.iter().map(|&p| e != 0 && !needed.has(p)).collect())
        .collect();
    for (e, x) in f.ebbs.iter_mut().enumerate() {
        let mut gone = unused[e].iter();
        x.params.retain(|_| !gone.next().unwrap());
        let mut above = Vec::new();
        for mut o in std::mem::take(&mut x.ops) {
            above.append(&mut o.above);
            let dead = !o.acts() && !o.res.iter().any(|&r| needed.has(r));
            if dead || o.res.iter().any(|&r| f.vals[r].con.is_some()) {
                continue;
            }
            if let Some(edge) = &mut o.edge {
                let mut gone = unused[edge.to].iter();
                edge.args.retain(|_| !gone.next().unwrap());
            }
            o.above = std::mem::take(&mut above);
            x.ops.push(o);
        }
    }
}

/// Gives a conditional branch into an EBB with more than one way into it an
/// EBB of its own, where the values can be put in order: that costs nothing if
/// the branch is not taken. A branch back to the top of a loop does without,
/// unless `own` says that it needs one.
///
/// ponytail: the branch could list the values itself. But then they have to be on
/// the belt earlier, and that made about half of the C programs slower. So it
/// only does if they are there anyway (`Function::fold`).
pub fn split(f: &mut Func, own: impl Fn(usize) -> bool) {
    let ways = ways_in(&f.ebbs);
    let l = Loops::new(f);
    for e in 0..f.ebbs.len() {
        for k in 0..f.ebbs[e].ops.len() {
            let o = &f.ebbs[e].ops[k];
            let Some(edge) = o.edge.as_ref().filter(|_| o.is_cond()) else {
                continue;
            };
            let to = edge.to;
            if ways[to] < 2 && to != 0 || l.is_back(e, to) && !own(to) {
                continue;
            }
            let base = format!("{}_to_{}", f.ebbs[e].name, f.ebbs[to].name);
            let name = (1..)
                .map(|i| match i {
                    1 => base.clone(),
                    _ => format!("{base}_{i}"),
                })
                .find(|n| f.ebbs.iter().all(|x| x.name != *n))
                .unwrap();
            let mut br = Op::new("br", Vec::new(), Class::F, 1);
            br.line = o.line;
            let new = Edge {
                to: f.ebbs.len(),
                args: Vec::new(),
            };
            br.edge = f.ebbs[e].ops[k].edge.replace(new);
            f.ebbs.push(Ebb {
                name,
                head: Vec::new(),
                params: Vec::new(),
                ops: vec![br],
                taken: false,
            });
        }
    }
}

pub struct Loops {
    /// How many loops each EBB is in.
    pub depth: Vec<usize>,
    /// The top of each loop, and the EBBs in it.
    loops: Vec<(usize, Set)>,
}

impl Loops {
    pub fn new(f: &Func) -> Loops {
        let order = order(&f.ebbs);
        let idom = dominators(&f.ebbs, &order);
        let mut from = vec![Vec::new(); f.ebbs.len()];
        for &e in &order {
            next(&f.ebbs, e).into_iter().for_each(|t| from[t].push(e));
        }
        let mut loops: Vec<(usize, Set)> = Vec::new();
        for &top in &order {
            let mut body = Set::default();
            body.add(top);
            let mut work: Vec<usize> = from[top].clone();
            work.retain(|&e| dominates(&idom, top, e));
            if work.is_empty() {
                continue;
            }
            while let Some(e) = work.pop() {
                if body.add(e) {
                    work.extend(&from[e]);
                }
            }
            loops.push((top, body));
        }
        let within = |e: usize| loops.iter().filter(|(_, b)| b.has(e)).count();
        Loops {
            depth: (0..f.ebbs.len()).map(within).collect(),
            loops,
        }
    }

    /// `e` is in a loop, and `to` is its top.
    pub fn is_back(&self, e: usize, to: usize) -> bool {
        self.loops.iter().any(|(t, b)| *t == to && b.has(e))
    }

    /// Going from `e` to `to` leaves a loop.
    fn leaves(&self, e: usize, to: usize) -> bool {
        self.loops.iter().any(|(_, b)| b.has(e) && !b.has(to))
    }
}

/// Which values are in use at the start of each EBB, its parameters included.
/// Constants are among them, as if they were made at the function's entry.
pub fn live(f: &Func) -> Vec<Set> {
    let order = order(&f.ebbs);
    let mut live = vec![Set::default(); f.ebbs.len()];
    loop {
        let mut changed = false;
        for &e in order.iter().rev() {
            let mut now = Set::default();
            for o in f.ebbs[e].ops.iter().rev() {
                o.res.iter().for_each(|&r| now.remove(r));
                if let Some(edge) = &o.edge {
                    let mut there = live[edge.to].clone();
                    f.ebbs[edge.to].params.iter().for_each(|&p| there.remove(p));
                    now.add_all(&there);
                    edge.args.iter().for_each(|&a| {
                        now.add(a);
                    });
                }
                if o.edge.is_none() {
                    for t in targets(&f.ebbs, o) {
                        now.add_all(&live[t]);
                    }
                }
                o.reads().for_each(|v| {
                    now.add(v);
                });
            }
            f.ebbs[e].params.iter().for_each(|&p| {
                now.add(p);
            });
            if now != live[e] {
                live[e] = now;
                changed = true;
            }
        }
        if !changed {
            return live;
        }
    }
}

/// For each EBB how many operations away the next use of a value is, `NEVER`
/// without one, and more than `FAR` if a loop has to end first.
pub fn distances(f: &Func, l: &Loops) -> Vec<Vec<u32>> {
    let order = order(&f.ebbs);
    let mut dist = vec![vec![NEVER; f.vals.len()]; f.ebbs.len()];
    loop {
        let mut changed = false;
        for &e in order.iter().rev() {
            let mut d = vec![NEVER; f.vals.len()];
            for (k, o) in f.ebbs[e].ops.iter().enumerate().rev() {
                let k = k as u32;
                o.res.iter().for_each(|&r| d[r] = NEVER);
                if let Some(edge) = &o.edge {
                    let far = if l.leaves(e, edge.to) { FAR } else { 0 };
                    let to = &f.ebbs[edge.to];
                    for (v, x) in dist[edge.to].iter().enumerate() {
                        if *x != NEVER && !to.params.contains(&v) {
                            let x = if *x < FAR { x + far } else { *x };
                            d[v] = d[v].min(k + x);
                        }
                    }
                    for (&p, &a) in to.params.iter().zip(&edge.args) {
                        d[a] = d[a].min(dist[edge.to][p].saturating_add(k));
                    }
                }
                o.args.iter().for_each(|a| {
                    if let Arg::Val(v) = a {
                        d[*v] = k;
                    }
                });
            }
            for (old, new) in dist[e].iter_mut().zip(&d) {
                if new < old {
                    *old = *new;
                    changed = true;
                }
            }
        }
        if !changed {
            return dist;
        }
    }
}

/// The order in which the EBBs are written: each before the one it goes on
/// with, if that has no other place yet, and loops before what follows them.
pub fn place(f: &Func, l: &Loops) -> Vec<usize> {
    let mut out = Vec::new();
    let mut placed = vec![false; f.ebbs.len()];
    let mut waiting = vec![0];
    while let Some(i) = (0..waiting.len()).max_by_key(|&i| (l.depth[waiting[i]], i)) {
        let mut e = waiting.remove(i);
        while !placed[e] {
            placed[e] = true;
            out.push(e);
            let to = next(&f.ebbs, e);
            waiting.extend(&to);
            match to.last() {
                Some(&t) => e = t,
                None => break,
            }
        }
        waiting.retain(|&e| !placed[e]);
    }
    out
}
