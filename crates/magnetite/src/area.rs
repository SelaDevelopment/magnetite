// Chunk areas around players kept cheap for thousands of players.

use magnetite_lattice::TilePos;
use magnetite_world::ChunkPos;
use std::collections::{HashMap, HashSet};

/// Chunks within a square radius of some centers, updated by the difference to the last call.
#[derive(Default)]
pub(crate) struct Coverage {
    // Distinct centers with their radius.
    centers: HashSet<(ChunkPos, i32)>,
    // How many centers reach each chunk.
    counts: HashMap<ChunkPos, u32>,
}

impl Coverage {
    /// Moves to a new list of centers and reports chunks that entered or left the area.
    pub fn update(
        &mut self,
        next: impl IntoIterator<Item = (ChunkPos, i32)>,
        mut changed: impl FnMut(ChunkPos, bool),
    ) {
        let next: HashSet<(ChunkPos, i32)> = next.into_iter().collect();
        if next == self.centers {
            return;
        }
        for &(c, r) in self.centers.difference(&next) {
            for p in square(c, r) {
                if let Some(n) = self.counts.get_mut(&p) {
                    *n -= 1;
                    if *n == 0 {
                        self.counts.remove(&p);
                        changed(p, false);
                    }
                }
            }
        }
        for &(c, r) in next.difference(&self.centers) {
            for p in square(c, r) {
                let n = self.counts.entry(p).or_insert(0);
                *n += 1;
                if *n == 1 {
                    changed(p, true);
                }
            }
        }
        self.centers = next;
    }
}

/// Simulated chunks of one world and how many of them each tile holds.
#[derive(Default)]
pub(crate) struct SimArea {
    cover: Coverage,
    tiles: HashMap<TilePos, u32>,
    /// The simulated chunks while another world is active.
    pub parked: HashSet<ChunkPos>,
}

impl SimArea {
    /// Moves the simulated area to new centers, editing the live set of simulated chunks.
    pub fn update(
        &mut self,
        centers: impl IntoIterator<Item = (ChunkPos, i32)>,
        set: &mut HashSet<ChunkPos>,
    ) {
        let tiles = &mut self.tiles;
        self.cover.update(centers, |p, on| {
            let t = TilePos::of_chunk(p);
            if on {
                set.insert(p);
                *tiles.entry(t).or_insert(0) += 1;
            } else {
                set.remove(&p);
                if let Some(n) = tiles.get_mut(&t) {
                    *n -= 1;
                    if *n == 0 {
                        tiles.remove(&t);
                    }
                }
            }
        });
    }

    /// Tiles holding at least one simulated chunk.
    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + '_ {
        self.tiles.keys().copied()
    }
}

/// View centers of one world bucketed by area, rebuilt when the tick or world changes.
pub(crate) struct ViewGrid {
    /// Tick and world the grid was built for.
    pub key: (u64, u8),
    cell: i32,
    cells: HashMap<(i32, i32), Vec<i32>>,
}

impl ViewGrid {
    /// Grid of view ids by center, with the largest view distance among them.
    pub fn new(key: (u64, u8), views: impl IntoIterator<Item = (i32, ChunkPos, i32)>) -> Self {
        let views: Vec<(i32, ChunkPos, i32)> = views.into_iter().collect();
        // Cells as wide as the largest view distance keep every viewer in the eight cells around.
        let cell = views.iter().map(|v| v.2).max().unwrap_or(1).max(1);
        let mut cells: HashMap<(i32, i32), Vec<i32>> = HashMap::new();
        for (id, c, _) in views {
            cells
                .entry((c.x.div_euclid(cell), c.z.div_euclid(cell)))
                .or_default()
                .push(id);
        }
        Self { key, cell, cells }
    }

    /// Ids of views whose center may be close enough to have the chunk loaded.
    pub fn candidates(&self, p: ChunkPos) -> Vec<i32> {
        let (cx, cz) = (p.x.div_euclid(self.cell), p.z.div_euclid(self.cell));
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                if let Some(l) = self.cells.get(&(cx + dx, cz + dz)) {
                    out.extend_from_slice(l);
                }
            }
        }
        out
    }
}

fn square(c: ChunkPos, r: i32) -> impl Iterator<Item = ChunkPos> {
    (-r..=r).flat_map(move |dx| (-r..=r).map(move |dz| ChunkPos::new(c.x + dx, c.z + dz)))
}

/// Centers bucketed by area, to ask whether a chunk is near any of them.
pub(crate) struct Near {
    cell: i32,
    radius: i32,
    cells: HashMap<(i32, i32), Vec<ChunkPos>>,
}

impl Near {
    /// Index of centers for a fixed square radius.
    pub fn new(centers: impl IntoIterator<Item = ChunkPos>, radius: i32) -> Self {
        // A cell at least as wide as the radius keeps every match in the eight cells around.
        let cell = radius.max(1);
        let mut cells: HashMap<(i32, i32), Vec<ChunkPos>> = HashMap::new();
        for c in centers {
            cells
                .entry((c.x.div_euclid(cell), c.z.div_euclid(cell)))
                .or_default()
                .push(c);
        }
        Self {
            cell,
            radius,
            cells,
        }
    }

    /// True when a center lies within the radius of the chunk.
    pub fn near(&self, p: ChunkPos) -> bool {
        let (cx, cz) = (p.x.div_euclid(self.cell), p.z.div_euclid(self.cell));
        (-1..=1).any(|dx| {
            (-1..=1).any(|dz| {
                self.cells
                    .get(&(cx + dx, cz + dz))
                    .is_some_and(|l| l.iter().any(|c| c.distance(p) <= self.radius))
            })
        })
    }
}

impl crate::game::Game {
    /// Players of the active world who have a chunk loaded, found through the view grid.
    pub(crate) fn chunk_viewers(&self, p: ChunkPos) -> impl Iterator<Item = &crate::view::View> {
        let dim = self.dims.active;
        let ids = {
            let mut grid = self.view_grid.lock();
            let key = (self.tick, dim);
            if grid.as_ref().is_none_or(|g| g.key != key) {
                let views = self
                    .views
                    .iter()
                    .filter(|(_, v)| v.dim == dim)
                    .filter_map(|(&id, v)| v.center().map(|c| (id, c, v.view_distance())));
                *grid = Some(ViewGrid::new(key, views));
            }
            grid.as_ref().map(|g| g.candidates(p)).unwrap_or_default()
        };
        ids.into_iter()
            .filter_map(|id| self.views.get(&id))
            .filter(move |v| v.dim == dim && v.has_chunk(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_tracks_moves() {
        let mut cov = Coverage::default();
        let mut set = HashSet::new();
        let mut apply = |cov: &mut Coverage, list: Vec<(ChunkPos, i32)>| {
            cov.update(list, |p, on| {
                if on {
                    assert!(set.insert(p));
                } else {
                    assert!(set.remove(&p));
                }
            });
            set.clone()
        };
        let a = ChunkPos::new(0, 0);
        let b = ChunkPos::new(3, 0);
        assert_eq!(apply(&mut cov, vec![(a, 1)]).len(), 9);
        assert_eq!(apply(&mut cov, vec![(a, 1), (b, 1)]).len(), 18);
        let s = apply(&mut cov, vec![(ChunkPos::new(1, 0), 1), (b, 1)]);
        assert_eq!(s.len(), 15);
        assert!(s.contains(&ChunkPos::new(0, 1)) && !s.contains(&ChunkPos::new(-1, 0)));
        assert!(apply(&mut cov, vec![]).is_empty());
    }

    #[test]
    fn near_matches_scan() {
        let centers: Vec<ChunkPos> = (0..40)
            .map(|i| ChunkPos::new((i * 37) % 61 - 30, (i * 53) % 47 - 23))
            .collect();
        for r in [0, 1, 3, 13] {
            let near = Near::new(centers.iter().copied(), r);
            for x in -50..50 {
                for z in -40..40 {
                    let p = ChunkPos::new(x, z);
                    let scan = centers.iter().any(|c| c.distance(p) <= r);
                    assert_eq!(near.near(p), scan, "{p:?} radius {r}");
                }
            }
        }
    }

    #[test]
    fn sim_area_matches_a_full_rebuild() {
        let mut seed = 5u64;
        let mut rnd = move |n: i32| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % n as u64) as i32
        };
        let mut players: Vec<ChunkPos> = (0..200)
            .map(|_| ChunkPos::new(rnd(60) - 30, rnd(60) - 30))
            .collect();
        let sim = 4;
        let mut area = SimArea::default();
        let mut set = HashSet::new();
        for _ in 0..60 {
            // About one player in sixteen crosses a chunk edge each tick.
            for p in players.iter_mut() {
                if rnd(16) == 0 {
                    p.x += rnd(3) - 1;
                    p.z += rnd(3) - 1;
                }
            }
            let mut centers = players.clone();
            centers.sort_unstable();
            centers.dedup();
            let mut full = HashSet::new();
            for c in &centers {
                for dx in -sim..=sim {
                    for dz in -sim..=sim {
                        full.insert(ChunkPos::new(c.x + dx, c.z + dz));
                    }
                }
            }
            let tiles: HashSet<TilePos> = full.iter().map(|&p| TilePos::of_chunk(p)).collect();
            area.update(centers.iter().map(|&c| (c, sim)), &mut set);
            assert_eq!(full, set);
            assert_eq!(tiles, area.tiles().collect::<HashSet<TilePos>>());
        }
    }
}
