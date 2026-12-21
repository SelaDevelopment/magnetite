// Entities that left the world while plugins still hold them.

use crate::game::GameEntity;
use crate::host::GameHost;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

// A plugin that never lets go does not fill the memory.
const MOST: usize = 4096;

/// What plugins hold of the entities.
#[derive(Default)]
pub(crate) struct Left {
    // Every entity a plugin got and still has.
    held: HashSet<i32>,
    // Those that left. One is missing while a change works on it.
    kept: HashMap<i32, Option<Arc<GameEntity>>>,
    order: VecDeque<i32>,
}

impl Left {
    /// Notes that a plugin got an entity.
    pub(crate) fn hold(&mut self, id: i32) {
        self.held.insert(id);
    }

    /// Keeps an entity that left when a plugin still holds it.
    pub(crate) fn keep(&mut self, mut e: GameEntity) {
        let id = e.id;
        if !self.held.contains(&id) {
            return;
        }
        e.removed = true;
        if self.kept.insert(id, Some(Arc::new(e))).is_none() {
            self.order.push_back(id);
        }
        while self.kept.len() > MOST {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            self.kept.remove(&old);
        }
    }

    /// Lets go of entities no plugin has any more.
    pub(crate) fn release(&mut self, ids: &[i32]) {
        let before = self.kept.len();
        for id in ids {
            self.held.remove(id);
            self.kept.remove(id);
        }
        if self.kept.len() < before {
            let kept = &self.kept;
            self.order.retain(|id| kept.contains_key(id));
        }
    }

    /// True for an entity that left and that a plugin still holds.
    pub(crate) fn has(&self, id: i32) -> bool {
        self.kept.contains_key(&id)
    }
}

impl GameHost {
    /// Reads an entity that left the world.
    pub(crate) fn with_left<R>(&self, id: i32, f: impl FnOnce(&GameEntity) -> R) -> Option<R> {
        let e = self.left.lock().kept.get(&id)?.clone()?;
        Some(f(&e))
    }

    /// Changes an entity that left the world.
    pub(crate) fn change_left<R>(
        &self,
        id: i32,
        change: impl FnOnce(&mut GameEntity) -> R,
    ) -> Option<R> {
        let mut e = self.left.lock().kept.get_mut(&id)?.take()?;
        // Readers on other threads are done in a moment.
        for _ in 0..1000 {
            if Arc::get_mut(&mut e).is_some() {
                break;
            }
            std::thread::yield_now();
        }
        let out = Arc::get_mut(&mut e).map(|e| magnetite_entity::apart(id, || change(e)));
        if let Some(place) = self.left.lock().kept.get_mut(&id) {
            *place = Some(e);
        }
        out
    }
}

#[cfg(test)]
#[path = "left_tests.rs"]
mod tests;
