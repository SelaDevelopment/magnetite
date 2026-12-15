// Room on the stack for Java on threads that Rust made.

use std::cell::Cell;
#[cfg(windows)]
use std::hint::black_box;

thread_local! {
    static READY: Cell<bool> = const { Cell::new(false) };
}

/// Prepares the stack of this thread for Java once.
pub(crate) fn ready() {
    if !READY.with(|r| r.replace(true)) {
        grow();
    }
}

// Touches every page of the stack in order, so it is fully grown before Java checks it for room.
#[cfg(windows)]
fn grow() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    // Pages at the end stay free for the overflow checks of Java and Windows.
    const SPARE: usize = 64 * 1024;
    let (mut low, mut high) = (0, 0);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    touch(low + SPARE);
}

#[cfg(not(windows))]
fn grow() {}

// Touches one page per call down to an address.
#[cfg(windows)]
#[inline(never)]
fn touch(until: usize) {
    let mut page = [0u8; 4096];
    if black_box(page.as_mut_ptr()) as usize > until + page.len() * 2 {
        touch(until);
    }
    black_box(&page);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    // Writes far below the stack pointer, where a Java method checks for room.
    #[inline(never)]
    fn probe_like_java() {
        let mark = 0u8;
        let at = (black_box(&raw const mark) as usize) - 8 * 4096;
        unsafe { std::ptr::write_volatile(at as *mut u8, 0) };
    }

    #[inline(never)]
    fn deep(calls: usize) -> usize {
        let page = black_box([1u8; 4096]);
        if calls == 0 {
            0
        } else {
            deep(calls - 1) + page[calls % 4096] as usize
        }
    }

    #[test]
    fn a_ready_thread_survives_the_stack_check_of_java() {
        let t = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
        let run = t.spawn(|| {
            ready();
            probe_like_java();
            deep(100)
        });
        assert_eq!(run.unwrap().join().unwrap(), 100);
    }
}
