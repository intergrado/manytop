//! Native stdin/stdout endpoint. No terminal setup, network listener or
//! child processes. Each request is exactly one ASCII command on a line.
use crate::stdio as io;
use crate::{delta, host_stats, os, process_stats};

pub const VERSION: &str = "manytop 0.8.0";
// Keep the existing wire identifier so pre-rename consoles can find this collector.
pub const PROTOCOL: &str = "rackfinch/1";
pub const USAGE: &str = "Usage: manytop --collector [--once | --protocol | --help]";
pub const HELP: &str = "\
ManyTop collector - serve local CPU, memory and process counters

Usage: manytop --collector [--once | --protocol | --help]

Options:
  --once         Print one raw host sample (TT1) and exit.
  --protocol     Print the protocol identifier and exit.
  -h, --help     Show this help and exit.

Without options, send one request per line on stdin. Replies go to stdout.
  g   Host counters (TT1)
  p   Full process list (TP1, TPR records, TPE)
  d   Changes since the last p or d (also permits TPK references)
  x   Forget the previous process list without replying
  q   Exit cleanly. Closing stdin also ends the session.

Examples:
  manytop --collector --once
  printf 'g\\np\\nq\\n' | manytop --collector

Use manytop --once for a human-readable report with percentages.
Exits with 0 on success, 1 on request or I/O errors, 2 on invalid options.";

pub enum Mode { Stream, Sample, Protocol, Help }

pub fn mode(arg: Option<&str>) -> Option<Mode> {
    match arg {
        None => Some(Mode::Stream),
        Some("--once") => Some(Mode::Sample),
        Some("--protocol") => Some(Mode::Protocol),
        Some("-h" | "--help") => Some(Mode::Help),
        _ => None,
    }
}

pub struct Collector {
    ticks: u64,
    page: u64,
    buffer: String,
    previous: String,
    packed: String,
}

impl Collector {
    pub fn new() -> Self {
        Self {
            ticks: os::rf_clock_ticks().max(0) as u64,
            page: os::rf_page_bytes().max(0) as u64,
            buffer: String::new(), previous: String::new(), packed: String::new(),
        }
    }

    // Both the stdin server and the in-process worker on portable targets
    // use the same request state, wire encoder and process baseline.
    pub fn response(&mut self, command: u8) -> Result<&[u8], &'static str> {
        self.buffer.clear();
        let reply = match command {
            b'g' => {
                host_stats::sample(&mut self.buffer)?;
                self.buffer.as_bytes()
            }
            b'p' | b'd' => {
                if process_stats::sample(&mut self.buffer, self.ticks, self.page).is_err() {
                    self.previous.clear();
                    self.buffer.push_str("TPE error\n");
                    self.buffer.as_bytes()
                } else {
                    let delta = command == b'd' && !self.previous.is_empty();
                    if delta {
                        delta::pack(&self.previous, &self.buffer, &mut self.packed)?;
                    }
                    std::mem::swap(&mut self.previous, &mut self.buffer);
                    if delta { self.packed.as_bytes() } else { self.previous.as_bytes() }
                }
            }
            b'x' => {
                self.buffer = String::new();
                self.previous = String::new();
                self.packed = String::new();
                return Ok(&[]);
            }
            _ => return Err("unknown request (use g, p, d, x or q)"),
        };
        Ok(reply)
    }

    fn answer(&mut self, command: u8) -> Result<(), &'static str> {
        let reply = self.response(command)?;
        io::write_all(1, reply).map_err(|_| "cannot write to stdout")
    }
}

fn serve(once: bool) -> Result<(), &'static str> {
    let mut collector = Collector::new();
    if once { return collector.answer(b'g'); }
    if os::rf_interactive() != 0 { eprintln!("{HELP}"); }

    // Keep at most a command and an optional carriage return, even if a
    // caller never terminates the line. Handle coalesced and split requests.
    let mut input = [0u8; 512];
    let mut command = None;
    let mut cr = false;
    loop {
        let n = io::read(0, &mut input).map_err(|_| "cannot read stdin")?;
        if n == 0 {
            if let Some(byte) = command {
                if byte != b'q' { collector.answer(byte)?; }
            }
            return Ok(());
        }
        for &byte in input.iter().take(n) {
            match byte {
                b'\n' => {
                    cr = false;
                    if let Some(op) = command.take() {
                        if op == b'q' { return Ok(()); }
                        collector.answer(op)?;
                    }
                }
                b'\r' if !cr => cr = true,
                _ if command.is_none() && !cr => command = Some(byte),
                _ => return Err("expected one command per line"),
            }
        }
    }
}

pub fn run(mode: Mode) -> u8 {
    let once = match mode {
        Mode::Stream => false,
        Mode::Sample => true,
        Mode::Protocol | Mode::Help => {
            let text = if matches!(mode, Mode::Protocol) { PROTOCOL } else { HELP };
            return if io::write_all(1, format!("{text}\n").as_bytes()).is_ok() { 0 } else { 1 };
        }
    };
    match serve(once) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("manytop collector: {message}");
            1
        }
    }
}
