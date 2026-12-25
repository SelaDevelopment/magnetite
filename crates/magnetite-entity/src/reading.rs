use std::cell::RefCell;
use std::marker::PhantomData;

/// Most named files open inside each other.
const MOST: usize = 32;

thread_local! {
    static OPEN: RefCell<Vec<(&'static str, String)>> = const { RefCell::new(Vec::new()) };
}

/// A named data file that is in use until this drops.
pub struct Reading(PhantomData<*const ()>);

impl Reading {
    /// Opens a file or gives none when it is already open.
    pub fn of(kind: &'static str, id: &str) -> Option<Self> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        OPEN.with_borrow_mut(|open| {
            if open.len() >= MOST || open.iter().any(|o| o.0 == kind && o.1 == id) {
                return None;
            }
            open.push((kind, id.to_owned()));
            Some(Self(PhantomData))
        })
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        OPEN.with_borrow_mut(Vec::pop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_file_opens_again_only_after_it_closed() {
        let first = Reading::of("predicate", "a");
        assert!(first.is_some());
        assert!(Reading::of("predicate", "minecraft:a").is_none());
        assert!(Reading::of("loot_table", "a").is_some());
        assert!(Reading::of("predicate", "x:a").is_some());
        drop(first);
        assert!(Reading::of("predicate", "a").is_some());
    }
}
