//! Checks the bundles of a function: does every operation read the value that
//! the source says it reads?
//!
//! `mas` finds a read of nothing, but not a read of the wrong value. So this
//! follows the values through the bundles once more, on its own: which are in
//! each belt position and in each scratchpad slot, on every way through the
//! function.

use super::flow::{self, Set};
use super::gm::{Arg, Class, Func, Op, Slot, Val};
use super::{Bundles, Member};

/// The values that each place holds at an EBB's start. That can be more than
/// one: a parameter is the same as what the branch brought for it.
#[derive(Clone, Default, PartialEq)]
struct State {
    belt: Vec<Set>,
    pad: Vec<Set>,
}

/// What `mas` takes a belt position for, and what is in it.
type Place = (Option<Val>, Set);

pub fn check(m: Member, f: &Func, r: &Bundles) -> Result<(), String> {
    let mut at: Vec<Option<State>> = vec![None; f.ebbs.len()];
    let args = f.ebbs[0].params.iter();
    at[0] = Some(State {
        belt: args.map(|&p| Set::from_iter([p])).collect(),
        pad: Vec::new(),
    });
    let order = flow::order(&f.ebbs);
    loop {
        let old = at.clone();
        for &e in &order {
            // what it reads is only known once all ways are
            let _ = follow(m, f, r, e, &mut at);
        }
        if at == old {
            break;
        }
    }
    let mut all = order.iter().map(|&e| follow(m, f, r, e, &mut at));
    all.find(|x| x.is_err()).unwrap_or(Ok(()))
}

/// Follows the values through one EBB, and hands them on at each way out.
/// Returns the first operation that reads something else than it should.
fn follow(
    m: Member,
    f: &Func,
    r: &Bundles,
    e: usize,
    at: &mut [Option<State>],
) -> Result<(), String> {
    let ebb = &f.ebbs[e];
    let mut wrong = Ok(());
    let mut s = at[e].clone().unwrap_or_default();
    // what the last time through the loop left is not what is made here now
    for v in ebb.ops.iter().flat_map(|o| &o.res) {
        s.belt
            .iter_mut()
            .chain(&mut s.pad)
            .for_each(|p| p.remove(*v));
    }
    if r.ebbs[e].bundles.is_empty() {
        leave(f, &ebb.ops[0], &s, at);
        return Ok(());
    }
    if s.belt.len() < r.entry[e].len() {
        wrong = Err(format!("`{}` gets too few values", ebb.name));
    }
    let names = r.entry[e].iter().copied();
    let mut belt: Vec<Place> = names.zip(std::mem::take(&mut s.belt)).collect();
    // when it lands, when it started, its slot
    let mut flying: Vec<((usize, usize, usize), Place)> = Vec::new();
    for (t, b) in r.ebbs[e].bundles.iter().enumerate() {
        let cons = b.iter().flat_map(|(_, o)| &o.res);
        let cons = Set::from_iter(cons.copied().filter(|&v| f.vals[v].con.is_some()));
        for late in [false, true] {
            let mut b: Vec<&(usize, Op)> =
                b.iter().filter(|(_, o)| o.is_writer() == late).collect();
            b.sort_by_key(|(slot, o)| (o.class as usize, *slot));
            for (slot, o) in b {
                let find = |v: Val| belt.iter().position(|p| p.0 == Some(v));
                let mut read = Set::default();
                for (i, v) in o.reads().enumerate() {
                    // `sys` reads b0 and up
                    let p = if o.is("sys") { Some(i) } else { find(v) };
                    match p.filter(|&p| belt.get(p).is_some_and(|x| x.1.has(v))) {
                        Some(p) => read = belt[p].1.clone(),
                        None if !late && cons.has(v) => {}
                        None => {
                            let (op, v) = (&o.mnem, &f.vals[v].name);
                            let e = format!(
                                "`{op}` in bundle {t} of `{}` does not get `{v}`",
                                ebb.name
                            );
                            wrong = wrong.and(Err(e));
                        }
                    }
                }
                let mut is: Vec<Set> = o.res.iter().map(|&v| Set::from_iter([v])).collect();
                if o.class == Class::A && o.res.is_empty() {
                    is.push(Set::default());
                }
                match (o.mnem.as_str(), &o.slot) {
                    ("spill", Some(Slot::Fixed(n))) => {
                        s.pad.resize(s.pad.len().max(n + 1), Set::default());
                        s.pad[*n] = read;
                    }
                    ("fill", Some(Slot::Fixed(n))) if o.line == 0 => {
                        is = vec![s.pad.get(*n).cloned().unwrap_or_default()];
                        if !is[0].has(o.res[0]) {
                            let v = &f.vals[o.res[0]].name;
                            let e = format!("s{n} in bundle {t} of `{}` is not `{v}`", ebb.name);
                            wrong = wrong.and(Err(e));
                        }
                    }
                    ("rescue" | "conform", _) => {
                        let mut keep: Vec<usize> = Vec::new();
                        for a in &o.args {
                            match a {
                                Arg::Val(v) => keep.extend(find(*v)),
                                Arg::Text(x) => match x.strip_prefix("0x") {
                                    Some(x) => {
                                        let mask = u64::from_str_radix(x, 16).unwrap();
                                        keep.extend((0..64).filter(|i| mask >> i & 1 != 0));
                                    }
                                    None => keep.push(x[1..].parse().unwrap()),
                                },
                            }
                        }
                        if keep.iter().any(|&p| p >= belt.len()) {
                            let (op, n) = (&o.mnem, belt.len());
                            return Err(format!(
                                "`{op}` in bundle {t} of `{}` keeps more than the {n} values there are",
                                ebb.name
                            ));
                        }
                        belt = keep.iter().map(|&p| belt[p].clone()).collect();
                    }
                    // a copy
                    _ if o.res.len() == 1 && o.reads().any(|v| v == o.res[0]) => is = vec![read],
                    _ => {}
                }
                s.belt = belt.iter().map(|p| p.1.clone()).collect();
                leave(f, o, &s, at);
                let slot = slot + [0, m.alu, m.alu + m.mem][o.class as usize];
                for (i, is) in is.into_iter().enumerate() {
                    flying.push(((t + o.lat - 1, t, slot), (o.res.get(i).copied(), is)));
                }
            }
            flying.sort_by_key(|x| x.0);
            for (_, p) in flying.iter().filter(|x| x.0.0 == t) {
                belt.insert(0, p.clone());
            }
            flying.retain(|x| x.0.0 != t);
            belt.truncate(m.belt);
        }
    }
    for o in ebb.ops.iter().filter(|o| o.acts() && !o.is("br")) {
        let mut all = r.ebbs[e].bundles.iter().flatten();
        if !all.any(|(_, x)| x.line == o.line && x.mnem == o.mnem) {
            wrong = Err(format!("the `{}` in line {} is missing", o.mnem, o.line));
        }
    }
    if !r.ebbs[e]
        .bundles
        .last()
        .unwrap()
        .iter()
        .any(|(_, o)| o.ends())
    {
        // it goes on without a branch
        s.belt = belt.into_iter().map(|p| p.1).collect();
        leave(f, ebb.ops.last().unwrap(), &s, at);
    }
    wrong
}

/// Everything is in the same place where `o` leads to, but parameters have new
/// values there. Only what is true on all ways to an EBB counts.
fn leave(f: &Func, o: &Op, s: &State, at: &mut [Option<State>]) {
    for t in flow::targets(&f.ebbs, o) {
        let params = &f.ebbs[t].params;
        let args = o.edge.iter().flat_map(|x| &x.args);
        let brings: Vec<(Val, Val)> = params.iter().copied().zip(args.copied()).collect();
        let there = |p: &Set| -> Set {
            let same = p.iter().filter(|v| !params.contains(v));
            same.chain(brings.iter().filter(|x| p.has(x.1)).map(|x| x.0))
                .collect()
        };
        let new = State {
            belt: s.belt.iter().map(there).collect(),
            pad: s.pad.iter().map(there).collect(),
        };
        let both = |a: &[Set], b: &[Set]| -> Vec<Set> {
            let both = a.iter().zip(b);
            both.map(|(a, b)| a.iter().filter(|&v| b.has(v)).collect())
                .collect()
        };
        at[t] = Some(match &at[t] {
            Some(old) => State {
                belt: both(&old.belt, &new.belt),
                pad: both(&old.pad, &new.pad),
            },
            None => new,
        });
    }
}
