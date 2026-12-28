//! Cargo-only target bindings. Rattle cannot link frameworks or declare
//! extern statics. Keep the system's record definitions and constants here.
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {}
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {}

pub use libc::{
    _SC_PAGESIZE, HOST_VM_INFO64, HOST_VM_INFO64_COUNT, PROC_PIDTASKALLINFO,
    PROCESSOR_CPU_LOAD_INFO, RTLD_LAZY, RTLD_LOCAL, SIDL, SRUN, SSLEEP, SSTOP, SZOMB,
    proc_taskallinfo, vm_statistics64,
};
pub const APPLE_SILICON: bool = cfg!(target_arch = "aarch64");
pub const STATES: usize = libc::CPU_STATE_MAX as usize;
pub const IDLE: usize = libc::CPU_STATE_IDLE as usize;

#[allow(deprecated)]
pub fn task_self() -> u32 {
    // SAFETY: read the borrowed task right that libSystem initializes at startup.
    unsafe { libc::mach_task_self() }
}
