// How many files and connections the process may hold open.

/// Raises the limit as far as the system lets this process and returns it.
pub(crate) fn raise() -> Option<usize> {
    os::raise()
}

/// Connections that may wait for a login while enough files stay free for the world and the players.
pub(crate) fn room_to_wait(wanted: usize, limit: Option<usize>) -> usize {
    limit.map_or(wanted, |limit| wanted.min(limit / 2).max(1))
}

#[cfg(target_os = "linux")]
mod os {
    use std::ffi::{c_int, c_ulong};

    const OPEN_FILES: c_int = 7;

    #[repr(C)]
    struct Limit {
        now: c_ulong,
        most: c_ulong,
    }

    unsafe extern "C" {
        fn getrlimit(what: c_int, limit: *mut Limit) -> c_int;
        fn setrlimit(what: c_int, limit: *const Limit) -> c_int;
    }

    pub(super) fn raise() -> Option<usize> {
        let mut limit = Limit { now: 0, most: 0 };
        // Safe because the call only fills the limit.
        if unsafe { getrlimit(OPEN_FILES, &mut limit) } != 0 {
            return None;
        }
        let raised = Limit {
            now: limit.most,
            most: limit.most,
        };
        // Safe because the call only reads the limit.
        let now = match unsafe { setrlimit(OPEN_FILES, &raised) } {
            0 => raised.now,
            _ => limit.now,
        };
        Some(usize::try_from(now).unwrap_or(usize::MAX))
    }
}

#[cfg(not(target_os = "linux"))]
mod os {
    pub(super) fn raise() -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_connections_leave_files_free() {
        assert_eq!(room_to_wait(1024, None), 1024);
        assert_eq!(room_to_wait(1024, Some(1024)), 512);
        assert_eq!(room_to_wait(1024, Some(1 << 20)), 1024);
        assert_eq!(room_to_wait(1024, Some(1)), 1);
        assert_eq!(raise().is_some(), cfg!(target_os = "linux"));
    }
}
