// The entities behind the hit that runs on this thread.

use std::cell::RefCell;

/// Id, type key and position of an entity behind a hit.
pub type Dealer = (i32, &'static str, [f64; 3]);

thread_local! {
    static DEALERS: RefCell<Vec<Dealer>> = const { RefCell::new(Vec::new()) };
}

/// Runs a hit with the entities behind it known.
pub fn with_dealers<R>(known: Vec<Dealer>, hit: impl FnOnce() -> R) -> R {
    let before = DEALERS.replace(known);
    let out = hit();
    DEALERS.set(before);
    out
}

/// What is known about an entity behind the hit.
pub fn dealer(id: i32) -> Option<Dealer> {
    DEALERS.with_borrow(|d| d.iter().find(|d| d.0 == id).copied())
}
