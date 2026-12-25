// Entities that left the world while plugins still hold them.

use crate::game::GameEntity;
use crate::host::GameHost;
use crate::world_access;
use magnetite_entity::Taken;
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
    kept: HashMap<i32, Option<Arc<Taken<GameEntity>>>>,
    order: VecDeque<i32>,
    // Those that game code may still work with until the next tick.
    resting: Vec<Arc<Taken<GameEntity>>>,
}

impl Left {
    /// Notes that a plugin got an entity.
    pub(crate) fn hold(&mut self, id: i32) {
        self.held.insert(id);
    }

    /// Keeps an entity that left when a plugin still holds it.
    pub(crate) fn keep(&mut self, mut e: Taken<GameEntity>) {
        let id = e.id;
        e.removed = true;
        if !self.held.contains(&id) {
            self.part(e);
            return;
        }
        if self.kept.insert(id, Some(Arc::new(e))).is_none() {
            self.order.push_back(id);
        }
        while self.kept.len() > MOST {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            self.resting.extend(self.kept.remove(&old).flatten());
        }
    }

    /// Drops an entity once no game code works with it any more.
    pub(crate) fn part(&mut self, e: Taken<GameEntity>) {
        if world_access::nested() {
            self.resting.push(Arc::new(e));
        }
    }

    /// Lets go of entities no plugin has any more.
    pub(crate) fn release(&mut self, ids: &[i32]) {
        let before = self.kept.len();
        for id in ids {
            self.held.remove(id);
            self.resting.extend(self.kept.remove(id).flatten());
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
    /// Drops the entities that waited for the end of the last tick.
    pub(crate) fn bury(&self) {
        let gone = std::mem::take(&mut self.left.lock().resting);
        drop(gone);
    }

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
        let mut left = self.left.lock();
        match left.kept.get_mut(&id) {
            Some(place) => *place = Some(e),
            None => left.resting.push(e),
        }
        out
    }
}

#[cfg(test)]
#[path = "left_tests.rs"]
mod tests;
