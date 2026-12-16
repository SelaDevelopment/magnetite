// Slots of plugin inventories that every viewer and the plugin work on.

use magnetite_inventory::Menu;
use magnetite_protocol::types::ItemStack;
use parking_lot::{Mutex, ReentrantMutex};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

#[derive(Debug, Default)]
struct State {
    slots: Vec<ItemStack>,
    version: i64,
}

/// The slots of one inventory.
#[derive(Debug, Default)]
pub(crate) struct SharedSlots {
    /// Held while a viewer changes its menu.
    pub turn: ReentrantMutex<()>,
    state: Mutex<State>,
}

impl SharedSlots {
    fn of(slots: Vec<ItemStack>) -> Self {
        let version = 1;
        Self {
            turn: ReentrantMutex::new(()),
            state: Mutex::new(State { slots, version }),
        }
    }

    /// The version and the slots unless the caller has that version.
    pub fn read(&self, known: i64) -> (i64, Option<Vec<ItemStack>>) {
        let s = self.state.lock();
        let slots = (s.version != known).then(|| s.slots.clone());
        (s.version, slots)
    }

    /// Sets one slot and returns the new version.
    pub fn write(&self, slot: usize, stack: ItemStack) -> Option<i64> {
        let mut s = self.state.lock();
        *s.slots.get_mut(slot)? = stack;
        s.version += 1;
        Some(s.version)
    }
}

/// Every shared inventory by its key.
#[derive(Default)]
pub(crate) struct SharedMenus {
    next: AtomicI64,
    list: Mutex<HashMap<i64, Arc<SharedSlots>>>,
}

impl SharedMenus {
    /// Shares slots and returns their key.
    pub fn add(&self, slots: Vec<ItemStack>) -> i64 {
        let key = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.list
            .lock()
            .insert(key, Arc::new(SharedSlots::of(slots)));
        key
    }

    /// The slots of a key.
    pub fn get(&self, key: i64) -> Option<Arc<SharedSlots>> {
        self.list.lock().get(&key).cloned()
    }

    /// Forgets the slots of a key.
    pub fn remove(&self, key: i64) {
        self.list.lock().remove(&key);
    }
}

/// A menu that shows shared slots.
#[derive(Debug, Clone)]
pub(crate) struct Viewing {
    pub slots: Arc<SharedSlots>,
    // What the menu last took or gave.
    base: Vec<ItemStack>,
    seen: i64,
}

impl Viewing {
    /// Starts to view the slots through a menu.
    pub fn start(slots: Arc<SharedSlots>, menu: &mut Menu) -> Self {
        let (seen, now) = slots.read(0);
        let mut base = now.unwrap_or_default();
        base.resize(menu.own.len(), ItemStack::empty());
        menu.own.clone_from(&base);
        Self { slots, base, seen }
    }

    /// True when someone else changed a slot.
    pub fn stale(&self) -> bool {
        self.slots.state.lock().version != self.seen
    }

    /// Takes what others changed.
    pub fn pull(&mut self, menu: &mut Menu) {
        let (seen, now) = self.slots.read(self.seen);
        self.seen = seen;
        for (i, now) in now.into_iter().flatten().enumerate() {
            if self.base.get(i).is_some_and(|b| *b != now) {
                self.base[i].clone_from(&now);
                menu.put(i, now);
            }
        }
    }

    /// Gives what the viewer changed.
    pub fn push(&mut self, menu: &Menu) {
        let mut s = self.slots.state.lock();
        let before = s.version;
        for (i, (base, now)) in self.base.iter_mut().zip(&menu.own).enumerate() {
            if *base != *now
                && let Some(slot) = s.slots.get_mut(i)
            {
                slot.clone_from(now);
                base.clone_from(now);
                s.version += 1;
            }
        }
        // Changes others made meanwhile still have to come in.
        if before == self.seen {
            self.seen = s.version;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_inventory::Kind;
    use magnetite_text::Component;

    fn menu() -> Menu {
        magnetite_inventory::new_menu(1, Kind::Generic(1), Component::text("Shared"))
    }

    #[test]
    fn viewers_and_the_plugin_work_on_the_same_slots() {
        let all = SharedMenus::default();
        let mut given = vec![ItemStack::empty(); 9];
        given[0] = ItemStack::new(5, 3);
        let key = all.add(given);
        let slots = all.get(key).expect("shared");
        let (mut a, mut b) = (menu(), menu());
        let mut first = Viewing::start(slots.clone(), &mut a);
        let mut second = Viewing::start(slots.clone(), &mut b);
        assert_eq!(a.own[0], ItemStack::new(5, 3));

        // One viewer takes the stack and the other sees it gone.
        a.own[0] = ItemStack::empty();
        first.push(&a);
        assert!(second.stale() && !first.stale());
        second.pull(&mut b);
        assert!(b.own[0].is_empty());

        // A change of the plugin during a click stays.
        a.own[1] = ItemStack::new(7, 1);
        let version = slots.write(2, ItemStack::new(8, 1)).expect("in range");
        first.push(&a);
        assert!(first.stale(), "the plugin change still comes in");
        first.pull(&mut a);
        assert_eq!(a.own[2], ItemStack::new(8, 1));
        assert_eq!(slots.read(version + 1), (version + 1, None));
        assert_eq!(slots.write(9, ItemStack::empty()), None);
        all.remove(key);
        assert!(all.get(key).is_none());
    }
}
