//! Native macOS counters. Grid samples use Mach and sysctl without listing PIDs.
use crate::counters::{Host, Process, Processes};
use std::mem::{offset_of, size_of};
use std::ptr;

const ROW_LIMIT: usize = 16_384;
const PID_CAPACITY: usize = 131_072;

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
pub fn host() -> Result<Host, &'static str> {
    // SAFETY: mach_host_self gives this task one send right, released below
    // on either result. mach_task_self returns a borrowed right.
    let port = unsafe { libc::mach_host_self() };
    if port == 0 {
        return Err("Cannot obtain macOS host port");
    }
    let sample = memory(port).and_then(|(memory_kib, available_kib)| {
        Ok(Host {
            memory_kib,
            available_kib,
            cores: core_times(port)?,
        })
    });
    // SAFETY: port is our send right. No borrowed data depends on it.
    unsafe { mach_port_deallocate(libc::mach_task_self(), port) };
    sample
}

fn memory(port: libc::host_t) -> Result<(u64, u64), &'static str> {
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
    if status != 0 || size != size_of::<u64>() || bytes < 1024 || page < 1024 {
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

    // Estimate used RAM from nonpurgeable app pages, wired pages and the
    // physical pages holding compressed data. File cache remains available.
    let app = vm.internal_page_count.saturating_sub(vm.purgeable_count);
    let used = u64::from(app) + u64::from(vm.wire_count) + u64::from(vm.compressor_page_count);
    let available = bytes.saturating_sub(used.saturating_mul(page as u64));
    Ok((bytes / 1024, available / 1024))
}

#[allow(deprecated)] // See host() for the Mach bindings.
fn core_times(port: libc::host_t) -> Result<Vec<(u64, u64)>, &'static str> {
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
    let width = libc::CPU_STATE_MAX as usize;
    let len = words as usize;
    let result = if processors > 0 && processors <= 1_048_576 && len == processors as usize * width
    {
        // SAFETY: the returned allocation holds exactly len initialized
        // words. The counters are unsigned even though the Mach API uses
        // integer_t as the transport type.
        let ticks = unsafe { std::slice::from_raw_parts(raw.cast::<u32>(), len) };
        let cores = ticks
            .chunks_exact(width)
            .map(|cpu| {
                let total = cpu.iter().copied().map(u64::from).sum();
                (total, u64::from(cpu[libc::CPU_STATE_IDLE as usize]))
            })
            .collect();
        Ok(cores)
    } else {
        Err("Invalid macOS CPU count")
    };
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

struct Timebase {
    numer: u32,
    denom: u32,
}

impl Timebase {
    #[allow(deprecated)] // See host() for the Mach bindings.
    fn read() -> Result<(Self, u64), &'static str> {
        let mut info = libc::mach_timebase_info_data_t { numer: 0, denom: 0 };
        // SAFETY: info is writable and mach_absolute_time takes no pointers.
        let status = unsafe { libc::mach_timebase_info(&mut info) };
        if status != libc::KERN_SUCCESS || info.denom == 0 || info.numer == 0 {
            return Err("Cannot read macOS timebase");
        }
        let base = Self {
            numer: info.numer,
            denom: info.denom,
        };
        // SAFETY: reading the monotonic uptime clock has no preconditions.
        let uptime_cs = base.micros(unsafe { libc::mach_absolute_time() }) / 10_000;
        Ok((base, uptime_cs))
    }

    fn micros(&self, ticks: u64) -> u64 {
        // libproc reports Mach ticks. They are nanoseconds on Intel, but
        // have a different scale on Apple Silicon. Widen before multiplying.
        let us = u128::from(ticks) * u128::from(self.numer) / (u128::from(self.denom) * 1000);
        us.min(u128::from(u64::MAX)) as u64
    }
}

fn process(pid: libc::pid_t, base: &Timebase) -> Option<Process> {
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
    if bsd.pbi_pid != pid as u32 {
        return None;
    }
    let mut name = bsd.pbi_name.map(|ch| ch as u8);
    if name[0] == 0 {
        name.fill(0);
        name[..bsd.pbi_comm.len()].copy_from_slice(&bsd.pbi_comm.map(|ch| ch as u8));
    }
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    let state = match bsd.pbi_status {
        libc::SIDL => 'I',
        libc::SRUN if task.pti_numrunning > 0 => 'R',
        libc::SRUN | libc::SSLEEP => 'S',
        libc::SSTOP => 'T',
        libc::SZOMB => 'Z',
        _ => 'U',
    };
    Some(Process {
        pid: bsd.pbi_pid,
        started_us: bsd
            .pbi_start_tvsec
            .checked_mul(1_000_000)?
            .checked_add(bsd.pbi_start_tvusec)?,
        cpu_us: base.micros(task.pti_total_user.checked_add(task.pti_total_system)?),
        rss_kib: task.pti_resident_size / 1024,
        threads: task.pti_threadnum.try_into().ok()?,
        state,
        name: String::from_utf8_lossy(&name[..end]).into_owned(),
    })
}

pub fn processes() -> Result<Processes, &'static str> {
    let (base, uptime_cs) = Timebase::read()?;
    // Enumerate more than the wire limit because some PIDs may be unreadable.
    // libproc accepts the buffer size in bytes and returns a count of PIDs.
    let mut pids: Vec<libc::pid_t> = vec![0; PID_CAPACITY];
    // SAFETY: each output slot is a writable pid_t. The capacity in bytes
    // is bounded well below c_int::MAX.
    let count = unsafe {
        libc::proc_listallpids(
            pids.as_mut_ptr().cast(),
            size_of_val(pids.as_slice()) as libc::c_int,
        )
    };
    if count <= 0 || count as usize > pids.len() {
        return Err("Cannot list macOS processes");
    }
    let mut truncated = count as usize == pids.len();
    let mut rows = Vec::with_capacity((count as usize).min(ROW_LIMIT));
    for pid in pids.into_iter().take(count as usize).filter(|&pid| pid > 0) {
        let Some(row) = process(pid, &base) else {
            continue;
        };
        if rows.len() == ROW_LIMIT {
            truncated = true;
            break;
        }
        rows.push(row);
    }
    Ok(Processes {
        uptime_cs,
        rows,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_tick_units_and_wide_products() {
        let intel = Timebase { numer: 1, denom: 1 };
        let silicon = Timebase {
            numer: 125,
            denom: 3,
        };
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
