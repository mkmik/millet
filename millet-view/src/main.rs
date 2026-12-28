//! `mview` — a terminal viewer for `msim --trace-json` traces.
//!
//! The trace is a full per-bundle state record, so the whole run is in memory
//! and time is just an index: every key moves the cursor, and the screen is
//! redrawn from the record it lands on. Memory, scratch and program output are
//! the only accumulated state, and those are replayed from the start.

mod page;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::process::ExitCode;
use std::sync::OnceLock;

use millet_core::isa::{BrKind, Op, Slot, decode, decode_bundle, format_op};
use millet_core::{BELT_MAX, Image, Tag, image::MAGIC};
use millet_sim::{Options, Stop, run_capture};
use ratatui::Frame;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, List, ListItem, ListState, Padding, Paragraph, Row, Table, Wrap,
};

const USAGE: &str = "\
mview — Millet trace viewer

usage:
  mview [options] <image.mimg | source.mil> [trace.jsonl]
  mview --web [--clocks <file>] <image.mimg | source.mil> [trace.jsonl]

A source file is assembled on the fly.
With no trace file mview runs the image itself. `-` reads the trace from stdin
(`msim --trace-json prog.mimg 2>trace.jsonl` writes one there).

options:
  --web               show the run as a web page, until Ctrl-C: opens a browser if there
                      is one ($BROWSER, or the system's) and prints the address
  --html              print that page to stdout instead, to keep it or send it
  --clocks <file>     for the page: what the hardware did in every clock, from the
                      Verilog simulation (`make -C hw page PROG=x.mil` does both)
  --max-bundles <n>   cap for the built-in run (default 200000)
  -h, --help          this message
";

const KEYS: &[(&str, &str)] = &[
    ("\u{2190} \u{2192}  h l", "step one bundle"),
    ("\u{2191} \u{2193}  H L", "ten bundles"),
    ("PgUp/PgDn", "a hundred bundles"),
    ("g / G", "jump to the first / last bundle of the trace"),
    ("n / p", "next / previous run of this same bundle"),
    (
        "o",
        "step over a call (next bundle at this depth or shallower)",
    ),
    ("u", "step out (next bundle in the caller)"),
    (
        "[ / ]",
        "scroll the memory window; = follows the last store again",
    ),
    ("x", "belt values as hex or signed decimal"),
    ("?", "this help"),
    ("q", "quit"),
    ("", ""),
    ("wheel", "step; over the memory pane, scroll it"),
    ("click bar", "seek to that point in the run; drag to scrub"),
    ("click code", "jump to the next run of that bundle"),
    (
        "shift-drag",
        "select text, as usual — the mouse is captured",
    ),
];

// ---------------------------------------------------------------------------
// A minimal JSON reader. The trace is our own output, but a half-written last
// line is normal (the sim was killed), so parsing stays fallible.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum J {
    Num(i128),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
    Bool(bool),
    Null,
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(fields) => fields.iter().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }
    fn num(&self) -> i128 {
        match self {
            J::Num(n) => *n,
            _ => 0,
        }
    }
    fn arr(&self) -> &[J] {
        match self {
            J::Arr(v) => v,
            _ => &[],
        }
    }
    fn text(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => "",
        }
    }
    /// Field lookups are total: absent means "this bundle had no such effect",
    /// which is how the writer omits empty lists.
    fn at(&self, k: &str) -> &J {
        static NULL: J = J::Null;
        self.get(k).unwrap_or(&NULL)
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected `{}` at byte {}", c as char, self.i))
        }
    }

    fn value(&mut self) -> Result<J, String> {
        self.ws();
        match self.b.get(self.i) {
            None => Err("unexpected end of input".into()),
            Some(b'{') => {
                self.i += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(J::Obj(fields));
                }
                loop {
                    self.ws();
                    let key = match self.value()? {
                        J::Str(s) => s,
                        _ => return Err(format!("object key at byte {} is not a string", self.i)),
                    };
                    self.eat(b':')?;
                    fields.push((key, self.value()?));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(J::Obj(fields));
                        }
                        _ => return Err(format!("unterminated object at byte {}", self.i)),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(J::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(J::Arr(items));
                        }
                        _ => return Err(format!("unterminated array at byte {}", self.i)),
                    }
                }
            }
            Some(b'"') => {
                self.i += 1;
                let mut s = String::new();
                loop {
                    let c = *self.b.get(self.i).ok_or("unterminated string")?;
                    self.i += 1;
                    match c {
                        b'"' => return Ok(J::Str(s)),
                        b'\\' => {
                            let e = *self.b.get(self.i).ok_or("unterminated escape")?;
                            self.i += 1;
                            match e {
                                b'n' => s.push('\n'),
                                b't' => s.push('\t'),
                                b'r' => s.push('\r'),
                                b'b' => s.push('\u{8}'),
                                b'f' => s.push('\u{c}'),
                                b'u' => {
                                    let hex = self
                                        .b
                                        .get(self.i..self.i + 4)
                                        .ok_or("truncated \\u escape")?;
                                    let n = u32::from_str_radix(
                                        std::str::from_utf8(hex).map_err(|e| e.to_string())?,
                                        16,
                                    )
                                    .map_err(|e| e.to_string())?;
                                    self.i += 4;
                                    s.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                                }
                                other => s.push(other as char),
                            }
                        }
                        // The writer emits valid UTF-8; rebuild it byte by byte.
                        _ => {
                            let start = self.i - 1;
                            while self.b.get(self.i).is_some_and(|c| c & 0xc0 == 0x80) {
                                self.i += 1;
                            }
                            s.push_str(&String::from_utf8_lossy(&self.b[start..self.i]));
                        }
                    }
                }
            }
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                self.i += 1;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_digit() || *c == b'.' || *c == b'e' || *c == b'-')
                {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.b[start..self.i]).map_err(|e| e.to_string())?;
                t.parse::<i128>()
                    .map(J::Num)
                    .map_err(|_| format!("`{t}` is not an integer"))
            }
            Some(_) if self.b[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(J::Bool(true))
            }
            Some(_) if self.b[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(J::Bool(false))
            }
            Some(_) if self.b[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(J::Null)
            }
            Some(c) => Err(format!("unexpected byte `{}` at {}", *c as char, self.i)),
        }
    }
}

fn parse_json(s: &str) -> Result<J, String> {
    let mut p = Parser {
        b: s.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.ws();
    match p.i == p.b.len() {
        true => Ok(v),
        false => Err(format!("trailing junk at byte {}", p.i)),
    }
}

// ---------------------------------------------------------------------------
// Trace records
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct Rec {
    cycle: u64,
    frame: usize,
    bundle: usize,
    live_in: u16,
    live_out: u16,
    belt_in: [u64; BELT_MAX],
    belt: [u64; BELT_MAX],
    /// Metadata over the live prefix of each belt: NaR and None (docs: None and NaR).
    tags_in: (u16, u16),
    tags: (u16, u16),
    /// value, slot, bundles since it was issued, metadata.
    drops: Vec<(u64, Slot, usize, Tag)>,
    /// address, width, value.
    mem: Vec<(u64, u8, u64)>,
    scr: Vec<(u8, u64, Tag)>,
    /// bundles until it lands, slot, number of values.
    flight: Vec<(usize, Slot, usize)>,
    out: String,
}

fn belt_of(j: &J) -> [u64; BELT_MAX] {
    let mut b = [0u64; BELT_MAX];
    for (i, v) in j.arr().iter().take(BELT_MAX).enumerate() {
        b[i] = v.num() as u64;
    }
    b
}

fn slot_of(j: &J) -> Slot {
    Slot::from_tag(j.text()).unwrap_or(Slot::A0)
}

/// A `"t"` field, present only on a value that carries metadata.
fn tag_of(j: &J) -> Tag {
    match j.at("t").text() {
        "nar" => Tag::Nar,
        "none" => Tag::None,
        _ => Tag::Val,
    }
}

fn tag_at(masks: (u16, u16), p: usize) -> Tag {
    match (masks.0 & (1 << p) != 0, masks.1 & (1 << p) != 0) {
        (true, _) => Tag::Nar,
        (_, true) => Tag::None,
        _ => Tag::Val,
    }
}

/// The line that says which machine the trace is from.
fn machine_line(text: &str) -> Option<&str> {
    text.lines().find(|l| l.starts_with("{\"machine\":"))
}

fn parse_trace(text: &str) -> (Vec<Rec>, Vec<String>) {
    let mut recs = Vec::new();
    let mut errs = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let j = match parse_json(line) {
            Ok(j) => j,
            Err(e) => {
                errs.push(format!("line {}: {e}", n + 1));
                continue;
            }
        };
        if j.get("machine").is_some() {
            continue;
        }
        if j.get("bundle").is_none() {
            errs.push(format!("line {}: not a trace record", n + 1));
            continue;
        }
        recs.push(Rec {
            cycle: j.at("cycle").num() as u64,
            frame: j.at("frame").num() as usize,
            bundle: j.at("bundle").num() as usize,
            live_in: j.at("live_in").num() as u16,
            live_out: j.at("live_out").num() as u16,
            belt_in: belt_of(j.at("belt_in")),
            belt: belt_of(j.at("belt")),
            tags_in: (j.at("nar_in").num() as u16, j.at("none_in").num() as u16),
            tags: (j.at("nar").num() as u16, j.at("none").num() as u16),
            drops: j
                .at("drops")
                .arr()
                .iter()
                .map(|d| {
                    (
                        d.at("v").num() as u64,
                        slot_of(d.at("slot")),
                        d.at("age").num() as usize,
                        tag_of(d),
                    )
                })
                .collect(),
            mem: j
                .at("mem")
                .arr()
                .iter()
                .map(|m| {
                    (
                        m.at("a").num() as u64,
                        m.at("w").num() as u8,
                        m.at("v").num() as u64,
                    )
                })
                .collect(),
            scr: j
                .at("scr")
                .arr()
                .iter()
                .map(|s| (s.at("s").num() as u8, s.at("v").num() as u64, tag_of(s)))
                .collect(),
            flight: j
                .at("flight")
                .arr()
                .iter()
                .map(|f| {
                    (
                        f.at("in").num() as usize,
                        slot_of(f.at("slot")),
                        f.at("n").num() as usize,
                    )
                })
                .collect(),
            out: j.at("out").text().to_string(),
        });
    }
    // A bundle containing a call finishes only once the callee has returned, so
    // records arrive in completion order; `cycle` is the real execution order.
    recs.sort_by_key(|r| r.cycle);
    (recs, errs)
}

// ---------------------------------------------------------------------------
// Accumulated state: everything that is not in a single record
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Acc {
    /// Number of records applied; state is "after record `applied - 1`".
    applied: usize,
    mem: BTreeMap<u64, u8>,
    last_store: Option<u64>,
    /// Per frame depth — the scratchpad is frame-local (docs: Calls), and it
    /// holds whole operands, metadata included (§8.6).
    scratch: Vec<BTreeMap<u8, (u64, Tag)>>,
    /// Bundle currently executing at each depth: the call stack.
    stack: Vec<usize>,
    out: String,
    prev_frame: Option<usize>,
}

impl Acc {
    fn reset(&mut self, img: &Image) {
        *self = Acc::default();
        for seg in &img.data {
            for (i, b) in seg.bytes.iter().enumerate() {
                self.mem.insert(seg.addr.wrapping_add(i as u64), *b);
            }
        }
    }

    fn apply(&mut self, r: &Rec) {
        if self.stack.len() <= r.frame {
            self.stack.resize(r.frame + 1, 0);
            self.scratch.resize(r.frame + 1, BTreeMap::new());
        }
        // Deeper than the last record means a fresh frame: its scratchpad and
        // everything below it are gone.
        if self.prev_frame.is_none_or(|p| p < r.frame) {
            self.scratch[r.frame].clear();
        }
        self.stack.truncate(r.frame + 1);
        self.stack[r.frame] = r.bundle;
        self.prev_frame = Some(r.frame);

        for (a, w, v) in &r.mem {
            for i in 0..*w as u64 {
                self.mem.insert(a.wrapping_add(i), (v >> (8 * i)) as u8);
            }
            self.last_store = Some(*a);
        }
        for (s, v, tag) in &r.scr {
            self.scratch[r.frame].insert(*s, (*v, *tag));
        }
        self.out.push_str(&r.out);
    }

    /// State as of record `i`. Stepping forward is incremental; stepping back
    /// replays from the start.
    // ponytail: replay is O(n) per backward seek — fine at trace sizes that fit
    // in memory. Snapshot every 1k records if that ever stops being true.
    fn seek(&mut self, img: &Image, recs: &[Rec], i: usize) {
        if self.applied > i + 1 {
            self.reset(img);
        }
        while self.applied < i + 1 {
            self.apply(&recs[self.applied]);
            self.applied += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// Image queries
// ---------------------------------------------------------------------------

/// The function a bundle belongs to: the last one whose entry EBB starts at or
/// before it.
fn func_at(img: &Image, bundle: usize) -> Option<usize> {
    img.funcs
        .iter()
        .enumerate()
        .filter(|(_, f)| img.ebbs[f.ebb as usize].bundle as usize <= bundle)
        .max_by_key(|(_, f)| img.ebbs[f.ebb as usize].bundle)
        .map(|(i, _)| i)
}

fn ops_at(img: &Image, bundle: usize) -> Vec<(Slot, Op)> {
    let Some(words) = img.bundles.get(bundle) else {
        return Vec::new();
    };
    // if something is wrong with it, what is right in it
    let ops = decode_bundle(words).unwrap_or_else(|_| words.map(|w| decode(w).unwrap_or(Op::Nop)));
    let ops = Slot::ALL.into_iter().zip(ops);
    ops.filter(|(_, op)| *op != Op::Nop).collect()
}

fn render_op(img: &Image, op: &Op) -> String {
    format_op(op, &|i| img.ebb_label(i as usize), &|i| {
        img.func_label(i as usize)
    })
}

/// Where the value dropping now was issued: walk back over records of this same
/// frame, stopping if we leave it.
fn issuer(img: &Image, recs: &[Rec], i: usize, age: usize, slot: Slot) -> String {
    let depth = recs[i].frame;
    let mut seen = 0;
    for j in (0..i).rev() {
        if recs[j].frame < depth {
            break;
        }
        if recs[j].frame != depth {
            continue;
        }
        seen += 1;
        if seen == age {
            return match ops_at(img, recs[j].bundle)
                .into_iter()
                .find(|(s, _)| *s == slot)
            {
                Some((_, op)) => render_op(img, &op),
                None => String::new(),
            };
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// Screen
// ---------------------------------------------------------------------------

static COLOR: OnceLock<bool> = OnceLock::new();

/// Every style goes through here so `NO_COLOR` can flatten it.
fn st(s: Style) -> Style {
    match COLOR.get() {
        Some(false) => Style::new(),
        _ => s,
    }
}

fn dim() -> Style {
    st(Style::new().add_modifier(Modifier::DIM))
}
fn bold() -> Style {
    st(Style::new().add_modifier(Modifier::BOLD))
}
fn head() -> Style {
    st(Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD))
}
fn new_val() -> Style {
    st(Style::new().fg(Color::Green).add_modifier(Modifier::BOLD))
}
fn read_mark() -> Style {
    st(Style::new().fg(Color::Yellow))
}
fn here() -> Style {
    st(Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD))
}
fn bar() -> Style {
    st(Style::new().add_modifier(Modifier::REVERSED))
}

fn pane(title: impl Into<String>) -> Block<'static> {
    Block::new().title(Span::styled(title.into(), head()))
}

fn fmt_val(v: u64, hex: bool) -> String {
    match hex {
        true => format!("{v:#x}"),
        false => format!("{}", v as i64),
    }
}

/// A tagged value shows its tag, not its bits — a NaR's bits are its payload.
fn fmt_tagged(v: u64, tag: Tag, hex: bool) -> String {
    match tag {
        Tag::Val => fmt_val(v, hex),
        Tag::None => "None".into(),
        Tag::Nar => "NaR".into(),
    }
}

/// One text line per source line of the disassembly, tagged with its bundle.
fn listing(img: &Image) -> (Vec<(usize, bool, String)>, Vec<usize>) {
    let mut lines = Vec::new();
    let mut first = vec![0usize; img.bundles.len()];
    for b in 0..img.bundles.len() {
        if let Some(ei) = img.ebb_at(b as u32) {
            let e = &img.ebbs[ei];
            let text = match img.funcs.iter().position(|f| f.ebb as usize == ei) {
                Some(fi) => format!(
                    ".func {}({}) -> {}",
                    img.func_label(fi),
                    e.arity,
                    img.funcs[fi].nres
                ),
                None => format!(".ebb {}({})", img.ebb_label(ei), e.arity),
            };
            lines.push((b, true, text));
        }
        first[b] = lines.len();
        let ops = ops_at(img, b);
        if ops.is_empty() {
            lines.push((b, false, format!("{b:>4}  nop")));
            continue;
        }
        for (n, (slot, op)) in ops.iter().enumerate() {
            let num = match n {
                0 => format!("{b:>4}"),
                _ => "    ".into(),
            };
            lines.push((
                b,
                false,
                format!("{num}  {:<3} {}", slot.tag(), render_op(img, op)),
            ));
        }
    }
    (lines, first)
}

/// Everything the screen is drawn from. Time is `i`; the rest is what the user
/// has toggled.
struct App {
    img: Image,
    recs: Vec<Rec>,
    acc: Acc,
    lines: Vec<(usize, bool, String)>,
    first: Vec<usize>,
    seen: Vec<Option<usize>>,
    title: String,
    i: usize,
    hex: bool,
    help: bool,
    /// Base address of the memory window, or None while it follows stores.
    mem_at: Option<u64>,
    code: ListState,
    /// Where the clickable panes ended up last frame. Widgets draw themselves
    /// but nothing remembers where they went, so hit-testing needs this.
    hit: Hit,
}

#[derive(Default)]
struct Hit {
    timeline: Rect,
    code: Rect,
    mem: Rect,
}

impl App {
    fn rec(&self) -> &Rec {
        &self.recs[self.i]
    }

    fn last(&self) -> usize {
        self.recs.len() - 1
    }

    /// Where the memory window sits: pinned, else the last store, else
    /// whatever `.data` put there.
    fn mem_base(&self) -> Option<u64> {
        self.mem_at
            .or_else(|| self.acc.last_store.map(|a| a & !0xf))
            .or_else(|| self.acc.mem.keys().next().map(|a| a & !0xf))
    }

    fn title_bar(&self) -> Paragraph<'static> {
        let r = self.rec();
        let ebb = self
            .img
            .ebb_containing(r.bundle as u32)
            .map(|e| self.img.ebb_label(e))
            .unwrap_or_default();
        Paragraph::new(format!(
            " mview  {}   cycle {}/{}   bundle {} in {ebb}   frame {} ",
            self.title,
            r.cycle,
            self.recs[self.last()].cycle,
            r.bundle,
            r.frame,
        ))
        .style(bar())
    }

    fn code(&self) -> List<'static> {
        let cur = self.rec().bundle;
        let items = self.lines.iter().map(|(b, is_header, text)| {
            let visited = self.seen[*b].is_some_and(|f| f <= self.i);
            let gutter = match (*b == cur && !is_header, visited) {
                (true, _) => Span::styled("\u{25b8} ", here()),
                (_, true) => Span::styled("\u{00b7} ", dim()),
                _ => Span::raw("  "),
            };
            let style = match (*b == cur, is_header) {
                (true, false) => bold(),
                (_, true) => head(),
                _ => dim(),
            };
            ListItem::new(Line::from(vec![gutter, Span::styled(text.clone(), style)]))
        });
        let name = func_at(&self.img, cur)
            .map(|f| self.img.func_label(f))
            .unwrap_or_default();
        List::new(items).block(pane(format!("CODE  {name}")))
    }

    /// Both belts side by side: what the ops read, and what they left behind.
    fn belt(&self) -> (Table<'static>, usize) {
        let r = self.rec();
        let ops = ops_at(&self.img, r.bundle);

        // Which slots read which value: one on the entry belt, or one of
        // `r.drops`. An op's positions count what dropped before it reads (docs:
        // Phases): the constants of its bundle for an ALU op or a load, all but
        // slot F's own results for a store, a spill or slot F.
        let own = |slot: Slot| ops.iter().find(|(s, _)| *s == slot).map(|(_, op)| op);
        let consts = (0..r.drops.len()).filter(|&d| {
            let (_, slot, age, _) = r.drops[d];
            age == 0 && own(slot).is_some_and(|op| op.is_const())
        });
        let consts: Vec<usize> = consts.collect();
        let not_f = |&d: &usize| (r.drops[d].1, r.drops[d].2) != (Slot::F, 0);
        let landed: Vec<usize> = (0..r.drops.len()).filter(not_f).collect();
        let not_zero = |p: u8| match landed.iter().rev().nth(p as usize) {
            Some(&d) => r.drops[d].0 != 0,
            None => r.belt_in[p as usize - landed.len()] != 0,
        };
        // a branch that is not taken reads only its condition
        let taken = match own(Slot::F) {
            Some(Op::Br { kind, cond, .. }) if *kind != BrKind::Always => {
                not_zero(*cond) == (*kind == BrKind::IfTrue)
            }
            _ => true,
        };
        let mut reads: Vec<Vec<&str>> = vec![Vec::new(); BELT_MAX];
        let mut fresh: Vec<Vec<&str>> = vec![Vec::new(); r.drops.len()];
        for (slot, op) in &ops {
            let first = if op.is_writer() { &landed } else { &consts };
            let most = if *slot == Slot::F && !taken {
                1
            } else {
                BELT_MAX
            };
            for p in op.belt_reads().into_iter().take(most) {
                let p = p as usize;
                let by = match first.iter().rev().nth(p) {
                    Some(&d) => &mut fresh[d],
                    None if p < BELT_MAX => &mut reads[p - first.len()],
                    None => continue,
                };
                if !by.contains(&slot.tag()) {
                    by.push(slot.tag());
                }
            }
        }
        // `rescue`, or the list of a branch that is taken, rewrites the belt
        // last, so each exit position names where it was picked up from (docs:
        // Reshaping the belt).
        let reshape: Option<Vec<usize>> = match own(Slot::F) {
            Some(Op::Rescue(m)) => Some((0..BELT_MAX).filter(|i| m & (1 << i) != 0).collect()),
            Some(op) if taken && !op.list().is_empty() => {
                Some(op.list().iter().map(|p| *p as usize).collect())
            }
            _ => None,
        };

        let top = |live: u16| (0..BELT_MAX).rev().find(|p| live & (1 << p) != 0);
        let shown = top(r.live_in)
            .into_iter()
            .chain(top(r.live_out))
            .max()
            .map(|t| t + 1)
            .unwrap_or(1);

        let cell = |s: String, style: Style| Cell::from(Line::from(s).right_aligned().style(style));
        let val_in = |p: usize| fmt_tagged(r.belt_in[p], tag_at(r.tags_in, p), self.hex);
        let val_out = |p: usize| fmt_tagged(r.belt[p], tag_at(r.tags, p), self.hex);
        // What made this drop, and who reads it in the same bundle.
        let made = |d: usize| {
            let (_, slot, age, _) = r.drops[d];
            let op = match age {
                0 => own(slot)
                    .map(|op| render_op(&self.img, op))
                    .unwrap_or_default(),
                _ => issuer(&self.img, &self.recs, self.i, age, slot),
            };
            let when = match age {
                0 => String::new(),
                _ => format!("  (-{age})"),
            };
            let by = match fresh[d].is_empty() {
                true => String::new(),
                false => format!("  \u{2192} {}", fresh[d].join(",")),
            };
            format!("{} {op}{when}{by}", slot.tag())
        };
        let rows = (0..shown).map(|p| {
            let entry = match r.live_in & (1 << p) != 0 {
                true => cell(val_in(p), Style::new()),
                false => cell("\u{00b7}".into(), dim()),
            };
            let read = match reads[p].is_empty() {
                // `Cell::default()` would take no column
                true => Cell::from(""),
                false => Cell::from(format!("\u{2190}{}", reads[p].join(","))).style(read_mark()),
            };
            // Drops land at the bottom of the belt in issue order: the last one
            // dropped is b0, unless a reshape put it somewhere else.
            let picked = reshape.as_ref().map(|r| r.get(p).copied());
            let src = picked.unwrap_or(Some(p));
            let from_drop = src.and_then(|p| (r.drops.len() > p).then(|| r.drops.len() - 1 - p));
            let exit = match (r.live_out & (1 << p) != 0, from_drop) {
                (true, Some(_)) => cell(val_out(p), new_val()),
                (true, None) => cell(val_out(p), Style::new()),
                (false, _) => cell("\u{00b7}".into(), dim()),
            };
            let picked = match picked.flatten() {
                Some(src) if r.drops.is_empty() => format!("\u{2190} b{src}"),
                // Reshape reads the post-drop belt, which is the entry belt
                // only when nothing landed this bundle.
                Some(src) => format!("\u{2190} b{src}  (post-drop)"),
                _ => String::new(),
            };
            let note = match from_drop {
                Some(d) => Cell::from(format!("{}  {picked}", made(d))).style(new_val()),
                None => Cell::from(picked).style(read_mark()),
            };
            Row::new(vec![
                Cell::from(format!("b{p}")).style(dim()),
                entry,
                read,
                exit,
                note,
            ])
        });

        // Read in this bundle, and then not kept: such as the condition of a branch
        // that is taken and does not list it.
        let mut lost: Vec<usize> = (0..r.drops.len()).rev().collect();
        lost.retain(|&d| {
            let p = r.drops.len() - 1 - d;
            !fresh[d].is_empty() && reshape.as_ref().is_some_and(|r| !r.contains(&p))
        });
        let was = |d: usize| fmt_tagged(r.drops[d].0, r.drops[d].3, self.hex);
        let gone = lost.iter().map(|&d| {
            let mut row = vec![Cell::from(""); 3];
            row.push(cell(was(d), dim()));
            row.push(Cell::from(format!("{}  gone", made(d))).style(dim()));
            Row::new(row)
        });
        let height = shown + lost.len() + 1;

        let vw = (0..shown)
            .flat_map(|p| [val_in(p), val_out(p)])
            .chain(lost.iter().map(|&d| was(d)))
            .map(|s| s.len() as u16)
            .max()
            .unwrap_or(4)
            .clamp(4, 20);
        let widths = [
            Constraint::Length(4),
            Constraint::Length(vw),
            Constraint::Length(7),
            Constraint::Length(vw),
            Constraint::Min(0),
        ];
        let title = format!("BELT  frame {}", r.frame);
        let table = Table::new(rows.chain(gone), widths).block(
            pane(title).title(Span::styled("entry \u{2192} exit", dim()).into_right_aligned_line()),
        );
        (table, height)
    }

    fn flight(&self) -> Paragraph<'static> {
        let mut f = self.rec().flight.clone();
        f.sort();
        let text: Vec<Line> = f
            .iter()
            .map(|(bundles, slot, n)| {
                let vals = match n {
                    1 => String::new(),
                    n => format!(" ({n} values)"),
                };
                Line::raw(format!(" {:<3} lands in {bundles}{vals}", slot.tag()))
            })
            .collect();
        Paragraph::new(text).block(pane("IN FLIGHT"))
    }

    fn stack(&self) -> (Paragraph<'static>, usize) {
        let depth = self.rec().frame;
        // Deep recursion is mostly the same frame over and over; keep the ends.
        let hidden = self.acc.stack.len().saturating_sub(7);
        let mut text = Vec::new();
        for (d, bundle) in self.acc.stack.iter().enumerate().rev() {
            if hidden > 0 && d == self.acc.stack.len() - 6 {
                text.push(Line::styled(format!("  \u{2026} {hidden} more"), dim()));
            }
            if hidden > 0 && d > 0 && d <= self.acc.stack.len() - 6 {
                continue;
            }
            let name = func_at(&self.img, *bundle)
                .map(|f| self.img.func_label(f))
                .unwrap_or_default();
            let ebb = self
                .img
                .ebb_containing(*bundle as u32)
                .map(|e| self.img.ebb_label(e))
                .filter(|e| *e != name)
                .map(|e| format!(" in {e}"))
                .unwrap_or_default();
            let line = format!(" #{d} {name}  bundle {bundle}{ebb}");
            text.push(match d == depth {
                true => Line::styled(line, bold()),
                false => Line::styled(line, dim()),
            });
        }
        let n = text.len();
        let title = format!("STACK  depth {}", self.acc.stack.len() - 1);
        (Paragraph::new(text).block(pane(title)), n + 1)
    }

    fn scratch(&self) -> (Paragraph<'static>, usize) {
        let touched: Vec<String> = self
            .acc
            .scratch
            .get(self.rec().frame)
            .into_iter()
            .flatten()
            .map(|(s, (val, tag))| format!("s{s}={}", fmt_tagged(*val, *tag, self.hex)))
            .collect();
        let text: Vec<Line> = touched
            .chunks(4)
            .map(|c| Line::raw(format!(" {}", c.join("  "))))
            .collect();
        // Nothing spilled in this frame yet: no pane at all, not an empty one.
        let h = match text.is_empty() {
            true => 0,
            false => text.len() + 1,
        };
        (Paragraph::new(text).block(pane("SCRATCH")), h)
    }

    fn memory(&self, rows: usize, wide: bool) -> Paragraph<'static> {
        let bpr: u64 = if wide { 16 } else { 8 };
        let text: Vec<Line> = self
            .mem_base()
            .into_iter()
            .flat_map(|base| (0..rows as u64).map(move |row| base.wrapping_add(bpr * row)))
            .filter_map(|addr| {
                let bytes: Vec<Option<u8>> = (0..bpr)
                    .map(|k| self.acc.mem.get(&(addr + k)).copied())
                    .collect();
                if bytes.iter().all(|b| b.is_none()) {
                    return None;
                }
                let hex: Vec<String> = bytes
                    .iter()
                    .map(|b| match b {
                        Some(b) => format!("{b:02x}"),
                        None => "..".into(),
                    })
                    .collect();
                let ascii: String = bytes
                    .iter()
                    .map(|b| match b {
                        Some(c) if c.is_ascii_graphic() || *c == b' ' => *c as char,
                        _ => '.',
                    })
                    .collect();
                let hit = self
                    .acc
                    .last_store
                    .is_some_and(|a| a >= addr && a < addr + bpr);
                let line = format!(" {addr:#010x}  {}  {ascii}", hex.join(" "));
                Some(match hit {
                    true => Line::raw(line),
                    false => Line::styled(line, dim()),
                })
            })
            .collect();
        let follow = match self.mem_at {
            Some(_) => "",
            None => "  (following stores)",
        };
        Paragraph::new(text).block(pane(format!("MEMORY{follow}")))
    }

    fn output(&self) -> Paragraph<'static> {
        Paragraph::new(self.acc.out.clone())
            .wrap(Wrap { trim: false })
            .block(pane("OUTPUT"))
    }

    /// Frame depth over the whole run, one column per screen cell, with the
    /// cursor showing where in it we are.
    fn timeline(&self, w: usize) -> Line<'static> {
        let bars = [
            ' ', '\u{2581}', '\u{2583}', '\u{2585}', '\u{2586}', '\u{2588}',
        ];
        let maxd = self.recs.iter().map(|r| r.frame).max().unwrap_or(0);
        let n = self.recs.len();
        let here_col = self.i * w / n;
        let spans = (0..w).map(|c| {
            let lo = c * n / w;
            let hi = (((c + 1) * n).div_ceil(w)).clamp(lo + 1, n);
            let d = self.recs[lo..hi]
                .iter()
                .map(|r| r.frame + 1)
                .max()
                .unwrap_or(0);
            // Depth 0 is a low track rather than a full block, so the bar reads
            // as a scrubber even for a program that never calls anything.
            let step = match maxd {
                0 => 1,
                _ => 1 + d.saturating_sub(1) * (bars.len() - 2) / maxd,
            };
            let sym = bars[step.min(bars.len() - 1)].to_string();
            match c == here_col {
                true => Span::styled(sym, bar()),
                false => Span::styled(sym, dim()),
            }
        });
        Line::from(spans.collect::<Vec<_>>())
    }

    fn render(&mut self, f: &mut Frame) {
        let [title, body, tl, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(f.area());

        f.render_widget(self.title_bar(), title);
        f.render_widget(self.timeline(tl.width as usize), tl);
        self.hit = Hit {
            timeline: tl,
            ..Hit::default()
        };
        f.render_widget(
            Paragraph::new(
                " \u{2190}\u{2192} step  \u{2191}\u{2193} x10  n/p same bundle  o over  u out  \
                 g/G first/last  ? keys  q quit",
            )
            .style(dim()),
            footer,
        );

        if self.help {
            let text: Vec<Line> = KEYS
                .iter()
                .map(|(k, what)| {
                    Line::from(vec![
                        Span::styled(format!("  {k:<12}"), bold()),
                        Span::raw(*what),
                    ])
                })
                .collect();
            f.render_widget(
                Paragraph::new(text).block(Block::bordered().title(Span::styled("KEYS", head()))),
                body,
            );
            return;
        }

        let [left, right] =
            Layout::horizontal([Constraint::Percentage(46), Constraint::Min(0)]).areas(body);
        let divider = Block::new()
            .borders(Borders::RIGHT)
            .border_style(dim())
            .padding(Padding::right(1));
        let inner = divider.inner(left);
        f.render_widget(divider, left);

        let mem_h = match self.mem_base() {
            Some(_) => 5,
            None => 0,
        };
        let out_h = match self.acc.out.is_empty() {
            true => 0,
            false => 4,
        };
        let [a_code, a_mem, a_out] = Layout::vertical([
            // The code always keeps a few rows; memory and output give way.
            Constraint::Min(4),
            Constraint::Max(mem_h),
            Constraint::Max(out_h),
        ])
        .spacing(1)
        .areas(inner);
        self.hit.code = a_code;
        self.hit.mem = a_mem;
        self.code.select(Some(self.first[self.rec().bundle]));
        let code = self.code();
        f.render_stateful_widget(code, a_code, &mut self.code);
        f.render_widget(
            self.memory(mem_h.saturating_sub(1) as usize, inner.width >= 78),
            a_mem,
        );
        f.render_widget(self.output(), a_out);

        // Each pane asks for exactly the rows it needs — a title plus content —
        // and the layout gives the leftovers to whatever comes last.
        let (belt, belt_h) = self.belt();
        let (stack, stack_h) = self.stack();
        let (scratch, scratch_h) = self.scratch();
        let flight_h = match self.rec().flight.is_empty() {
            true => 0,
            false => self.rec().flight.len() + 1,
        };
        let [a_belt, a_fl, a_st, a_sc, _] = Layout::vertical([
            Constraint::Length(belt_h as u16),
            Constraint::Length(flight_h as u16),
            Constraint::Length(stack_h as u16),
            Constraint::Length(scratch_h as u16),
            Constraint::Min(0),
        ])
        .spacing(1)
        .areas(right.inner(Margin::new(1, 0)));
        f.render_widget(belt, a_belt);
        f.render_widget(self.flight(), a_fl);
        f.render_widget(stack, a_st);
        f.render_widget(scratch, a_sc);
    }

    fn mouse(&mut self, m: MouseEvent) {
        let at = Position::new(m.column, m.row);
        let seek = |i: usize, n: isize| (i as isize + n).clamp(0, self.last() as isize) as usize;
        match m.kind {
            // The timeline is already a scrubber; make it one you can grab.
            MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
                if self.hit.timeline.contains(at) =>
            {
                let w = self.hit.timeline.width.max(1) as usize;
                let col = (m.column - self.hit.timeline.x) as usize;
                self.i = (col * self.recs.len() / w).min(self.last());
            }
            // A click on a bundle asks when it runs next, which is the question
            // you have when you are staring at a loop body.
            MouseEventKind::Down(MouseButton::Left) if self.hit.code.contains(at) => {
                let row = (m.row - self.hit.code.y) as usize;
                // Row 0 of the pane is its title.
                let Some(line) = row.checked_sub(1).map(|r| r + self.code.offset()) else {
                    return;
                };
                if let Some((b, _, _)) = self.lines.get(line) {
                    let hit = |j: &usize| self.recs[*j].bundle == *b;
                    self.i = (self.i + 1..=self.last())
                        .find(hit)
                        .or_else(|| (0..=self.last()).find(hit))
                        .unwrap_or(self.i);
                }
            }
            MouseEventKind::ScrollDown if self.hit.mem.contains(at) => {
                self.mem_at = Some(self.mem_base().unwrap_or(0).wrapping_add(16));
            }
            MouseEventKind::ScrollUp if self.hit.mem.contains(at) => {
                self.mem_at = Some(self.mem_base().unwrap_or(0).wrapping_sub(16));
            }
            MouseEventKind::ScrollDown => self.i = seek(self.i, 1),
            MouseEventKind::ScrollUp => self.i = seek(self.i, -1),
            _ => {}
        }
    }

    /// True to keep going.
    fn key(&mut self, k: KeyEvent) -> bool {
        if self.help {
            self.help = false;
            return k.code != KeyCode::Char('q');
        }
        let step = |i: usize, n: isize| (i as isize + n).clamp(0, self.last() as isize) as usize;
        let scan = |pred: &dyn Fn(&Rec) -> bool, back: bool| {
            let i = self.i;
            match back {
                false => (i + 1..=self.last())
                    .find(|j| pred(&self.recs[*j]))
                    .unwrap_or(i),
                true => (0..i).rev().find(|j| pred(&self.recs[*j])).unwrap_or(i),
            }
        };
        let bundle = self.rec().bundle;
        let depth = self.rec().frame;
        self.i = match k.code {
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return false,
            KeyCode::Char('q') | KeyCode::Esc => return false,
            KeyCode::Char('?') => {
                self.help = true;
                self.i
            }
            KeyCode::Char('x') => {
                self.hex = !self.hex;
                self.i
            }
            KeyCode::Char('[') => {
                self.mem_at = Some(self.mem_base().unwrap_or(0).wrapping_sub(16));
                self.i
            }
            KeyCode::Char(']') => {
                self.mem_at = Some(self.mem_base().unwrap_or(0).wrapping_add(16));
                self.i
            }
            KeyCode::Char('=') => {
                self.mem_at = None;
                self.i
            }
            KeyCode::Right | KeyCode::Char('l' | ' ') => step(self.i, 1),
            KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => step(self.i, -1),
            KeyCode::Down | KeyCode::Char('L') => step(self.i, 10),
            KeyCode::Up | KeyCode::Char('H') => step(self.i, -10),
            KeyCode::PageDown => step(self.i, 100),
            KeyCode::PageUp => step(self.i, -100),
            KeyCode::Home | KeyCode::Char('g') => 0,
            KeyCode::End | KeyCode::Char('G') => self.last(),
            KeyCode::Char('n') => scan(&|r| r.bundle == bundle, false),
            KeyCode::Char('p') => scan(&|r| r.bundle == bundle, true),
            KeyCode::Char('o') => scan(&|r| r.frame <= depth, false),
            KeyCode::Char('u') => scan(&|r| r.frame < depth, false),
            _ => self.i,
        };
        true
    }
}

// ---------------------------------------------------------------------------

fn main() -> ExitCode {
    let mut path = None;
    let mut trace_path = None;
    let mut web = false;
    let mut html = false;
    let mut clocks = None;
    let mut max_bundles = 200_000u64;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--max-bundles" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse().ok()) {
                    Some(n) => max_bundles = n,
                    None => {
                        eprintln!("mview: --max-bundles needs a number");
                        return ExitCode::from(2);
                    }
                }
            }
            "--web" => web = true,
            "--html" => html = true,
            "--clocks" => {
                i += 1;
                clocks = args.get(i).cloned();
                if clocks.is_none() {
                    eprintln!("mview: --clocks needs a file");
                    return ExitCode::from(2);
                }
            }
            a if a.starts_with("--") => {
                eprintln!("mview: unknown option `{a}`\n{USAGE}");
                return ExitCode::from(2);
            }
            a if path.is_none() => path = Some(a.to_string()),
            a => trace_path = Some(a.to_string()),
        }
        i += 1;
    }
    let Some(path) = path else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    COLOR.set(std::env::var_os("NO_COLOR").is_none()).ok();

    let img = match millet_asm::load(&path) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };

    let (text, title, stop) = match trace_path.as_deref() {
        Some("-") => {
            let mut s = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut s) {
                eprintln!("mview: stdin: {e}");
                return ExitCode::from(2);
            }
            (s, format!("{path} + stdin"), String::new())
        }
        Some(t) => match std::fs::read_to_string(t) {
            Ok(s) => (s, format!("{path} + {t}"), String::new()),
            Err(e) => {
                eprintln!("mview: {t}: {e}");
                return ExitCode::from(2);
            }
        },
        None => {
            let run = run_capture(
                &img,
                Options {
                    trace_json: true,
                    max_bundles,
                    ..Default::default()
                },
            );
            let stop = match &run.stop {
                Stop::Exit(c) => format!("exit {c}"),
                Stop::Halt => "halted".into(),
                Stop::Fault(m) => format!("fault: {m}"),
            };
            (
                String::from_utf8_lossy(&run.log).into_owned(),
                format!("{path}  [{stop}]"),
                stop,
            )
        }
    };

    let (recs, errs) = parse_trace(&text);
    for e in errs.iter().take(5) {
        eprintln!("mview: {e}");
    }
    if recs.is_empty() {
        eprintln!("mview: no trace records (did you pass --trace-json?)");
        return ExitCode::from(2);
    }

    if web || html {
        let page = make_page(&path, &stop, &img, &recs, &text, clocks.as_deref());
        return match page.and_then(|p| match web {
            true => page::show(p),
            false => std::io::stdout()
                .write_all(p.as_bytes())
                .map_err(|e| format!("stdout: {e}")),
        }) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("mview: {e}");
                ExitCode::from(2)
            }
        };
    }

    let mut app = App::new(img, recs, title);
    let mut term = ratatui::init();
    // Capturing the mouse takes drag-to-select away from the terminal; every
    // terminal I know of gives it back under shift.
    let _ = execute!(std::io::stdout(), EnableMouseCapture);
    let res = loop {
        app.acc.seek(&app.img, &app.recs, app.i);
        if let Err(e) = term.draw(|f| app.render(f)) {
            break Err(e);
        }
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                if !app.key(k) {
                    break Ok(());
                }
            }
            Ok(Event::Mouse(m)) => app.mouse(m),
            Ok(_) => {}
            Err(e) => break Err(e),
        }
    };
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mview: {e}");
            ExitCode::from(2)
        }
    }
}

fn make_page(
    path: &str,
    stop: &str,
    img: &Image,
    recs: &[Rec],
    trace: &str,
    clocks: Option<&str>,
) -> Result<String, String> {
    let machine = machine_line(trace)
        .ok_or("the trace does not say which machine it is from: make it with this msim")?;
    let read = |p: &str| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let src = match String::from_utf8(read(path)?) {
        Ok(text) if !text.as_bytes().starts_with(MAGIC) => page::Source::of_text(&text)?,
        _ => page::Source::of_image(img),
    };
    let clocks = match clocks {
        Some(p) => String::from_utf8(read(p)?).map_err(|_| format!("{p}: that is not a trace"))?,
        None => String::new(),
    };
    let name = std::path::Path::new(path).file_name().unwrap_or_default();
    page::html(
        &name.to_string_lossy(),
        stop,
        img,
        &src,
        machine,
        recs,
        &clocks,
    )
}

impl App {
    fn new(img: Image, recs: Vec<Rec>, title: String) -> App {
        let (lines, first) = listing(&img);
        let seen: Vec<Option<usize>> = (0..img.bundles.len())
            .map(|b| recs.iter().position(|r| r.bundle == b))
            .collect();
        let mut acc = Acc::default();
        acc.reset(&img);
        App {
            img,
            recs,
            acc,
            lines,
            first,
            seen,
            title,
            i: 0,
            hex: false,
            help: false,
            mem_at: None,
            code: ListState::default(),
            hit: Hit::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use millet_core::{DataSeg, EbbEntry, FuncEntry};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn json_reads_what_the_simulator_writes() {
        let line = r#"{"cycle":11,"frame":0,"bundle":2,"live_in":7,"live_out":15,"belt_in":[1,4096,14],"belt":[14,1,4096,14],"drops":[{"v":14,"slot":"f","age":0}],"mem":[{"a":4096,"w":8,"v":255}],"scr":[{"s":3,"v":9}],"flight":[{"in":2,"slot":"a0","n":1}],"out":"hi \"x\"\n"}"#;
        let (recs, errs) = parse_trace(line);
        assert!(errs.is_empty(), "{errs:?}");
        let r = &recs[0];
        assert_eq!((r.cycle, r.frame, r.bundle), (11, 0, 2));
        assert_eq!(r.belt_in[1], 4096);
        assert_eq!(r.belt[0], 14);
        assert_eq!(r.drops, vec![(14, Slot::F, 0, Tag::Val)]);
        assert_eq!(r.mem, vec![(4096, 8, 255)]);
        assert_eq!(r.scr, vec![(3, 9, Tag::Val)]);
        assert_eq!(r.flight, vec![(2, Slot::A0, 1)]);
        assert_eq!(r.out, "hi \"x\"\n");
        // A half-written last line is skipped, not fatal.
        let (recs, errs) = parse_trace(&format!("{line}\n{{\"cycle\":12,\"bun"));
        assert_eq!(recs.len(), 1);
        assert_eq!(errs.len(), 1);
    }

    fn demo_image() -> Image {
        Image {
            bundles: vec![[0, 0, 0, 0]; 4],
            ebbs: vec![EbbEntry {
                bundle: 0,
                arity: 0,
                name: "main".into(),
            }],
            funcs: vec![FuncEntry {
                ebb: 0,
                arity: 0,
                nres: 0,
                name: "main".into(),
            }],
            data: vec![DataSeg {
                addr: 0x1000,
                bytes: vec![7, 7],
            }],
            entry: 0,
        }
    }

    #[test]
    fn state_replays_forwards_and_backwards() {
        let recs = parse_trace(
            r#"{"cycle":0,"frame":0,"bundle":0,"live_in":0,"live_out":0,"belt_in":[],"belt":[],"scr":[{"s":1,"v":5}]}
{"cycle":1,"frame":0,"bundle":1,"live_in":0,"live_out":0,"belt_in":[],"belt":[],"mem":[{"a":4096,"w":2,"v":513}],"out":"a"}
{"cycle":2,"frame":1,"bundle":2,"live_in":0,"live_out":0,"belt_in":[],"belt":[],"scr":[{"s":1,"v":9}]}
{"cycle":3,"frame":0,"bundle":3,"live_in":0,"live_out":0,"belt_in":[],"belt":[],"out":"b"}"#,
        )
        .0;
        let img = demo_image();
        let mut acc = Acc::default();
        acc.reset(&img);

        acc.seek(&img, &recs, 3);
        assert_eq!(acc.out, "ab");
        assert_eq!(acc.mem[&0x1000], 1, ".data seeds memory, the store wins");
        assert_eq!(acc.mem[&0x1001], 2);
        assert_eq!(acc.scratch[0][&1].0, 5, "the callee's spill is its own");
        assert_eq!(acc.stack, vec![3], "the callee frame is gone");

        // Seeking back must not leave the forward state behind.
        acc.seek(&img, &recs, 0);
        assert_eq!(acc.out, "");
        assert_eq!(acc.mem[&0x1000], 7);
        assert_eq!(acc.scratch[0][&1].0, 5);
        acc.seek(&img, &recs, 2);
        assert_eq!(acc.stack, vec![1, 2]);
        assert_eq!(acc.scratch[1][&1].0, 9);
    }

    fn screen(app: &mut App, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        app.acc.seek(&app.img, &app.recs, app.i);
        term.draw(|f| app.render(f)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn arraysum() -> App {
        let src = std::fs::read_to_string("../examples/arraysum.mil").unwrap();
        let a = millet_asm::asm::assemble(&src, &millet_core::Config::default()).unwrap();
        let run = run_capture(
            &a.image,
            Options {
                trace_json: true,
                ..Default::default()
            },
        );
        let (recs, errs) = parse_trace(&String::from_utf8_lossy(&run.log));
        assert!(errs.is_empty(), "{errs:?}");
        App::new(a.image, recs, "arraysum".into())
    }

    fn at(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    /// The panes are only where the last frame put them, so this walks the
    /// rendered screen and clicks what it reads there.
    #[test]
    fn the_mouse_lands_where_it_looks() {
        let mut app = arraysum();
        let rows: Vec<String> = screen(&mut app, 118, 34)
            .lines()
            .map(str::to_string)
            .collect();
        let click = |c, r| at(MouseEventKind::Down(MouseButton::Left), c, r);

        let tl = app.hit.timeline;
        app.mouse(click(tl.x, tl.y));
        assert_eq!(app.i, 0, "the left end of the bar is the start of the run");
        app.mouse(click(tl.x + tl.width - 1, tl.y));
        assert_eq!(app.i, app.last(), "and the right end is the end");
        app.mouse(at(MouseEventKind::Drag(MouseButton::Left), tl.x, tl.y));
        assert_eq!(app.i, 0, "dragging scrubs too");

        // Clicking a bundle jumps to the next time it runs.
        let row = rows
            .iter()
            .position(|l| l.contains("f   brt"))
            .expect("the loop branch is on screen");
        app.mouse(click(app.hit.code.x + 4, row as u16));
        assert_eq!(app.rec().bundle, 6);

        // The wheel steps, except over the memory dump, where it scrolls.
        let before = app.i;
        app.mouse(at(MouseEventKind::ScrollDown, 0, 0));
        assert_eq!(app.i, before + 1);
        let mem = app.hit.mem;
        app.mouse(at(MouseEventKind::ScrollDown, mem.x, mem.y));
        assert_eq!(app.i, before + 1, "that one belonged to the memory pane");
        assert_eq!(app.mem_at, Some(0x1010));
    }

    /// The whole screen for a real program, so a broken pane shows up here.
    /// `MVIEW_DUMP=1 cargo test -p millet-view -- --nocapture` prints it.
    #[test]
    fn a_real_program_draws_every_pane() {
        let mut app = arraysum();
        app.i = app.recs.iter().position(|r| r.bundle == 6).unwrap();
        let s = screen(&mut app, 118, 34);
        if std::env::var_os("MVIEW_DUMP").is_some() {
            println!("{s}");
        }
        for want in [
            "bundle 6 in as_loop",  // the title tracks the record
            "brt b2, as_loop, b0",  // the code pane found the bundle
            "\u{2190} b4",          // where the branch found it, on the exit belt
            "a0 add b0, b5",        // ... and what it kept of this bundle's own
            "#1 sum  bundle 6",     // the call stack was reconstructed
            "0x00001000  0a 00 00", // .data seeded the memory pane
        ] {
            assert!(s.contains(want), "the screen is missing `{want}`:\n{s}");
        }
        // The last time the branch is not taken: it reads its condition only, and
        // nothing on the belt moves.
        let last = app.recs.iter().rposition(|r| r.bundle == 6).unwrap();
        let read_by_f = |s: &str| s.matches("\u{2190}f").count() + s.matches("\u{2192} f").count();
        let taken = read_by_f(&s);
        app.i = last;
        let s = screen(&mut app, 118, 34);
        assert!(!s.contains("\u{2190} b"), "{s}");
        assert_eq!((taken, read_by_f(&s)), (3, 1), "{s}");
    }

    /// The condition is made and read in the bundle that forgets it.
    #[test]
    fn a_value_that_is_read_and_not_kept_is_shown() {
        let last = |body: &str| {
            let m = ".member alu=2 mem=1 flow=1 belt=16 scratch=64";
            let src = format!("{m}\n.func main(0) -> 0\n    a0  con 42\n\n    a0  con 7\n{body}\n");
            let a = millet_asm::asm::assemble(&src, &millet_core::Config::default()).unwrap();
            let opts = Options {
                trace_json: true,
                ..Default::default()
            };
            let run = run_capture(&a.image, opts);
            let (recs, _) = parse_trace(&String::from_utf8_lossy(&run.log));
            let mut app = App::new(a.image, recs, "t".into());
            app.i = 1;
            screen(&mut app, 118, 34)
        };
        // the condition of a branch that does not list it
        let s = last("    f   brt b0, end, b1\n\n.ebb end(1)\n    f   sys 0");
        assert!(s.contains("  7 a0 con 7  \u{2192} f  gone"), "{s}");
        // a `rescue` that keeps nothing
        let s = last("    m   spill s0, b0\n    f   rescue 0\n\n    f   halt");
        assert!(s.contains("  7 a0 con 7  \u{2192} m  gone"), "{s}");
    }

    /// A tagged value is shown as what it is, not as its payload bits.
    #[test]
    fn the_belt_names_a_nar_and_a_none() {
        let src = std::fs::read_to_string("../examples/speculate.mil").unwrap();
        let a = millet_asm::asm::assemble(&src, &millet_core::Config::default()).unwrap();
        let run = run_capture(
            &a.image,
            Options {
                trace_json: true,
                ..Default::default()
            },
        );
        let (recs, errs) = parse_trace(&String::from_utf8_lossy(&run.log));
        assert!(errs.is_empty(), "{errs:?}");
        let mut app = App::new(a.image, recs, "speculate".into());
        for (want, find) in [("NaR", 0), ("None", 1)] {
            app.i = app
                .recs
                .iter()
                .position(|r| match find {
                    0 => r.tags.0 != 0,
                    _ => r.tags.1 != 0,
                })
                .unwrap_or_else(|| panic!("no bundle leaves a {want} on the belt"));
            let s = screen(&mut app, 118, 34);
            assert!(s.contains(want), "the belt pane should say `{want}`:\n{s}");
        }
    }

    #[test]
    fn a_narrow_screen_still_draws() {
        let img = demo_image();
        let recs = parse_trace(
            r#"{"cycle":0,"frame":0,"bundle":0,"live_in":0,"live_out":3,"belt_in":[0,0],"belt":[42,7],"drops":[{"v":7,"slot":"a0","age":0},{"v":42,"slot":"a1","age":0}],"mem":[{"a":4096,"w":1,"v":9}],"out":"hi\n"}"#,
        )
        .0;
        let mut app = App::new(img, recs, "t.mimg".into());
        for (w, h) in [(40u16, 10u16), (80, 24), (200, 60)] {
            let s = screen(&mut app, w, h);
            if std::env::var_os("MVIEW_DUMP").is_some() {
                println!("{w}x{h}\n{s}\n");
            }
            assert_eq!(s.lines().count(), h as usize);
            assert!(s.lines().all(|l| l.chars().count() == w as usize));
        }
        assert!(screen(&mut app, 80, 24).contains("42"), "the belt is shown");
    }
}
