//! Read local Linux host counters and emit the same record as the remote probe.
pub const CORE_LIMIT: usize = 128;
const MAX_COUNTER: u64 = 9_007_199_254_740_991;
use std::fmt::Write;
use std::fs::File;
use std::io::Read;

const STAT_LIMIT: usize = 4 * 1024 * 1024;
const MEMINFO_LIMIT: usize = 64 * 1024;
const CPU_ERROR: &str = "Invalid /proc/stat counters";
const MEMORY_ERROR: &str = "Invalid /proc/meminfo counters";

fn fields(line: &str) -> impl Iterator<Item = &str> {
    // The remote probe's awk splits a line on spaces and tabs.
    line.split(|c| c == ' ' || c == '\t').filter(|field| !field.is_empty())
}

fn counter(field: &str) -> Option<u64> {
    if field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: u64 = field.parse().ok()?;
    if value > MAX_COUNTER { None } else { Some(value) }
}

fn memory_counters(memory: &str) -> Option<(u64, u64)> {
    let (mut total, mut available, mut free, mut buffers, mut cached, mut reclaimable, mut shared) =
        (None, None, None, None, None, None, None);
    for line in memory.split('\n') {
        let mut fields = fields(line);
        let slot = match fields.next() {
            Some("MemTotal:") => &mut total,
            Some("MemAvailable:") => &mut available,
            Some("MemFree:") => &mut free,
            Some("Buffers:") => &mut buffers,
            Some("Cached:") => &mut cached,
            Some("SReclaimable:") => &mut reclaimable,
            Some("Shmem:") => &mut shared,
            _ => continue,
        };
        let value = counter(fields.next()?)?;
        if slot.is_some() || fields.next() != Some("kB") || fields.next().is_some() {
            return None;
        }
        *slot = Some(value);
    }

    let total = total?;
    if total == 0 { return None; }
    let available = match available {
        Some(value) => value.min(total),
        None => {
            // Match awk's evaluation order and rounding if a sum exceeds 2^53.
            let free_cache = free? as f64 + buffers.unwrap_or(0) as f64 + cached.unwrap_or(0) as f64;
            let slab = reclaimable.unwrap_or(0) as f64 - shared.unwrap_or(0) as f64;
            let raw = free_cache + slab;
            let clamped = raw.max(0.0).min(total as f64);
            clamped as u64
        }
    };
    Some((total, available))
}

pub fn parse(stats: &str, memory: &str, out: &mut String) -> Result<(), &'static str> {
    if stats.len() > STAT_LIMIT { return Err(CPU_ERROR); }
    if memory.len() > MEMINFO_LIMIT { return Err(MEMORY_ERROR); }
    let (mem_total, available) = memory_counters(memory).ok_or(MEMORY_ERROR)?;
    let mut aggregate = None;
    let mut cpus = 0;
    let mut pairs = [(0u64, 0u64); CORE_LIMIT];

    for line in stats.split('\n') {
        let mut fields = fields(line);
        let Some(id) = fields.next().and_then(|label| label.strip_prefix("cpu")) else { continue; };
        if !id.bytes().all(|byte| byte.is_ascii_digit()) { continue; }

        let (mut total, mut idle) = (0, 0);
        // The first eight counters include steal. Guest time is already counted.
        for field in 0..8 {
            let value = fields.next().and_then(counter).ok_or(CPU_ERROR)?;
            // Both addends are bounded by MAX_COUNTER, and idle is a subset of total.
            total += value;
            if total > MAX_COUNTER { return Err(CPU_ERROR); }
            if field == 3 || field == 4 { idle += value; }
        }
        if id.is_empty() {
            if aggregate.is_some() { return Err(CPU_ERROR); }
            aggregate = Some((total, idle));
        } else {
            if let Some(pair) = pairs.get_mut(cpus) { *pair = (total, idle); }
            // The input byte limit also bounds the number of logical CPU lines.
            cpus += 1;
        }
    }

    let (total, idle) = aggregate.ok_or(CPU_ERROR)?;
    if cpus == 0 { return Err(CPU_ERROR); }
    let mut line = format!("TT1 {total} {idle} {mem_total} {available} {cpus}");
    for &(total, idle) in pairs.iter().take(cpus) {
        write!(&mut line, " {total} {idle}").map_err(|_| "Cannot format sampler record")?;
    }
    line.push('\n');
    out.push_str(&line);
    Ok(())
}

fn read(path: &str, limit: usize, error: &'static str) -> Result<String, &'static str> {
    let file = File::open(path).map_err(|_| error)?;
    let mut contents = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut contents).map_err(|_| error)?;
    if contents.len() > limit { return Err(error); }
    Ok(contents)
}

pub fn sample(out: &mut String) -> Result<(), &'static str> {
    let stats = read("/proc/stat", STAT_LIMIT, "Cannot read /proc/stat")?;
    let memory = read("/proc/meminfo", MEMINFO_LIMIT, "Cannot read /proc/meminfo")?;
    parse(&stats, &memory, out)
}
