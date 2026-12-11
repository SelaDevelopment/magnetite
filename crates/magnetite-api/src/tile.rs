use std::fmt;

use crate::entity::EntityHandle;
use crate::world::{BlockPos, ChunkPos, WorldId};

/// Tile coordinates inside one world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct TilePos {
    /// Tile X.
    pub x: i32,
    /// Tile Z.
    pub z: i32,
}

impl TilePos {
    /// Creates a tile position.
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Checkerboard color of this tile.
    pub const fn color(self) -> TileColor {
        TileColor::of(self)
    }
}

impl fmt::Display for TilePos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tile {}, {}", self.x, self.z)
    }
}

/// A tile in a specific world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    /// World the tile belongs to.
    pub world: WorldId,
    /// Tile coordinates.
    pub pos: TilePos,
}

impl TileId {
    /// Creates a tile id.
    pub const fn new(world: WorldId, pos: TilePos) -> Self {
        Self { world, pos }
    }
}

impl fmt::Display for TileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} in {}", self.pos, self.world)
    }
}

/// Checkerboard color of a tile. All active tiles of one color tick in parallel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum TileColor {
    /// Even X, even Z.
    C0 = 0,
    /// Odd X, even Z.
    C1 = 1,
    /// Even X, odd Z.
    C2 = 2,
    /// Odd X, odd Z.
    C3 = 3,
}

impl TileColor {
    /// Colors in sub-step order.
    pub const ALL: [TileColor; 4] = [TileColor::C0, TileColor::C1, TileColor::C2, TileColor::C3];

    /// Color of a tile, from the parity of its X and Z.
    pub const fn of(tile: TilePos) -> Self {
        match (tile.x & 1) | ((tile.z & 1) << 1) {
            0 => TileColor::C0,
            1 => TileColor::C1,
            2 => TileColor::C2,
            _ => TileColor::C3,
        }
    }

    /// Color index from 0 to 3.
    pub const fn index(self) -> u8 {
        self as u8
    }
}

/// Inclusive rectangle of chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkRect {
    /// Lowest corner.
    pub min: ChunkPos,
    /// Highest corner, inclusive.
    pub max: ChunkPos,
}

impl ChunkRect {
    /// Creates a rectangle from any two corners.
    pub const fn new(a: ChunkPos, b: ChunkPos) -> Self {
        let min = ChunkPos::new(min_i32(a.x, b.x), min_i32(a.z, b.z));
        let max = ChunkPos::new(max_i32(a.x, b.x), max_i32(a.z, b.z));
        Self { min, max }
    }

    /// True if the chunk lies inside.
    pub const fn contains(&self, chunk: ChunkPos) -> bool {
        chunk.x >= self.min.x
            && chunk.x <= self.max.x
            && chunk.z >= self.min.z
            && chunk.z <= self.max.z
    }

    /// True if the two rectangles share at least one chunk.
    pub const fn intersects(&self, other: &ChunkRect) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.z <= other.max.z
            && other.min.z <= self.max.z
    }

    /// Grows the rectangle by n chunks on every side.
    pub const fn expand(&self, n: i32) -> ChunkRect {
        ChunkRect {
            min: ChunkPos::new(self.min.x - n, self.min.z - n),
            max: ChunkPos::new(self.max.x + n, self.max.z + n),
        }
    }

    /// Number of chunks inside.
    pub const fn chunk_count(&self) -> u64 {
        let w = (self.max.x as i64 - self.min.x as i64 + 1) as u64;
        let d = (self.max.z as i64 - self.min.z as i64 + 1) as u64;
        w * d
    }
}

const fn min_i32(a: i32, b: i32) -> i32 {
    if a < b { a } else { b }
}

const fn max_i32(a: i32, b: i32) -> i32 {
    if a > b { a } else { b }
}

/// Tile size and halo width in chunks. Twice the halo must fit in the tile size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileGeometry {
    tile_chunks: u32,
    halo_chunks: u32,
}

impl TileGeometry {
    /// The default geometry, 4 by 4 chunk tiles with a 2 chunk halo.
    pub const DEFAULT: TileGeometry = TileGeometry {
        tile_chunks: 4,
        halo_chunks: 2,
    };

    /// Validates and creates a geometry.
    pub const fn new(tile_chunks: u32, halo_chunks: u32) -> Result<Self, GeometryError> {
        if tile_chunks == 0 {
            return Err(GeometryError::ZeroSize);
        }
        if tile_chunks > i32::MAX as u32 || halo_chunks > i32::MAX as u32 / 2 {
            return Err(GeometryError::TooLarge);
        }
        if 2 * halo_chunks > tile_chunks {
            return Err(GeometryError::HaloTooWide {
                tile: tile_chunks,
                halo: halo_chunks,
            });
        }
        Ok(Self {
            tile_chunks,
            halo_chunks,
        })
    }

    /// Tile edge length in chunks.
    pub const fn tile_chunks(self) -> u32 {
        self.tile_chunks
    }

    /// Halo width in chunks.
    pub const fn halo_chunks(self) -> u32 {
        self.halo_chunks
    }

    /// Halo width in blocks.
    pub const fn halo_blocks(self) -> u32 {
        self.halo_chunks * 16
    }

    /// Tile that owns a chunk.
    pub const fn tile_of_chunk(self, chunk: ChunkPos) -> TilePos {
        let t = self.tile_chunks as i32;
        TilePos::new(chunk.x.div_euclid(t), chunk.z.div_euclid(t))
    }

    /// Tile that owns a block.
    pub const fn tile_of_block(self, pos: BlockPos) -> TilePos {
        self.tile_of_chunk(pos.chunk())
    }

    /// Chunks the tile owns.
    pub const fn owned(self, tile: TilePos) -> ChunkRect {
        let t = self.tile_chunks as i32;
        let min = ChunkPos::new(tile.x * t, tile.z * t);
        let max = ChunkPos::new(tile.x * t + t - 1, tile.z * t + t - 1);
        ChunkRect { min, max }
    }

    /// Chunks the tile's lease covers, which is its own chunks plus the halo.
    pub const fn lease(self, tile: TilePos) -> ChunkRect {
        self.owned(tile).expand(self.halo_chunks as i32)
    }

    /// True if the tile's lease covers the chunk.
    pub const fn lease_contains(self, tile: TilePos, chunk: ChunkPos) -> bool {
        self.lease(tile).contains(chunk)
    }
}

impl Default for TileGeometry {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Rejected tile geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GeometryError {
    /// Tile size was zero.
    #[error("tile size must be at least one chunk")]
    ZeroSize,
    /// Values do not fit chunk coordinates.
    #[error("tile size or halo is too large")]
    TooLarge,
    /// Same color leases would overlap.
    #[error("a halo of {halo} chunks needs tiles of at least {} chunks, got {tile}", 2 * halo)]
    HaloTooWide {
        /// Requested tile size.
        tile: u32,
        /// Requested halo.
        halo: u32,
    },
}

/// Overload state of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuarantineState {
    /// Ticked every tick at full rate.
    #[default]
    Normal,
    /// Non-player systems are throttled.
    Throttled,
    /// Over budget for too long, so it is ticked every other tick.
    Quarantined,
}

/// Metrics for one active tile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileStats {
    /// The tile.
    pub tile: TileId,
    /// Its color.
    pub color: TileColor,
    /// Time spent in the last tick, in milliseconds.
    pub last_mspt: f32,
    /// Moving average of time per tick, in milliseconds.
    pub avg_mspt: f32,
    /// Loaded chunks the tile owns.
    pub chunks: u32,
    /// Entities homed in the tile.
    pub entities: u32,
    /// Players homed in the tile.
    pub players: u32,
    /// Overload state.
    pub quarantine: QuarantineState,
}

/// A write that needs a lease the current thread does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("chunk {chunk} in {world} is outside the current lease")]
pub struct OutOfLease {
    /// World of the rejected write.
    pub world: WorldId,
    /// Chunk of the rejected write.
    pub chunk: ChunkPos,
}

/// Tile queries. Implemented by the server and safe from any thread.
pub trait TileInfo: Send + Sync {
    /// Geometry used by every world.
    fn geometry(&self) -> TileGeometry;

    /// Tile that owns a block.
    fn tile_of(&self, world: WorldId, pos: BlockPos) -> TileId {
        TileId::new(world, self.geometry().tile_of_block(pos))
    }

    /// Tile an entity is homed in, from published state. None if the entity is gone.
    fn tile_of_entity(&self, entity: &EntityHandle) -> Option<TileId>;

    /// Metrics for one tile. None if it is not active.
    fn stats(&self, tile: TileId) -> Option<TileStats>;

    /// Metrics for every active tile in a world.
    fn active_tiles(&self, world: WorldId) -> Vec<TileStats>;

    /// Tile whose lease the calling thread holds, if any.
    fn current_tile(&self) -> Option<TileId>;

    /// True if a write to this block would apply immediately.
    fn in_current_lease(&self, world: WorldId, pos: BlockPos) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_color_leases_disjoint(geometry: TileGeometry, range: i32) {
        let tiles: Vec<TilePos> = (-range..=range)
            .flat_map(|x| (-range..=range).map(move |z| TilePos::new(x, z)))
            .collect();
        for a in &tiles {
            for b in &tiles {
                if a != b && a.color() == b.color() {
                    let (la, lb) = (geometry.lease(*a), geometry.lease(*b));
                    assert!(!la.intersects(&lb), "{a} and {b} overlap with {geometry:?}");
                }
            }
        }
    }

    #[test]
    fn default_geometry_is_disjoint() {
        same_color_leases_disjoint(TileGeometry::DEFAULT, 5);
    }

    #[test]
    fn other_valid_geometries_are_disjoint() {
        for t in 1..=8 {
            for m in 0..=t / 2 {
                same_color_leases_disjoint(TileGeometry::new(t, m).unwrap(), 3);
            }
        }
    }

    #[test]
    fn halo_too_wide_is_rejected() {
        assert_eq!(TileGeometry::new(0, 0), Err(GeometryError::ZeroSize));
        assert!(matches!(
            TileGeometry::new(4, 3),
            Err(GeometryError::HaloTooWide { .. })
        ));
    }

    #[test]
    fn neighbours_of_other_colors_overlap() {
        let g = TileGeometry::DEFAULT;
        let a = TilePos::new(0, 0);
        let b = TilePos::new(1, 0);
        assert_ne!(a.color(), b.color());
        assert!(g.lease(a).intersects(&g.lease(b)));
    }

    #[test]
    fn tile_math_handles_negatives() {
        let g = TileGeometry::DEFAULT;
        assert_eq!(g.tile_of_chunk(ChunkPos::new(-1, 3)), TilePos::new(-1, 0));
        assert_eq!(
            g.tile_of_block(BlockPos::new(-1, 64, 64)),
            TilePos::new(-1, 1)
        );
        assert_eq!(g.owned(TilePos::new(-1, 0)).min, ChunkPos::new(-4, 0));
        assert_eq!(g.lease(TilePos::new(0, 0)).chunk_count(), 64);
        assert_eq!(g.halo_blocks(), 32);
        assert!(g.lease_contains(TilePos::new(0, 0), ChunkPos::new(-2, 5)));
        assert!(!g.lease_contains(TilePos::new(0, 0), ChunkPos::new(-3, 0)));
    }

    #[test]
    fn colors_follow_parity() {
        assert_eq!(TileColor::of(TilePos::new(0, 0)), TileColor::C0);
        assert_eq!(TileColor::of(TilePos::new(-1, 0)), TileColor::C1);
        assert_eq!(TileColor::of(TilePos::new(2, -3)), TileColor::C2);
        assert_eq!(TileColor::of(TilePos::new(3, 5)), TileColor::C3);
    }
}
