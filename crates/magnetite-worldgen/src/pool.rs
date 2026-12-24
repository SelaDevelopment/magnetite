// Per thread stash of big state buffers.

use std::cell::RefCell;

const KEEP: usize = 10;

thread_local! {
    static STASH: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
}

/// An empty buffer with room for the given length.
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

/// Frees every buffer this thread keeps for the next chunk.
pub fn forget() {
    STASH.with(|s| *s.borrow_mut() = Vec::new());
    crate::density::forget_spare();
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
