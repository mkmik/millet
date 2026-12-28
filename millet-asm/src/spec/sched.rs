//! Puts the operations of one EBB into bundles.
//!
//! It goes from bundle to bundle, and knows what is on the belt at each. A
//! bundle takes those of the operations that could go there which have the
//! longest way to go to the end of the EBB, as long as the values that are
//! still needed fit on the belt.
//!
//! What keeps them there is `rescue`: it takes what is not needed any more off
//! the belt, and slot F is free most of the time. If there are too many values
//! even so, the one that is needed last goes. Then a constant is made again,
//! and anything else is filled from the scratchpad, where it has a home.
//!
//! How early to start things, and how many values to keep on the belt, has no
//! one answer that is good for every EBB. So the caller tries a few (`Try`).

use super::Member;
use super::flow::Set;
use super::gm::{Arg, Class, Func, Op, Slot, Val};
use millet_core::MAX_LIST;

/// What is on a belt, b0 first. `None` is something nobody needs.
pub type Belt = Vec<Option<Val>>;

#[derive(Clone, Copy, Debug)]
pub struct Try {
    /// How many values to keep on the belt.
    pub limit: usize,
    /// Take the operations in the order they are written.
    pub written: bool,
    /// Start operations before a branch that comes before them.
    pub ahead: bool,
    /// The delay of a division.
    pub div: usize,
    /// One operation after the other, for an EBB where nothing else works.
    pub careful: bool,
}

/// A way out of the EBB.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    /// What the belt has to look like; `None` if that does not matter.
    pub want: Option<Belt>,
    /// These have to be on the belt.
    pub needs: Vec<Val>,
    /// These are of use there, but there are other ways to get them.
    pub likes: Vec<Val>,
    /// These have to be at home: a parameter's home, and the value for it.
    pub brings: Vec<(Val, Val)>,
    /// The code goes on there without a branch.
    pub falls: bool,
    /// Other ways lead there, too.
    pub merges: bool,
}

pub struct Job<'a> {
    pub m: Member,
    pub f: &'a Func,
    pub ebb: usize,
    pub entry: &'a Belt,
    /// One for each operation of the EBB that is a way out.
    pub outs: &'a [Option<Out>],
    /// The values in use at each EBB's start.
    pub live: &'a [Set],
}

pub enum Fail {
    /// These values have to have a home.
    Homes(Vec<Val>),
    /// It does not work with this `Try`.
    Tight,
}

#[derive(Clone, Debug, Default)]
pub struct Schedule {
    /// Each operation of a bundle, with its slot among those of its class.
    pub bundles: Vec<Vec<(usize, Op)>>,
    /// For each operation that is a way out, the belt when it leaves.
    pub belts: Vec<Option<Belt>>,
    /// Constants made only because a way out wants them on the belt.
    pub again: Vec<Val>,
    /// Clocks that the core waits for divisions, guessed.
    pub waits: usize,
}

impl Schedule {
    /// Fills and spills among the operations.
    pub fn moves(&self) -> usize {
        let ops = self.bundles.iter().flatten();
        ops.filter(|(_, o)| o.slot.is_some()).count()
    }
}

struct Node {
    op: Op,
    /// The values it needs on the belt, each once.
    uses: Vec<Val>,
    /// Its index in the EBB, if it is a way out.
    out: Option<usize>,
    before: Vec<(usize, usize)>,
    after: Vec<(usize, usize)>,
    /// How many of `before` are not placed yet, and when those that are allow it.
    waits: usize,
    ready: usize,
    /// Bundles from here to the end of the EBB, if nothing gets in the way.
    height: usize,
    /// Counts the ways out: the first one that cannot go before this.
    due: usize,
    done: bool,
}

struct Flight {
    land: usize,
    issue: usize,
    slot: usize,
    val: Option<Val>,
}

pub struct Scheduler<'a> {
    job: &'a Job<'a>,
    how: Try,
    homed: &'a Set,
    nodes: Vec<Node>,
    /// The nodes in slot F, in order, and how many of them are placed.
    flow: Vec<usize>,
    flowed: usize,
    /// How many ways out are placed.
    left: usize,

    now: usize,
    belt: Belt,
    flying: Vec<Flight>,
    /// The constants of this bundle.
    cons: Vec<Val>,
    /// The deepest position that the bundle's first readers read.
    deepest: usize,
    /// How many operations are in each class's slots in this bundle.
    used: [usize; 3],
    out: Schedule,

    /// By value: the nodes that use it, how many are left, the bundle from
    /// which on it is at home, and if it may fall off the belt.
    users: Vec<Vec<usize>>,
    uses_left: Vec<usize>,
    home: Vec<usize>,
    let_go: Vec<bool>,
    /// How many ways out are left that like it.
    liked: Vec<usize>,
    /// When a node can go at the earliest, as far as is known. The first does
    /// not count the time to get back what is not on the belt.
    base: Vec<usize>,
    early: Vec<usize>,
    turn: Vec<usize>,
    /// The nodes that may be next: all before them are done.
    window: std::ops::Range<usize>,
    /// Divisions: for each slot when it is free again.
    dividing: Vec<usize>,
    /// What should have a home. It goes on as if that was so, to find out all
    /// of them.
    wish: Vec<Val>,
    /// Slow loads: when they land.
    slow: Vec<usize>,
    idle: usize,
    /// From this bundle on it is clear that nothing will ever move again.
    stuck: usize,
}

const NEVER: usize = usize::MAX / 2;

/// How many operations it looks at. More is slower, and does not make the code
/// better: the belt would not hold their results.
const WINDOW: usize = 64;

/// So many bundles may only bring values back, or wait, and place nothing new.
const PATIENCE: usize = 50;

impl<'a> Scheduler<'a> {
    pub fn new(job: &'a Job<'a>, how: Try, homed: &'a Set) -> Self {
        let n = job.f.vals.len();
        let mut s = Scheduler {
            job,
            how,
            homed,
            nodes: Vec::new(),
            flow: Vec::new(),
            flowed: 0,
            left: 0,
            now: 0,
            belt: job.entry.clone(),
            flying: Vec::new(),
            cons: Vec::new(),
            deepest: 0,
            used: [0; 3],
            out: Schedule::default(),
            users: vec![Vec::new(); n],
            uses_left: vec![0; n],
            home: vec![NEVER; n],
            let_go: vec![false; n],
            liked: vec![0; n],
            base: Vec::new(),
            early: Vec::new(),
            turn: Vec::new(),
            window: 0..0,
            dividing: vec![0; job.m.alu],
            wish: Vec::new(),
            slow: Vec::new(),
            idle: 0,
            stuck: PATIENCE,
        };
        s.build();
        s
    }

    // ---- the graph of operations ------------------------------------------

    fn build(&mut self) {
        let ebb = &self.job.f.ebbs[self.job.ebb];
        self.out.belts = vec![None; ebb.ops.len()];
        // who made it, by value
        let mut maker: Vec<Option<usize>> = vec![None; self.job.f.vals.len()];
        // what is at home comes from other EBBs, except what is made here
        for v in self.homed.iter() {
            self.home[v] = 0;
        }
        let mut made: Vec<Val> = Vec::new();
        made.extend(ebb.params.iter().filter(|p| self.belt.contains(&Some(**p))));
        made.extend(ebb.ops.iter().flat_map(|o| &o.res));
        for &v in &made {
            self.home[v] = NEVER;
        }
        // the memory operations since the last call
        let mut loads: Vec<usize> = Vec::new();
        let mut stores: Vec<usize> = Vec::new();
        let mut call: Option<usize> = None;
        // the last operation in slot F, the last way out
        let mut flow: Option<usize> = None;
        let mut exit: Option<usize> = None;
        // spills to the homes of values, and fixed scratchpad slots
        let mut homes: Vec<(Val, usize)> = Vec::new();
        let mut slots: Vec<usize> = Vec::new();
        let mut acts: Vec<usize> = Vec::new();

        for &p in ebb.params.iter() {
            if self.homed.has(p) && self.home[p] == NEVER {
                let i = self.add(spill(p, p), &[]);
                homes.push((p, i));
            }
        }
        for (k, op) in ebb.ops.iter().enumerate() {
            let out = self.job.outs[k].as_ref();
            for &(param, v) in out.iter().flat_map(|o| &o.brings) {
                // after everything that reads what is there now
                let old = self.users[param].clone();
                let i = self.add(spill(param, v), &[]);
                self.data(&maker, i);
                old.into_iter().for_each(|u| self.link(u, i, 0));
                if let Some(x) = exit {
                    self.link(x, i, 1);
                }
                acts.push(i);
            }
            let mut op = op.clone();
            if op.is_div() {
                op.lat = op.lat.max(self.how.div);
                op.args[2] = Arg::Text(op.lat.to_string());
            }
            let mut more: Vec<Val> = Vec::new();
            if let Some(o) = out {
                more.extend(&o.needs);
                more.extend(o.want.iter().flatten().flatten());
                more.retain(|&v| o.want.is_none() || self.con(v).is_none());
                o.likes.iter().for_each(|&v| self.liked[v] += 1);
            }
            let res = op.res.clone();
            let i = self.add(op, &more);
            self.data(&maker, i);
            let op = &self.nodes[i].op;
            let (class, writes) = (op.class, op.is_writer());
            let (is_load, is_store, is_call) = (op.is("load"), op.is("store"), op.is_call());
            let fixed = matches!(op.slot, Some(Slot::Fixed(_)));
            if is_load || is_store {
                if let Some(c) = call {
                    self.link(c, i, 1);
                }
                // those further back are done when the window gets here
                loads.retain(|&l| l + WINDOW > i);
                stores.retain(|&s| s + WINDOW > i);
                for &s in &stores {
                    if self.overlap(s, i) {
                        self.link(s, i, 1);
                    }
                }
                if is_store {
                    for &l in &loads {
                        if self.overlap(l, i) {
                            self.link(l, i, 0);
                        }
                    }
                    stores.push(i);
                } else {
                    loads.push(i);
                }
            }
            if is_call {
                loads.drain(..).for_each(|l| self.link(l, i, 0));
                stores.drain(..).for_each(|s| self.link(s, i, 0));
                call = Some(i);
            }
            if fixed {
                for &s in &slots {
                    if self.nodes[s].op.slot == self.nodes[i].op.slot {
                        let gap = usize::from(self.nodes[s].op.is("spill"));
                        self.link(s, i, gap);
                    }
                }
                slots.push(i);
            }
            if class == Class::F {
                if let Some(x) = flow {
                    self.link(x, i, 1);
                }
                flow = Some(i);
                self.flow.push(i);
            } else if writes {
                // not before it is known that the code gets here
                if let Some(x) = exit {
                    self.link(x, i, 1);
                }
                acts.push(i);
            }
            if out.is_some() || self.nodes[i].op.ends() {
                acts.drain(..).for_each(|a| self.link(a, i, 0));
            }
            if let Some(o) = out {
                self.nodes[i].out = Some(k);
                for &(v, s) in &homes {
                    if self.job.live_out(k, v) || o.needs.contains(&v) {
                        self.link(s, i, 0);
                    }
                }
                exit = Some(i);
            }
            for r in res {
                maker[r] = Some(i);
                if self.homed.has(r) {
                    let s = self.add(spill(r, r), &[]);
                    self.data(&maker, s);
                    homes.push((r, s));
                }
            }
        }

        let n = self.nodes.len();
        self.base = vec![0; n];
        self.early = vec![0; n];
        self.turn = vec![0; n];
        for i in (0..n).rev() {
            let after = self.nodes[i].after.iter();
            let far = after.map(|&(j, gap)| gap + self.nodes[j].height).max();
            self.nodes[i].height = far.unwrap_or(0).max(self.nodes[i].op.lat);
        }
        // what each way out has to wait for
        let mut count = 0;
        for &x in &self.flow {
            if self.nodes[x].out.is_none() {
                continue;
            }
            let mut work = vec![x];
            while let Some(i) = work.pop() {
                if self.nodes[i].due == usize::MAX {
                    self.nodes[i].due = count;
                    work.extend(self.nodes[i].before.iter().map(|b| b.0));
                }
            }
            count += 1;
        }
    }

    fn add(&mut self, op: Op, more: &[Val]) -> usize {
        let i = self.nodes.len();
        let mut uses: Vec<Val> = Vec::new();
        for v in op.reads().chain(more.iter().copied()) {
            // arrange() makes what this needs to be in front
            if !uses.contains(&v) && !(op.is("sys") && self.con(v).is_some()) {
                uses.push(v);
                self.users[v].push(i);
                self.uses_left[v] += 1;
            }
        }
        self.nodes.push(Node {
            op,
            uses,
            out: None,
            before: Vec::new(),
            after: Vec::new(),
            waits: 0,
            ready: 0,
            height: 0,
            due: usize::MAX,
            done: false,
        });
        i
    }

    fn link(&mut self, a: usize, b: usize, gap: usize) {
        self.nodes[a].after.push((b, gap));
        self.nodes[b].before.push((a, gap));
        self.nodes[b].waits += 1;
    }

    fn data(&mut self, maker: &[Option<usize>], i: usize) {
        for v in self.nodes[i].uses.clone() {
            let Some(m) = maker[v] else { continue };
            let o = &self.nodes[i].op;
            // the core takes a clock more for a store whose address lands in
            // the store's own bundle
            let late = o.is("store") && o.args[0] == Arg::Val(v);
            let gap = self.nodes[m].op.gap(o) + usize::from(late);
            self.link(m, i, gap);
        }
    }

    /// Two loads or stores may use the same bytes.
    fn overlap(&self, a: usize, b: usize) -> bool {
        let place = |i: usize| {
            let o = &self.nodes[i].op;
            let num = |k: usize| match &o.args[k] {
                Arg::Text(s) => s.parse::<i64>().ok(),
                Arg::Val(_) => None,
            };
            let Arg::Val(base) = o.args[0] else {
                return None;
            };
            let (off, width) = (num(1)?, num(2)?);
            Some(match self.con(base).map(|c| c.num) {
                Some(Some(n)) => (None, n.wrapping_add(off), width),
                _ => (Some(base), off, width),
            })
        };
        match (place(a), place(b)) {
            (Some((x, i, n)), Some((y, j, m))) if x == y => i < j + m && j < i + n,
            _ => true,
        }
    }

    fn con(&self, v: Val) -> Option<&super::gm::Con> {
        self.job.f.vals[v].con.as_ref()
    }

    // ---- where values are -------------------------------------------------

    fn position(&self, v: Val) -> Option<usize> {
        self.belt.iter().position(|x| *x == Some(v))
    }

    /// How many results land at the end of this bundle, so far.
    fn landing(&self) -> usize {
        self.flying.iter().filter(|f| f.land == self.now).count()
    }

    /// The bundle's stores and slot F can read it.
    fn in_reach_late(&self, v: Val) -> bool {
        let n = self.landing();
        self.flying
            .iter()
            .any(|f| f.land == self.now && f.val == Some(v))
            || self.position(v).is_some_and(|p| p + n < self.job.m.belt)
    }

    /// It is not on the belt and nobody is bringing it.
    fn is_away(&self, v: Val) -> bool {
        self.position(v).is_none() && !self.flying.iter().any(|f| f.val == Some(v))
    }

    fn is_at_home(&self, v: Val) -> bool {
        self.home[v] <= self.now
    }

    /// It has to stay on the belt.
    fn is_held(&self, v: Val) -> bool {
        self.uses_left[v] > 0 && !self.let_go[v]
    }

    /// The belt after this bundle.
    fn after(&self) -> Belt {
        let mut land: Vec<&Flight> = self.flying.iter().filter(|f| f.land == self.now).collect();
        land.sort_by_key(|f| (f.issue, f.slot));
        let mut b: Belt = land.iter().rev().map(|f| f.val).collect();
        b.extend_from_slice(&self.belt);
        b
    }

    /// The values that have to stay fit on the belt, and none that is nowhere
    /// else falls off.
    fn fits(&self) -> bool {
        let n = self.landing();
        let mut held = 0;
        for (p, v) in self.belt.iter().enumerate() {
            let Some(v) = *v else { continue };
            if self.uses_left[v] == 0 || self.position(v) != Some(p) {
                continue;
            }
            let safe = self.con(v).is_some() || self.home[v] < NEVER;
            if p + n >= self.job.m.belt && !safe {
                return false;
            }
            held += usize::from(!self.let_go[v]);
        }
        let coming = self.flying.iter().filter_map(|f| f.val);
        held += coming
            .filter(|&v| self.uses_left[v] > 0 && self.position(v).is_none())
            .count();
        // more results than positions would push each other off
        held <= self.how.limit && n <= self.job.m.belt
    }

    // ---- time -------------------------------------------------------------

    fn estimate(&mut self) {
        let t = self.now;
        let n = self.nodes.len();
        let first = (self.window.start..n).find(|&i| !self.nodes[i].done);
        let first = first.unwrap_or(n);
        self.window = first..n.min(first + WINDOW);
        // when it is its turn, if nothing but the number of slots matters
        let mut rest: Vec<usize> = self
            .window
            .clone()
            .filter(|&i| !self.nodes[i].done)
            .collect();
        rest.sort_by_key(|&i| -self.priority(i));
        let mut turn = [0; 3];
        for i in rest {
            let c = self.nodes[i].op.class as usize;
            let width = [self.job.m.alu, self.job.m.mem, 1][c];
            self.turn[i] = t + turn[c] / width;
            turn[c] += 1;
        }
        for i in self.window.clone() {
            let n = &self.nodes[i];
            if n.done {
                continue;
            }
            let (mut base, mut early) = (n.ready.max(t), n.ready.max(self.turn[i]));
            for &(j, gap) in &n.before {
                if !self.nodes[j].done {
                    base = base.max(self.base[j] + gap);
                    early = early.max(self.early[j] + gap);
                }
            }
            let late = usize::from(n.op.is_writer());
            for &v in &n.uses {
                if self.con(v).is_some() || !self.is_away(v) {
                    if let Some(f) = self.flying.iter().find(|f| f.val == Some(v))
                        && self.position(v).is_none()
                    {
                        early = early.max(f.land + 1 - late);
                        base = base.max(f.land + 1 - late);
                    }
                } else if self.home[v] < NEVER {
                    early = early.max(t.max(self.home[v]) + 3 - late);
                }
            }
            self.base[i] = base;
            self.early[i] = early;
        }
    }

    /// Who still needs it. Of those after the window it is only the first one.
    fn waiting(&self, v: Val) -> impl Iterator<Item = usize> {
        let users = &self.users[v];
        let first = users.partition_point(|&i| i < self.window.start);
        let end = users.partition_point(|&i| i < self.window.end) + 1;
        let users = users[first..end.min(users.len())].iter().copied();
        users.filter(|&i| !self.nodes[i].done)
    }

    /// When a value is used next.
    fn next_use(&self, v: Val) -> usize {
        self.waiting(v)
            .map(|i| self.start(i))
            .min()
            .unwrap_or(NEVER)
    }

    /// When node `i` can go at the earliest.
    fn start(&self, i: usize) -> usize {
        match i < self.window.end {
            true => self.early[i],
            false => self.now + i - self.window.start,
        }
    }

    fn priority(&self, i: usize) -> i64 {
        let n = &self.nodes[i];
        if self.how.written {
            return -(i as i64) * 4;
        }
        // of two with the same way to go, first the one that frees a place
        let last = n.uses.iter().filter(|&&v| self.uses_left[v] == 1).count();
        let frees = i64::from(last >= n.op.res.len().max(1));
        n.height as i64 * 4 + frees
    }

    /// It may go in this bundle, as far as other operations are concerned.
    fn is_ready(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        if n.done || n.waits > 0 || n.ready > self.now || !self.is_next(i) {
            return false;
        }
        if self.is_due(i) || n.op.is("spill") {
            return true;
        }
        // A way out waits until everything has landed: this must not make it
        // wait longer.
        let Some(x) = self.next_exit() else {
            return true;
        };
        let o = self.nodes[x].out.unwrap();
        let free = self.job.outs[o].as_ref().unwrap().want.is_none();
        self.how.ahead && free && self.now + n.op.lat - 1 <= self.start(x)
    }

    /// It belongs before the next way out, or there is none. If it has to be
    /// `careful`, everything goes in order.
    fn is_due(&self, i: usize) -> bool {
        self.how.careful || self.nodes[i].due <= self.left || self.next_exit().is_none()
    }

    /// Only this one may get what it needs, if it has to be `careful`.
    fn is_next(&self, i: usize) -> bool {
        !self.how.careful || self.nodes[self.window.start..i].iter().all(|n| n.done)
    }

    fn next_exit(&self) -> Option<usize> {
        let mut rest = self.flow[self.flowed..].iter();
        rest.find(|&&i| self.nodes[i].out.is_some()).copied()
    }

    // ---- placing ----------------------------------------------------------

    fn put(&mut self, class: Class, op: Op) {
        let slot = self.used[class as usize];
        self.used[class as usize] += 1;
        self.out.bundles[self.now].push((slot, op));
    }

    fn slot_index(&self, class: Class) -> usize {
        let before = match class {
            Class::A => 0,
            Class::M => self.job.m.alu,
            Class::F => self.job.m.alu + self.job.m.mem,
        };
        before + self.used[class as usize]
    }

    fn take_off(&mut self, op: &Op, class: Class) {
        let slot = self.slot_index(class);
        for &val in &op.res {
            self.flying.push(Flight {
                land: self.now + op.lat - 1,
                issue: self.now,
                slot,
                val: Some(val),
            });
            self.let_go[val] = false;
        }
    }

    fn issue(&mut self, i: usize) {
        let t = self.now;
        let n = &mut self.nodes[i];
        n.done = true;
        let op = n.op.clone();
        for v in n.uses.clone() {
            self.uses_left[v] -= 1;
        }
        for (j, gap) in n.after.clone() {
            let m = &mut self.nodes[j];
            m.waits -= 1;
            m.ready = m.ready.max(t + gap);
        }
        if let Some(Slot::Home(v)) = op.slot {
            self.home[v] = t + 1;
        }
        self.stuck = t + op.lat + PATIENCE;
        let class = op.class;
        self.take_off(&op, class);
        if op.is_div() {
            self.dividing[self.used[0]] = t + op.lat - 1;
            self.out.waits += 25usize.saturating_sub(op.lat);
        }
        if op.is("load") && op.lat > 3 {
            self.slow.push(t + op.lat - 1);
        }
        self.put(class, op);
    }

    /// `issue`, but not if there is no room on the belt for that.
    fn try_issue(&mut self, i: usize) -> bool {
        let n = &self.nodes[i];
        let (uses, op) = (n.uses.clone(), n.op.clone());
        uses.iter().for_each(|&v| self.uses_left[v] -= 1);
        let before = self.flying.len();
        let let_go: Vec<bool> = op.res.iter().map(|&r| self.let_go[r]).collect();
        self.take_off(&op, op.class);
        let fits = self.fits();
        self.flying.truncate(before);
        for (&r, g) in op.res.iter().zip(let_go) {
            self.let_go[r] = g;
        }
        uses.iter().for_each(|&v| self.uses_left[v] += 1);
        if fits {
            self.issue(i);
        }
        fits
    }

    fn con_op(&self, v: Val) -> Op {
        let c = self.con(v).unwrap();
        let mut o = Op::new(&c.text, Vec::new(), Class::A, 1);
        o.comment = c.comment.clone();
        o.res = vec![v];
        o
    }

    /// Makes constants in this bundle.
    fn make(&mut self, vs: &[Val]) -> bool {
        let n = vs.len();
        if self.used[0] + n > self.job.m.alu
            || self.cons.len() + n + self.deepest >= self.job.m.belt && self.deepest > 0
        {
            return false;
        }
        let before = self.flying.len();
        for (k, &v) in vs.iter().enumerate() {
            let op = self.con_op(v);
            self.take_off(&op, Class::A);
            self.flying.last_mut().unwrap().slot += k;
        }
        if !self.fits() {
            self.flying.truncate(before);
            return false;
        }
        for &v in vs {
            let op = self.con_op(v);
            self.put(Class::A, op);
            self.cons.push(v);
        }
        true
    }

    /// The bundle's first readers can read it, after `more` constants.
    fn in_reach(&self, v: Val, more: usize) -> bool {
        self.cons.contains(&v)
            || self
                .position(v)
                .is_some_and(|p| p + self.cons.len() + more < self.job.m.belt)
    }

    /// Takes the value that is needed last off the belt, if it is needed after
    /// bundle `after`, to make room for node `for_`.
    fn make_room(&mut self, after: usize, for_: Option<usize>) -> bool {
        let after = if self.how.careful { 0 } else { after };
        let mut best: Option<(usize, Val)> = None;
        let mut homeless: Option<(usize, Val)> = None;
        for &v in self.belt.iter().flatten() {
            if !self.is_held(v) || for_.is_some_and(|i| self.nodes[i].uses.contains(&v)) {
                continue;
            }
            let at = self.next_use(v);
            if at <= after {
                continue;
            }
            // a constant costs less to bring back
            if self.con(v).is_some() {
                best = best.max(Some((at + 3, v)));
            } else if self.home[v] < NEVER {
                best = best.max(Some((at, v)));
            } else {
                homeless = homeless.max(Some((at, v)));
            }
        }
        if let Some((at, v)) = homeless
            && best.is_none_or(|b| b.0 + 6 < at)
            && !self.homed.has(v)
        {
            self.wish_for(v);
            best = homeless;
        }
        if let Some((_, v)) = best {
            self.let_go[v] = true;
        }
        best.is_some()
    }

    fn wish_for(&mut self, v: Val) {
        self.wish.push(v);
        self.home[v] = self.now;
    }

    // ---- one bundle -------------------------------------------------------

    fn alu(&mut self) {
        let t = self.now;
        // an operation that can go, or a constant that one needs soon
        let mut can: Vec<(i64, usize, Option<Val>)> = Vec::new();
        for i in self.window.clone() {
            let n = &self.nodes[i];
            if n.done {
                continue;
            }
            if n.op.class == Class::A && self.is_ready(i) {
                can.push((self.priority(i), i, None));
            }
            let wait = self.base[i] - t;
            if wait <= 2 && (self.is_due(i) || self.how.ahead) && self.is_next(i) {
                for &v in &n.uses {
                    if self.con(v).is_some() && self.is_away(v) {
                        can.push((self.priority(i) - 1 - 12 * wait as i64, i, Some(v)));
                    }
                }
            }
        }
        can.sort_by_key(|&(p, i, _)| (-p, i));
        let mut evicted = 0;
        for (_, i, con) in can {
            if self.used[0] == self.job.m.alu {
                break;
            }
            if let Some(v) = con {
                if self.is_away(v) {
                    self.make(&[v]);
                }
                continue;
            }
            let n = &self.nodes[i];
            let missing: Vec<Val> = n
                .uses
                .iter()
                .copied()
                .filter(|&v| self.con(v).is_some() && !self.in_reach(v, 0))
                .collect();
            let away = |&v: &Val| self.con(v).is_none() && !self.in_reach(v, missing.len());
            if n.uses.iter().any(away) {
                continue;
            }
            let reads = n.uses.iter().filter_map(|&v| self.position(v)).max();
            let deepest = self.deepest.max(reads.unwrap_or(0));
            if deepest + self.cons.len() + missing.len() >= self.job.m.belt {
                continue;
            }
            if self.used[0] + missing.len() + 1 > self.job.m.alu {
                // what fits now does not have to later
                let k = self.job.m.alu - self.used[0];
                self.make(&missing[..k.min(missing.len())]);
                continue;
            }
            if n.op.is_div() && self.dividing[self.used[0] + missing.len()] > t {
                continue;
            }
            loop {
                if (missing.is_empty() || self.make(&missing)) && self.try_issue(i) {
                    self.deepest = deepest;
                    break;
                }
                let gone = missing.iter().any(|v| self.cons.contains(v));
                evicted += 1;
                if gone || evicted > 2 || !self.make_room(t + 5, Some(i)) {
                    break;
                }
            }
        }
    }

    fn mem(&mut self) {
        let t = self.now;
        while self.used[1] < self.job.m.mem {
            // an operation, or a value to fill
            let mut can: Vec<(i64, usize, Option<Val>)> = Vec::new();
            for i in self.window.clone() {
                let n = &self.nodes[i];
                if n.done {
                    continue;
                }
                if n.op.class == Class::M && self.is_ready(i) {
                    let there = match n.op.is_writer() {
                        true => n.uses.iter().all(|&v| self.in_reach_late(v)),
                        false => n.uses.iter().all(|&v| self.in_reach(v, 0)),
                    };
                    let slow = n.op.is("load") && n.op.lat > 3;
                    let full = slow && self.slow.iter().filter(|&&l| l > t).count() >= 8;
                    if there && !full {
                        can.push((self.priority(i), i, None));
                    }
                }
                let late = usize::from(n.op.is_writer());
                if self.base[i] + late <= t + 3 && self.is_next(i) {
                    for &v in &n.uses {
                        let var = self.con(v).is_none();
                        if var && self.is_away(v) && self.is_at_home(v) {
                            let wait = (self.base[i] - t) as i64;
                            can.push((self.priority(i) + 12 - 4 * wait, i, Some(v)));
                        }
                    }
                }
            }
            can.sort_by_key(|&(p, i, _)| (-p, i));
            let mut done = false;
            for (_, i, fill) in can {
                done = match fill {
                    None => self.try_issue(i),
                    Some(v) => self.fill(v),
                };
                if done {
                    break;
                }
                // Two values must not take each other's place all the time.
                let after = match fill {
                    Some(_) if !self.wish.is_empty() => self.start(i),
                    _ => 0,
                };
                if self.make_room(after.max(t + 5), Some(i)) {
                    done = match fill {
                        None => self.try_issue(i),
                        Some(v) => self.fill(v),
                    };
                    if done {
                        break;
                    }
                }
            }
            if !done {
                break;
            }
        }
    }

    fn fill(&mut self, v: Val) -> bool {
        // It must not keep a way out waiting that does not need it. One that is
        // `careful` only fills what comes next.
        if let Some(x) = self.next_exit().filter(|_| !self.how.careful) {
            if !self.waiting(v).any(|i| self.is_due(i)) && self.now + 2 > self.start(x) {
                return false;
            }
        }
        let mut op = Op::new("fill", Vec::new(), Class::M, 3);
        op.slot = Some(Slot::Home(v));
        op.res = vec![v];
        let old = self.let_go[v];
        self.take_off(&op, Class::M);
        if !self.fits() {
            self.flying.pop();
            self.let_go[v] = old;
            return false;
        }
        self.put(Class::M, op);
        true
    }

    /// Slot F, and the end of the bundle. Returns true at the end of the EBB.
    fn flow(&mut self) -> Result<bool, Fail> {
        let next = self.flow.get(self.flowed).copied();
        if let Some(i) = next.filter(|&i| self.can_flow(i)) {
            let n = &self.nodes[i];
            let (op, out) = (n.op.clone(), n.out);
            let o = out.and_then(|k| self.job.outs[k].as_ref());
            // these have to find the belt as they want it
            let want: Option<Belt> = match o {
                Some(o) => o.want.clone(),
                None if op.is("sys") => Some(op.reads().map(Some).collect()),
                None => None,
            };
            let falls = o.is_some_and(|o| o.falls);
            n.uses.clone().iter().for_each(|&v| self.uses_left[v] -= 1);
            if let Some(w) = &want {
                self.nodes[i].op.list = self.arrange(w, &op, falls && op.is("br"))?;
            }
            let lists = !self.nodes[i].op.list.is_empty();
            self.nodes[i]
                .uses
                .clone()
                .iter()
                .for_each(|&v| self.uses_left[v] += 1);
            let b = match (lists, &want) {
                (true, Some(w)) => w.clone(),
                _ => self.after(),
            };
            for (p, w) in want.iter().flatten().enumerate() {
                assert!(w.is_none() || b[p] == *w, "the belt is not as it should be");
            }
            self.flowed += 1;
            if let Some(k) = out {
                self.left += 1;
                self.out.belts[k] = Some(b);
                if let Some(o) = o {
                    o.likes.iter().for_each(|&v| self.liked[v] -= 1);
                }
            }
            if falls && op.is("br") && !lists {
                self.nodes[i].done = true;
                // a function needs one to start with
                let first = self.job.ebb == 0 && self.now == 0;
                if self.out.bundles[self.now].is_empty() && self.landing() == 0 && !first {
                    self.out.bundles.pop();
                }
                return Ok(true);
            }
            if op.is("call") || op.is("calli") {
                let fits =
                    self.try_issue(i) || self.make_room(self.now + 5, Some(i)) && self.try_issue(i);
                if !fits {
                    self.flowed -= 1;
                }
            } else {
                self.issue(i);
            }
            if op.ends() {
                return Ok(true);
            }
        } else if let Some(mask) = self.rescue() {
            self.reshape(&mask)?;
        }
        self.end_bundle()?;
        Ok(false)
    }

    fn can_flow(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        let is_there = |&v: &Val| self.in_reach_late(v);
        if n.waits > 0 || n.ready > self.now || !self.is_next(i) || !n.uses.iter().all(is_there) {
            return false;
        }
        let empty = self.flying.iter().all(|f| f.land <= self.now);
        let leaves = n.out.is_some();
        if (leaves || n.op.is("sys")) && !empty {
            return false;
        }
        if n.out.is_none() && !n.op.ends() {
            // First take the rest off the belt, if there may be no other time.
            let keep = self.rescue();
            let deep = keep.and_then(|k| k.last().copied());
            if deep.is_some_and(|d| d + 5 >= self.job.m.belt) {
                return false;
            }
        }
        true
    }

    /// The belt positions to keep after this bundle, if there is something to
    /// take off.
    fn rescue(&self) -> Option<Vec<usize>> {
        let b = self.after();
        let first = |p: usize, v: Val| b.iter().position(|x| *x == Some(v)) == Some(p);
        let mut keep: Vec<usize> = Vec::new();
        let mut spare: Vec<(usize, usize)> = Vec::new();
        for (p, v) in b.iter().enumerate().take(self.job.m.belt) {
            let Some(v) = *v else { continue };
            if !first(p, v) {
                continue;
            }
            if self.is_held(v) {
                keep.push(p);
            } else if self.uses_left[v] > 0 || self.liked[v] > 0 {
                spare.push((self.next_use(v), p));
            }
        }
        if keep.is_empty() {
            return None;
        }
        spare.sort();
        let room = self.how.limit.saturating_sub(keep.len());
        keep.extend(spare.iter().take(room).map(|s| s.1));
        keep.sort();
        (keep.len() < b.len().min(self.job.m.belt)).then_some(keep)
    }

    /// Leaves these positions of the belt after this bundle.
    fn reshape(&mut self, keep: &[usize]) -> Result<(), Fail> {
        let b = self.after();
        let mask: u64 = keep.iter().map(|p| 1 << p).sum();
        let mask = vec![Arg::Text(format!("{mask:#x}"))];
        self.put(Class::F, Op::new("rescue", mask, Class::F, 1));
        self.flying.retain(|f| f.land > self.now);
        self.set_belt(&b, keep.iter().map(|&p| b[p]).collect())
    }

    /// The belt goes from `old` to `new`. What is still needed and not there any
    /// more has to be somewhere else.
    fn set_belt(&mut self, old: &Belt, new: Belt) -> Result<(), Fail> {
        for &v in old.iter().flatten() {
            let safe = self.con(v).is_some() || self.home[v] < NEVER;
            if self.uses_left[v] > 0 && !safe && !new.contains(&Some(v)) {
                if self.homed.has(v) {
                    return Err(Fail::Tight);
                }
                self.wish_for(v);
            }
        }
        self.belt = new;
        Ok(())
    }

    /// Everything that lands does, and the next bundle starts.
    fn end_bundle(&mut self) -> Result<(), Fail> {
        let b = self.after();
        let new = b.iter().copied().take(self.job.m.belt).collect();
        self.set_belt(&b, new)?;
        let t = self.now;
        self.flying.retain(|f| f.land > t);
        self.now += 1;
        self.cons.clear();
        self.deepest = 0;
        self.used = [0; 3];
        self.out.bundles.push(Vec::new());
        Ok(())
    }

    /// Fails if it takes more than `most` bundles.
    pub fn run(mut self, most: usize) -> Result<Schedule, Fail> {
        let done = self.bundles(most);
        match self.wish.is_empty() {
            true => done.map(|()| self.out),
            false => Err(Fail::Homes(self.wish)),
        }
    }

    fn bundles(&mut self, most: usize) -> Result<(), Fail> {
        self.out.bundles.push(Vec::new());
        loop {
            self.estimate();
            let left = self.uses_left.len();
            debug_assert_eq!(left, self.job.f.vals.len());
            self.alu();
            self.mem();
            let busy = !self.out.bundles[self.now].is_empty() || !self.flying.is_empty();
            let flowed = self.flowed;
            if self.flow()? {
                break;
            }
            self.idle = match busy || self.flowed > flowed {
                true => 0,
                false => self.idle + 1,
            };
            if self.idle > 1 {
                // Everything waits for room on the belt.
                let mut window = self.window.clone();
                let first = window.find(|&i| !self.nodes[i].done && self.nodes[i].waits == 0);
                if !self.make_room(0, first) && self.idle > 4 {
                    // what stays on the belt and has no home
                    let held = self.belt.iter().flatten().copied();
                    let can = held.filter(|&v| self.con(v).is_none() && self.home[v] == NEVER);
                    let can = can.filter(|&v| !self.homed.has(v));
                    let last = can.max_by_key(|&v| (self.next_use(v), v));
                    self.wish_for(last.ok_or(Fail::Tight)?);
                }
            }
            if self.now > most.min(self.stuck) {
                return Err(Fail::Tight);
            }
        }
        Ok(())
    }

    // ---- the belt as somebody wants it ------------------------------------

    /// Makes the front of the belt look like `want` at the end of the last
    /// bundle, which may be a new one. `falls`: nothing else has to go into it.
    /// Or it returns what `op`, a branch, has to list instead.
    fn arrange(&mut self, want: &Belt, op: &Op, falls: bool) -> Result<Vec<Arg>, Fail> {
        let mut b = self.after();
        b.truncate(self.job.m.belt);
        // what else has to stay: first try with what would have to be filled
        let mut stay: Vec<Val> = b.iter().flatten().copied().collect();
        stay.retain(|&v| {
            let used = self.uses_left[v] > 0 && (!self.let_go[v] || self.home[v] == NEVER);
            used || op.is_cond() && op.reads().any(|c| c == v)
        });
        stay.dedup();
        let can_go = |v: &Val| {
            let safe = self.con(*v).is_some() || self.home[*v] < NEVER;
            !(op.is_cond() && op.reads().any(|c| c == *v)) && safe
        };
        let mut best: Option<Plan> = None;
        for all in [true, false] {
            stay.retain(|v| all || !can_go(v));
            for j in 0..=want.len() {
                let front = |v: &Val| self.con(*v).is_none() && want[..j].contains(&Some(*v));
                let mut others: Vec<Val> = want[..j].iter().flatten().copied().collect();
                others.retain(front);
                others.extend(&stay);
                others.sort();
                others.dedup();
                let p = self.plan(&b, want, j, &others, &stay, falls);
                if let Some(p) = p.filter(|p| best.as_ref().is_none_or(|b| p.cost < b.cost)) {
                    best = Some(p);
                }
            }
            for new in [false, true] {
                let p = self
                    .plan_list(&b, want, &stay, new)
                    .filter(|_| op.edge.is_some());
                if let Some(p) = p.filter(|p| best.as_ref().is_none_or(|b| p.cost < b.cost)) {
                    best = Some(p);
                }
            }
            if best.is_some() {
                break;
            }
        }
        let Some(plan) = best else {
            // somebody has to wait at home
            let can = stay
                .iter()
                .copied()
                .filter(|&v| self.home[v] == NEVER && !self.homed.has(v));
            let can = can.filter(|v| !(op.is_cond() && op.reads().any(|c| c == *v)));
            let last = can.max_by_key(|&v| self.next_use(v));
            self.wish_for(last.ok_or(Fail::Tight)?);
            return self.arrange(want, op, falls);
        };
        let let_go = self.let_go.clone();
        for (k, step) in plan.steps.iter().enumerate() {
            if k > 0 {
                self.end_bundle()?;
            }
            for w in &step.copies {
                self.copy(*w);
            }
            if let Some(keep) = &step.keep {
                self.reshape(keep)?;
            }
        }
        self.let_go = let_go;
        if plan.list {
            let b = self.after();
            let there = |v: Val| b.contains(&Some(v)).then_some(Arg::Val(v));
            // any place is good for what nobody needs
            let list = want.iter().map(|w| match w {
                Some(v) => there(*v).expect("it has been made"),
                None => Arg::Text("b0".into()),
            });
            return Ok(list.collect());
        }
        if !falls && plan.steps.last().unwrap().keep.is_some() {
            // the branch needs slot F, too
            self.end_bundle()?;
        }
        Ok(Vec::new())
    }

    /// The branch lists `want`, in the last bundle or in a `new` one. Then what
    /// is not on belt `b` can only be a constant, made in the same bundle.
    fn plan_list(&self, b: &Belt, want: &Belt, stay: &[Val], new: bool) -> Option<Plan> {
        let at = |v: Val| b.iter().position(|x| *x == Some(v));
        let mut cons: Vec<Option<Val>> = Vec::new();
        for &v in want.iter().flatten().filter(|v| at(**v).is_none()) {
            self.con(v)?;
            if !cons.contains(&Some(v)) {
                cons.push(Some(v));
            }
        }
        let n = cons.len();
        let last = want
            .iter()
            .flatten()
            .chain(stay)
            .filter_map(|&v| at(v))
            .max();
        let fits = (1..=MAX_LIST).contains(&want.len())
            && self.job.m.mem > 0
            && b.len() + n > 0
            && last.is_none_or(|p| p + n < self.job.m.belt)
            && match new {
                true => n <= self.job.m.alu,
                // it takes the place of slot M
                false => self.used[1] < self.job.m.mem && self.has_room(&cons, n),
            };
        let mut steps: Vec<Step> = Vec::new();
        steps.resize_with(1 + usize::from(new), Step::default);
        steps.last_mut().unwrap().copies = cons;
        fits.then_some(Plan {
            cost: 4 * steps.len() + n,
            steps,
            list: true,
        })
    }

    /// Copies `want[..j]` to the front of belt `b`, last one first, where the
    /// rest of `want` has its order already. `others` are needed for the
    /// copies, or later (`stay`).
    fn plan(
        &self,
        b: &Belt,
        want: &Belt,
        j: usize,
        others: &[Val],
        stay: &[Val],
        falls: bool,
    ) -> Option<Plan> {
        let tail = &want[j..];
        let at = |v: Val| b.iter().position(|x| *x == Some(v));
        let keep = in_order(b, tail, others)?;
        let rest = others.iter().map(|&v| at(v));
        let mut rest: Vec<usize> = rest.collect::<Option<_>>()?;
        rest.sort();
        rest.retain(|p| !keep.contains(p));
        // What is on the belt: its place there, and if it is a part of `want`.
        let mut now: Vec<(Option<Val>, bool, bool)> = Vec::new();
        let mut steps = vec![Step::default()];
        for (p, v) in b.iter().enumerate() {
            now.push((*v, keep.contains(&p), rest.contains(&p)));
        }
        let belt = self.job.m.belt;
        let mut left = j;
        loop {
            // copies for this bundle: as many as there is room for
            let first = steps.len() == 1;
            let needed = |x: &(Option<Val>, bool, bool), left: usize| {
                let later = |v: Val| stay.contains(&v) || want[..left].contains(&Some(v));
                x.1 || x.2 && x.0.is_some_and(later)
            };
            let fits = |n: usize| {
                let copies = &want[left - n..left];
                let cons = copies
                    .iter()
                    .filter(|v| v.is_none_or(|v| self.con(v).is_some()));
                let cons = cons.count();
                let in_reach = |&v: &Val| {
                    let p = now.iter().position(|x| x.0 == Some(v));
                    self.con(v).is_some() || p.is_some_and(|p| p + cons < belt)
                };
                let last = now.iter().rposition(|x| needed(x, left - n));
                last.is_none_or(|p| p + n < belt)
                    && match first {
                        true => self.has_room(copies, cons),
                        false => copies.iter().flatten().all(in_reach),
                    }
            };
            let n = (1..=left.min(self.job.m.alu)).rev().find(|&n| fits(n));
            if n.is_none() && !first && left > 0 {
                return None;
            }
            let rest = left - n.unwrap_or(0);
            let copies: Vec<Option<Val>> = want[rest..left].iter().rev().copied().collect();
            left = rest;
            for x in &mut now {
                x.2 = needed(x, left) && !x.1;
            }
            now.splice(0..0, copies.iter().rev().map(|v| (*v, true, false)));
            let last = now.iter().rposition(|x| x.1 || x.2);
            let step = steps.last_mut().unwrap();
            step.copies = copies;
            // take off the rest, if it is in the way
            let done = now.iter().rposition(|x| x.1).map_or(0, |p| p + 1);
            let good = now[..done].iter().all(|x| x.1) && last.map_or(0, |p| p + 1) + left <= belt;
            if !good && step.keep.is_none() {
                let list: Vec<usize> = (0..now.len()).filter(|&p| now[p].1 || now[p].2).collect();
                now.retain(|x| x.1 || x.2);
                if list.iter().enumerate().any(|(i, &p)| i != p) {
                    step.keep = Some(list);
                }
            }
            if left == 0 {
                break;
            }
            steps.push(Step::default());
        }
        let done = now.iter().rposition(|x| x.1).map_or(0, |p| p + 1);
        if !now[..done].iter().all(|x| x.1) {
            return None;
        }
        let more = steps.last().unwrap().keep.is_some() && !falls;
        Some(Plan {
            cost: 4 * (steps.len() + usize::from(more)) + j,
            steps,
            list: false,
        })
    }

    /// This bundle can make these copies, too. `cons`: how many are constants.
    fn has_room(&self, copies: &[Option<Val>], cons: usize) -> bool {
        let (b, belt) = (self.after(), self.job.m.belt);
        let early = |v: Val| {
            let p = self.position(v);
            self.cons.contains(&v) || p.is_some_and(|p| p + self.cons.len() + cons < belt)
        };
        let late = |v: Val| {
            let p = b.iter().position(|x| *x == Some(v));
            p.is_some_and(|p| p + copies.len() < belt)
        };
        let mut ops = self.out.bundles[self.now].iter();
        self.used[0] + copies.len() <= self.job.m.alu
            && copies
                .iter()
                .flatten()
                .all(|&v| self.con(v).is_some() || early(v))
            && ops.all(|(_, o)| match o.is_writer() {
                true => o.reads().all(late),
                false => o.reads().all(early),
            })
    }

    /// Puts one more of it on the belt.
    fn copy(&mut self, w: Option<Val>) {
        let op = match w {
            Some(v) if self.con(v).is_some() => {
                self.cons.push(v);
                self.out.again.push(v);
                self.con_op(v)
            }
            Some(v) => {
                let mut o = Op::new("or", vec![Arg::Val(v), Arg::Val(v)], Class::A, 1);
                o.res = vec![v];
                o
            }
            None => Op::new("con 0", Vec::new(), Class::A, 1),
        };
        self.flying.push(Flight {
            land: self.now,
            issue: self.now,
            slot: self.used[0],
            val: w,
        });
        self.put(Class::A, op);
    }
}

/// How to get the belt in order: copies, and then what to keep, bundle by
/// bundle. The first bundle is one that is there already, and has room for
/// so many copies as it has.
#[derive(Default)]
struct Step {
    copies: Vec<Option<Val>>,
    keep: Option<Vec<usize>>,
}

struct Plan {
    cost: usize,
    steps: Vec<Step>,
    /// The branch puts what is there in order itself.
    list: bool,
}

/// The positions of `b` that make up `tail`, in this order. Where it does not
/// matter what is there, that is one of `others` if possible.
fn in_order(b: &Belt, tail: &[Option<Val>], others: &[Val]) -> Option<Vec<usize>> {
    let mut keep: Vec<usize> = Vec::new();
    let mut any = 0;
    for w in tail {
        let Some(v) = w else {
            any += 1;
            continue;
        };
        let from = keep.last().map_or(0, |p| p + 1);
        let p = (from..b.len()).find(|&p| b[p] == Some(*v))?;
        if p - from < any {
            return None;
        }
        let mut fill: Vec<usize> = (from..p).collect();
        fill.sort_by_key(|&q| !b[q].is_some_and(|v| others.contains(&v)));
        fill.truncate(any);
        fill.sort();
        keep.extend(fill);
        keep.push(p);
        any = 0;
    }
    Some(keep)
}

fn spill(home: Val, v: Val) -> Op {
    let mut o = Op::new("spill", vec![Arg::Val(v)], Class::M, 1);
    o.slot = Some(Slot::Home(home));
    o
}

impl Job<'_> {
    /// `v` is in use where the operation `k` leads to.
    fn live_out(&self, k: usize, v: Val) -> bool {
        let to = super::flow::targets(&self.f.ebbs, &self.f.ebbs[self.ebb].ops[k]);
        to.into_iter().any(|t| self.live[t].has(v))
    }
}
