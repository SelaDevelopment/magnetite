// Spawn limits counted around each player.

use super::CATEGORIES;
use magnetite_world::ChunkPos;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// Chunks of one cell of the player grid as a shift.
const CELL: i32 = 4;

/// A player of the world with the mobs around it.
pub(crate) struct Around {
    pub id: i32,
    pub chunk: ChunkPos,
    /// Chunks the world ticks around it.
    pub reach: i32,
    /// Its place and the squared distance chunks spawn mobs in. None for a player without spawns.
    pub spawns: Option<([f64; 2], f64)>,
    counts: [AtomicI32; CATEGORIES.len()],
    // Tries plugins refused lately.
    refused: [AtomicI32; CATEGORIES.len()],
}

impl Around {
    pub fn new(id: i32, chunk: ChunkPos, reach: i32) -> Self {
        Self {
            id,
            chunk,
            reach,
            spawns: None,
            counts: Default::default(),
            refused: Default::default(),
        }
    }

    fn near(&self, c: ChunkPos) -> bool {
        (c.x - self.chunk.x).abs() <= self.reach && (c.z - self.chunk.z).abs() <= self.reach
    }
}

/// The players of a world by place.
#[derive(Default)]
pub(crate) struct Caps {
    players: Vec<Around>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl Caps {
    /// Starts a tick. Counts start over or stay as they were.
    pub fn renew(&mut self, players: Vec<Around>, recount: bool) {
        let old = std::mem::replace(&mut self.players, players);
        let old: HashMap<i32, Around> = old.into_iter().map(|p| (p.id, p)).collect();
        self.cells.clear();
        for (i, p) in self.players.iter().enumerate() {
            if let Some(o) = old.get(&p.id) {
                for cat in 0..CATEGORIES.len() {
                    let refused = o.refused[cat].load(Relaxed) - 1;
                    p.refused[cat].store(refused.max(0), Relaxed);
                    if !recount {
                        p.counts[cat].store(o.counts[cat].load(Relaxed), Relaxed);
                    }
                }
            }
            let cells = |v: i32| (v - p.reach) >> CELL..=(v + p.reach) >> CELL;
            for x in cells(p.chunk.x) {
                for z in cells(p.chunk.z) {
                    self.cells.entry((x, z)).or_default().push(i as u32);
                }
            }
        }
    }

    // Players whose ticked chunks hold a chunk.
    fn near(&self, c: ChunkPos) -> impl Iterator<Item = &Around> {
        let cell = self.cells.get(&(c.x >> CELL, c.z >> CELL));
        cell.into_iter()
            .flatten()
            .map(|&i| &self.players[i as usize])
            .filter(move |p| p.near(c))
    }

    /// Counts a mob for every player around it.
    pub fn count(&self, c: ChunkPos, cat: usize) {
        for p in self.near(c) {
            p.counts[cat].fetch_add(1, Relaxed);
        }
    }

    /// Holds a category back for a while after a plugin refused a spawn.
    pub fn refuse(&self, c: ChunkPos, cat: usize) {
        for p in self.near(c) {
            p.refused[cat].fetch_add(1, Relaxed);
        }
    }

    /// How many more mobs of a category the players around a chunk allow.
    pub fn room(&self, c: ChunkPos, cat: usize, limit: i32) -> i32 {
        let mut room = None;
        for p in self.near(c) {
            let left = limit - p.counts[cat].load(Relaxed) - p.refused[cat].load(Relaxed);
            if left <= 0 {
                return 0;
            }
            room = Some(room.map_or(left, |r: i32| r.min(left)));
        }
        room.unwrap_or(0)
    }

    /// True when a player is close enough to the middle of a chunk for natural spawning.
    pub fn reaches(&self, c: ChunkPos) -> bool {
        let middle = |v: i32| f64::from(v * 16 + 8);
        self.near(c).any(|p| {
            p.spawns.is_some_and(|(at, range)| {
                let (dx, dz) = (middle(c.x) - at[0], middle(c.z) - at[1]);
                dx * dx + dz * dz < range
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: i32, x: i32, reach: i32) -> Around {
        let mut p = Around::new(id, ChunkPos::new(x, 0), reach);
        let at = [f64::from(x * 16 + 8), 8.0];
        p.spawns = Some((at, 128.0 * 128.0));
        p
    }

    #[test]
    fn the_fullest_player_around_a_chunk_decides() {
        let mut caps = Caps::default();
        caps.renew(vec![player(1, 0, 10), player(2, 15, 10)], true);
        let (left, both, right) = (
            ChunkPos::new(-5, 0),
            ChunkPos::new(8, 0),
            ChunkPos::new(20, 0),
        );
        for _ in 0..4 {
            caps.count(left, 1);
        }
        assert_eq!(caps.room(left, 1, 10), 6);
        assert_eq!(caps.room(both, 1, 10), 6);
        assert_eq!(caps.room(right, 1, 10), 10);
        assert_eq!(caps.room(left, 0, 70), 70, "another category");
        caps.count(both, 1);
        assert_eq!(caps.room(right, 1, 10), 9);
        assert_eq!(caps.room(ChunkPos::new(60, 0), 1, 10), 0, "nobody there");
    }

    #[test]
    fn counts_stay_until_they_start_over_and_refusals_fade() {
        let mut caps = Caps::default();
        let spot = ChunkPos::new(0, 0);
        caps.renew(vec![player(1, 0, 4)], true);
        caps.count(spot, 0);
        caps.refuse(spot, 0);
        caps.refuse(spot, 0);
        assert_eq!(caps.room(spot, 0, 10), 7);
        caps.renew(vec![player(1, 0, 4)], false);
        assert_eq!(caps.room(spot, 0, 10), 8);
        caps.renew(vec![player(1, 0, 4)], true);
        assert_eq!(caps.room(spot, 0, 10), 10);
    }

    #[test]
    fn mobs_spawn_in_a_circle_of_ticked_chunks() {
        let mut caps = Caps::default();
        caps.renew(vec![player(1, 0, 10)], true);
        assert!(caps.reaches(ChunkPos::new(7, 0)));
        assert!(!caps.reaches(ChunkPos::new(8, 0)));
        assert!(caps.reaches(ChunkPos::new(5, 5)));
        assert!(!caps.reaches(ChunkPos::new(6, 6)), "a corner");
        caps.renew(vec![player(1, 0, 3)], true);
        assert!(!caps.reaches(ChunkPos::new(4, 0)), "not ticked");
        caps.renew(vec![Around::new(1, ChunkPos::new(0, 0), 10)], true);
        assert!(!caps.reaches(ChunkPos::new(0, 0)), "nothing spawns");
    }
}
