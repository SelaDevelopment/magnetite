use magnetite_world::ChunkPos;

/// Tile width in chunks.
pub const TILE_CHUNKS: i32 = 4;
/// Halo width in chunks around each tile.
pub const HALO: i32 = 2;

// Same color tiles are one tile apart.
const _: () = assert!(2 * HALO <= TILE_CHUNKS);

/// Tile coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct TilePos {
    /// Tile X.
    pub x: i32,
    /// Tile Z.
    pub z: i32,
}

impl TilePos {
    /// Tile owning a chunk.
    pub fn of_chunk(p: ChunkPos) -> Self {
        Self {
            x: p.x.div_euclid(TILE_CHUNKS),
            z: p.z.div_euclid(TILE_CHUNKS),
        }
    }

    /// Checkerboard color from zero to three.
    pub fn color(self) -> u8 {
        ((self.x & 1) | ((self.z & 1) << 1)) as u8
    }

    fn min(self) -> ChunkPos {
        ChunkPos::new(self.x * TILE_CHUNKS, self.z * TILE_CHUNKS)
    }

    /// True if the chunk belongs to this tile.
    pub fn owns(self, p: ChunkPos) -> bool {
        Self::of_chunk(p) == self
    }

    /// First and last chunk of the tile with its halo.
    pub fn lease_corners(self) -> [ChunkPos; 2] {
        let m = self.min();
        let last = TILE_CHUNKS + HALO - 1;
        [
            ChunkPos::new(m.x - HALO, m.z - HALO),
            ChunkPos::new(m.x + last, m.z + last),
        ]
    }

    /// True if the chunk is in the tile or its halo.
    pub fn lease_covers(self, p: ChunkPos) -> bool {
        let m = self.min();
        (m.x - HALO..m.x + TILE_CHUNKS + HALO).contains(&p.x)
            && (m.z - HALO..m.z + TILE_CHUNKS + HALO).contains(&p.z)
    }

    /// Chunks owned by the tile.
    pub fn chunks(self) -> impl Iterator<Item = ChunkPos> {
        let m = self.min();
        (0..TILE_CHUNKS)
            .flat_map(move |dx| (0..TILE_CHUNKS).map(move |dz| ChunkPos::new(m.x + dx, m.z + dz)))
    }

    /// Chunks in the tile and its halo.
    pub fn lease_chunks(self) -> impl Iterator<Item = ChunkPos> {
        let m = self.min();
        let r = -HALO..TILE_CHUNKS + HALO;
        r.clone()
            .flat_map(move |dx| r.clone().map(move |dz| ChunkPos::new(m.x + dx, m.z + dz)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_lease_lies_between_its_corners() {
        for t in [TilePos { x: 0, z: 0 }, TilePos { x: -7, z: 3 }] {
            let [first, last] = t.lease_corners();
            assert_eq!(t.lease_chunks().next(), Some(first));
            assert_eq!(t.lease_chunks().last(), Some(last));
            assert!(!t.lease_covers(ChunkPos::new(last.x + 1, last.z)));
        }
    }

    proptest! {
        #[test]
        fn same_color_leases_are_disjoint(ax in -50i32..50, az in -50i32..50, bx in -50i32..50, bz in -50i32..50) {
            let (a, b) = (TilePos { x: ax, z: az }, TilePos { x: bx, z: bz });
            prop_assume!(a != b && a.color() == b.color());
            for p in a.lease_chunks() {
                prop_assert!(!b.lease_covers(p), "{:?} {:?} share {:?}", a, b, p);
            }
        }

        #[test]
        fn every_chunk_has_one_owner(x in -1000i32..1000, z in -1000i32..1000) {
            let p = ChunkPos::new(x, z);
            let t = TilePos::of_chunk(p);
            prop_assert!(t.owns(p) && t.lease_covers(p));
            prop_assert_eq!(t.chunks().filter(|&c| c == p).count(), 1);
        }
    }
}
