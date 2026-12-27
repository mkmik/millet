//! A function's part of the stack.
//!
//! `frame 48 -> sp, old` at a function's start gives it 48 bytes. `%sp` is
//! their address. `%old` is where the caller's part starts: that is where
//! arguments are that did not fit on the belt.
//!
//! There is no register for the stack pointer. It is in memory, at the address
//! that `.def __sp` gives. A function that calls no other one does not have to
//! change it.
//!
//! `mspec` uses it, too: if a function has more values than the scratchpad has
//! room for, some of them wait here. Memory cannot hold a None or a NaR, the
//! scratchpad can. So in such a function every load and division must be one
//! that is meant to work: one that fails is a fault, also if nobody looks at
//! its result.

use std::collections::HashMap;

use super::flow;
use super::gm::{Arg, Class, Con, Func, Op, Val, Value};

pub const TOO_MANY: &str =
    "more values are in use at the same time than the scratchpad has room for";

fn text(n: impl ToString) -> Arg {
    Arg::Text(n.to_string())
}

fn load(base: Val, off: i64, to: Val) -> Op {
    let args = vec![Arg::Val(base), text(off), text(8), text("zero"), text(3)];
    let mut o = Op::new("load", args, Class::M, 3);
    o.res = vec![to];
    o
}

fn store(base: Val, off: i64, v: Val) -> Op {
    let args = vec![Arg::Val(base), text(off), text(8), Arg::Val(v)];
    Op::new("store", args, Class::M, 1)
}

fn add(a: Val, b: Val, to: Val) -> Op {
    let mut o = Op::new("add", vec![Arg::Val(a), Arg::Val(b)], Class::A, 1);
    o.res = vec![to];
    o
}

impl Func {
    /// One more value. If the name is taken, it gets a number.
    pub fn value(&mut self, name: &str) -> Val {
        let taken = |n: &String| self.vals.iter().any(|v| v.name == *n);
        let others = (self.vals.len()..).map(|i| format!("{name}_{i}"));
        let mut names = std::iter::once(name.to_string()).chain(others);
        let name = names.find(|n| !taken(n)).unwrap();
        self.vals.push(Value {
            name,
            con: None,
            stays: false,
        });
        self.vals.len() - 1
    }

    fn con(&mut self, name: &str, what: impl ToString) -> Val {
        let v = self.value(name);
        self.vals[v].con = Some(Con {
            text: format!("con {}", what.to_string()),
            num: None,
            comment: String::new(),
        });
        v
    }

    /// Writes `frame` as operations that the machine has.
    pub fn enter(&mut self) {
        if !self.has_frame() {
            return;
        }
        let frame = self.ebbs[0].ops.remove(0);
        let (sp, old, bytes) = (frame.res[0], frame.res[1], size(&frame));
        self.vals[sp].stays = true;
        self.vals[old].stays = true;
        let ops = || self.ebbs.iter().flat_map(|e| &e.ops);
        let calls = ops().any(|o| o.is("call") || o.is("calli"));
        let mut cons = self.vals.iter().filter_map(|v| v.con.as_ref());
        let looks = cons.any(|c| c.num == self.stack);
        // others have to find a free part of the stack
        let moves = calls && bytes > 0 || looks;
        let used = |v: Val| {
            let brings = |o: &Op| o.edge.as_ref().is_some_and(|x| x.args.contains(&v));
            ops().any(|o| o.reads().any(|r| r == v) || brings(o))
        };
        let needs_sp = moves || used(sp);
        if !needs_sp && !used(old) {
            return;
        }
        let cell = self.con("stack", "__sp");
        let mut new = vec![load(cell, 0, old)];
        if needs_sp {
            let size = self.con("size", -bytes);
            new.push(add(old, size, sp));
        }
        if moves {
            new.push(store(cell, 0, sp));
            for e in &mut self.ebbs {
                if e.ops.last().is_some_and(|o| o.is("retn")) {
                    e.ops.insert(e.ops.len() - 1, store(cell, 0, old));
                }
            }
        }
        new[0].above = frame.above;
        self.ebbs[0].ops.splice(0..0, new);
    }

    fn has_frame(&self) -> bool {
        self.ebbs[0].ops[0].is("frame")
    }

    /// Has these values wait in memory. Each is written there once, when it is
    /// made, and read from there by everyone who needs it.
    pub fn keep_in_memory(&mut self, vals: &[Val]) -> Result<(), String> {
        if self.stack.is_none() {
            return Err(format!(
                "{TOO_MANY}, and no `.def __sp` says where a stack is"
            ));
        }
        let mut ops = self.ebbs.iter().flat_map(|e| &e.ops);
        let mut cons = self.vals.iter().filter_map(|v| v.con.as_ref());
        if ops.any(|o| o.is("isnar") || o.is("isnone")) || cons.any(|c| c.text.starts_with("none"))
        {
            return Err(format!(
                "{TOO_MANY}, and memory cannot hold a None or a NaR"
            ));
        }
        if flow::ways_in(&self.ebbs)[0] > 1 {
            return Err(format!("{TOO_MANY}, and it branches to its start"));
        }
        if !self.has_frame() {
            let mut o = Op::new("frame", vec![text(0)], Class::A, 1);
            o.res = vec![self.value("sp"), self.value("old")];
            self.ebbs[0].ops.insert(0, o);
        }
        let frame = &mut self.ebbs[0].ops[0];
        let first = size(frame);
        frame.args[0] = text(first + (vals.len() as i64 * 8 + 15) / 16 * 16);
        let homes = Homes {
            sp: frame.res[0],
            at: vals
                .iter()
                .zip((first..).step_by(8))
                .map(|(&v, at)| (v, at))
                .collect(),
        };
        let moved = |v: &Val| homes.at.contains_key(v);

        // an edge that brings such a value writes it, so it needs a place where
        // the code does not go another way
        let params: Vec<Vec<Val>> = self.ebbs.iter().map(|e| e.params.clone()).collect();
        flow::split(self, |t| params[t].iter().any(moved));

        for e in 0..self.ebbs.len() {
            if e != 0 {
                self.ebbs[e].params.retain(|p| !moved(p));
            }
            let mut out: Vec<Op> = Vec::new();
            for mut o in std::mem::take(&mut self.ebbs[e].ops) {
                let mut puts: Vec<(Val, Val)> = Vec::new();
                if let Some(x) = o.edge.as_mut().filter(|x| x.to < params.len()) {
                    let to = &params[x.to];
                    let all = to.iter().copied().zip(x.args.drain(..));
                    let (gone, stay): (Vec<_>, Vec<_>) = all.partition(|(p, _)| moved(p));
                    x.args.extend(stay.into_iter().map(|s| s.1));
                    puts.extend(gone.into_iter().filter(|(p, a)| p != a));
                    // before another one is written over it
                    for a in puts.iter_mut().map(|p| &mut p.1).chain(&mut x.args) {
                        if to.contains(a) && moved(a) {
                            *a = homes.get(self, *a, &mut out);
                        }
                    }
                }
                for (p, mut a) in puts {
                    if moved(&a) {
                        a = homes.get(self, a, &mut out);
                        self.vals[a].stays = true;
                    }
                    homes.put(self, p, a, &mut out);
                }
                let mut here: Vec<(Val, Val)> = Vec::new();
                for r in o.reads_mut().filter(|r| moved(r)) {
                    let known = here.iter().find(|h| h.0 == *r).map(|h| h.1);
                    let v = known.unwrap_or_else(|| homes.get(self, *r, &mut out));
                    self.vals[v].stays = true;
                    here.push((*r, v));
                    *r = v;
                }
                let mut made = o.res.clone();
                if o.is("frame") {
                    made.extend(&params[0]);
                }
                out.push(o);
                for v in made.into_iter().filter(|v| moved(v)) {
                    homes.put(self, v, v, &mut out);
                }
            }
            self.ebbs[e].ops = out;
        }
        Ok(())
    }
}

/// Where values are in memory.
struct Homes {
    sp: Val,
    at: HashMap<Val, i64>,
}

impl Homes {
    /// Writes `v` to the home of `p`.
    fn put(&self, f: &mut Func, p: Val, v: Val, out: &mut Vec<Op>) {
        let (base, off) = self.near(f, p, 12, out);
        out.push(store(base, off, v));
    }

    fn get(&self, f: &mut Func, v: Val, out: &mut Vec<Op>) -> Val {
        let (base, off) = self.near(f, v, 10, out);
        let name = f.vals[v].name.clone();
        let to = f.value(&name);
        out.push(load(base, off, to));
        to
    }

    /// The operation has this many bits for an offset.
    fn near(&self, f: &mut Func, v: Val, bits: u32, out: &mut Vec<Op>) -> (Val, i64) {
        let off = self.at[&v];
        if off < 1 << bits {
            return (self.sp, off);
        }
        let (by, to) = (f.con("off", off), f.value("home"));
        f.vals[to].stays = true;
        out.push(add(self.sp, by, to));
        (to, 0)
    }
}

/// The bytes that a `frame` asks for.
fn size(o: &Op) -> i64 {
    match &o.args[0] {
        Arg::Text(n) => n.parse().unwrap(),
        Arg::Val(_) => unreachable!("gm.rs has checked it"),
    }
}
