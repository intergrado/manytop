//! Optional, unprivileged IOReport sampling. The ABI is private, so resolve
//! it at runtime and return no measurement on unknown channel layouts.
use crate::macos::{self, Frequencies};
use std::cell::RefCell;
use std::ffi::{CStr, c_void};
use std::ptr::{self, null};

type Ref = *const c_void;
const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(obj: Ref);
    fn CFStringCreateWithCString(alloc: Ref, data: *const i8, encoding: u32) -> Ref;
    fn CFStringGetCString(s: Ref, dest: *mut i8, len: isize, encoding: u32) -> u8;
    fn CFDictionaryGetValue(d: Ref, k: Ref) -> Ref;
    fn CFGetTypeID(o: Ref) -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    fn CFDataGetTypeID() -> usize;
    fn CFDataGetLength(d: Ref) -> isize;
    fn CFDataGetBytePtr(d: Ref) -> *const u8;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IORegistryEntryFromPath(port: u32, path: *const i8) -> u32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Ref, alloc: Ref, options: u32) -> Ref;
    fn IOObjectRelease(entry: u32) -> i32;
}

struct Owned(Ref);
impl Owned {
    // SAFETY: object must be a new +1 CoreFoundation reference, or null.
    unsafe fn take(obj: Ref) -> Option<Self> {
        if obj.is_null() {
            return None;
        }
        Some(Self(obj))
    }
    fn string(value: &CStr) -> Option<Self> {
        // SAFETY: value is NUL terminated; CF creates an owned copy.
        unsafe { Self::take(CFStringCreateWithCString(null(), value.as_ptr(), UTF8)) }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: each constructor took exactly one owned reference.
        unsafe { CFRelease(self.0) }
    }
}

fn table(entry: u32, key: &CStr) -> Option<Vec<u64>> {
    let name = Owned::string(key)?;
    // SAFETY: entry and key are live through the call. Check type and
    // length before borrowing bytes from the returned owned property.
    unsafe {
        let data = Owned::take(IORegistryEntryCreateCFProperty(entry, name.0, null(), 0))?;
        if CFGetTypeID(data.0) != CFDataGetTypeID() {
            return None;
        }
        let len = CFDataGetLength(data.0);
        if !(8..=1024).contains(&len) || len % 8 != 0 {
            return None;
        }
        let p = CFDataGetBytePtr(data.0);
        if p.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(p, len as usize);
        let raw: Vec<u32> = bytes
            .chunks(8)
            .map(|row| u32::from_le_bytes([row[0], row[1], row[2], row[3]]))
            .collect();
        macos::table_khz(&raw)
    }
}

type CopyChannels = unsafe extern "C" fn(Ref, Ref, u64, u64, u64) -> Ref;
type Subscribe = unsafe extern "C" fn(Ref, Ref, *mut Ref, u64, Ref) -> Ref;
type Sample = unsafe extern "C" fn(Ref, Ref, Ref) -> Ref;
type ChannelName = unsafe extern "C" fn(Ref) -> Ref;
type StateCount = unsafe extern "C" fn(Ref) -> i32;
type StateName = unsafe extern "C" fn(Ref, i32) -> Ref;
type Number = unsafe extern "C" fn(Ref, i32) -> i64;

enum Cpu {
    Intel {
        khz: u64,
        value: Number,
    },
    Apple {
        efficiency: Vec<u64>,
        performance: Vec<u64>,
        count: StateCount,
        name: StateName,
        residency: Number,
    },
}

struct Monitor {
    subscription: Owned,
    channels: Owned,
    key: Owned,
    sample: Sample,
    channel_name: ChannelName,
    cpu: Cpu,
    previous: Option<Frequencies>,
    // Last field, so the CF objects above are dropped before dlclose.
    _library: Library,
}

struct Library(*mut c_void);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: this is our own dlopen handle.
        unsafe {
            libc::dlclose(self.0);
        }
    }
}

// IA32_ACNT tracks actual cycles; IA32_MCNT counts at the TSC rate
// while active. This reference is only used to scale their measured ratio.
fn reference_khz() -> Option<u64> {
    let mut hz = 0u64;
    let mut size = size_of_val(&hz);
    // SAFETY: read-only sysctl, writable 64-bit destination.
    let rc = unsafe {
        libc::sysctlbyname(
            c"machdep.tsc.frequency".as_ptr(),
            (&raw mut hz).cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && size == size_of_val(&hz) && hz > 0).then_some(hz / 1000)
}

impl Monitor {
    fn open() -> Option<Self> {
        // SAFETY: resolve only the named system library. Each function
        // pointer below has the respective IOReport ABI. The library stays
        // loaded for the entire lifetime of the monitor.
        unsafe {
            let lib = libc::dlopen(
                c"/usr/lib/libIOReport.dylib".as_ptr(),
                libc::RTLD_LOCAL | libc::RTLD_LAZY,
            );
            if lib.is_null() {
                return None;
            }
            let library = Library(lib);
            macro_rules! load {
                ($sym:literal,$ty:ty) => {{
                    let p = libc::dlsym(lib, $sym.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, $ty>(p)
                }};
            }
            let copy = load!(c"IOReportCopyChannelsInGroup", CopyChannels);
            let subscribe = load!(c"IOReportCreateSubscription", Subscribe);
            let sample = load!(c"IOReportCreateSamples", Sample);
            let channel_name = load!(c"IOReportChannelGetChannelName", ChannelName);
            let (cpu, group, subgroup) = if cfg!(target_arch = "aarch64") {
                let pmgr = IORegistryEntryFromPath(0, c"IODeviceTree:/arm-io/pmgr".as_ptr());
                if pmgr == 0 {
                    return None;
                }
                let efficiency = table(pmgr, c"voltage-states1-sram");
                let performance = table(pmgr, c"voltage-states5-sram");
                IOObjectRelease(pmgr);
                (
                    Cpu::Apple {
                        efficiency: efficiency?,
                        performance: performance?,
                        count: load!(c"IOReportStateGetCount", StateCount),
                        name: load!(c"IOReportStateGetNameForIndex", StateName),
                        residency: load!(c"IOReportStateGetResidency", Number),
                    },
                    c"CPU Stats",
                    c"CPU Core Performance States",
                )
            } else {
                (
                    Cpu::Intel {
                        khz: reference_khz()?,
                        value: load!(c"IOReportSimpleGetIntegerValue", Number),
                    },
                    c"pmtelemetry_cpu",
                    c"msr",
                )
            };
            let group = Owned::string(group)?;
            let subgroup = Owned::string(subgroup)?;
            let key = Owned::string(c"IOReportChannels")?;
            let channels = Owned::take(copy(group.0, subgroup.0, 0, 0, 0))?;
            let array = CFDictionaryGetValue(channels.0, key.0);
            if array.is_null()
                || CFGetTypeID(array) != CFArrayGetTypeID()
                || !(1..=4096).contains(&CFArrayGetCount(array))
            {
                return None;
            }
            let mut selected = null();
            let raw = subscribe(null(), channels.0, &mut selected, 0, null());
            let _selected = Owned::take(selected);
            let subscription = Owned::take(raw)?;
            Some(Self {
                subscription,
                channels,
                key,
                sample,
                channel_name,
                cpu,
                previous: None,
                _library: library,
            })
        }
    }

    fn read(&self) -> Option<Frequencies> {
        // SAFETY: channel and state name references are borrowed only while
        // the sample lives. Getters run on bound indices of this subgroup.
        unsafe {
            let sample = Owned::take((self.sample)(self.subscription.0, self.channels.0, null()))?;
            let array = CFDictionaryGetValue(sample.0, self.key.0);
            if array.is_null() || CFGetTypeID(array) != CFArrayGetTypeID() {
                return None;
            }
            let size = CFArrayGetCount(array);
            if !(1..=4096).contains(&size) {
                return None;
            }
            let mut counters = Vec::new();
            let mut intel = std::collections::BTreeMap::new();
            for index in 0..size {
                let ch = CFArrayGetValueAtIndex(array, index);
                if ch.is_null() {
                    return None;
                }
                let mut buf = [0; 128];
                let key = string((self.channel_name)(ch), &mut buf)?;
                match &self.cpu {
                    Cpu::Intel { khz, value } => {
                        let Some((kind, core)) = key.rsplit_once(' ') else {
                            continue;
                        };
                        if !matches!(kind, "MSR_IA32_ACNT" | "MSR_IA32_MCNT") {
                            continue;
                        }
                        let pair = intel
                            .entry(core.parse::<u32>().ok()?)
                            .or_insert((*khz, None, None));
                        let slot = if kind == "MSR_IA32_ACNT" {
                            &mut pair.1
                        } else {
                            &mut pair.2
                        };
                        if slot.replace(u64::try_from(value(ch, 0)).ok()?).is_some() {
                            return None;
                        }
                    }
                    Cpu::Apple {
                        efficiency,
                        performance,
                        count,
                        name,
                        residency,
                    } => {
                        let table = if key.starts_with("ECPU") {
                            efficiency
                        } else if key.starts_with("PCPU") {
                            performance
                        } else {
                            return None;
                        };
                        let n = count(ch);
                        if !(1..=132).contains(&n) {
                            return None;
                        }
                        let mut index = 0;
                        for i in 0..n {
                            let state = string(name(ch, i), &mut buf)?;
                            if macos::active_state(state, index)? {
                                let time = u64::try_from(residency(ch, i)).ok()?;
                                counters.push((*table.get(index)?, time, time));
                                index += 1;
                            }
                        }
                        if index != table.len() {
                            return None;
                        }
                    }
                }
            }
            for (khz, actual, reference) in intel.into_values() {
                counters.push((khz, actual?, reference?));
            }
            if counters.is_empty() {
                return None;
            }
            Some(counters)
        }
    }
}

// SAFETY: value is a borrowed CFStringRef or null.
unsafe fn string(value: Ref, buf: &mut [u8]) -> Option<&str> {
    if value.is_null()
        || unsafe { CFStringGetCString(value, buf.as_mut_ptr().cast(), buf.len() as isize, UTF8) }
            == 0
    {
        return None;
    }
    std::str::from_utf8(buf.split(|&v| v == 0).next()?).ok()
}

thread_local! {
    static MONITOR: RefCell<Option<Monitor>> = RefCell::new(Monitor::open());
}

pub fn sample_frequency() -> Option<u64> {
    MONITOR.with(|cell| {
        let mut state = cell.try_borrow_mut().ok()?;
        let monitor = state.as_mut()?;
        let next = monitor.read();
        let prior = std::mem::replace(&mut monitor.previous, next)?;
        macos::clock_delta(&prior, monitor.previous.as_ref()?)
    })
}
