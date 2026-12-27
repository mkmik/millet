//! An estimate of how many clocks a run takes, and what they go to.
//!
//! The simulator itself counts bundles. This module looks at the same run and
//! adds the clocks in which the FPGA core (`hw/README.md`, "Clocks in which no
//! bundle starts") could not start a bundle. It never changes a result.
//!
//! Memory answers at once unless `Options::mem` describes a slower one. Then
//! every load and store goes through it, by the rules of the board's DRAM and
//! its cache (`hw/rtl/dcache.v`): one line is fetched at a time, in order; a
//! load with a delay of 8 or more waits in the background and only the bundle
//! it lands in may have to wait; a shorter one stops the core at once; stores
//! wait in a queue.
//!
//! ponytail: left out are the core's spiller, clearing new DRAM pages, DRAM
//! refresh, and how long the serial port takes.
//! Code is always there at once, as in the board's block RAM. If the estimate
//! drifts from `make -C hw test`, add the reason its hw.stats shows.

use std::collections::VecDeque;

/// Clocks lost to a branch that was guessed wrong.
const MISPREDICT: u64 = 5;
/// `bri` and `calli`: fetch waits for the target.
const INDIRECT: u64 = 6;
/// `sys`: the pipeline empties first. A write also has to get its text from the
/// memory, a byte per clock.
const SYS: u64 = 10;
const WRITE: u64 = 7;
/// A load with a smaller delay is not put off when it misses.
const PUT_OFF: u32 = 8;
/// Accesses that can wait for the memory at once.
const QUEUE: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stall {
    Memory,
    Division,
    Mispredict,
    Indirect,
    /// Calls and returns: copies, and a return right behind a call.
    Call,
    /// A store's address that lands in the store's own bundle.
    Address,
    /// Several old results land in one bundle, or `retire` drops Nones.
    Landing,
    /// Its slot has no free register for a result.
    Register,
    Sys,
}

impl Stall {
    pub const ALL: [(Stall, &'static str); 9] = [
        (Stall::Memory, "memory"),
        (Stall::Division, "division"),
        (Stall::Mispredict, "mispredicted branch"),
        (Stall::Indirect, "bri, calli"),
        (Stall::Call, "call and return copies"),
        (Stall::Address, "store address from the same bundle"),
        (Stall::Landing, "several old results at once"),
        (Stall::Register, "no free register"),
        (Stall::Sys, "sys"),
    ];
}

/// Sizes in bytes. `size` 0: no cache, every access goes to the memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub size: u64,
    pub ways: u64,
    pub line: u64,
    /// Clocks until a line is there.
    pub latency: u64,
}

impl Default for Memory {
    /// The board's.
    fn default() -> Memory {
        Memory {
            size: 16 << 10,
            ways: 1,
            line: 64,
            latency: 25,
        }
    }
}

impl Memory {
    pub fn check(&self) -> Result<(), String> {
        if !self.line.is_power_of_two() || self.line < 8 {
            return Err("a cache line is a power of two, and at least 8 bytes".into());
        }
        if self.size != 0 {
            let way = self.ways.checked_mul(self.line).filter(|&w| w != 0);
            let sets = way.filter(|w| self.size % w == 0).map(|w| self.size / w);
            if !sets.is_some_and(u64::is_power_of_two) || self.size > 1 << 30 {
                return Err(
                    "cache size / (ways * line) has to be a power of two, and size at most 1024m"
                        .into(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct CacheStats {
    pub loads: u64,
    pub load_misses: u64,
    pub stores: u64,
    pub store_misses: u64,
    /// Lines written back to the memory because another one needed the place.
    pub written_back: u64,
}

struct Line {
    tag: u64,
    dirty: bool,
}

/// Write-back, a store fetches its line, the least recently used one goes.
struct Cache {
    mem: Memory,
    /// Of each set, the most recently used line first.
    sets: Vec<Vec<Line>>,
    /// When the last access in the queue is done, and the last store in it.
    busy: u64,
    store_busy: u64,
    queue: VecDeque<u64>,
    stats: CacheStats,
}

impl Cache {
    fn new(mem: Memory) -> Cache {
        let sets = mem.size / (mem.ways * mem.line).max(1);
        Cache {
            mem,
            sets: (0..sets).map(|_| Vec::new()).collect(),
            busy: 0,
            store_busy: 0,
            queue: VecDeque::new(),
            stats: CacheStats::default(),
        }
    }

    /// Whether the line was there; it is afterwards.
    fn touch(&mut self, line: u64, store: bool) -> bool {
        if self.sets.is_empty() {
            return false;
        }
        let n = self.sets.len() as u64;
        let set = &mut self.sets[(line % n) as usize];
        let at = set.iter().position(|l| l.tag == line);
        let mut l = match at {
            Some(i) => set.remove(i),
            None => Line {
                tag: line,
                dirty: false,
            },
        };
        l.dirty |= store;
        if at.is_none() && set.len() as u64 == self.mem.ways {
            self.stats.written_back += set.pop().is_some_and(|old| old.dirty) as u64;
        }
        set.insert(0, l);
        at.is_some()
    }

    /// An access at clock `now`; when it is done. `now` if at once.
    fn access(&mut self, now: u64, addr: u64, len: u64, store: bool) -> u64 {
        let first = addr / self.mem.line;
        let last = addr.wrapping_add(len - 1) / self.mem.line;
        let mut fetched = !self.touch(first, store) as u64;
        if last != first {
            fetched += !self.touch(last, store) as u64;
        }
        let s = &mut self.stats;
        let (n, missed) = match store {
            true => (&mut s.stores, &mut s.store_misses),
            false => (&mut s.loads, &mut s.load_misses),
        };
        *n += 1;
        *missed += (fetched != 0) as u64;
        // A load may overtake loads in the queue, but no store; a store nothing.
        let behind = if store { self.busy } else { self.store_busy };
        if fetched == 0 && behind <= now {
            return now;
        }
        self.busy = self.busy.max(now) + (fetched * self.mem.latency).max(1);
        if store {
            self.store_busy = self.busy;
        }
        self.queue.push_back(self.busy);
        self.busy
    }

    /// When there is room in the queue again.
    fn room(&mut self, now: u64) -> u64 {
        while self.queue.front().is_some_and(|&t| t <= now) {
            self.queue.pop_front();
        }
        match self.queue.len() {
            n if n >= QUEUE => self.queue[n - QUEUE],
            _ => now,
        }
    }
}

/// The registers that a frame has for the results of a slot. The core goes round
/// and round in 16 of them, looks at two per clock, an even one and the next, and
/// stops when it has two that are free. From an odd one it looks at that one alone.
/// If too many of the 16 are in use, it takes 32 from then on.
///
/// Even and odd are counted from the frame's start here. The core goes by the
/// register's real number, and a frame can start at an odd one. Then its pairs
/// are others, and it looks at one register alone at both ends of the round. So
/// it can lose a clock per round that is not counted here.
#[derive(Clone, Debug, Default)]
pub struct Registers {
    free: Vec<u8>,
    at: u8,
    skipped: u8,
    all: bool,
}

impl Registers {
    pub fn take(&mut self) -> Option<u8> {
        (!self.free.is_empty()).then(|| self.free.remove(0))
    }

    /// After a return or a wrong guess the core does not know what it skipped.
    pub fn back(&mut self) {
        self.skipped = 0;
    }

    /// What the core does in one clock.
    fn look(&mut self, used: u32) {
        let pair = self.at.is_multiple_of(2);
        self.look_at_one(used);
        if pair {
            self.look_at_one(used);
        }
    }

    fn look_at_one(&mut self, used: u32) {
        if self.free.len() == 2 {
            return;
        }
        if self.at == 15 {
            self.all |= self.skipped >= 6;
        }
        if used >> self.at & 1 == 0 && !self.free.contains(&self.at) {
            self.free.push(self.at);
        } else {
            self.skipped += 1;
        }
        self.at = (self.at + 1) % if self.all { 32 } else { 16 };
        if self.at.is_multiple_of(16) {
            self.skipped = 0;
        }
    }
}

pub struct Clock {
    /// The clock the current bundle starts in, counted from 1.
    pub now: u64,
    pub stalls: [u64; 9],
    pub branches: u64,
    pub mispredicts: u64,
    cache: Option<Cache>,
    /// Two-bit counters, chosen by the bundle and the last eight branches
    /// without the one right before.
    counters: [u8; 1024],
    history: u8,
    seen: u8,
    seen_next: u8,
    last_call: u64,
    /// When the last bundle started, and how long the core could look for free
    /// registers since then: not while it waited for the memory, and what
    /// `register` did itself is not counted twice.
    start: u64,
    passed: u64,
    /// When the divider is free, and what it is working on since when.
    div_free: u64,
    div: (u64, u64, u64),
}

impl Clock {
    pub fn new(mem: Option<Memory>) -> Clock {
        Clock {
            now: 0,
            stalls: [0; 9],
            branches: 0,
            mispredicts: 0,
            cache: mem.map(Cache::new),
            counters: [2; 1024],
            history: 0,
            seen: 0,
            seen_next: 0,
            last_call: 0,
            start: 0,
            passed: 0,
            div_free: 0,
            div: (0, 0, 0),
        }
    }

    pub fn cache(&self) -> Option<(Memory, &CacheStats)> {
        self.cache.as_ref().map(|c| (c.mem, &c.stats))
    }

    /// The next bundle starts.
    pub fn bundle(&mut self) {
        self.now += 1;
        self.passed = self.now - self.start;
        self.start = self.now;
        self.seen = self.seen_next;
        self.seen_next = self.history;
    }

    /// A register for the result of a slot, if it `takes` one. `used`: those of
    /// the slot that hold a value.
    pub fn register(&mut self, r: &mut Registers, used: u32, takes: bool) -> Option<u8> {
        for _ in 1..self.passed {
            r.look(used);
        }
        while takes && r.free.is_empty() {
            self.stall(Stall::Register, 1);
            self.passed += 1; // for the other slots
            r.look(used);
        }
        let got = if takes { r.take() } else { None };
        r.look(used);
        got
    }

    pub fn stall(&mut self, why: Stall, clocks: u64) {
        self.now += clocks;
        self.stalls[why as usize] += clocks;
        if matches!(why, Stall::Memory | Stall::Register) {
            self.start += clocks;
        }
    }

    /// Nothing starts before clock `t`.
    pub fn wait(&mut self, why: Stall, t: u64) {
        self.stall(why, t.saturating_sub(self.now));
    }

    /// When the value is there.
    pub fn load(&mut self, addr: u64, len: u64, delay: u32) -> u64 {
        let Some(c) = &mut self.cache else { return 0 };
        let room = c.room(self.now);
        let ready = c.access(self.now.max(room), addr, len, false);
        if ready > self.now {
            self.wait(Stall::Memory, if delay < PUT_OFF { ready } else { room });
        }
        ready
    }

    pub fn store(&mut self, addr: u64, len: u64) {
        let Some(c) = &mut self.cache else { return };
        let room = c.room(self.now);
        c.access(self.now.max(room), addr, len, true);
        self.wait(Stall::Memory, room);
    }

    /// `x` and `y` are the magnitudes. When the result is there.
    pub fn divide(&mut self, x: u64, y: u64) -> u64 {
        // quotient and remainder in one bundle are one division
        if self.div != (self.now, x, y) {
            self.wait(Stall::Division, self.div_free);
            self.div = (self.now, x, y);
            self.div_free = self.now + div_delay(x) - 1;
        }
        self.div_free
    }

    pub fn branch(&mut self, bundle: usize, taken: bool, regs: &mut [Registers]) {
        let c = &mut self.counters[(bundle ^ (self.seen as usize) << 2) & 1023];
        let wrong = (*c >= 2) != taken;
        *c = if taken {
            (*c + 1).min(3)
        } else {
            c.saturating_sub(1)
        };
        self.history = self.history << 1 | taken as u8;
        self.branches += 1;
        if wrong {
            self.mispredicts += 1;
            self.stall(Stall::Mispredict, MISPREDICT);
            regs.iter_mut().for_each(Registers::back);
        }
    }

    pub fn indirect(&mut self) {
        self.stall(Stall::Indirect, INDIRECT);
    }

    /// `n` values are copied to another frame, by a bundle with `free` empty
    /// ALU slots. `late`: one of them lands in this bundle.
    pub fn copies(&mut self, n: usize, free: usize, late: bool) {
        let split = n.min(2) > free || late;
        self.stall(Stall::Call, split as u64 + (n == 3) as u64);
    }

    pub fn called(&mut self) {
        self.last_call = self.now;
    }

    pub fn returns(&mut self) {
        if self.last_call != 0 {
            self.wait(Stall::Call, self.last_call + 3);
        }
    }

    /// `written`: how many bytes.
    pub fn sys(&mut self, written: u64) {
        let write = if written > 0 { WRITE + written } else { 0 };
        self.stall(Stall::Sys, SYS + write);
    }

    /// `old` results of divisions and loads with a delay over 3 land in this
    /// bundle, and `nones` that `retire` makes up.
    pub fn landing(&mut self, old: usize, nones: usize) {
        if old >= 2 {
            self.stall(Stall::Landing, 1 + 2 * (old as u64 - 2));
        }
        if nones != 0 {
            self.stall(Stall::Landing, 2 + nones as u64);
        }
    }
}

/// The delay a division needs so that nothing waits: two bits per clock, after
/// skipping leading zeros 16 or 4 at a time (`hw/rtl/divider.v`).
fn div_delay(mut x: u64) -> u64 {
    let (mut pairs, mut steps) = (32, 0);
    while pairs > 8 && x >> 48 == 0 {
        (x, pairs, steps) = (x << 16, pairs - 8, steps + 1);
    }
    while pairs > 2 && x >> 60 == 0 {
        (x, pairs, steps) = (x << 4, pairs - 2, steps + 1);
    }
    9 + steps + pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(size: u64, ways: u64) -> Clock {
        let m = Memory {
            size,
            ways,
            line: 64,
            latency: 25,
        };
        m.check().unwrap();
        let mut c = Clock::new(Some(m));
        c.bundle();
        c
    }

    #[test]
    fn division_delays_are_those_of_the_hardware_readme() {
        assert_eq!(div_delay(0), 17);
        assert_eq!(div_delay(0xff), 18);
        assert_eq!(div_delay(0xff_ffff), 25);
        assert_eq!(div_delay(u64::MAX), 41);
    }

    #[test]
    fn two_lines_of_one_set_need_two_ways() {
        for (ways, misses, back) in [(1, 6, 5), (2, 2, 0)] {
            let mut c = cache(128, ways);
            for _ in 0..3 {
                c.store(0, 8);
                c.store(128, 8);
            }
            let s = c.cache().unwrap().1;
            assert_eq!(
                (s.stores, s.store_misses, s.written_back),
                (6, misses, back)
            );
        }
    }

    #[test]
    fn a_short_delay_waits_at_once_and_a_long_one_at_most_when_it_lands() {
        let mut c = cache(1024, 1);
        assert_eq!(c.load(0, 8, 3), 26);
        assert_eq!(c.now, 26);
        assert_eq!(c.load(8, 8, 3), 26); // the same line
        // one line after the other
        assert_eq!(c.load(64, 8, 30), 51);
        assert_eq!(c.load(128, 8, 30), 76);
        assert_eq!(c.load(0, 8, 3), 26); // a hit overtakes them
        assert_eq!(c.now, 26);
        // but no store
        c.store(192, 8);
        assert_eq!(c.load(0, 8, 30), 102);
        assert_eq!(c.now, 26);
        assert_eq!(c.stalls.iter().sum::<u64>(), 25);
    }

    #[test]
    fn a_full_queue_stops_the_core() {
        let mut c = Clock::new(Some(Memory {
            size: 0,
            ..Memory::default()
        }));
        c.bundle();
        for i in 0..QUEUE as u64 {
            c.store(i * 64, 8);
        }
        assert_eq!(c.now, 1);
        c.store(0, 8);
        assert_eq!(c.now, 26); // the first is done
    }

    #[test]
    fn a_loop_branch_is_learned() {
        let mut c = Clock::new(None);
        for i in 0..1000 {
            c.bundle();
            c.branch(7, i % 4 != 3, &mut []);
        }
        assert!(c.mispredicts < 20, "{}", c.mispredicts);
    }

    #[test]
    fn impossible_caches_are_refused() {
        for (size, ways, line) in [(100, 1, 64), (1024, 3, 64), (1024, 0, 64), (1024, 1, 48)] {
            let m = Memory {
                size,
                ways,
                line,
                latency: 1,
            };
            assert!(m.check().is_err(), "{m:?}");
        }
    }

    #[test]
    fn values_that_stay_cost_a_clock_each_time_round() {
        // A result per bundle, and some registers of the 16 are never free. Two or
        // three cost nothing. Of four, a clock finds none twice each time round, and
        // the two in reserve make up for one of them.
        let (mut c, mut r) = (Clock::new(None), Registers::default());
        for (used, each_round) in [(0x30_u32, 0), (0x70, 0), (0xf0, 1)] {
            (c, r) = (Clock::new(None), Registers::default());
            let free = 16 - u64::from(used.count_ones());
            for _ in 0..free * 50 {
                c.bundle();
                let got = c.register(&mut r, used, true).unwrap();
                assert!(got < 16 && used >> got & 1 == 0);
            }
            let waits = c.stalls[Stall::Register as usize];
            // the first bundle waits, too: nothing has been found yet
            assert!(
                (each_round * 49..=each_round * 51 + 1).contains(&waits),
                "{used:#x}: {waits}"
            );
        }
        // of 32, with too many in use
        let used = 0xff;
        for _ in 0..100 {
            c.bundle();
            c.register(&mut r, used, true);
        }
        assert!((0..32).any(|_| {
            c.bundle();
            c.register(&mut r, used, true).unwrap() >= 16
        }));
    }
}
