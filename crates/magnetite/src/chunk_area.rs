// The chunks whose entities a search looks at.

use magnetite_entity::{Aabb, mth};
use magnetite_lattice::{ChunkMap, TilePos};
use magnetite_world::{Chunk, ChunkPos};

/// How far an entity may reach out of the chunk that lists it.
const REACH: f64 = 2.0;
/// An area with fewer chunks than this is walked position by position.
const FEW: i64 = 64;

/// A rectangle of chunks with both corners inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChunkArea {
    first: ChunkPos,
    last: ChunkPos,
}

impl ChunkArea {
    /// The chunks a box touches.
    pub fn under(b: &Aabb) -> Self {
        let chunk = |x: f64, z: f64| ChunkPos::new(mth::floor(x) >> 4, mth::floor(z) >> 4);
        Self {
            first: chunk(b.min.x, b.min.z),
            last: chunk(b.max.x, b.max.z),
        }
    }

    /// The chunks whose entities may reach into a box.
    pub fn around(b: &Aabb) -> Self {
        Self::under(&b.inflate(REACH, 0.0, REACH))
    }

    /// The part of the area that the lease of a tile covers.
    pub fn in_lease(self, tile: TilePos) -> Self {
        let [first, last] = tile.lease_corners();
        Self {
            first: ChunkPos::new(self.first.x.max(first.x), self.first.z.max(first.z)),
            last: ChunkPos::new(self.last.x.min(last.x), self.last.z.min(last.z)),
        }
    }

    /// Visits every position of the area.
    pub fn each(self, mut visit: impl FnMut(ChunkPos)) {
        for x in self.first.x..=self.last.x {
            for z in self.first.z..=self.last.z {
                visit(ChunkPos::new(x, z));
            }
        }
    }

    /// Visits the loaded chunks of the area in the order of their positions.
    pub fn each_loaded(self, map: &ChunkMap, mut visit: impl FnMut(&Chunk)) {
        let mut show = |p: ChunkPos| {
            // Safe because the whole map is borrowed.
            if let Some(c) = map.get(&p) {
                visit(unsafe { c.get() });
            }
        };
        if self.size() <= FEW.max(map.len() as i64) {
            self.each(show);
            return;
        }
        let mut held: Vec<ChunkPos> = map.keys().copied().filter(|p| self.holds(*p)).collect();
        held.sort_unstable_by_key(|p| (p.x, p.z));
        held.into_iter().for_each(&mut show);
    }

    fn size(self) -> i64 {
        let side = |a: i32, b: i32| (i64::from(b) - i64::from(a) + 1).max(0);
        side(self.first.x, self.last.x) * side(self.first.z, self.last.z)
    }

    fn holds(self, p: ChunkPos) -> bool {
        (self.first.x..=self.last.x).contains(&p.x) && (self.first.z..=self.last.z).contains(&p.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_entity::Vec3;
    use magnetite_world::ChunkCell;

    fn map(at: &[[i32; 2]]) -> ChunkMap {
        let cell = |p: ChunkPos| (p, Box::new(ChunkCell::new(Chunk::new(p, 0))));
        at.iter().map(|p| cell(ChunkPos::new(p[0], p[1]))).collect()
    }

    fn cube(half: f64) -> Aabb {
        Aabb::new(Vec3::ZERO, Vec3::ZERO).inflate(half, half, half)
    }

    fn found(area: ChunkArea, map: &ChunkMap) -> Vec<[i32; 2]> {
        let mut out = Vec::new();
        area.each_loaded(map, |c| out.push([c.pos.x, c.pos.z]));
        out
    }

    #[test]
    fn a_box_of_any_size_finds_the_loaded_chunks_in_order() {
        let all = [[3, 3], [0, 1], [-1, 0], [0, 0], [900, -900]];
        let map = map(&all);
        assert_eq!(
            found(ChunkArea::around(&cube(1.0)), &map),
            [[-1, 0], [0, 0]]
        );
        let near = [[-1, 0], [0, 0], [0, 1], [3, 3]];
        assert_eq!(found(ChunkArea::around(&cube(48.0)), &map), near);
        for half in [1.0e6, 1.0e12, f64::from(f32::MAX), f64::INFINITY] {
            let far = found(ChunkArea::around(&cube(half)), &map);
            assert_eq!(far, [[-1, 0], [0, 0], [0, 1], [3, 3], [900, -900]]);
        }
    }

    #[test]
    fn a_lease_bounds_a_box_of_any_size() {
        let tile = TilePos { x: 0, z: 0 };
        let mut seen = Vec::new();
        ChunkArea::around(&cube(f64::MAX))
            .in_lease(tile)
            .each(|p| seen.push(p));
        assert_eq!(seen, tile.lease_chunks().collect::<Vec<_>>());
        let mut small = Vec::new();
        ChunkArea::around(&cube(1.0))
            .in_lease(tile)
            .each(|p| small.push([p.x, p.z]));
        assert_eq!(small, [[-1, -1], [-1, 0], [0, -1], [0, 0]]);
    }

    #[test]
    fn an_area_outside_the_lease_is_empty() {
        let far = Aabb::new(Vec3::new(1.0e5, 0.0, 0.0), Vec3::new(1.0e6, 9.0, 9.0));
        let area = ChunkArea::around(&far).in_lease(TilePos { x: 0, z: 0 });
        area.each(|p| panic!("{p:?} is outside"));
        assert_eq!(area.size(), 0);
    }
}
