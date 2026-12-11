// Memory numbers for the memory command, from the system and from the bridge.

use crate::host::GameHost;
use magnetite_command::server::JavaMemory;
use magnetite_jvm::wire::WireReader;

/// Host call the bridge makes once a second with what the Java side holds.
pub(crate) const JAVA_MEMORY: i32 = 163;

/// Resident memory of the process and its peak in bytes, where the system tells.
pub(crate) fn process() -> (Option<u64>, Option<u64>) {
    os::process()
}

impl GameHost {
    /// Keeps the five longs of the Java memory report, negative ones counting as zero.
    pub(crate) fn java_memory_report(&self, r: &mut WireReader<'_>) -> Result<(), i32> {
        let mut next = || r.long().map(|v| v.max(0) as u64).ok_or(-1);
        let report = JavaMemory {
            heap_used: next()?,
            heap_committed: next()?,
            heap_max: next()?,
            non_heap: next()?,
            buffers: next()?,
        };
        *self.java_memory.lock() = Some(report);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod os {
    pub(super) fn process() -> (Option<u64>, Option<u64>) {
        let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
            return (None, None);
        };
        let kib = |key: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(key))
                .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
                .map(|k| k * 1024)
        };
        (kib("VmRSS:"), kib("VmHWM:"))
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;

    // PROCESS_MEMORY_COUNTERS.
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_non_paged_pool: usize,
        non_paged_pool: usize,
        page_file: usize,
        peak_page_file: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, size: u32)
        -> i32;
    }

    pub(super) fn process() -> (Option<u64>, Option<u64>) {
        let mut c = Counters {
            size: size_of::<Counters>() as u32,
            ..Counters::default()
        };
        // Safe because the pseudo handle names this process and the size matches the struct.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.size) } != 0;
        if ok {
            (Some(c.working_set as u64), Some(c.peak_working_set as u64))
        } else {
            (None, None)
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    pub(super) fn process() -> (Option<u64>, Option<u64>) {
        (None, None)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_process_reports_its_memory() {
        let (now, peak) = super::process();
        if cfg!(any(windows, target_os = "linux")) {
            let (now, peak) = (now.unwrap(), peak.unwrap());
            assert!(now > 1 << 20 && peak >= now, "{now} {peak}");
        }
    }
}
