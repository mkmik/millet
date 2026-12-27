//! `mdb` — the debugger for the board, talking to its monitor (`hw/mon.mil`)
//! over the serial port. So far it can only load and run: write the program
//! into memory, run it, print what it writes, and exit with its exit code.
//!
//!     mdb <prog.mil | image.mimg> <port>
//!
//! <port> is the board's serial port: /dev/cu.usbserial-XXXX2 on macOS,
//! /dev/ttyUSB1 on Linux (the second of the two the board's FTDI chip shows).
//! The packets are the ones `mhex` writes to prog.rsp; one that arrived
//! damaged, or got no answer, is sent again. A halt or a fault is reported on stderr, with exit
//! status 1. Standard input goes to the program once it runs; the board holds
//! up to 63 bytes the program has not read yet, and has no end of input.

use std::error::Error;
use std::fs::File;
use std::io::{Read, Write};
use std::process::{Command, ExitCode};

const USAGE: &str = "usage: mdb <prog.mil | image.mimg> <port>";
/// Fault 1, 2, …: F_* in hw/rtl/millet_core.v.
const FAULTS: [&str; 13] = [
    "ran past the end of the code",
    "illegal op",
    "realized a NaR or None",
    "branch target out of range",
    "call target out of range",
    "wrong argument count",
    "wrong result count",
    "calls nested too deep",
    "too many results in flight",
    "store outside memory",
    "unknown sys code or fd",
    "write from unused memory",
    "indirect branch without the entry arity",
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [prog, port] = args.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    run(prog, port).unwrap_or_else(|e| {
        eprintln!("mdb: {e}");
        ExitCode::from(1)
    })
}

fn run(prog: &str, path: &str) -> Result<ExitCode, Box<dyn Error>> {
    let rsp = millet_asm::board::layout(&millet_asm::load(prog)?, false)?.rsp;
    let mut port = File::options().read(true).write(true).open(path)?;
    // 115200 8N1, no flow control, bytes as they are; a read returns what
    // has arrived, or nothing after 0.1 s.
    let raw = "115200 cs8 -cstopb -parenb clocal -crtscts raw -echo -iexten min 0 time 1";
    let stty = Command::new("stty")
        .args(raw.split(' '))
        .stdin(port.try_clone()?)
        .status()?;
    if !stty.success() {
        return Err(format!("stty could not set up {path}").into());
    }
    let mut buf = [0u8; 4096];
    for _ in 0..10 {
        if port.read(&mut buf)? == 0 {
            break; // whatever the board sent before we came along is gone
        }
    }

    for p in rsp.lines() {
        send(&mut port, p)?;
        if p == RUN {
            break;
        }
    }

    let mut to_board = port.try_clone()?;
    std::thread::spawn(move || std::io::copy(&mut std::io::stdin().lock(), &mut to_board));
    let mut out = std::io::stdout().lock();
    let mut from = FromBoard::default();
    let (kind, code, pc) = loop {
        let n = port.read(&mut buf)?;
        let mut text = Vec::new();
        let stop = buf[..n].iter().find_map(|&c| from.byte(c, &mut text));
        out.write_all(&text)?;
        out.flush()?;
        if let Some(reply) = stop {
            break stop_reply(&reply).ok_or("the monitor's report of how it stopped is damaged")?;
        }
    };
    port.write_all(b"+")?;
    if kind == b'W' {
        return Ok(ExitCode::from(code));
    }
    let what = match code {
        0 => "halt".to_string(),
        n => format!("fault {n} ({})", FAULTS.get(n as usize - 1).unwrap_or(&"?")),
    };
    eprintln!("mdb: {what} in bundle {pc}");
    Ok(ExitCode::from(1))
}

const RUN: &str = "$c#63";

/// Send one packet until the monitor has taken it. All of them can be sent
/// twice, except the one that runs the program: its `+` may have been lost.
fn send(port: &mut File, p: &str) -> Result<(), Box<dyn Error>> {
    let mut silent = 0;
    for _ in 0..5 {
        port.write_all(p.as_bytes())?;
        match get(port)? {
            Some(b'+') if p == RUN => return Ok(()),
            Some(b'+') => match reply(port)?.as_deref() {
                Some(b"OK") => return Ok(()),
                Some(b"") | None => {}
                Some(r) => {
                    let what = String::from_utf8_lossy(r);
                    return Err(format!("the monitor answered {what:?} to {p:.24}").into());
                }
            },
            Some(_) => {} // '-': damaged on the way
            None => {
                silent += 1;
                if silent == 2 || p == RUN {
                    return Err(
                        "no answer from the board's monitor. Is the bitstream on it? \
                         If a program is still running, press reset."
                            .into(),
                    );
                }
            }
        }
    }
    Err(format!("the monitor did not accept {p:.24} in five tries").into())
}

/// A reply packet's body; `None` if it is damaged or does not come.
fn reply(port: &mut File) -> std::io::Result<Option<Vec<u8>>> {
    let mut r = Vec::new();
    loop {
        let Some(c) = get(port)? else { return Ok(None) };
        if c == b'$' {
            r.clear();
        }
        r.push(c);
        let n = r.len();
        if n >= 4 && r[n - 3] == b'#' {
            port.write_all(b"+")?;
            return Ok(body(&r).map(<[u8]>::to_vec));
        }
    }
}

/// The body of a whole packet, `$<body>#<sum>`, if the sum is right.
fn body(p: &[u8]) -> Option<&[u8]> {
    let (body, sum) = p.strip_prefix(b"$")?.split_last_chunk::<3>()?;
    let want = format!("#{:02x}", body.iter().fold(0u8, |a, b| a.wrapping_add(*b)));
    (sum == want.as_bytes()).then_some(body)
}

/// The next byte from the board, waiting up to 3 s for it.
fn get(port: &mut File) -> std::io::Result<Option<u8>> {
    let mut b = [0];
    for _ in 0..30 {
        if port.read(&mut b)? == 1 {
            return Ok(Some(b[0]));
        }
    }
    Ok(None)
}

/// Tells a running program's output from the monitor's report that it
/// stopped. The board sends the program's own `$` and `}` as `}` and the byte
/// with bit 5 flipped, so a plain `$` starts the report.
#[derive(Default)]
struct FromBoard {
    escaped: bool,
    report: Vec<u8>,
}

impl FromBoard {
    /// Take one byte: output goes to `text`, a finished report is returned.
    fn byte(&mut self, c: u8, text: &mut Vec<u8>) -> Option<Vec<u8>> {
        if !self.report.is_empty() || (c == b'$' && !self.escaped) {
            self.report.push(c);
            return (self.report.len() == 15).then(|| std::mem::take(&mut self.report));
        }
        match (std::mem::take(&mut self.escaped), c) {
            (true, c) => text.push(c ^ 0x20),
            (false, b'}') => self.escaped = true,
            (false, c) => text.push(c),
        }
        None
    }
}

/// The stop reply, `$W<cc>;pc:<pppp>#<sum>` or `$X…`: its letter, code and
/// bundle.
fn stop_reply(p: &[u8]) -> Option<(u8, u8, u16)> {
    let t = std::str::from_utf8(body(p)?).ok()?;
    let (stop, pc) = t.split_once(";pc:")?;
    let code = stop.strip_prefix(['W', 'X'])?;
    Some((
        t.as_bytes()[0],
        u8::from_str_radix(code, 16).ok()?,
        u16::from_str_radix(pc, 16).ok()?,
    ))
}

#[test]
fn finds_the_stop_reply() {
    let mut b = FromBoard::default();
    let mut text = Vec::new();
    let mut feed = |s: &str| s.bytes().find_map(|c| b.byte(c, &mut text));
    // the program wrote "$W2a;pc:0003#f5}"
    assert_eq!(feed("}\x04W2a;pc:0003#f5}]"), None);
    let end = feed(millet_asm::board::packet("W07;pc:0010").trim_end()).unwrap();
    assert_eq!(stop_reply(&end), Some((b'W', 7, 16)));
    assert_eq!(text, b"$W2a;pc:0003#f5}");
    assert_eq!(stop_reply(b"$X0a;pc:0010#00"), None); // bad checksum
}
