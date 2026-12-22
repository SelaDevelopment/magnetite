// How long chunks stay loaded after the last player left them.

use crate::area::Near;
use magnetite_world::ChunkPos;
use std::collections::HashMap;

/// Ticks a chunk stays loaded after it left the range of every player.
const DELAY: u64 = 200;

/// Ticks a chunk stays loaded after a plugin loaded it.
const ASKED: u64 = 600;

/// Chunks of one world that wait for their unload.
#[derive(Default)]
pub(crate) struct Left {
    // The range of the players at the last check.
    near: Option<Near>,
    due: HashMap<ChunkPos, u64>,
    // Chunks a plugin loaded and the tick that lets them go.
    asked: HashMap<ChunkPos, u64>,
}

impl Left {
    /// The chunks to unload now out of all that nothing holds. Chunks no player was near go at once.
    pub fn due(&mut self, far: Vec<ChunkPos>, near: Near, tick: u64) -> Vec<ChunkPos> {
        self.asked.retain(|_, until| *until > tick);
        let before = self.near.replace(near);
        let mut old = std::mem::take(&mut self.due);
        let mut gone = Vec::new();
        for pos in far {
            let until = old.remove(&pos).or_else(|| {
                let left = before.as_ref().is_some_and(|n| n.near(pos));
                left.then_some(tick + DELAY)
            });
            let until = until.max(self.asked.get(&pos).copied());
            match until {
                Some(t) if t > tick => {
                    self.due.insert(pos, t);
                }
                _ => gone.push(pos),
            }
        }
        gone
    }

    /// Keeps a chunk a plugin loads for a while.
    pub fn ask(&mut self, at: ChunkPos, tick: u64) {
        self.asked.insert(at, tick + ASKED);
    }

    /// True while a plugin keeps some chunk.
    pub fn asks(&self) -> bool {
        !self.asked.is_empty()
    }

    /// True while a plugin keeps a chunk.
    pub fn asks_for(&self, at: ChunkPos) -> bool {
        self.asked.contains_key(&at)
    }

    /// Lets a chunk go that only a plugin kept.
    pub fn let_go(&mut self, at: ChunkPos) {
        if self
            .asked
            .remove(&at)
            .is_some_and(|t| self.due.get(&at) == Some(&t))
        {
            self.due.remove(&at);
        }
    }

    /// True while players keep a chunk or just left it.
    pub fn holds(&self, at: ChunkPos) -> bool {
        self.due.contains_key(&at) || self.near.as_ref().is_some_and(|n| n.near(at))
    }
}

#[cfg(test)]
#[path = "unloading_tests.rs"]
mod tests;
