// Memory numbers for the memory command.

use crate::host::GameHost;
use magnetite_command::server::JavaMemory;
use magnetite_jvm::wire::WireReader;

/// Host call the bridge makes once a second with what the Java side holds.
pub(crate) const JAVA_MEMORY: i32 = 163;

/// Resident memory of the process and its peak in bytes.
pub(crate) fn process() -> (Option<u64>, Option<u64>) {
    os::process()
}

/// Gives the memory this thread no longer uses back to the system.
#[cfg(feature = "mimalloc")]
pub(crate) fn give_back() {
    unsafe extern "C" {
        fn mi_collect(force: bool);
    }
    // Safe because the call only touches the heap of this thread and free memory.
    unsafe { mi_collect(true) }
}

/// The system allocator returns memory on its own.
#[cfg(not(feature = "mimalloc"))]
pub(crate) fn give_back() {}

/// Bytes a new process could take now.
pub(crate) fn free() -> Option<u64> {
    os::free()
}

impl GameHost {
    /// Keeps the five longs of the Java memory report.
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
    use std::path::{Path, PathBuf};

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

    // Containers and services may have less than the whole system.
    pub(super) fn free() -> Option<u64> {
        let system = std::fs::read_to_string("/proc/meminfo")
            .ok()?
            .lines()
            .find_map(|l| l.strip_prefix("MemAvailable:"))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse::<u64>()
            .ok()?
            * 1024;
        Some(
            groups()
                .iter()
                .filter_map(|g| left(g))
                .fold(system, u64::min),
        )
    }

    // The control groups of this process with every parent.
    fn groups() -> Vec<PathBuf> {
        let mut out = Vec::new();
        for line in std::fs::read_to_string("/proc/self/cgroup")
            .unwrap_or_default()
            .lines()
        {
            let mut parts = line.splitn(3, ':').skip(1);
            let (Some(kind), Some(path)) = (parts.next(), parts.next()) else {
                continue;
            };
            let root = match kind {
                "" => "/sys/fs/cgroup",
                k if k.split(',').any(|c| c == "memory") => "/sys/fs/cgroup/memory",
                _ => continue,
            };
            let inside = Path::new(root).join(path.trim_start_matches('/'));
            out.extend(
                inside
                    .ancestors()
                    .take_while(|p| p.starts_with(root))
                    .map(Path::to_path_buf),
            );
        }
        out
    }

    // Files a group only keeps cached can go at any time.
    pub(super) fn left(group: &Path) -> Option<u64> {
        let read = |name: &str| std::fs::read_to_string(group.join(name)).ok();
        let number = |name: &str| read(name)?.trim().parse::<u64>().ok();
        let limit = number("memory.max").or_else(|| number("memory.limit_in_bytes"))?;
        let used = number("memory.current").or_else(|| number("memory.usage_in_bytes"))?;
        let stat = read("memory.stat").unwrap_or_default();
        let cached = ["total_inactive_file ", "inactive_file "]
            .iter()
            .find_map(|key| stat.lines().find_map(|l| l.strip_prefix(key)))
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0);
        Some(limit.saturating_sub(used.saturating_sub(cached)))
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

    // MEMORYSTATUSEX.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        size: u32,
        load: u32,
        total: u64,
        free: u64,
        total_page_file: u64,
        free_page_file: u64,
        total_virtual: u64,
        free_virtual: u64,
        free_extended: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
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

    pub(super) fn free() -> Option<u64> {
        let mut s = Status {
            size: size_of::<Status>() as u32,
            ..Status::default()
        };
        // Safe because the size matches the struct.
        let ok = unsafe { GlobalMemoryStatusEx(&mut s) } != 0;
        ok.then(|| s.free.min(s.free_page_file))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    pub(super) fn process() -> (Option<u64>, Option<u64>) {
        (None, None)
    }

    pub(super) fn free() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_reports_free_memory() {
        if cfg!(any(windows, target_os = "linux")) {
            assert!(super::free().unwrap() > 1 << 20);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_control_group_limits_the_free_memory() {
        let dir = std::env::temp_dir().join(format!("magnetite-group-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("memory.max"), "max\n").unwrap();
        std::fs::write(dir.join("memory.current"), "700\n").unwrap();
        std::fs::write(dir.join("memory.stat"), "anon 1\ninactive_file 100\n").unwrap();
        assert_eq!(super::os::left(&dir), None);
        std::fs::write(dir.join("memory.max"), "1000\n").unwrap();
        assert_eq!(super::os::left(&dir), Some(400));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_process_reports_its_memory() {
        let (now, peak) = super::process();
        if cfg!(any(windows, target_os = "linux")) {
            let (now, peak) = (now.unwrap(), peak.unwrap());
            assert!(now > 1 << 20 && peak >= now, "{now} {peak}");
        }
    }
}
