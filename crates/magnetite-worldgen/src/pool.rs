// Per thread stash of big state buffers, so chunk generation does not hit the heap for each one.

use std::cell::RefCell;

const KEEP: usize = 10;

thread_local! {
    static STASH: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
}

/// An empty buffer with room for the given length, contents unspecified.
pub fn take(capacity: usize) -> Vec<u32> {
    let reused = STASH.with(|s| {
        let mut s = s.borrow_mut();
        let i = s.iter().position(|v| v.capacity() >= capacity)?;
        Some(s.swap_remove(i))
    });
    match reused {
        Some(mut v) => {
            v.clear();
            v
        }
        None => Vec::with_capacity(capacity),
    }
}

/// A buffer of the given length filled with zeros.
pub fn take_zeroed(len: usize) -> Vec<u32> {
    let mut v = take(len);
    v.resize(len, 0);
    v
}

/// Hands a buffer back for reuse on this thread.
pub fn recycle(v: Vec<u32>) {
    if v.capacity() < 4096 {
        return;
    }
    STASH.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() < KEEP {
            s.push(v);
        }
    });
}
