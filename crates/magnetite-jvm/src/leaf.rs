// Critical downcalls must never call back into Java, so leaf calls mark their thread.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Marks the running thread as inside a leaf downcall until dropped.
pub(crate) struct Leaf;

impl Leaf {
    pub(crate) fn enter() -> Leaf {
        DEPTH.with(|d| d.set(d.get() + 1));
        Leaf
    }
}

impl Drop for Leaf {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// The upcall with the stack ready for it, or none inside a leaf downcall where calling Java would crash the JVM.
pub(crate) fn gate<F>(upcall: Option<F>) -> Option<F> {
    if DEPTH.with(Cell::get) == 0 {
        crate::stack::ready();
        return upcall;
    }
    static WARNED: AtomicBool = AtomicBool::new(false);
    if upcall.is_some() && !WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "an upcall was skipped inside a leaf downcall, which may not call Java\n{}",
            std::backtrace::Backtrace::force_capture()
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upcalls_are_gated_only_inside_a_leaf() {
        let f: Option<fn()> = Some(|| {});
        assert!(gate(f).is_some());
        {
            let _outer = Leaf::enter();
            let _inner = Leaf::enter();
            assert!(gate(f).is_none());
        }
        assert!(gate(f).is_some(), "the mark ends with the call");
    }
}
