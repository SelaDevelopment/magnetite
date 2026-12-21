// Thread priority of the tick threads and of plugin network threads.

/// Raises the calling thread.
pub fn raise_tick_thread() {
    if std::thread::available_parallelism().map_or(1, |n| n.get()) > 4 {
        os::raise();
    }
}

/// Puts the calling thread below the tick. Windows raises the tick threads instead.
pub fn lower_thread() {
    os::lower();
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
    }

    // THREAD_PRIORITY_ABOVE_NORMAL.
    const ABOVE_NORMAL: i32 = 1;

    pub(super) fn raise() {
        // Safe because the pseudo handle always names the calling thread.
        unsafe {
            SetThreadPriority(GetCurrentThread(), ABOVE_NORMAL);
        }
    }

    pub(super) fn lower() {}
}

#[cfg(target_os = "linux")]
mod os {
    unsafe extern "C" {
        fn setpriority(which: i32, who: u32, priority: i32) -> i32;
    }

    // PRIO_PROCESS with id zero names the calling thread on Linux.
    const PRIO_PROCESS: i32 = 0;
    const LOWER: i32 = 5;

    // A thread needs special rights to go above normal.
    pub(super) fn raise() {}

    pub(super) fn lower() {
        // Safe because the call takes plain numbers.
        unsafe {
            setpriority(PRIO_PROCESS, 0, LOWER);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    pub(super) fn raise() {}

    pub(super) fn lower() {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_thread_can_go_below_the_tick() {
        std::thread::spawn(super::lower_thread).join().unwrap();
    }
}
