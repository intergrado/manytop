//! Convert native Windows and macOS readings to the same cumulative counters
//! used by the Linux collector. All rates are computed in the console.
use crate::rates::MAX_COUNTER;
use std::fmt::Write;

pub const CORE_LIMIT: usize = 128;
const ROW_LIMIT: usize = 16_384;
const INVALID: &str = "Invalid native counters";

pub struct Host {
    pub memory_kib: u64,
    pub available_kib: u64,
    pub cores: Vec<(u64, u64)>,
}

pub struct Processes {
    pub uptime_cs: u64,
    pub rows: Vec<Process>,
    pub truncated: bool,
}

pub struct Process {
    pub pid: u32,
    pub started_us: u64,
    pub cpu_us: u64,
    pub rss_kib: u64,
    pub threads: u32,
    pub state: char,
    pub name: String,
}

pub fn host_record(host: Host, out: &mut String) -> Result<(), &'static str> {
    let n = host.cores.len();
    if !(1..=1_048_576).contains(&n)
        || !(1..=MAX_COUNTER).contains(&host.memory_kib)
        || host.available_kib > host.memory_kib
    {
        return Err(INVALID);
    }
    let (mut total, mut idle) = (0, 0);
    for &(ticks, inactive) in &host.cores {
        if inactive > ticks || ticks > MAX_COUNTER - total {
            return Err(INVALID);
        }
        total += ticks;
        idle += inactive;
    }
    write!(
        out,
        "TT1 {total} {idle} {} {} {n}",
        host.memory_kib, host.available_kib
    )
    .map_err(|_| INVALID)?;
    for (ticks, inactive) in host.cores.into_iter().take(CORE_LIMIT) {
        write!(out, " {ticks} {inactive}").map_err(|_| INVALID)?;
    }
    out.push('\n');
    Ok(())
}

pub fn process_records(mut sample: Processes, out: &mut String) -> Result<(), &'static str> {
    if sample.uptime_cs > MAX_COUNTER {
        return Err(INVALID);
    }
    // One tick per microsecond, one memory unit per KiB. These are wire
    // units, independent of the OS page size and processor clock.
    writeln!(out, "TP1 {} 1000000 1024", sample.uptime_cs).map_err(|_| INVALID)?;
    sample.rows.sort_unstable_by_key(|r| r.pid);
    let mut previous = 0;
    let mut count = 0;
    for row in sample.rows {
        if row.pid <= previous
            || row.pid > 9_999_999
            || row.threads > 9_999_999
            || !row.state.is_ascii_alphabetic()
            || row.started_us > MAX_COUNTER
            || row.cpu_us > MAX_COUNTER
            || row.rss_kib > MAX_COUNTER
        {
            continue;
        }
        if count == ROW_LIMIT {
            sample.truncated = true;
            break;
        }
        previous = row.pid;
        count += 1;
        write!(
            out,
            "TPR {} {} {} {} {} {} ",
            row.pid, row.started_us, row.cpu_us, row.rss_kib, row.threads, row.state
        )
        .map_err(|_| INVALID)?;
        if row.name.is_empty() {
            out.push('_');
        }
        for b in row.name.bytes().take(64) {
            out.push(if b.is_ascii_graphic() { b as char } else { '_' });
        }
        out.push('\n');
    }
    out.push_str(if sample.truncated {
        "TPE truncated\n"
    } else {
        "TPE\n"
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{List, Reader};

    #[test]
    fn aggregates_every_core_but_limits_the_strip() {
        let mut out = String::new();
        let host = Host {
            memory_kib: 1024,
            available_kib: 512,
            cores: vec![(42, 32); 136],
        };
        host_record(host, &mut out).unwrap();
        assert!(out.starts_with("TT1 5712 4352 1024 512 136 "));
        assert_eq!(out.split_whitespace().count(), 6 + 2 * CORE_LIMIT);
        assert!(crate::metrics::decode(out.as_bytes()).is_some());
        let invalid = Host {
            memory_kib: 1024,
            available_kib: 1,
            cores: vec![(MAX_COUNTER, 1), (2, 1)],
        };
        assert!(host_record(invalid, &mut out).is_err());
    }

    #[test]
    fn real_wire_reader_computes_cpu_and_sanitizes_names() {
        let mut reader = Reader::new(true);
        let mut list = List::new();
        for i in 0..2 {
            let row = Process {
                pid: 7,
                started_us: 1,
                cpu_us: 1_750_000 * i,
                rss_kib: 4096,
                threads: 2,
                state: 'A',
                name: "test app\n\x1b".into(),
            };
            let mut out = String::new();
            process_records(
                Processes {
                    uptime_cs: 200 + 100 * i,
                    rows: vec![row],
                    truncated: false,
                },
                &mut out,
            )
            .unwrap();
            for line in out.lines() {
                reader.ingest(line.as_bytes(), &mut list, i);
            }
        }
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].name, "test_app__");
        assert_eq!(list.rows[0].cpu, Some(1750));
        assert_eq!(list.rows[0].rss_kib, 4096);
    }
}
