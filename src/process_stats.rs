//! Read Linux process counters for the local sampler's TP1 protocol.
use std::fmt::Write;
use std::fs::{File, ReadDir, read_dir};
use std::io::Read;
use std::str::from_utf8;

const PROC: &str = "/proc";
const LIMIT: usize = 16_384;
const STAT_LIMIT: usize = 4096;
const COUNTER_MAX: u64 = 9_007_199_254_740_991;

struct Row<'a> {
    start: u64,
    ticks: u64,
    rss: u64,
    threads: u64,
    state: char,
    name: &'a [u8],
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn counter(text: &str) -> Option<u64> {
    if text.len() > 16 || !digits(text) { return None; }
    let value = text.parse::<u64>().ok()?;
    if value > COUNTER_MAX { None } else { Some(value) }
}

fn uptime(line: &[u8]) -> Option<u64> {
    let mut fields = from_utf8(line.strip_suffix(b"\n")?).ok()?.split_ascii_whitespace();
    let (seconds, hundredths) = fields.next()?.split_once('.')?;
    fields.next()?;
    if hundredths.len() != 2 || fields.next().is_some() { return None; }
    let value = counter(seconds)?.checked_mul(100)?.checked_add(counter(hundredths)?)?;
    if value > COUNTER_MAX { None } else { Some(value) }
}

fn row<'a>(line: &'a [u8], pid: &str) -> Option<Row<'a>> {
    let content = line.strip_prefix(pid.as_bytes())?.strip_prefix(b" (")?;
    // The final ')' closes the raw comm. It can contain parens, newlines and non-UTF-8 bytes.
    let close = content.iter().rposition(|&byte| byte == b')')?;
    let name = content.get(..close)?;
    let suffix = content.get(close + 1..)?.strip_prefix(b" ")?.strip_suffix(b"\n")?;
    let mut fields = from_utf8(suffix).ok()?.split(' ');
    let state = fields.next()?;
    if state.len() != 1 { return None; }
    let state = state.bytes().next()?;
    if !state.is_ascii_alphabetic() { return None; }

    let (mut user, mut system, mut threads, mut start, mut rss) = (0, 0, 0, 0, 0);
    let mut count = 0;
    for (offset, field) in fields.enumerate() {
        // The numeric suffix starts at field 4 in proc_pid_stat(5).
        match offset + 4 {
            14 => user = counter(field)?,
            15 => system = counter(field)?,
            20 => threads = counter(field)?,
            22 => start = counter(field)?,
            24 => rss = counter(field)?,
            _ if !digits(field.strip_prefix('-').unwrap_or(field)) => return None,
            _ => {}
        }
        count += 1;
    }
    let ticks = user.checked_add(system)?;
    if count < 21 || threads == 0 || threads > 9_999_999 || ticks > COUNTER_MAX { return None; }
    Some(Row { start, ticks, rss, threads, state: state as char, name })
}

impl Row<'_> {
    fn append(&self, out: &mut String, pid: &str) -> Result<(), &'static str> {
        write!(out, "TPR {pid} {} {} {} {} {} ", self.start, self.ticks, self.rss, self.threads, self.state)
            .map_err(|_| "Cannot format process counters")?;
        for &byte in self.name.iter().take(64) {
            out.push(if byte.is_ascii_graphic() { byte as char } else { '_' });
        }
        if self.name.is_empty() { out.push('_'); }
        out.push('\n');
        Ok(())
    }
}

fn rows(entries: ReadDir, out: &mut String, buffer: &mut [u8]) -> Result<(), &'static str> {
    let mut count = 0;
    let mut path = String::with_capacity(PROC.len() + 13);
    path.push_str(PROC);
    path.push('/');
    let prefix = path.len();
    for entry in entries {
        let entry = entry.map_err(|_| "Cannot list Linux processes")?;
        let name = entry.file_name().into_encoded_bytes();
        let Ok(pid) = from_utf8(&name) else { continue; };
        if pid.len() > 7 || pid.starts_with('0') || !digits(pid) { continue; }

        path.truncate(prefix);
        path.push_str(pid);
        path.push_str("/stat");
        // Procfs generates a single bounded record. PIDs can vanish between listing and reading.
        let Ok(mut file) = File::open(path.as_str()) else { continue; };
        let Ok(size) = file.read(buffer) else { continue; };
        if size > STAT_LIMIT { continue; }
        let Some(record) = buffer.get(..size).and_then(|line| row(line, pid)) else { continue; };
        if count == LIMIT {
            out.push_str("TPE truncated\n");
            return Ok(());
        }
        record.append(out, pid)?;
        count += 1;
    }
    out.push_str("TPE\n");
    Ok(())
}

/// Append one full snapshot. Leave the caller's buffer intact on failure.
pub fn sample(out: &mut String, hz: u64, page_bytes: u64) -> Result<(), &'static str> {
    if hz == 0 || hz > 1_000_000 || page_bytes < 1024 || page_bytes > 1_048_576 || page_bytes % 1024 != 0 {
        return Err("Invalid Linux process clock frequency or page size");
    }
    let mut buffer = [0u8; STAT_LIMIT + 1];
    let size = File::open(format!("{PROC}/uptime")).map_err(|_| "Cannot open Linux uptime")?
        .read(&mut buffer).map_err(|_| "Cannot read Linux uptime")?;
    let elapsed = buffer.get(..size).and_then(|line| uptime(line)).ok_or("Invalid Linux uptime")?;
    let entries = read_dir(PROC).map_err(|_| "Cannot list Linux processes")?;
    let previous = out.len();
    let result = write!(out, "TP1 {elapsed} {hz} {page_bytes}\n")
        .map_err(|_| "Cannot format process counters")
        .and_then(|()| rows(entries, out, &mut buffer));
    if result.is_err() { out.truncate(previous); }
    result
}
