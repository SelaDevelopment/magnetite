// Spawn limits counted around each player.

use super::{CATEGORIES, chunk_key};
use magnetite_entity::IdBuild;
use magnetite_world::ChunkPos;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// Chunks of one cell of the player grid as a shift.
const CELL: i32 = 4;

/// A number for every category.
pub(crate) type PerCategory = [i32; CATEGORIES.len()];

/// A player that counts for the limits.
pub(crate) struct Around {
    pub id: i32,
    pub chunk: ChunkPos,
    /// Chunks the world ticks around it.
    pub reach: i32,
    /// Its place and the squared distance chunks spawn mobs in. None for a player without spawns.
    pub spawns: Option<([f64; 2], f64)>,
}

impl Around {
    pub fn new(id: i32, chunk: ChunkPos, reach: i32) -> Self {
        Self {
            id,
            chunk,
            reach,
            spawns: None,
        }
    }
}

/// Players of one chunk with the same reach. All have the same mobs around them.
#[derive(Default)]
struct Group {
    counts: [AtomicI32; CATEGORIES.len()],
    // Most tries plugins refused a member before this tick.
    held: PerCategory,
    // Tries plugins refused in this tick.
    refused: [AtomicI32; CATEGORIES.len()],
    spawns: Vec<([f64; 2], f64)>,
}

/// The chunks around a group.
#[derive(Clone, Copy)]
struct Area {
    middle: ChunkPos,
    reach: i32,
    group: u32,
}

impl Area {
    fn holds(&self, c: ChunkPos) -> bool {
        (c.x - self.middle.x).abs() <= self.reach && (c.z - self.middle.z).abs() <= self.reach
    }
}

/// The players of a world by place.
#[derive(Default)]
pub(crate) struct Caps {
    groups: Vec<Group>,
    cells: HashMap<u64, Vec<Area>, IdBuild>,
    // Group and refused tries of every player.
    players: HashMap<i32, (u32, PerCategory), IdBuild>,
    // Counted mobs of every chunk.
    mobs: HashMap<u64, (ChunkPos, PerCategory), IdBuild>,
    // Mobs of this tick.
    fresh: Mutex<Vec<(ChunkPos, usize)>>,
}

fn cell_of(c: ChunkPos) -> u64 {
    chunk_key(c.x >> CELL, c.z >> CELL)
}

impl Caps {
    /// Starts a tick with every mob that counts. Without them the last count goes on.
    pub fn renew(&mut self, players: &[Around], mobs: Option<&[(ChunkPos, usize)]>) {
        let fresh = std::mem::take(self.fresh.get_mut());
        if mobs.is_some() {
            self.mobs.clear();
        }
        for &(c, cat) in mobs.unwrap_or(&fresh) {
            let slot = self.mobs.entry(chunk_key(c.x, c.z));
            slot.or_insert((c, Default::default())).1[cat] += 1;
        }
        let old = std::mem::take(&mut self.players);
        let before = std::mem::take(&mut self.groups);
        self.cells.clear();
        let mut known: HashMap<(i32, i32, i32), u32> = HashMap::new();
        for p in players {
            let key = (p.chunk.x, p.chunk.z, p.reach);
            let group = *known.entry(key).or_insert_with(|| {
                self.groups.push(Group::default());
                let group = self.groups.len() as u32 - 1;
                self.cover(Area {
                    middle: p.chunk,
                    reach: p.reach,
                    group,
                });
                group
            });
            let mut held = PerCategory::default();
            if let Some((g, had)) = old.get(&p.id) {
                let last = &before[*g as usize].refused;
                for (cat, h) in held.iter_mut().enumerate() {
                    *h = (had[cat] + last[cat].load(Relaxed) - 1).max(0);
                }
            }
            let g = &mut self.groups[group as usize];
            for (most, h) in g.held.iter_mut().zip(held) {
                *most = h.max(*most);
            }
            g.spawns.extend(p.spawns);
            self.players.insert(p.id, (group, held));
        }
        let mut groups = std::mem::take(&mut self.groups);
        for (c, counts) in self.mobs.values() {
            for a in self.near(*c) {
                let g = &mut groups[a.group as usize];
                for (all, n) in g.counts.iter_mut().zip(counts) {
                    *all.get_mut() += n;
                }
            }
        }
        self.groups = groups;
    }

    // Notes the area of a group in every cell it touches.
    fn cover(&mut self, a: Area) {
        let cells = |v: i32| (v - a.reach) >> CELL..=(v + a.reach) >> CELL;
        for x in cells(a.middle.x) {
            for z in cells(a.middle.z) {
                self.cells.entry(chunk_key(x, z)).or_default().push(a);
            }
        }
    }

    // Groups whose ticked chunks hold a chunk.
    fn near(&self, c: ChunkPos) -> impl Iterator<Item = &Area> {
        let cell = self.cells.get(&cell_of(c));
        cell.into_iter().flatten().filter(move |a| a.holds(c))
    }

    fn groups_near(&self, c: ChunkPos) -> impl Iterator<Item = &Group> {
        self.near(c).map(|a| &self.groups[a.group as usize])
    }

    /// Counts a new mob for every player around it.
    pub fn count(&self, c: ChunkPos, cat: usize) {
        for g in self.groups_near(c) {
            g.counts[cat].fetch_add(1, Relaxed);
        }
        self.fresh.lock().push((c, cat));
    }

    /// Holds a category back for a while after a plugin refused a spawn.
    pub fn refuse(&self, c: ChunkPos, cat: usize) {
        for g in self.groups_near(c) {
            g.refused[cat].fetch_add(1, Relaxed);
        }
    }

    /// The most mobs of every category around one player near a chunk. None without players.
    pub fn fullest(&self, c: ChunkPos) -> Option<PerCategory> {
        let mut most = None;
        for g in self.groups_near(c) {
            let most = most.get_or_insert([i32::MIN; CATEGORIES.len()]);
            for (cat, m) in most.iter_mut().enumerate() {
                let refused = g.held[cat] + g.refused[cat].load(Relaxed);
                *m = (g.counts[cat].load(Relaxed) + refused).max(*m);
            }
        }
        most
    }

    /// True when a player is close enough to the middle of a chunk for natural spawning.
    pub fn reaches(&self, c: ChunkPos) -> bool {
        let middle = |v: i32| f64::from(v * 16 + 8);
        self.groups_near(c)
            .flat_map(|g| &g.spawns)
            .any(|(at, range)| {
                let (dx, dz) = (middle(c.x) - at[0], middle(c.z) - at[1]);
                dx * dx + dz * dz < *range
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

    // How many more mobs of a category fit around a chunk.
    fn room(caps: &Caps, c: ChunkPos, cat: usize, limit: i32) -> i32 {
        caps.fullest(c).map_or(0, |most| (limit - most[cat]).max(0))
    }

    #[test]
    fn the_fullest_player_around_a_chunk_decides() {
        let mut caps = Caps::default();
        caps.renew(&[player(1, 0, 10), player(2, 15, 10)], Some(&[]));
        let (left, both, right) = (
            ChunkPos::new(-5, 0),
            ChunkPos::new(8, 0),
            ChunkPos::new(20, 0),
        );
        for _ in 0..4 {
            caps.count(left, 1);
        }
        assert_eq!(room(&caps, left, 1, 10), 6);
        assert_eq!(room(&caps, both, 1, 10), 6);
        assert_eq!(room(&caps, right, 1, 10), 10);
        assert_eq!(room(&caps, left, 0, 70), 70, "another category");
        caps.count(both, 1);
        assert_eq!(room(&caps, right, 1, 10), 9);
        assert_eq!(
            room(&caps, ChunkPos::new(60, 0), 1, 10),
            0,
            "nobody is there"
        );
    }

    #[test]
    fn counts_stay_until_they_start_over_and_refusals_fade() {
        let mut caps = Caps::default();
        let spot = ChunkPos::new(0, 0);
        caps.renew(&[player(1, 0, 4)], Some(&[]));
        caps.count(spot, 0);
        caps.refuse(spot, 0);
        caps.refuse(spot, 0);
        assert_eq!(room(&caps, spot, 0, 10), 7);
        caps.renew(&[player(1, 0, 4)], None);
        assert_eq!(room(&caps, spot, 0, 10), 8);
        caps.renew(&[player(1, 0, 4)], Some(&[]));
        assert_eq!(room(&caps, spot, 0, 10), 10);
    }

    #[test]
    fn counted_mobs_count_for_everyone_around_them() {
        let mut caps = Caps::default();
        let mobs = [(ChunkPos::new(3, 0), 0), (ChunkPos::new(3, 1), 0)];
        let all = [player(1, 0, 4), player(2, 0, 4), player(3, 12, 4)];
        caps.renew(&all, Some(&mobs));
        assert_eq!(room(&caps, ChunkPos::new(0, 0), 0, 10), 8);
        assert_eq!(room(&caps, ChunkPos::new(12, 0), 0, 10), 10);
    }

    #[test]
    fn refusals_follow_the_player_to_another_chunk() {
        let mut caps = Caps::default();
        let both = [player(1, 0, 2), player(2, 40, 2)];
        caps.renew(&both, Some(&[]));
        for _ in 0..5 {
            caps.refuse(ChunkPos::new(0, 0), 0);
        }
        caps.renew(&[player(1, 20, 2), player(2, 40, 2)], Some(&[]));
        assert_eq!(room(&caps, ChunkPos::new(20, 0), 0, 10), 6);
        assert_eq!(room(&caps, ChunkPos::new(40, 0), 0, 10), 10);
    }

    #[test]
    fn mobs_spawn_in_a_circle_of_ticked_chunks() {
        let mut caps = Caps::default();
        caps.renew(&[player(1, 0, 10)], Some(&[]));
        assert!(caps.reaches(ChunkPos::new(7, 0)));
        assert!(!caps.reaches(ChunkPos::new(8, 0)));
        assert!(caps.reaches(ChunkPos::new(5, 5)));
        assert!(!caps.reaches(ChunkPos::new(6, 6)), "a corner");
        caps.renew(&[player(1, 0, 3)], Some(&[]));
        assert!(!caps.reaches(ChunkPos::new(4, 0)), "not ticked");
        caps.renew(&[Around::new(1, ChunkPos::new(0, 0), 10)], Some(&[]));
        assert!(!caps.reaches(ChunkPos::new(0, 0)), "nothing spawns");
    }
}
