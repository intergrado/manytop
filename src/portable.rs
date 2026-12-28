//! Baseline x86-64 entry for Linux machines without x86-64-v3.
//! tools/build supplies the same console and collector modules to both
//! compilers. Only argument handling, POSIX slice bindings and I/O differ.
mod app;
mod canvas;
mod cli;
mod collector;
mod delta;
mod demo;
mod feed;
mod host_stats;
mod input;
mod keys;
mod layout;
mod metrics;
mod plot;
mod process;
mod process_stats;
mod rates;
mod table;
mod tile;
mod ui;

mod os {
    // These are the C declarations behind the slice-based API of os.rt.
    unsafe extern "C" {
        pub safe fn rf_interactive() -> i32;
        pub safe fn rf_setup(interactive: i32) -> i32;
        pub safe fn rf_size(cols: &mut i32, rows: &mut i32);
        pub safe fn rf_now() -> u64;
        pub safe fn rf_clock() -> i32;
        pub safe fn rf_clock_ticks() -> i64;
        pub safe fn rf_page_bytes() -> i64;
        pub safe fn rf_stop(slot: usize);
        pub safe fn rf_request(slot: usize, command: u8) -> i32;
        fn gethostname(dst: *mut u8, size: usize) -> i32;
        #[link_name = "rf_start"]
        fn start(slot: usize, args: *const u8, size: usize) -> i32;
        #[link_name = "rf_read"]
        fn read(slot: usize, stream: i32, dst: *mut u8, size: usize) -> i32;
        #[link_name = "rf_wait"]
        fn wait(timeout: i32, dst: *mut u8, size: usize) -> i32;
    }

    pub fn hostname() -> Option<String> {
        let mut bytes = [0; 256];
        // SAFETY: the OS writes at most the length of this owned buffer.
        if unsafe { gethostname(bytes.as_mut_ptr(), bytes.len()) } != 0 {
            return None;
        }
        let end = bytes.iter().position(|&b| b == 0)?;
        std::str::from_utf8(&bytes[..end]).ok().map(str::to_owned)
    }

    pub fn rf_start(slot: usize, args: &[u8]) -> i32 {
        // SAFETY: start checks the supplied length and never retains the slice.
        unsafe { start(slot, args.as_ptr(), args.len()) }
    }

    pub fn rf_read(slot: usize, stream: i32, dst: &mut [u8]) -> i32 {
        // SAFETY: read writes at most dst.len() bytes during the borrow.
        unsafe { read(slot, stream, dst.as_mut_ptr(), dst.len()) }
    }

    pub fn rf_wait(timeout: i32, dst: &mut [u8]) -> i32 {
        // SAFETY: wait writes at most dst.len() bytes during the borrow.
        unsafe { wait(timeout, dst.as_mut_ptr(), dst.len()) }
    }
}

mod stdio {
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

/// # Safety
/// Called only by __wrap_main with the process's original argc and argv.
/// Static C startup does not initialize Rust's std::env::args_os.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rf_portable_main(
    argc: i32,
    argv: *const *const std::ffi::c_char,
) -> i32 {
    let mut args = Vec::new();
    for index in 1..argc {
        // SAFETY: argv[0..argc] are NUL-terminated strings supplied by libc.
        let arg = unsafe { std::ffi::CStr::from_ptr(*argv.add(index as usize)) };
        let Ok(value) = arg.to_str() else {
            eprintln!("rackfinch: arguments must be UTF-8");
            return 2;
        };
        args.push(value.to_owned());
    }
    app::entry(args) as i32
}
