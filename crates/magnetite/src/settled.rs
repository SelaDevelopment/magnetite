// The world as mob code sees it outside the entity stage.

use crate::blocks::{ChunkAccess, WorldInfo};
use crate::explosion::Reader;
use crate::game::Game;
use magnetite_entity::{BlockView, Edges, Level, NearPlayer, Vec3};
use magnetite_lattice::ChunkMap;
use magnetite_world::ChunkPos;

/// Blocks and border of the active world without its entities.
pub(crate) struct Settled<'a> {
    reader: Reader<'a>,
    world: WorldInfo,
    tick: u64,
}

impl<'a> Settled<'a> {
    /// The view of some chunks of a world.
    pub(crate) fn new(chunks: &'a ChunkMap, world: WorldInfo, tick: u64) -> Self {
        Self {
            reader: Reader(chunks),
            world,
            tick,
        }
    }
}

impl Game {
    /// The active world outside the entity stage.
    pub(crate) fn settled(&self) -> Settled<'_> {
        Settled::new(&self.chunks, self.world_info(), self.tick)
    }
}

impl BlockView for Settled<'_> {
    fn border(&self) -> Option<Edges> {
        self.world.edges()
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.reader.block(x, y, z)
    }
}

impl Level for Settled<'_> {
    fn tick(&self) -> u64 {
        self.tick
    }

    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }

    fn player(&self, _id: i32) -> Option<NearPlayer> {
        None
    }

    fn has_chunk_at(&self, x: i32, z: i32) -> bool {
        ChunkAccess::chunk(self.reader.0, ChunkPos::new(x >> 4, z >> 4)).is_some()
    }
}
