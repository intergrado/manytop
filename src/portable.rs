//! Baseline x86-64 entry for Linux machines without x86-64-v3.
//! tools/build supplies the same console and collector modules to both
//! compilers. The static library receives argv directly from the C dispatcher.
const PROBE: &str = env!("PROBE");
include!("modules.rs");
mod linux_nvidia;
mod scripts;
use linux_sensors as sensor_api;

/// # Safety
/// Called only by __wrap_main with the process's original argc and argv.
/// Static C startup does not initialize Rust's std::env::args_os.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rf_portable_main(argc: i32, argv: *const *const std::ffi::c_char) -> i32 {
    let mut args = Vec::new();
    for index in 1..argc {
        // SAFETY: argv[0..argc] are NUL-terminated strings supplied by libc.
        let arg = unsafe { std::ffi::CStr::from_ptr(*argv.add(index as usize)) };
        let Ok(value) = arg.to_str() else {
            eprintln!("manytop: arguments must be UTF-8");
            return 2;
        };
        args.push(value.to_owned());
    }
    app::entry(args) as i32
}
