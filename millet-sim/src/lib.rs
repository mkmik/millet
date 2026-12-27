//! millet-sim — a bundle-accurate, deterministic Millet simulator.
//!
//! One bundle per cycle, never stalls; `clock` estimates beside it how many
//! clocks the hardware would take. Results drop at bundle end in (issuing
//! bundle, slot) order. ALU ops and loads read the belt before the bundle with
//! the bundle's own constants on it; stores, spills and slot F read it after
//! the drops (`docs/ISA.md`, "Phases"). `conform`/`rescue` rewrite the belt
//! last (PRD §3.1, §5.3, §7.2).
//!
//! Every belt and scratchpad value carries its metadata tag (PRD §8.6): a
//! failed operation drops a NaR rather than stopping the machine, and the
//! fault surfaces at the store, branch or `sys` that realizes it.

use std::collections::HashMap;
use std::io::{Read, Write};

use millet_core::isa::{AluOp, BrKind, Op, Slot, decode, format_op};
use millet_core::{Config, Image, NarKind, Tag, Value};

pub mod clock;
pub mod ilp;
use clock::{CacheStats, Clock, Memory, Registers, Stall};
use ilp::{Class, Ctl, Dep, IlpOp};

const PAGE: u64 = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// `sys 0` or a `retn` from the entry function.
    Exit(i32),
    /// `halt`: abnormal stop.
    Halt,
    Fault(String),
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub bundles: u64,
    pub slot_ops: [u64; 4],
    pub max_depth: usize,
    pub calls: u64,
    /// Of `slot_ops`, those that only move values: spill, fill, conform,
    /// rescue, retire.
    pub moves: u64,
    /// The estimate of `clock`: all clocks, and those without a new bundle, in
    /// the order of `Stall::ALL`.
    pub clocks: u64,
    pub stalls: [u64; 9],
    pub branches: u64,
    pub mispredicts: u64,
    pub cache: Option<(Memory, CacheStats)>,
}

impl Stats {
    pub fn occupancy(&self) -> f64 {
        if self.bundles == 0 {
            return 0.0;
        }
        self.ops() as f64 / (self.bundles as f64 * 4.0)
    }

    pub fn ops(&self) -> u64 {
        self.slot_ops.iter().sum()
    }

    /// What `--stats` prints.
    pub fn report(&self) -> String {
        let per = |a: u64, b: u64| a as f64 / b.max(1) as f64;
        let pct = |a, b| 100.0 * per(a, b);
        let mut s = format!(
            "msim: {} bundles, {} calls, max depth {}, slot occupancy {:.1}% (a0 {} a1 {} m {} f {})\n",
            self.bundles,
            self.calls,
            self.max_depth,
            self.occupancy() * 100.0,
            self.slot_ops[0],
            self.slot_ops[1],
            self.slot_ops[2],
            self.slot_ops[3],
        );
        let (ops, clocks) = (self.ops(), self.clocks);
        s += &format!(
            "ops per bundle   {:.2}\n\
             ops per clock    {:.2}  (effective ILP; {:.2} without spill, fill, conform, rescue, retire)\n\
             clocks           {clocks}  (estimate, {:.2} per bundle)\n\
             stalled          {}  ({:.1}% of the clocks)\n",
            per(ops, self.bundles),
            per(ops, clocks),
            per(ops - self.moves, clocks),
            per(clocks, self.bundles),
            self.stalls.iter().sum::<u64>(),
            pct(self.stalls.iter().sum(), clocks),
        );
        for (why, name) in Stall::ALL {
            let n = self.stalls[why as usize];
            if n != 0 {
                s += &format!("  {n:>12}  {:>5.1}%  {name}\n", pct(n, clocks));
            }
        }
        s += &format!(
            "branches         {}, {} mispredicted ({:.1}%)\n",
            self.branches,
            self.mispredicts,
            pct(self.mispredicts, self.branches)
        );
        if let Some((m, c)) = &self.cache {
            s += &match m.size {
                0 => format!("memory           no cache, {} clocks\n", m.latency),
                _ => format!(
                    "cache            {} bytes, {}-way, {}-byte lines; a miss takes {} clocks\n",
                    m.size, m.ways, m.line, m.latency
                ),
            };
            for (name, n, missed) in [
                ("loads", c.loads, c.load_misses),
                ("stores", c.stores, c.store_misses),
            ] {
                s += &format!(
                    "  {name:<14} {n}, {missed} missed ({:.1}%)\n",
                    pct(missed, n)
                );
            }
            s += &format!("  written back   {} lines\n", c.written_back);
        }
        s
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub trace: bool,
    pub trace_json: bool,
    /// Safety net for runaway programs; 0 means unlimited.
    pub max_bundles: u64,
    /// Record every executed op and what it read, for the limit study in `ilp`.
    pub ilp: bool,
    /// A memory that takes time; `None`: every access is done at once. Only
    /// the clocks in `Stats` depend on it.
    pub mem: Option<Memory>,
}

#[derive(Clone, Debug)]
struct Pending {
    retire_at: usize,
    issue: usize,
    slot: Slot,
    vals: Vec<Value>,
    from: From,
    /// It takes one of the places in its slot (`Op::room`).
    far: bool,
    /// The clock from which on it is there.
    ready: u64,
}

/// Which recorded op a value is from, for `ilp` (0: none or from before the
/// frame), and which register the core has it in, for `clock`.
#[derive(Clone, Copy, Debug, Default)]
struct From {
    id: u32,
    reg: Option<(Slot, u8)>,
}

#[derive(Clone, Debug)]
struct Frame {
    belt: Vec<Value>,
    live: u16,
    scratch: Vec<Value>,
    pending: Vec<Pending>,
    /// Bundles executed in this frame; latencies are frame-local (PRD §6.2).
    time: usize,
    pc: usize,
    /// What dropped each belt position.
    prov: Vec<From>,
    regs: [Registers; 3],
    /// For `ilp`: the EBB visit being run, drops since it began.
    region: u32,
    region_drops: usize,
    /// For `ilp`: what each scratchpad slot was last spilled from, and by
    /// which recorded spill.
    scr_prov: Vec<(Dep, u32)>,
}

impl Frame {
    fn new(cfg: &Config, pc: usize) -> Frame {
        // Nothing has been dropped and nothing spilled, so every position holds
        // a None — the metadata replacement for v0's reads-as-zero (PRD §12.8).
        Frame {
            belt: vec![Value::NONE; cfg.belt],
            live: 0,
            scratch: vec![Value::NONE; cfg.scratch],
            pending: Vec::new(),
            time: 0,
            pc,
            prov: vec![From::default(); cfg.belt],
            regs: Default::default(),
            region: 0,
            region_drops: 0,
            scr_prov: vec![(Dep { id: 0, pos: 0 }, 0); cfg.scratch],
        }
    }

    fn drop_value(&mut self, v: Value, from: From) {
        self.belt.pop();
        self.belt.insert(0, v);
        self.prov.pop();
        self.prov.insert(0, from);
        self.region_drops += 1;
        self.live = ((self.live << 1) | 1) & mask(self.belt.len());
    }

    /// " (in flight: +2, +5)" — how many bundles until each pending result
    /// lands. Empty when nothing is outstanding.
    fn pending_summary(&self, now: usize) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        let mut when: Vec<String> = self
            .pending
            .iter()
            .map(|p| format!("+{}", p.retire_at as i64 - now as i64))
            .collect();
        when.sort();
        format!("  (in flight: {})", when.join(", "))
    }

    fn truncate(&mut self, k: usize) {
        for i in k..self.belt.len() {
            self.belt[i] = Value::NONE;
        }
        self.live &= mask(k);
    }
}

/// The belt as the ops of one phase see it.
struct View {
    belt: Vec<Value>,
    /// As `Frame::prov` and `Frame::region_drops`.
    prov: Vec<From>,
    drops: usize,
}

impl View {
    fn of(f: &Frame) -> View {
        View {
            belt: f.belt.clone(),
            prov: f.prov.clone(),
            drops: f.region_drops,
        }
    }
    fn push(&mut self, v: Value, from: From) {
        self.belt.rotate_right(1);
        self.belt[0] = v;
        self.prov.rotate_right(1);
        self.prov[0] = from;
        self.drops += 1;
    }
    /// What each operand of `op` came from, for `ilp`.
    fn deps(&self, op: &Op) -> Vec<Dep> {
        let read = match op {
            Op::Conform(list) => list.clone(),
            Op::Rescue(m) => (0..16).filter(|i| m >> i & 1 != 0).collect(),
            _ => op.belt_reads(),
        };
        let dep = |&p: &u8| Dep {
            id: self.prov[p as usize].id,
            pos: (p as usize).saturating_sub(self.drops) as u8,
        };
        read.iter().map(dep).collect()
    }
}

fn mask(k: usize) -> u16 {
    if k >= 16 { u16::MAX } else { (1u16 << k) - 1 }
}

/// The NaR and None masks over a belt's live prefix — dead positions all read
/// as None and liveness already says so.
fn tag_masks(belt: &[Value], live: u16) -> (u16, u16) {
    let (mut nar, mut none) = (0u16, 0u16);
    for (i, v) in belt.iter().enumerate() {
        match v.tag {
            _ if live & (1 << i) == 0 => {}
            Tag::Nar => nar |= 1 << i,
            Tag::None => none |= 1 << i,
            Tag::Val => {}
        }
    }
    (nar, none)
}

/// The diagnostic for a non-speculable op meeting a poisoned operand.
fn realizes(what: &str, pc: usize, v: Value) -> Stop {
    Stop::Fault(format!(
        "the {what} in bundle {pc} consumed {}",
        v.describe()
    ))
}

/// One executed-bundle record, kept for differential testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TracePoint {
    pub bundle: usize,
    pub depth: usize,
    /// Belt liveness at bundle entry.
    pub live: u16,
}

pub struct Machine<'a> {
    cfg: Config,
    img: &'a Image,
    mem: HashMap<u64, Vec<u8>>,
    frames: Vec<Frame>,
    pub stats: Stats,
    pub points: Vec<TracePoint>,
    /// Every executed op, in execution order, when `opts.ilp` is set.
    pub ilp_ops: Vec<IlpOp>,
    regions: u32,
    clock: Clock,
    opts: Options,
    out: &'a mut dyn Write,
    log: &'a mut dyn Write,
    /// Bytes this bundle wrote to fd 1, for the JSON trace.
    // ponytail: fd 1 only; fd 2 shares the terminal with the trace anyway.
    out_log: Vec<u8>,
    /// Bytes this bundle's `sys` read into memory, the same way.
    in_log: Vec<(u64, u8, u64)>,
}

impl<'a> Machine<'a> {
    pub fn new(
        img: &'a Image,
        cfg: Config,
        opts: Options,
        out: &'a mut dyn Write,
        log: &'a mut dyn Write,
    ) -> Machine<'a> {
        let mut m = Machine {
            cfg,
            img,
            mem: HashMap::new(),
            frames: Vec::new(),
            stats: Stats::default(),
            points: Vec::new(),
            ilp_ops: Vec::new(),
            regions: 0,
            clock: Clock::new(opts.mem),
            opts,
            out,
            log,
            out_log: Vec::new(),
            in_log: Vec::new(),
        };
        for seg in &img.data {
            m.store_bytes(seg.addr, &seg.bytes);
        }
        m
    }

    // -- memory -----------------------------------------------------------

    fn store_bytes(&mut self, addr: u64, bytes: &[u8]) {
        for (i, b) in bytes.iter().enumerate() {
            let a = addr.wrapping_add(i as u64);
            let page = self
                .mem
                .entry(a / PAGE)
                .or_insert_with(|| vec![0; PAGE as usize]);
            page[(a % PAGE) as usize] = *b;
        }
    }

    fn load_bytes(&self, addr: u64, len: usize) -> Result<Vec<u8>, Stop> {
        // not `with_capacity`: `len` can be any number a program computed
        let mut out = Vec::new();
        for i in 0..len {
            let a = addr.wrapping_add(i as u64);
            match self.mem.get(&(a / PAGE)) {
                Some(p) => out.push(p[(a % PAGE) as usize]),
                None => {
                    return Err(Stop::Fault(format!(
                        "load from unbacked address {a:#018x} (no .data section covers it, and nothing has been stored there)"
                    )));
                }
            }
        }
        Ok(out)
    }

    // -- execution --------------------------------------------------------

    pub fn run(&mut self) -> Stop {
        let f = &self.img.funcs[self.img.entry as usize];
        if f.arity != 0 {
            return Stop::Fault("entry function must take 0 arguments".into());
        }
        let pc = self.img.ebbs[f.ebb as usize].bundle as usize;
        // Which member the trace is from: a reader does not have to guess it.
        if self.opts.trace_json {
            let slots: Vec<String> = Slot::ALL.map(|s| format!("\"{}\"", s.tag())).into();
            let _ = writeln!(
                self.log,
                "{{\"machine\":{{\"slots\":[{}],\"belt\":{},\"scratch\":{}}}}}",
                slots.join(","),
                self.cfg.belt,
                self.cfg.scratch
            );
        }
        self.frames.push(Frame::new(&self.cfg, pc));
        let stop = match self.run_frame() {
            Ok(_) => Stop::Exit(0),
            Err(s) => s,
        };
        self.stats.clocks = self.clock.now;
        self.stats.stalls = self.clock.stalls;
        self.stats.branches = self.clock.branches;
        self.stats.mispredicts = self.clock.mispredicts;
        self.stats.cache = self.clock.cache().map(|(m, c)| (m, c.clone()));
        stop
    }

    /// The bundle being run, or the one that stopped the program.
    pub fn pc(&self) -> usize {
        self.frames.last().map_or(0, |f| f.pc)
    }

    /// Run the topmost frame until it returns; pops it on the way out.
    fn run_frame(&mut self) -> Result<Vec<Value>, Stop> {
        loop {
            if self.opts.max_bundles != 0 && self.stats.bundles >= self.opts.max_bundles {
                return Err(Stop::Fault(format!(
                    "bundle limit of {} reached (runaway program?)",
                    self.opts.max_bundles
                )));
            }
            if let Some(res) = self.step()? {
                self.frames.pop();
                return Ok(res);
            }
        }
    }

    /// Execute one bundle of the topmost frame. `Some(results)` means the
    /// frame executed a `retn`.
    fn step(&mut self) -> Result<Option<Vec<Value>>, Stop> {
        let img = self.img;
        let depth = self.frames.len() - 1;
        let pc = self.frames[depth].pc;
        if pc >= img.bundles.len() {
            return Err(Stop::Fault("execution ran off the end of the code".into()));
        }
        let words = img.bundles[pc];
        let mut ops: Vec<Option<Op>> = Vec::with_capacity(4);
        for slot in Slot::ALL {
            let w = words[slot.index()];
            match decode(w) {
                Ok(Op::Nop) => ops.push(None),
                Ok(op) => {
                    if !op.allowed_in(slot) {
                        return Err(Stop::Fault(format!(
                            "bundle {pc}: op in slot {} is not legal there",
                            slot.tag()
                        )));
                    }
                    ops.push(Some(op))
                }
                Err(e) => return Err(Stop::Fault(format!("bundle {pc}: {e}"))),
            }
        }

        let t = self.frames[depth].time;
        if self.opts.ilp && img.ebb_at(pc as u32).is_some() {
            self.regions += 1;
            let f = &mut self.frames[depth];
            f.region = self.regions;
            f.region_drops = 0;
        }
        let entry_belt = self.frames[depth].belt.clone();
        let live_in = self.frames[depth].live;
        self.points.push(TracePoint {
            bundle: pc,
            depth,
            live: live_in,
        });
        self.stats.bundles += 1;
        self.clock.bundle();
        let mut regs = [None; 3];
        for slot in [Slot::A0, Slot::A1, Slot::M] {
            let f = &mut self.frames[depth];
            let on = f.prov.iter().take(live_in.count_ones() as usize);
            let all = on.chain(f.pending.iter().map(|p| &p.from));
            let all = all.filter_map(|p| p.reg.filter(|r| r.0 == slot));
            let used = all.fold(0, |m, r| m | 1u32 << r.1);
            let i = slot.index();
            let takes = ops[i].as_ref().is_some_and(|o| o.n_results(None) != 0);
            let r = self.clock.register(&mut f.regs[i], used, takes);
            regs[i] = r.map(|r| (slot, r));
        }
        // Taken at entry: a bundle containing a `call` finishes after the whole
        // callee has run, so `stats.bundles` is no longer this bundle's cycle.
        let cycle = self.stats.bundles - 1;
        self.out_log.clear();
        self.in_log.clear();
        if self.opts.trace {
            let ebb = img
                .ebb_containing(pc as u32)
                .map(|i| img.ebb_label(i))
                .unwrap_or_default();
            let inflight = self.frames[depth].pending_summary(t);
            let _ = writeln!(
                self.log,
                "[{cycle:>6}] frame {depth} bundle {pc} in {ebb}{inflight}"
            );
        }

        let mut stores: Vec<(u64, u8, u64)> = Vec::new();
        let mut skipped: Vec<u64> = Vec::new();
        let mut spills: Vec<(usize, Value)> = Vec::new();
        let mut spill_deps: Vec<(usize, (Dep, u32))> = Vec::new();
        let mut retire: Option<(usize, Slot)> = None;
        let mut drops: Vec<(Value, Slot, usize)> = Vec::new();

        // -- slots A0, A1, M -------------------------------------------------
        // In phases (PRD §5.3). First the constants. Then the ALU ops and a
        // load, which read the entry belt with those constants on it. Then
        // everything drops that lands at the end of this bundle, and a store or
        // spill, like slot F after it, reads the belt as that left it.
        let mut view = View::of(&self.frames[depth]);
        let mut order = [Slot::A0, Slot::A1, Slot::M];
        order.sort_by_key(|s| match &ops[s.index()] {
            Some(op) if op.is_const() => 0,
            Some(op) if op.is_writer() => 2,
            _ => 1,
        });
        for slot in order {
            let Some(op) = ops[slot.index()].clone() else {
                continue;
            };
            if op.is_writer() {
                self.land(depth, retire.take(), &mut drops);
                view = View::of(&self.frames[depth]);
            }
            let b = |p: u8| view.belt[p as usize];
            self.stats.slot_ops[slot.index()] += 1;
            let mut ready = 0;
            if self.opts.trace {
                let line = format!("       {:<3} {}", slot.tag(), self.render(&op));
                let _ = writeln!(self.log, "{line}");
            }
            let val = match &op {
                Op::Alu { op: a, a: x, b: y }
                | Op::Div {
                    op: a, a: x, b: y, ..
                } => Some(match Value::poison(&[b(*x), b(*y)]) {
                    Some(p) => p,
                    None => {
                        let (x, y) = (b(*x).bits, b(*y).bits);
                        let v = alu(*a, x, y, pc);
                        if a.is_div() && !v.is_poison() {
                            let abs = |v: u64| match a {
                                AluOp::Div | AluOp::Rem => (v as i64).unsigned_abs(),
                                _ => v,
                            };
                            ready = self.clock.divide(abs(x), abs(y));
                        }
                        v
                    }
                }),
                // `pick` is what makes speculation pay off: only the selected
                // operand's tag survives, so the path not taken cannot poison.
                Op::Pick { c, t: x, f: y } => Some(match b(*c).tag {
                    Tag::Val if b(*c).bits != 0 => b(*x),
                    Tag::Val => b(*y),
                    _ => b(*c),
                }),
                Op::Con { imm } => Some(Value::val(*imm as i64 as u64)),
                Op::NoneVal => Some(Value::NONE),
                Op::IsNar { a } => Some(Value::val((b(*a).tag == Tag::Nar) as u64)),
                Op::Retire { n } => {
                    self.stats.moves += 1;
                    if retire.replace((*n as usize, slot)).is_some() {
                        return Err(Stop::Fault(format!(
                            "bundle {pc}: a second `retire` is not legal there"
                        )));
                    }
                    None
                }
                Op::IsNone { a } => Some(Value::val((b(*a).tag == Tag::None) as u64)),
                Op::Load {
                    addr,
                    offset,
                    width,
                    sext,
                    delay,
                } => Some(match Value::poison(&[b(*addr)]) {
                    // A load is speculable: a poisoned address propagates and a
                    // load that cannot be satisfied drops a NaR (PRD §8.6).
                    Some(p) => p,
                    None => {
                        let a = b(*addr).bits.wrapping_add(*offset as i64 as u64);
                        match self.load_bytes(a, *width as usize) {
                            Ok(bytes) => {
                                ready = self.clock.load(a, *width as u64, *delay as u32);
                                Value::val(assemble_word(&bytes, *sext))
                            }
                            Err(_) => Value::nar(NarKind::Unbacked, pc),
                        }
                    }
                }),
                Op::Store {
                    addr,
                    offset,
                    width,
                    val,
                } => {
                    // Realization: a None suppresses the store, a NaR raises the
                    // fault it has been carrying since it was created.
                    let a = b(*addr).bits.wrapping_add(*offset as i64 as u64);
                    match Value::poison(&[b(*addr), b(*val)]) {
                        None => {
                            if late(&ops, &drops, *addr) {
                                self.clock.stall(Stall::Address, 1);
                            }
                            self.clock.store(a, *width as u64);
                            stores.push((a, *width, b(*val).bits))
                        }
                        Some(p) if p.tag == Tag::None => skipped.push(a),
                        Some(p) => return Err(realizes("store", pc, p)),
                    }
                    None
                }
                Op::Spill { slot: s, val } => {
                    self.stats.moves += 1;
                    spills.push((*s as usize, b(*val)));
                    None
                }
                Op::Fill { slot: s } => {
                    self.stats.moves += 1;
                    Some(self.frames[depth].scratch[*s as usize])
                }
                other => {
                    return Err(Stop::Fault(format!("bundle {pc}: unexpected op {other:?}")));
                }
            };
            let mut id = 0;
            if self.opts.ilp && !matches!(op, Op::Retire { .. }) {
                let f = &self.frames[depth];
                // Scratchpad slots are given addresses of their own, so the
                // limit study orders spills and fills the way it orders memory.
                let mem = match &op {
                    Op::Load {
                        addr,
                        offset,
                        width,
                        ..
                    }
                    | Op::Store {
                        addr,
                        offset,
                        width,
                        ..
                    } => Some((
                        b(*addr).bits.wrapping_add(*offset as i64 as u64),
                        *width as u32,
                        matches!(op, Op::Store { .. }),
                    )),
                    Op::Spill { slot: s, .. } => Some((ilp::SCRATCH + *s as u64 * 8, 8, true)),
                    Op::Fill { slot: s } => Some((ilp::SCRATCH + *s as u64 * 8, 8, false)),
                    _ => None,
                };
                let deps = view.deps(&op);
                // the id this op is about to get
                let me = self.ilp_ops.len() as u32 + 1;
                let (spill, alias) = match &op {
                    Op::Spill { slot: s, .. } => {
                        spill_deps.push((*s as usize, (deps[0], me)));
                        (true, None)
                    }
                    Op::Fill { slot: s } => (false, Some(f.scr_prov[*s as usize])),
                    _ => (false, None),
                };
                let (alias, spilled_by) = match alias {
                    Some((d, by)) => (Some(d), by),
                    None => (None, 0),
                };
                self.ilp_ops.push(IlpOp {
                    region: f.region,
                    class: if slot == Slot::M { Class::M } else { Class::A },
                    lat: op.latency().unwrap_or(1) as u8,
                    drops: val.is_some() as u8,
                    deps,
                    mem,
                    ctl: Ctl::None,
                    spill,
                    alias,
                    spilled_by,
                    mul: matches!(op, Op::Alu { op: AluOp::Mul, .. } | Op::Div { .. }),
                });
                id = self.ilp_ops.len() as u32;
            }
            if let Some(v) = val {
                if op.is_const() {
                    view.push(v, From { id, reg: None });
                }
                let lat = op.latency().unwrap_or(1) as usize;
                if let Some(room) = op.room() {
                    // no place left: it takes the oldest one's
                    let pending = &mut self.frames[depth].pending;
                    let busy = |p: &Pending| p.far && p.slot == slot && p.retire_at > t;
                    if pending.iter().filter(|p| busy(p)).count() >= room
                        && let Some(i) = pending.iter().position(busy)
                    {
                        pending.remove(i);
                    }
                }
                self.frames[depth].pending.push(Pending {
                    far: op.room().is_some(),
                    ready,
                    retire_at: t + lat - 1,
                    issue: t,
                    slot,
                    vals: vec![v],
                    from: From {
                        id,
                        reg: regs[slot.index()],
                    },
                });
            }
        }

        self.land(depth, retire, &mut drops);
        let view = View::of(&self.frames[depth]);
        let b = |p: u8| view.belt[p as usize];

        // Nothing in this bundle can observe its store or spill: it has no
        // load or fill, and a callee has a scratchpad of its own. A callee does
        // see the store.
        for (a, w, v) in &stores {
            let bytes = v.to_le_bytes();
            self.store_bytes(*a, &bytes[..*w as usize]);
            if self.opts.trace {
                let line = format!("       mem  [{a:#x}] <- {v} ({w}B)");
                let _ = writeln!(self.log, "{line}");
            }
        }
        if self.opts.trace {
            for a in &skipped {
                let _ = writeln!(self.log, "       mem  [{a:#x}] <- (None: store suppressed)");
            }
        }
        // The scratchpad holds operands, not bytes: a spilled NaR fills back as
        // the same NaR (PRD §8.6).
        for (s, d) in spill_deps {
            self.frames[depth].scr_prov[s] = d;
        }
        for (s, v) in &spills {
            self.frames[depth].scratch[*s] = *v;
            if self.opts.trace {
                let line = format!("       scr  s{s} <- {v}");
                let _ = writeln!(self.log, "{line}");
            }
        }

        // -- slot F ----------------------------------------------------------
        let mut branch_to: Option<usize> = None;
        let mut branch_indirect = false;
        let mut returning: Option<Vec<Value>> = None;
        let mut stopped: Option<Stop> = None; // the program ended inside the call
        let fop = ops[Slot::F.index()].clone();
        let mut fid = 0;
        if let Some(op) = &fop {
            self.stats.slot_ops[Slot::F.index()] += 1;
            if self.opts.ilp {
                let f = &self.frames[depth];
                let ctl = match op {
                    Op::Call { .. } | Op::CallI { .. } => Ctl::Call,
                    Op::Sys(c) if !matches!(c, 0 | 6) => Ctl::Sys,
                    Op::Conform(_) | Op::Rescue(_) => Ctl::None,
                    _ => Ctl::Transfer,
                };
                self.ilp_ops.push(IlpOp {
                    region: f.region,
                    class: Class::F,
                    lat: 1,
                    drops: 0,
                    deps: view.deps(op),
                    mem: None,
                    ctl,
                    spill: false,
                    alias: None,
                    spilled_by: 0,
                    mul: false,
                });
                fid = self.ilp_ops.len() as u32;
            }
            if self.opts.trace {
                let line = format!("       {:<3} {}", Slot::F.tag(), self.render(op));
                let _ = writeln!(self.log, "{line}");
            }
            // An indirect call resolves to its direct equivalent here, once the
            // belt has been read: the result count written at the call site
            // must match the callee's declaration, because the assembler
            // renumbered the belt by that count.
            let resolved;
            let copies = |args: &[u8]| {
                let free = [Slot::A0, Slot::A1].iter();
                let free =
                    free.filter(|s| matches!(ops[s.index()], None | Some(Op::Retire { .. })));
                let late = args.iter().any(|&p| late(&ops, &drops, p));
                (args.len(), free.count(), late)
            };
            let op = match op {
                Op::CallI { nres, target, args } => {
                    // A target is control flow, and control flow is not
                    // speculable: a poisoned one resolves here or not at all.
                    if b(*target).is_poison() {
                        return Err(realizes("calli", pc, b(*target)));
                    }
                    let idx = b(*target).bits;
                    let t16 = u16::try_from(idx)
                        .map_err(|_| Stop::Fault(format!("calli target {idx} out of range")))?;
                    let f = img
                        .funcs
                        .get(t16 as usize)
                        .ok_or_else(|| Stop::Fault(format!("calli target {idx} out of range")))?;
                    if f.nres != *nres {
                        return Err(Stop::Fault(format!(
                            "calli declares {nres} result(s) but `{}` returns {}",
                            img.func_label(t16 as usize),
                            f.nres
                        )));
                    }
                    self.clock.indirect();
                    resolved = Op::Call {
                        target: t16,
                        args: args.clone(),
                    };
                    &resolved
                }
                other => other,
            };
            match op {
                Op::BrI { target } => {
                    if b(*target).is_poison() {
                        return Err(realizes("branch", pc, b(*target)));
                    }
                    branch_to = Some(b(*target).bits as usize);
                    branch_indirect = true;
                    self.clock.indirect();
                }
                Op::Br { kind, cond, target } => {
                    // Control flow is not speculable: a poisoned condition has
                    // to be resolved here or not at all.
                    if *kind != BrKind::Always && b(*cond).is_poison() {
                        return Err(realizes("branch", pc, b(*cond)));
                    }
                    let take = match kind {
                        BrKind::Always => true,
                        BrKind::IfTrue => b(*cond).bits != 0,
                        BrKind::IfFalse => b(*cond).bits == 0,
                    };
                    if *kind != BrKind::Always {
                        let regs = &mut self.frames[depth].regs;
                        self.clock.branch(pc, take, regs);
                    }
                    if take {
                        branch_to = Some(*target as usize);
                    }
                }
                Op::Call { target, args } => {
                    let f = img
                        .funcs
                        .get(*target as usize)
                        .ok_or_else(|| Stop::Fault("call target out of range".into()))?;
                    let (f_ebb, f_arity, f_nres) = (f.ebb, f.arity, f.nres);
                    if f_arity as usize != args.len() {
                        return Err(Stop::Fault(format!(
                            "call passes {} arguments to a function of arity {}",
                            args.len(),
                            f_arity
                        )));
                    }
                    if self.frames.len() >= 200_000 {
                        return Err(Stop::Fault("call depth exhausted".into()));
                    }
                    let entry = img.ebbs[f_ebb as usize].bundle as usize;
                    let nres = f_nres as usize;
                    let mut callee = Frame::new(&self.cfg, entry);
                    // Arguments drop in listed order: last-listed is b0.
                    for a in args {
                        callee.drop_value(b(*a), From::default());
                    }
                    let (n, free, late) = copies(args);
                    self.clock.copies(n, free, late);
                    self.clock.called();
                    self.frames.push(callee);
                    self.stats.calls += 1;
                    self.stats.max_depth = self.stats.max_depth.max(self.frames.len() - 1);
                    let res = self.run_frame().unwrap_or_else(|s| {
                        self.out_log.clear();
                        self.in_log.clear();
                        stopped = Some(s);
                        Vec::new()
                    });
                    self.frames[depth].regs.iter_mut().for_each(Registers::back);
                    if self.opts.trace && stopped.is_none() {
                        let _ = writeln!(
                            self.log,
                            "[{:>6}] frame {depth} bundle {pc} (resumed)",
                            self.stats.bundles - 1
                        );
                    }
                    if res.len() != nres && stopped.is_none() {
                        return Err(Stop::Fault(format!(
                            "callee returned {} values, declared {nres}",
                            res.len()
                        )));
                    }
                    if !res.is_empty() {
                        self.frames[depth].regs[0].take();
                        if fid != 0 {
                            self.ilp_ops[fid as usize - 1].drops = res.len() as u8;
                        }
                        self.frames[depth].pending.push(Pending {
                            retire_at: t,
                            issue: t,
                            slot: Slot::F,
                            vals: res,
                            from: From { id: fid, reg: None },
                            far: false,
                            ready: 0,
                        });
                    }
                }
                Op::Retn { res } => {
                    if depth != 0 {
                        self.clock.returns();
                        let (n, free, late) = copies(res);
                        self.clock.copies(n, free, late);
                    }
                    returning = Some(res.iter().map(|r| b(*r)).collect());
                }
                Op::Sys(code) => {
                    // IO is the other non-speculable op: it realizes whatever
                    // it is handed.
                    for p in op.belt_reads() {
                        if b(p).is_poison() {
                            return Err(realizes("sys", pc, b(p)));
                        }
                    }
                    let v = self.syscall(*code, b(0).bits, b(1).bits, b(2).bits)?;
                    self.clock.sys(if *code == 1 { v.unwrap_or(0) } else { 0 });
                    if let Some(v) = v {
                        if fid != 0 {
                            self.ilp_ops[fid as usize - 1].drops = 1;
                        }
                        self.frames[depth].pending.push(Pending {
                            retire_at: t,
                            issue: t,
                            slot: Slot::F,
                            vals: vec![Value::val(v)],
                            from: From { id: fid, reg: None },
                            far: false,
                            ready: 0,
                        });
                    }
                }
                Op::Halt => return Err(Stop::Halt),
                Op::Conform(_) | Op::Rescue(_) => self.stats.moves += 1,
                other => return Err(Stop::Fault(format!("bundle {pc}: unexpected op {other:?}"))),
            }
        }

        // What the call or `sys` returned.
        self.land(depth, None, &mut drops);

        // -- reshape (post-drop, applied last) --------------------------------
        match &fop {
            Some(Op::Conform(list)) => {
                let f = &mut self.frames[depth];
                let old = f.belt.clone();
                let mut nb = vec![Value::NONE; old.len()];
                let mut np = vec![From::default(); old.len()];
                for (i, p) in list.iter().enumerate() {
                    nb[i] = old[*p as usize];
                    np[i] = f.prov[*p as usize];
                }
                f.belt = nb;
                f.prov = np;
                f.live = mask(list.len());
            }
            Some(Op::Rescue(m)) => {
                let f = &mut self.frames[depth];
                let old = f.belt.clone();
                let mut nb = vec![Value::NONE; old.len()];
                let mut np = vec![From::default(); old.len()];
                let mut k = 0;
                for i in 0..old.len() {
                    if m & (1 << i) != 0 {
                        nb[k] = old[i];
                        np[k] = f.prov[i];
                        k += 1;
                    }
                }
                f.belt = nb;
                f.prov = np;
                f.live = mask(k);
            }
            _ => {}
        }

        if self.opts.trace && stopped.is_none() {
            let f = &self.frames[depth];
            // Only the live prefix is interesting; everything past it is zero.
            let top = (0..f.belt.len()).rev().find(|i| f.live & (1 << i) != 0);
            let cells: Vec<String> = match top {
                None => vec!["(empty)".into()],
                Some(top) => (0..=top)
                    .map(|i| {
                        if f.live & (1 << i) != 0 {
                            format!("b{i}={}", f.belt[i])
                        } else {
                            format!("b{i}=-")
                        }
                    })
                    .collect(),
            };
            let _ = writeln!(self.log, "       belt {}", cells.join(" "));
        }
        if self.opts.trace_json {
            let f = &self.frames[depth];
            let nums = |vs: &[Value]| {
                vs.iter()
                    .map(|v| v.bits.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            };
            let mut rec = format!(
                "{{\"cycle\":{cycle},\"frame\":{depth},\"bundle\":{pc},\"live_in\":{live_in},\"live_out\":{},\"belt_in\":[{}],\"belt\":[{}]",
                f.live,
                nums(&entry_belt),
                nums(&f.belt),
            );
            // Everything below is a per-bundle effect; omitted when it did not
            // happen, which is most bundles.
            let list = |name: &str, items: Vec<String>| match items.is_empty() {
                true => String::new(),
                false => format!(",\"{name}\":[{}]", items.join(",")),
            };
            // Metadata as masks over the live prefix, in the shape `live_in` and
            // `live_out` already use. All-zero for a run that never poisons
            // anything, and then omitted entirely.
            let (nar_in, none_in) = tag_masks(&entry_belt, live_in);
            let (nar_out, none_out) = tag_masks(&f.belt, f.live);
            for (name, m) in [
                ("nar_in", nar_in),
                ("none_in", none_in),
                ("nar", nar_out),
                ("none", none_out),
            ] {
                if m != 0 {
                    rec.push_str(&format!(",\"{name}\":{m}"));
                }
            }
            rec.push_str(&list(
                "drops",
                drops
                    .iter()
                    .map(|(v, s, age)| {
                        format!(
                            "{{\"v\":{},\"slot\":\"{}\",\"age\":{age}{}}}",
                            v.bits,
                            s.tag(),
                            tag_field(*v)
                        )
                    })
                    .collect(),
            ));
            rec.push_str(&list(
                "mem",
                stores
                    .iter()
                    .chain(&self.in_log)
                    .map(|(a, w, v)| format!("{{\"a\":{a},\"w\":{w},\"v\":{v}}}"))
                    .collect(),
            ));
            rec.push_str(&list(
                "scr",
                spills
                    .iter()
                    .map(|(s, v)| format!("{{\"s\":{s},\"v\":{}{}}}", v.bits, tag_field(*v)))
                    .collect(),
            ));
            rec.push_str(&list(
                "flight",
                f.pending
                    .iter()
                    .map(|p| {
                        format!(
                            "{{\"in\":{},\"slot\":\"{}\",\"n\":{}}}",
                            p.retire_at - t,
                            p.slot.tag(),
                            p.vals.len()
                        )
                    })
                    .collect(),
            ));
            if !self.out_log.is_empty() {
                rec.push_str(&format!(",\"out\":{}", json_string(&self.out_log)));
            }
            // A call that never came back: the bundle is only half done.
            if stopped.is_some() {
                rec.push_str(",\"stopped\":true");
            }
            rec.push('}');
            let _ = writeln!(self.log, "{rec}");
        }
        if let Some(s) = stopped {
            return Err(s);
        }

        if let Some(res) = returning {
            return Ok(Some(res));
        }
        if matches!(fop, Some(Op::Sys(0))) {
            return Err(Stop::Exit((b(0).bits & 0xff) as i32));
        }

        // -- control transfer -------------------------------------------------
        let f = &mut self.frames[depth];
        f.time += 1;
        match branch_to {
            Some(target) => {
                let e = img
                    .ebbs
                    .get(target)
                    .ok_or_else(|| Stop::Fault("branch target out of range".into()))?;
                let (bundle, arity) = (e.bundle as usize, e.arity as usize);
                let f = &mut self.frames[depth];
                // E2 cannot see an indirect edge, so the machine checks it.
                if branch_indirect && f.live & mask(arity) != mask(arity) {
                    return Err(Stop::Fault(format!(
                        "indirect branch to `{}` needs {arity} value(s) in b0.., \
                         but the belt's live mask is {:#06x}",
                        img.ebb_label(target),
                        f.live
                    )));
                }
                f.pc = bundle;
                f.truncate(arity);
            }
            None => {
                let next = pc + 1;
                let f = &mut self.frames[depth];
                f.pc = next;
                if let Some(ei) = img.ebb_at(next as u32) {
                    let arity = img.ebbs[ei].arity as usize;
                    self.frames[depth].truncate(arity);
                }
            }
        }
        Ok(None)
    }

    /// Everything that lands at the end of the bundle being run drops, oldest
    /// first. After slot F it is called again, for a call's results.
    fn land(
        &mut self,
        depth: usize,
        retire: Option<(usize, Slot)>,
        drops: &mut Vec<(Value, Slot, usize)>,
    ) {
        let f = &mut self.frames[depth];
        let t = f.time;
        let mut retiring: Vec<Pending> = f.pending.extract_if(.., |p| p.retire_at <= t).collect();
        retiring.sort_by_key(|p| (p.issue, p.slot));
        for p in &retiring {
            let why = match p.slot {
                Slot::M => Stall::Memory,
                _ => Stall::Division,
            };
            self.clock.wait(why, p.ready);
        }
        let far = retiring.iter().filter(|p| p.far && p.issue < t).count();
        let mut nones = 0;
        // `retire`: Nones for the results that did not come. The missing ones
        // are the oldest, so theirs is the first place in the order of drops.
        // (If more come than it says, it does nothing; mas rejects that.)
        if let Some((n, slot)) = retire {
            let old = retiring.iter().filter(|p| p.issue < t);
            let landed: usize = old.map(|p| p.vals.len()).sum();
            nones = n.saturating_sub(landed);
            for _ in landed..n {
                self.frames[depth].drop_value(Value::NONE, From::default());
                drops.push((Value::NONE, slot, 0));
                if self.opts.trace {
                    let line = format!("       drop <- None  (slot {} retire)", slot.tag());
                    let _ = writeln!(self.log, "{line}");
                }
            }
        }
        self.clock.landing(far, nones);
        for p in &retiring {
            for v in &p.vals {
                self.frames[depth].drop_value(*v, p.from);
                drops.push((*v, p.slot, t - p.issue));
                if self.opts.trace {
                    let line = format!(
                        "       drop <- {v}  (slot {} issued at {:+})",
                        p.slot.tag(),
                        p.issue as i64 - t as i64
                    );
                    let _ = writeln!(self.log, "{line}");
                }
            }
        }
    }

    fn render(&self, op: &Op) -> String {
        let img = self.img;
        format_op(op, &|i| img.ebb_label(i as usize), &|i| {
            img.func_label(i as usize)
        })
    }

    fn syscall(&mut self, code: u8, a: u64, b: u64, c: u64) -> Result<Option<u64>, Stop> {
        match code {
            0 => Ok(None), // handled by the caller: exit
            1 => {
                let bytes = self.load_bytes(b, c as usize)?;
                let n = match a {
                    1 => {
                        let _ = self.out.write_all(&bytes);
                        let _ = self.out.flush();
                        if self.opts.trace_json {
                            self.out_log.extend_from_slice(&bytes);
                        }
                        bytes.len()
                    }
                    2 => {
                        let _ = std::io::stderr().write_all(&bytes);
                        bytes.len()
                    }
                    fd => return Err(Stop::Fault(format!("write to unsupported fd {fd}"))),
                };
                Ok(Some(n as u64))
            }
            2 => {
                if a != 0 {
                    return Err(Stop::Fault(format!("read from unsupported fd {a}")));
                }
                // one read may return less than was asked for
                let mut buf = vec![0u8; c.min(1 << 20) as usize];
                let n = std::io::stdin().read(&mut buf).unwrap_or(0);
                self.store_bytes(b, &buf[..n]);
                if self.opts.trace_json {
                    let at = |(i, v): (usize, &u8)| (b.wrapping_add(i as u64), 1, *v as u64);
                    self.in_log.extend(buf[..n].iter().enumerate().map(at));
                }
                Ok(Some(n as u64))
            }
            // getc: one byte from stdin through the belt, all ones at the end
            3 => {
                let mut buf = [0u8];
                let n = std::io::stdin().read(&mut buf).unwrap_or(0);
                Ok(Some(if n == 1 { buf[0] as u64 } else { u64::MAX }))
            }
            // putc: the low byte of b0 to stdout
            4 => {
                let _ = self.out.write_all(&[a as u8]);
                let _ = self.out.flush();
                if self.opts.trace_json {
                    self.out_log.push(a as u8);
                }
                Ok(None)
            }
            // the board monitor's: how the last program it ran stopped, and
            // run the program it loaded. Nothing has run under msim.
            5 => Ok(Some(0)),
            6 => Err(Stop::Fault(
                "sys 6 runs the program the board's monitor loaded; msim has none".into(),
            )),
            other => Err(Stop::Fault(format!("unknown sys code {other}"))),
        }
    }
}

/// Whether belt position `p`, after the drops, is a result that landed in this
/// very bundle. Its constants do not count: the hardware has those early.
fn late(ops: &[Option<Op>], drops: &[(Value, Slot, usize)], p: u8) -> bool {
    let landed = drops.iter().rev().nth(p as usize);
    landed.is_some_and(|(_, slot, age)| {
        *age != 0 || !ops[slot.index()].as_ref().is_some_and(Op::is_const)
    })
}

/// A JSON string literal, quotes included. Invalid UTF-8 becomes U+FFFD.
fn json_string(bytes: &[u8]) -> String {
    let mut s = String::from("\"");
    for c in String::from_utf8_lossy(bytes).chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            '\r' => s.push_str("\\r"),
            c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

fn assemble_word(bytes: &[u8], sext: bool) -> u64 {
    let mut v = 0u64;
    for (i, b) in bytes.iter().enumerate() {
        v |= (*b as u64) << (8 * i);
    }
    if sext && bytes.len() < 8 {
        let bits = 8 * bytes.len() as u32;
        let shift = 64 - bits;
        return ((v << shift) as i64 >> shift) as u64;
    }
    v
}

/// `,"t":"nar"` for a tagged value, nothing for a plain one — so a trace of a
/// run that never poisons anything is byte-identical to a pre-metadata trace.
fn tag_field(v: Value) -> &'static str {
    match v.tag {
        Tag::Val => "",
        Tag::None => ",\"t\":\"none\"",
        Tag::Nar => ",\"t\":\"nar\"",
    }
}

/// Arithmetic on values already known to be untagged. A failure drops a NaR
/// carrying its origin rather than stopping the machine (PRD §8.6).
fn alu(op: AluOp, x: u64, y: u64, pc: usize) -> Value {
    let (sx, sy) = (x as i64, y as i64);
    let nar = |k| Value::nar(k, pc);
    Value::val(match op {
        AluOp::Add => x.wrapping_add(y),
        AluOp::Sub => x.wrapping_sub(y),
        AluOp::And => x & y,
        AluOp::Or => x | y,
        AluOp::Xor => x ^ y,
        AluOp::Shl => x.wrapping_shl((y & 63) as u32),
        AluOp::Shr => x.wrapping_shr((y & 63) as u32),
        AluOp::Sar => (sx >> (y & 63)) as u64,
        AluOp::Mul => x.wrapping_mul(y),
        AluOp::Div | AluOp::Rem => {
            if y == 0 {
                return nar(NarKind::DivZero);
            }
            if sx == i64::MIN && sy == -1 {
                return nar(NarKind::Overflow);
            }
            match op {
                AluOp::Div => (sx / sy) as u64,
                _ => (sx % sy) as u64,
            }
        }
        AluOp::Divu | AluOp::Remu => {
            if y == 0 {
                return nar(NarKind::DivZero);
            }
            match op {
                AluOp::Divu => x / y,
                _ => x % y,
            }
        }
        AluOp::Eq => (x == y) as u64,
        AluOp::Ne => (x != y) as u64,
        AluOp::Lt => (sx < sy) as u64,
        AluOp::Le => (sx <= sy) as u64,
        AluOp::Ltu => (x < y) as u64,
        AluOp::Leu => (x <= y) as u64,
    })
}

/// Everything a test wants out of a run.
pub struct Run {
    pub stop: Stop,
    pub out: Vec<u8>,
    pub log: Vec<u8>,
    pub stats: Stats,
    pub points: Vec<TracePoint>,
}

/// Convenience for tests: run an image, capturing stdout and the trace log.
pub fn run_capture(img: &Image, opts: Options) -> Run {
    let mut out: Vec<u8> = Vec::new();
    let mut log: Vec<u8> = Vec::new();
    let (stop, stats, points) = {
        let mut m = Machine::new(img, Config::default(), opts, &mut out, &mut log);
        let stop = m.run();
        (stop, m.stats.clone(), m.points.clone())
    };
    Run {
        stop,
        out,
        log,
        stats,
        points,
    }
}
