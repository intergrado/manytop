//! Native entry for Linux, macOS and Windows. The x86-64 Linux distribution
//! additionally links the Rattle runtime via src/main.rt and src/portable.rs.
use std::process::ExitCode;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!("ManyTop supports Linux, macOS and Windows");

const PROBE: &str = concat!(
    include_str!("platform.sh"),
    include_str!("select.sh"),
    include_str!("processes.sh"),
    include_str!("probe.sh"),
);

include!(concat!(env!("OUT_DIR"), "/modules.rs"));
mod collector;
mod scripts;
mod stdio;

#[cfg(any(not(target_os = "linux"), test))]
mod counters;

#[cfg(target_os = "linux")]
mod host_stats;
#[cfg(target_os = "linux")]
mod process_stats;

#[cfg(target_os = "macos")]
#[path = "macos_stats.rs"]
mod platform;

#[cfg(windows)]
#[path = "windows_stats.rs"]
mod platform;

#[cfg(not(target_os = "linux"))]
mod host_stats {
    pub use crate::counters::CORE_LIMIT;
    pub fn sample(out: &mut String) -> Result<(), &'static str> {
        crate::counters::host_record(crate::platform::host()?, out)
    }
}

#[cfg(not(target_os = "linux"))]
mod process_stats {
    pub fn sample(out: &mut String, _: u64, _: u64) -> Result<(), &'static str> {
        crate::counters::process_records(crate::platform::processes()?, out)
    }
}

#[cfg(unix)]
#[path = "unix_terminal.rs"]
mod terminal;
#[cfg(windows)]
#[path = "windows_terminal.rs"]
mod terminal;

#[path = "runtime.rs"]
mod os;

fn main() -> ExitCode {
    let args = std::env::args_os()
        .skip(1)
        .map(|s| s.into_string())
        .collect();
    let Ok(args) = args else {
        eprintln!("manytop: arguments must be UTF-8");
        return ExitCode::from(2);
    };
    let code = app::entry(args);
    os::shutdown();
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_matches_manifest() {
        assert_eq!(
            crate::collector::VERSION,
            concat!("manytop ", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn counters_do_not_wrap_when_narrowed() {
        assert!(crate::metrics::decode(b"TT1 10 5 1024 512 4294967297 10 5").is_none());
        let mut reader = crate::process::Reader::new(true);
        let mut list = crate::process::List::new();
        for row in [
            b"TP1 100 100 1024".as_slice(),
            b"TPR 1 1 1 1 1 R alive",
            b"TPE",
            b"TP1 200 100 1024",
            b"TPK 4294967296 1",
            b"TPE",
        ] {
            reader.ingest(row, &mut list, 5);
        }
        assert_eq!(list.message, "Process counters unavailable");
    }
}
