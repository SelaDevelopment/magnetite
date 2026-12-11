use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::{Add, Deref, Mul, Sub};
use std::sync::Arc;

use crate::batch::{BatchReceipt, BlockBatch};
use crate::entity::{EntityHandle, PlayerHandle};
use crate::error::Result;
use crate::key::Key;
use crate::snapshot::RegionSnapshot;
use crate::tick::WriteOutcome;

/// Runtime id of a loaded world. Stable for the life of the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorldId(u32);

impl WorldId {
    /// Wraps a raw id. Used by the server.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The raw id.
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl fmt::Display for WorldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "world {}", self.0)
    }
}

/// One of the six block faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Negative Y.
    Down,
    /// Positive Y.
    Up,
    /// Negative Z.
    North,
    /// Positive Z.
    South,
    /// Negative X.
    West,
    /// Positive X.
    East,
}

impl Direction {
    /// All directions in vanilla order.
    pub const ALL: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    /// Unit offset along X, Y and Z.
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Direction::Down => (0, -1, 0),
            Direction::Up => (0, 1, 0),
            Direction::North => (0, 0, -1),
            Direction::South => (0, 0, 1),
            Direction::West => (-1, 0, 0),
            Direction::East => (1, 0, 0),
        }
    }

    /// The opposite face.
    pub const fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }
}

/// Integer block coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct BlockPos {
    /// East is positive.
    pub x: i32,
    /// Up is positive, the world floor is min_y.
    pub y: i32,
    /// South is positive.
    pub z: i32,
}

impl BlockPos {
    /// The origin.
    pub const ORIGIN: BlockPos = BlockPos::new(0, 0, 0);

    /// Creates a block position.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Chunk containing this block.
    pub const fn chunk(self) -> ChunkPos {
        ChunkPos::new(self.x >> 4, self.z >> 4)
    }

    /// Section index along Y.
    pub const fn section_y(self) -> i32 {
        self.y >> 4
    }

    /// Moves by the given deltas.
    pub const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }

    /// The neighbour on one face.
    pub const fn relative(self, direction: Direction) -> Self {
        let (dx, dy, dz) = direction.offset();
        self.offset(dx, dy, dz)
    }

    /// Center of the block.
    pub fn center(self) -> Vec3 {
        Vec3::new(
            self.x as f64 + 0.5,
            self.y as f64 + 0.5,
            self.z as f64 + 0.5,
        )
    }

    /// Squared distance to another block.
    pub const fn distance_squared(self, other: BlockPos) -> i64 {
        let dx = self.x as i64 - other.x as i64;
        let dy = self.y as i64 - other.y as i64;
        let dz = self.z as i64 - other.z as i64;
        dx * dx + dy * dy + dz * dz
    }
}

impl fmt::Display for BlockPos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, {}", self.x, self.y, self.z)
    }
}

/// Chunk coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ChunkPos {
    /// Chunk column along X, the block X divided by 16 rounded down.
    pub x: i32,
    /// Chunk column along Z, the block Z divided by 16 rounded down.
    pub z: i32,
}

impl ChunkPos {
    /// Creates a chunk position.
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Lowest block X in this chunk.
    pub const fn min_block_x(self) -> i32 {
        self.x << 4
    }

    /// Lowest block Z in this chunk.
    pub const fn min_block_z(self) -> i32 {
        self.z << 4
    }

    /// True if the block lies in this chunk.
    pub const fn contains(self, pos: BlockPos) -> bool {
        (pos.x >> 4) == self.x && (pos.z >> 4) == self.z
    }

    /// Region file coordinates.
    pub const fn region(self) -> (i32, i32) {
        (self.x >> 5, self.z >> 5)
    }

    /// Packed form used by vanilla, with X in the low half and Z in the high half.
    pub const fn to_long(self) -> i64 {
        ((self.x as u32) as u64 | (((self.z as u32) as u64) << 32)) as i64
    }

    /// Unpacks the vanilla packed form.
    pub const fn from_long(packed: i64) -> Self {
        Self::new(packed as i32, (packed >> 32) as i32)
    }
}

impl fmt::Display for ChunkPos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "chunk {}, {}", self.x, self.z)
    }
}

/// A point or vector in world space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    /// East is positive.
    pub x: f64,
    /// Up is positive.
    pub y: f64,
    /// South is positive.
    pub z: f64,
}

impl Vec3 {
    /// The zero vector.
    pub const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);

    /// Creates a vector.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Squared length.
    pub fn length_squared(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    /// Euclidean length in blocks.
    pub fn length(self) -> f64 {
        self.length_squared().sqrt()
    }

    /// Squared distance to another point.
    pub fn distance_squared(self, other: Vec3) -> f64 {
        (self - other).length_squared()
    }

    /// Block containing this point.
    pub fn block_pos(self) -> BlockPos {
        BlockPos::new(
            self.x.floor() as i32,
            self.y.floor() as i32,
            self.z.floor() as i32,
        )
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, rhs: f64) -> Vec3 {
        Vec3::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

/// A position with rotation in a specific world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Location {
    /// World the position is in.
    pub world: WorldId,
    /// Position in blocks.
    pub position: Vec3,
    /// Yaw in degrees, zero faces south and it grows clockwise seen from above.
    pub yaw: f32,
    /// Pitch in degrees, negative looks up and positive looks down.
    pub pitch: f32,
}

impl Location {
    /// Creates a location with zero rotation.
    pub const fn new(world: WorldId, x: f64, y: f64, z: f64) -> Self {
        Self {
            world,
            position: Vec3::new(x, y, z),
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// Returns a copy with the given rotation.
    pub const fn with_rotation(mut self, yaw: f32, pitch: f32) -> Self {
        self.yaw = yaw;
        self.pitch = pitch;
        self
    }

    /// Block containing this location.
    pub fn block_pos(&self) -> BlockPos {
        self.position.block_pos()
    }

    /// Chunk containing this location.
    pub fn chunk(&self) -> ChunkPos {
        self.block_pos().chunk()
    }

    /// Squared distance, or None if the worlds differ.
    pub fn distance_squared(&self, other: &Location) -> Option<f64> {
        (self.world == other.world).then(|| self.position.distance_squared(other.position))
    }
}

/// Handle to a global block state id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct BlockState(u32);

impl BlockState {
    /// Air. Always id 0.
    pub const AIR: BlockState = BlockState(0);

    /// Wraps a raw state id from the generated block table.
    pub const fn from_id(id: u32) -> Self {
        Self(id)
    }

    /// The raw state id.
    pub const fn id(self) -> u32 {
        self.0
    }

    /// True for air.
    pub const fn is_air(self) -> bool {
        self.0 == 0
    }
}

/// Block and block state lookup. Implemented by the server and safe from any thread.
pub trait BlockRegistry: Send + Sync {
    /// Parses a block id with optional properties into a state.
    fn parse(&self, spec: &str) -> Result<BlockState>;

    /// Formats a state as block id plus properties.
    fn describe(&self, state: BlockState) -> Option<String>;

    /// Default state of a block.
    fn default_state(&self, block: &Key) -> Option<BlockState>;

    /// Block a state belongs to.
    fn block_of(&self, state: BlockState) -> Option<Key>;

    /// Number of block states.
    fn state_count(&self) -> u32;
}

/// A loaded world. Reads are live in your lease and writes outside it wait for P5.
pub trait World: Send + Sync {
    /// Runtime id.
    fn id(&self) -> WorldId;

    /// Dimension key of this world.
    fn key(&self) -> &Key;

    /// Lowest buildable Y.
    fn min_y(&self) -> i32;

    /// Build height in blocks.
    fn height(&self) -> u32;

    /// Time of day in ticks.
    fn day_time(&self) -> u64;

    /// Total game time in ticks.
    fn game_time(&self) -> u64;

    /// Default spawn location.
    fn spawn_location(&self) -> Location;

    /// True if the chunk is loaded.
    fn is_chunk_loaded(&self, chunk: ChunkPos) -> bool;

    /// Block state at a position. Fails if the chunk is not loaded.
    fn block(&self, pos: BlockPos) -> Result<BlockState>;

    /// Sets a block. Immediate inside your lease, deferred to P5 elsewhere.
    fn set_block(&self, pos: BlockPos, state: BlockState) -> Result<WriteOutcome>;

    /// Sets a block now or fails with an out of lease error. Never defers.
    fn set_block_in_lease(&self, pos: BlockPos, state: BlockState) -> Result<()>;

    /// Players in this world.
    fn players(&self) -> Vec<PlayerHandle>;

    /// Entities within a radius, from published positions.
    fn entities_near(&self, center: Vec3, radius: f64) -> Vec<EntityHandle>;

    /// Spawns an entity. Returns an embryo whose setters apply before it appears.
    fn spawn_entity(&self, entity_type: &Key, at: Location) -> Result<EntityHandle>;

    /// Consistent copy of a block region from the last published tick.
    fn snapshot_region(&self, min: BlockPos, max: BlockPos) -> Result<RegionSnapshot>;

    /// Queues a bulk edit. Applied natively in P5, or at once inside your lease.
    fn apply_batch(&self, batch: BlockBatch) -> Result<BatchReceipt>;
}

/// Shared handle to a world. Compares by world id.
#[derive(Clone)]
pub struct WorldHandle(Arc<dyn World>);

impl WorldHandle {
    /// Wraps a server world.
    pub fn new(world: Arc<dyn World>) -> Self {
        Self(world)
    }
}

impl Deref for WorldHandle {
    type Target = dyn World;
    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl PartialEq for WorldHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Eq for WorldHandle {}

impl Hash for WorldHandle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id().hash(state);
    }
}

impl fmt::Debug for WorldHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WorldHandle({}, {})", self.id(), self.key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_blocks_map_to_negative_chunks() {
        assert_eq!(BlockPos::new(-1, 0, -17).chunk(), ChunkPos::new(-1, -2));
        assert_eq!(BlockPos::new(15, 0, 16).chunk(), ChunkPos::new(0, 1));
        assert_eq!(BlockPos::new(0, -1, 0).section_y(), -1);
    }

    #[test]
    fn chunk_long_round_trips() {
        for pos in [
            ChunkPos::new(0, 0),
            ChunkPos::new(-5, 7),
            ChunkPos::new(i32::MIN, i32::MAX),
        ] {
            assert_eq!(ChunkPos::from_long(pos.to_long()), pos);
        }
        assert_eq!(ChunkPos::new(1, 2).to_long(), 1 | (2 << 32));
    }

    #[test]
    fn vec_floor_and_distance() {
        assert_eq!(
            Vec3::new(-0.5, 64.9, 3.0).block_pos(),
            BlockPos::new(-1, 64, 3)
        );
        let w = WorldId::from_raw(1);
        let a = Location::new(w, 0.0, 0.0, 0.0);
        let b = Location::new(w, 3.0, 4.0, 0.0);
        assert_eq!(a.distance_squared(&b), Some(25.0));
        let c = Location::new(WorldId::from_raw(2), 0.0, 0.0, 0.0);
        assert_eq!(a.distance_squared(&c), None);
    }

    #[test]
    fn directions_are_symmetric() {
        let p = BlockPos::new(1, 2, 3);
        for d in Direction::ALL {
            assert_eq!(p.relative(d).relative(d.opposite()), p);
        }
    }
}
