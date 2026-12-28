//! Win32 calls, buffer sizes and owned handles. windows.rt interprets the readings.
use crate::windows::ProcessReading;
use std::cell::Cell;
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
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
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
pub use windows_sys::Win32::System::Power::PROCESSOR_POWER_INFORMATION as Power;
use windows_sys::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetActiveProcessorGroupCount,
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
pub use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION as Cpu;
use windows_sys::core::w;

pub fn processor_name() -> String {
    let mut name = [0u16; 256];
    let mut bytes = size_of_val(&name) as u32;
    // SAFETY: RegGetValueW reads a string into a fixed UTF-16 buffer. The
    // input length is in bytes and both key names are NUL-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            w!("ProcessorNameString"),
            RRF_RT_REG_SZ,
            null_mut(),
            name.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return String::new();
    }
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end])
}

pub fn processor_power() -> Option<Vec<Power>> {
    // SAFETY: ALL_PROCESSOR_GROUPS asks for the system-wide count.
    let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
    if !(1..=65_536).contains(&n) {
        return None;
    }
    let mut power = vec![Power::default(); n];
    // SAFETY: the information class takes no input and writes one Power
    // record per logical processor, bounded by the supplied size in bytes.
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            null(),
            0,
            power.as_mut_ptr().cast(),
            size_of_val(power.as_slice()) as u32,
        )
    };
    (status == 0).then_some(power)
}

struct Performance {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    primed: Cell<bool>,
}

impl Drop for Performance {
    fn drop(&mut self) {
        // SAFETY: we own the query and it closes every attached counter.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Performance {
    fn open() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: null selects the local, real-time source. The out pointer
        // is valid and ownership passes to the wrapper on success.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut perf = Self {
            query,
            counter: null_mut(),
            primed: Cell::new(false),
        };
        // SAFETY: the query is open. The English form works independently
        // of the current UI language and the API takes a UTF-16 C string.
        let status = unsafe {
            PdhAddEnglishCounterW(
                query,
                w!(r"\Processor Information(_Total)\% Processor Performance"),
                0,
                &mut perf.counter,
            )
        };
        (status == 0).then_some(perf)
    }

    fn sample(&self) -> Option<f64> {
        // pdh.h defines this flag, but windows-sys 0.61 omits it.
        const PDH_FMT_NOCAP100: u32 = 0x8000;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: the counter is owned by this open query. The selected
        // double member is read only after both API and data status checks.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                self.primed.set(false);
                return None;
            }
            if !self.primed.replace(true) {
                return None;
            }
            if PdhGetFormattedCounterValue(
                self.counter,
                PDH_FMT_DOUBLE | PDH_FMT_NOCAP100,
                null_mut(),
                &mut value,
            ) != 0
                || !matches!(value.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
            {
                return None;
            }
            Some(value.Anonymous.doubleValue)
        }
    }
}

pub fn performance_percent() -> Option<f64> {
    // Each collector runs on its own thread. Keep the query's previous
    // sample between requests rather than sleeping to obtain the first pair.
    thread_local! {
        static PERFORMANCE: Option<Performance> = Performance::open();
    }
    PERFORMANCE.with(|query| query.as_ref()?.sample())
}

// Each Windows processor group contains at most 64 logical processors.
// The ordinary query covers only the calling thread's group. The extended
// query takes a USHORT group index without changing the thread's affinity.
type QueryGroup =
    unsafe extern "system" fn(i32, *const c_void, u32, *mut c_void, u32, *mut u32) -> i32;

fn group_query() -> Option<QueryGroup> {
    // SAFETY: ntdll is loaded for the lifetime of every Windows process.
    // Both names are static NUL-terminated strings. The function pointer
    // uses the NT calling convention and the NtQuerySystemInformationEx ABI.
    unsafe {
        let module = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        if module.is_null() {
            return None;
        }
        let address = GetProcAddress(module, c"NtQuerySystemInformationEx".as_ptr().cast())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            QueryGroup,
        >(address))
    }
}

pub fn memory_bytes() -> Option<(u64, u64)> {
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the initialized structure carries its exact byte size.
    if unsafe { GlobalMemoryStatusEx(&mut memory) } == 0 {
        return None;
    }

    Some((memory.ullTotalPhys, memory.ullAvailPhys))
}

pub fn group_count() -> u16 {
    // SAFETY: no arguments or resource ownership.
    unsafe { GetActiveProcessorGroupCount() }
}

pub struct CpuQuery {
    extended: Option<QueryGroup>,
    records: [Cpu; 64],
}

impl CpuQuery {
    pub fn new(extended: bool) -> Option<Self> {
        Some(Self {
            extended: if extended { Some(group_query()?) } else { None },
            records: [Cpu::default(); 64],
        })
    }

    pub fn read(&mut self, group: u16) -> Option<&[Cpu]> {
        let mut bytes = 0;
        let class = SystemProcessorPerformanceInformation;
        let buffer = self.records.as_mut_ptr().cast();
        let capacity = size_of_val(&self.records) as u32;
        // SAFETY: the output is an aligned array with its byte capacity.
        // The group input and the length output stay alive across the call.
        let status = unsafe {
            if let Some(query) = self.extended {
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
        if status != 0 || bytes > capacity || count * size_of::<Cpu>() != bytes as usize {
            return None;
        }
        self.records.get(..count)
    }
}

pub fn uptime_ms() -> u64 {
    // SAFETY: GetTickCount64 takes no arguments.
    unsafe { GetTickCount64() }
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub fn read_process(pid: u32) -> Option<ProcessReading> {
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
        {
            return None;
        }
    }
    Some(ProcessReading {
        created: ticks(created),
        kernel: ticks(kernel),
        user: ticks(user),
        working_set: counters.WorkingSetSize as u64,
        active: status == STILL_ACTIVE as u32,
    })
}

pub struct Snapshot {
    handle: OwnedHandle,
    entry: PROCESSENTRY32W,
    first: bool,
}

impl Snapshot {
    pub fn open() -> Option<Self> {
        // SAFETY: process snapshots do not require a target PID. Success yields
        // one new CloseHandle-compatible handle, managed here by OwnedHandle.
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if raw == INVALID_HANDLE_VALUE {
            return None;
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Some(Self {
            handle,
            entry,
            first: true,
        })
    }

    pub fn next(&mut self) -> Result<Option<(u32, u32)>, ()> {
        // SAFETY: the snapshot stays open and entry is correctly sized.
        let ok = unsafe {
            if self.first {
                self.first = false;
                Process32FirstW(self.handle.as_raw_handle(), &mut self.entry)
            } else {
                Process32NextW(self.handle.as_raw_handle(), &mut self.entry)
            }
        };
        if ok != 0 {
            return Ok(Some((self.entry.th32ProcessID, self.entry.cntThreads)));
        }
        // SAFETY: read the thread's last error before another system call.
        if unsafe { GetLastError() } == ERROR_NO_MORE_FILES {
            Ok(None)
        } else {
            Err(())
        }
    }

    pub fn name(&self) -> String {
        let name = &self.entry.szExeFile;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::{cpu_ticks, host, processes};

    #[test]
    fn native_model_and_frequency_are_bounded() {
        let model = crate::windows::cpu_model();
        assert_eq!(model.trim(), model);
        assert!(!model.contains('\0'));
        for _ in 0..2 {
            if let Some(mhz) = crate::windows::frequency_mhz() {
                assert!((1..=100_000).contains(&mhz));
            }
        }
    }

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
