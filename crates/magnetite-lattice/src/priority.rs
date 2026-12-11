// Thread priority of the tick threads, like the vanilla Server thread.

/// Raises the calling thread like vanilla does its Server thread, Windows only.
pub fn raise_tick_thread() {
    if std::thread::available_parallelism().map_or(1, |n| n.get()) > 4 {
        os::raise();
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
    }

    // THREAD_PRIORITY_ABOVE_NORMAL, what the JVM uses for Java priority 8.
    const ABOVE_NORMAL: i32 = 1;

    pub(super) fn raise() {
        // Safe because the pseudo handle always names the calling thread.
        unsafe {
            SetThreadPriority(GetCurrentThread(), ABOVE_NORMAL);
        }
    }
}

#[cfg(not(windows))]
mod os {
    pub(super) fn raise() {}
}
