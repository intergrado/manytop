//! Native Windows counters. No performance counter localization, WMI or shells.
use crate::counters::{Host, Process, Processes};
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Win32::Foundation::{
    ERROR_NO_MORE_FILES, FILETIME, GetLastError, INVALID_HANDLE_VALUE, STILL_ACTIVE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading::{
    GetActiveProcessorGroupCount, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION as Cpu;

const CPU_ERROR: &str = "Cannot read Windows processor counters";
const PROCESS_ERROR: &str = "Cannot enumerate Windows processes";
const PROCESS_LIMIT: usize = 16_384;

// Each Windows processor group contains at most 64 logical processors.
// The ordinary query covers only the calling thread's group. The extended
// query takes a USHORT group index without changing the thread's affinity.
type QueryGroup =
    unsafe extern "system" fn(i32, *const c_void, u32, *mut c_void, u32, *mut u32) -> i32;

fn group_query() -> Result<QueryGroup, &'static str> {
    // SAFETY: ntdll is loaded for the lifetime of every Windows process.
    // Both names are static NUL-terminated strings. The function pointer
    // uses the NT calling convention and the NtQuerySystemInformationEx ABI.
    unsafe {
        let module = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        if module.is_null() {
            return Err(CPU_ERROR);
        }
        let address = GetProcAddress(module, c"NtQuerySystemInformationEx".as_ptr().cast())
            .ok_or(CPU_ERROR)?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            QueryGroup,
        >(address))
    }
}

fn cpu_ticks(cpu: &Cpu) -> Result<(u64, u64), &'static str> {
    // Windows includes idle time in KernelTime. Scale 100 ns units to ms
    // before summing cores so long uptimes fit the protocol's 53-bit limit.
    let kernel = u64::try_from(cpu.KernelTime).map_err(|_| CPU_ERROR)?;
    let user = u64::try_from(cpu.UserTime).map_err(|_| CPU_ERROR)?;
    let idle = u64::try_from(cpu.IdleTime).map_err(|_| CPU_ERROR)?;
    let total = kernel + user; // Both inputs were non-negative i64s.
    if idle > total {
        return Err(CPU_ERROR);
    }
    Ok((total / 10_000, idle / 10_000))
}

pub fn host() -> Result<Host, &'static str> {
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the initialized structure carries its exact byte size.
    if unsafe { GlobalMemoryStatusEx(&mut memory) } == 0 {
        return Err("Cannot read Windows memory counters");
    }

    // SAFETY: no arguments or resource ownership.
    let groups = unsafe { GetActiveProcessorGroupCount() };
    if groups == 0 {
        return Err(CPU_ERROR);
    }
    let extended = (groups > 1).then(group_query).transpose()?;
    let mut cores = Vec::new();
    let mut records = [Cpu::default(); 64];
    for group in 0..groups {
        let mut bytes = 0;
        let class = SystemProcessorPerformanceInformation;
        let buffer = records.as_mut_ptr().cast();
        let capacity = size_of_val(&records) as u32;
        // SAFETY: the output is an aligned array with its byte capacity.
        // The group input and the length output stay alive across the call.
        let status = unsafe {
            if let Some(query) = extended {
                query(
                    class,
                    (&raw const group).cast(),
                    size_of::<u16>() as u32,
                    buffer,
                    capacity,
                    &mut bytes,
                )
            } else {
                NtQuerySystemInformation(class, buffer, capacity, &mut bytes)
            }
        };
        let count = bytes as usize / size_of::<Cpu>();
        if status != 0
            || count == 0
            || bytes > capacity
            || count * size_of::<Cpu>() != bytes as usize
        {
            return Err(CPU_ERROR);
        }
        for cpu in records.iter().take(count) {
            cores.push(cpu_ticks(cpu)?);
        }
    }
    Ok(Host {
        memory_kib: memory.ullTotalPhys / 1024,
        available_kib: memory.ullAvailPhys / 1024,
        cores,
    })
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn process(entry: &PROCESSENTRY32W) -> Option<Process> {
    let pid = entry.th32ProcessID;
    if pid == 0 || entry.cntThreads == 0 {
        return None;
    }
    // SAFETY: only request read-only process metadata. The non-inheritable
    // handle, if returned, belongs to us and must be closed exactly once.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let mut status = 0;
    // SAFETY: all outputs are correctly sized local buffers. Use the same
    // live handle throughout so PID recycling cannot mix two sets of times.
    unsafe {
        let h = handle.as_raw_handle();
        if GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user) == 0
            || K32GetProcessMemoryInfo(
                h,
                &mut counters,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ) == 0
            || GetExitCodeProcess(h, &mut status) == 0
            || status != STILL_ACTIVE as u32
        {
            return None;
        }
    }
    let name = entry.szExeFile.split(|&unit| unit == 0).next()?;
    // Creation FILETIME counts from 1601. Convert to Unix microseconds to
    // preserve PID identity within the protocol's maximum counter value.
    let started_us = ticks(created).checked_sub(116_444_736_000_000_000)? / 10;
    Some(Process {
        pid,
        started_us,
        cpu_us: ticks(kernel).checked_add(ticks(user))? / 10,
        rss_kib: (counters.WorkingSetSize / 1024) as u64,
        threads: entry.cntThreads,
        state: 'A', // Active. Windows schedules individual threads.
        name: String::from_utf16_lossy(name),
    })
}

pub fn processes() -> Result<Processes, &'static str> {
    // SAFETY: process snapshots do not require a target PID. Success yields
    // one new CloseHandle-compatible handle, managed here by OwnedHandle.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(PROCESS_ERROR);
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut result = Processes {
        // SAFETY: GetTickCount64 takes no arguments and returns milliseconds.
        uptime_cs: unsafe { GetTickCount64() } / 10,
        rows: Vec::new(),
        truncated: false,
    };
    // SAFETY: the snapshot stays open and entry is a correctly sized buffer.
    let mut ok = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while ok != 0 {
        // Protected and short-lived processes can be unreadable by this user.
        if let Some(row) = process(&entry) {
            if result.rows.len() == PROCESS_LIMIT {
                result.truncated = true;
                return Ok(result);
            }
            result.rows.push(row);
        }
        // SAFETY: same handle and structure as Process32FirstW.
        ok = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    // SAFETY: read the calling thread's last error before closing the handle.
    if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
        return Err(PROCESS_ERROR);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};

    #[test]
    fn idle_is_part_of_kernel_time() {
        let mut cpu = Cpu {
            IdleTime: 30_000,
            KernelTime: 40_000,
            UserTime: 20_000,
            ..Default::default()
        };
        assert_eq!(cpu_ticks(&cpu), Ok((6, 3)));
        cpu.IdleTime = -1;
        assert!(cpu_ticks(&cpu).is_err());
    }

    #[test]
    fn native_host_and_current_process() {
        let counters = host().unwrap();
        // SAFETY: ALL_PROCESSOR_GROUPS asks for the system-wide count.
        let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        assert_eq!(counters.cores.len(), count as usize);
        assert!(counters.memory_kib > 0 && counters.available_kib <= counters.memory_kib);
        assert!(counters.cores.iter().all(|&(total, idle)| total >= idle));

        let current = || {
            let list = processes().unwrap();
            list.rows
                .into_iter()
                .find(|r| r.pid == std::process::id())
                .unwrap()
        };
        let first = current();
        let second = current();
        assert_eq!(first.started_us, second.started_us);
        assert!(first.started_us > 0 && first.started_us < (1 << 53));
        assert!(second.cpu_us >= first.cpu_us);
        assert!(first.rss_kib > 0 && first.threads > 0 && !first.name.is_empty());
    }
}
