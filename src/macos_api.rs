//! Darwin ABI bridge: obtain kernel records and release Mach resources.
use crate::macos::{self, Memory, Task};
use std::mem::{offset_of, size_of};
use std::ptr;

pub use libc::{SIDL, SRUN, SSLEEP, SSTOP, SZOMB};
pub const STATES: usize = libc::CPU_STATE_MAX as usize;
pub const IDLE: usize = libc::CPU_STATE_IDLE as usize;

type CoreTimes = Vec<(u64, u64)>;

unsafe extern "C" {
    // This send-right release function is missing from the libc bindings.
    fn mach_port_deallocate(
        task: libc::mach_port_t,
        name: libc::mach_port_t,
    ) -> libc::kern_return_t;
}

// libc marks some Mach declarations as moved to mach2. Use its existing ABI
// bindings here so the native sampler only needs libSystem.
#[allow(deprecated)]
pub fn host_counters() -> Result<(Memory, CoreTimes), &'static str> {
    // SAFETY: mach_host_self gives this task one send right, released below
    // on either result. mach_task_self returns a borrowed right.
    let port = unsafe { libc::mach_host_self() };
    if port == 0 {
        return Err("Cannot obtain macOS host port");
    }
    let sample = memory(port).and_then(|vm| Ok((vm, core_times(port)?)));
    // SAFETY: port is our send right. No borrowed data depends on it.
    unsafe { mach_port_deallocate(libc::mach_task_self(), port) };
    sample
}

fn memory(port: libc::host_t) -> Result<Memory, &'static str> {
    let mut bytes = 0u64;
    let mut size = size_of::<u64>();
    // SAFETY: read-only sysctl with the exact writable output size.
    let status = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut bytes).cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    // SAFETY: sysconf takes a constant and no pointers. Apple Silicon and
    // Intel Macs may use different page sizes.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if status != 0 || size != size_of::<u64>() {
        return Err("Cannot read macOS RAM or page size");
    }

    // SAFETY: the Mach structure contains integers. Zeroing also initializes
    // any trailing fields unknown to an older kernel.
    let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut words = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the count is the size of vm expressed in Mach integer words.
    let status = unsafe {
        libc::host_statistics64(port, libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut words)
    };
    let required = offset_of!(libc::vm_statistics64, internal_page_count) + size_of::<u32>();
    if status != libc::KERN_SUCCESS || words as usize * size_of::<libc::integer_t>() < required {
        return Err("Cannot read macOS virtual memory statistics");
    }

    Ok(Memory {
        bytes,
        page_bytes: page,
        internal: vm.internal_page_count,
        purgeable: vm.purgeable_count,
        wired: vm.wire_count,
        compressed: vm.compressor_page_count,
    })
}

#[allow(deprecated)] // See host_counters() for the Mach bindings.
fn core_times(port: libc::host_t) -> Result<CoreTimes, &'static str> {
    let (mut processors, mut words) = (0, 0);
    let mut raw = ptr::null_mut();
    // SAFETY: the kernel returns an out-of-line VM allocation, its length
    // in 32-bit words, and a logical processor count.
    let status = unsafe {
        libc::host_processor_info(
            port,
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut processors,
            &mut raw,
            &mut words,
        )
    };
    if status != libc::KERN_SUCCESS || raw.is_null() || words == 0 {
        return Err("Cannot read macOS CPU times");
    }
    // SAFETY: Mach returned a non-null VM allocation whose size it
    // provided in 32-bit words. Its CPU counters are unsigned even though
    // the transport type is integer_t. Borrow only until vm_deallocate.
    let len = words as usize;
    let ticks = unsafe { std::slice::from_raw_parts(raw.cast::<u32>(), len) };
    let result = macos::core_times(processors, ticks);
    // SAFETY: all counters were copied. Release the entire allocation,
    // including processors beyond the dashboard's visible core limit.
    unsafe {
        libc::vm_deallocate(
            libc::mach_task_self(),
            raw as usize,
            len * size_of::<libc::integer_t>(),
        )
    };
    result
}

#[allow(deprecated)] // See host_counters() for the Mach bindings.
pub fn clock() -> Result<(u32, u32, u64), &'static str> {
    let mut info = libc::mach_timebase_info_data_t { numer: 0, denom: 0 };
    // SAFETY: info is writable and mach_absolute_time takes no pointers.
    if unsafe { libc::mach_timebase_info(&mut info) } != libc::KERN_SUCCESS {
        return Err("Cannot read macOS timebase");
    }
    Ok((info.numer, info.denom, unsafe {
        libc::mach_absolute_time()
    }))
}

pub fn task(pid: i32) -> Option<Task> {
    // SAFETY: this record consists of integers and fixed-width character
    // buffers. Initialize the unused tails of short process names too.
    let mut info: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_taskallinfo>() as libc::c_int;
    // SAFETY: the flavor matches the exact size/type of the output buffer.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKALLINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if n != size {
        // Some PIDs are protected or exit between enumeration and sampling.
        return None;
    }
    let (bsd, task) = (info.pbsd, info.ptinfo);
    Some(Task {
        pid: bsd.pbi_pid,
        start_seconds: bsd.pbi_start_tvsec,
        start_micros: bsd.pbi_start_tvusec,
        user_ticks: task.pti_total_user,
        system_ticks: task.pti_total_system,
        resident_bytes: task.pti_resident_size,
        threads: task.pti_threadnum,
        running: task.pti_numrunning,
        status: bsd.pbi_status,
        name: bsd.pbi_name.map(|ch| ch as u8),
        command: bsd.pbi_comm.map(|ch| ch as u8),
    })
}

pub fn pids(ids: &mut [i32]) -> Result<usize, &'static str> {
    let bytes = libc::c_int::try_from(size_of_val(ids)).map_err(|_| "PID buffer too large")?;
    // SAFETY: ids is a writable pid_t array. libproc takes bytes and
    // returns a PID count, validated by the Rattle caller before slicing.
    let count = unsafe { libc::proc_listallpids(ids.as_mut_ptr().cast(), bytes) };
    if count <= 0 {
        return Err("Cannot list macOS processes");
    }
    Ok(count as usize)
}

#[path = "macos_frequency.rs"]
mod frequency;
pub use frequency::sample_frequency;

pub fn brand() -> String {
    let mut buffer = [0u8; 256];
    let mut size = buffer.len();
    // SAFETY: sysctl receives a writable buffer and its exact byte capacity.
    let result = unsafe {
        libc::sysctlbyname(
            c"machdep.cpu.brand_string".as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if result != 0 || size > buffer.len() {
        return String::new();
    }
    let bytes = &buffer[..size];
    let end = bytes.iter().position(|v| *v == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use crate::macos::{Timebase, host, processes};

    #[test]
    fn native_tick_units_and_wide_products() {
        let intel = Timebase::new(1, 1).unwrap();
        let silicon = Timebase::new(125, 3).unwrap();
        assert_eq!(intel.micros(1_000_000_000), 1_000_000);
        assert_eq!(silicon.micros(24_000_000), 1_000_000);
        assert_eq!(silicon.micros(u64::MAX), u64::MAX / 24);
    }

    #[test]
    fn live_host_and_current_process() {
        let sample = host().unwrap();
        assert!(sample.memory_kib > 0 && sample.available_kib <= sample.memory_kib);
        assert!(!sample.cores.is_empty());
        assert!(sample.cores.iter().all(|&(total, idle)| idle <= total));
        assert!(sample.cores.iter().any(|&(total, _)| total > 0));
        let snapshot = processes().unwrap();
        assert!(snapshot.uptime_cs > 0);
        let me = snapshot
            .rows
            .iter()
            .find(|p| p.pid == std::process::id())
            .unwrap();
        assert!(me.started_us > 0 && me.rss_kib > 0 && me.threads > 0);
        assert!(!me.name.is_empty());
    }
}
