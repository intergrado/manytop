//! Baseline x86-64 entry for older Linux hosts. Only this small adapter is
//! rustc-specific. The collector, both samplers and deltas share their source
//! with the Rattle build.
mod collector;
#[path = "delta.rt"]
mod delta;
mod host_stats;
mod process_stats;

mod os {
    // All three functions are argument-free, side-effect-free C queries in
    // posix.c. Their return types are int and int64_t respectively.
    unsafe extern "C" {
        pub safe fn rf_interactive() -> i32;
        pub safe fn rf_clock_ticks() -> i64;
        pub safe fn rf_page_bytes() -> i64;
    }
}

mod collector_io {
    use std::io::{self, Read, Write};

    pub fn read(_: u32, buf: &mut [u8]) -> io::Result<usize> {
        io::stdin().read(buf)
    }

    pub fn write_all(_: u32, bytes: &[u8]) -> io::Result<()> {
        let mut output = io::stdout().lock();
        output.write_all(bytes)?;
        output.flush()
    }
}

// This symbol is the only public entry from the C startup dispatcher.
#[unsafe(no_mangle)]
pub extern "C" fn rf_portable_main() -> i32 {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let option = args.next();
    match command.as_deref().and_then(|v| v.to_str()) {
        Some("--version" | "-V") if option.is_none() => {
            println!("{}", collector::VERSION);
            0
        }
        Some("--collector") => {
            let flag = option.as_deref().map(|s| s.to_string_lossy());
            if let Some(mode) = collector::mode(flag.as_deref()).filter(|_| args.next().is_none()) {
                return collector::run(mode) as i32;
            }
            eprintln!("{}", collector::USAGE);
            2
        }
        Some("--help" | "-h") => {
            println!("Collector-only mode on this CPU.\n\n{}", collector::HELP);
            0
        }
        _ => {
            eprintln!("rackfinch: this CPU supports --collector. The console requires x86-64-v3.");
            126
        }
    }
}
