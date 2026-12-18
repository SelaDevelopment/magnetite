// The world as mob code sees it outside the entity stage.

use crate::blocks::{ChunkAccess, WorldInfo};
use crate::explosion::Reader;
use crate::game::Game;
use magnetite_entity::{Aabb, BlockView, Edges, Level, NearPlayer, Shaper, Vec3};
use magnetite_lattice::ChunkMap;
use magnetite_world::ChunkPos;

/// Blocks and border and solid entities of the active world.
pub(crate) struct Settled<'a> {
    reader: Reader<'a>,
    world: WorldInfo,
    tick: u64,
    bodies: Vec<Aabb>,
}

impl<'a> Settled<'a> {
    /// The view of some chunks of a world.
    pub(crate) fn new(chunks: &'a ChunkMap, world: WorldInfo, tick: u64) -> Self {
        Self {
            reader: Reader(chunks),
            world,
            tick,
            bodies: Vec::new(),
        }
    }

    /// Adds the boxes of entities others cannot pass.
    pub(crate) fn with_bodies(mut self, bodies: Vec<Aabb>) -> Self {
        self.bodies = bodies;
        self
    }
}

impl Game {
    /// The active world outside the entity stage.
    pub(crate) fn settled(&self) -> Settled<'_> {
        Settled::new(&self.chunks, self.world_info(), self.tick).with_bodies(self.bodies(None))
    }

    /// Boxes of the solid entities of the active world but one and its vehicle.
    pub(crate) fn bodies(&self, but: Option<i32>) -> Vec<Aabb> {
        let dim = self.dims.active;
        let vehicle = but.and_then(|id| self.ent(id)?.vehicle);
        let others = self.entities.solid().iter().copied();
        others
            .filter(|&id| Some(id) != but && Some(id) != vehicle)
            .filter_map(|id| Some(self.entities.published(id)?.read()))
            .filter(|s| s.dim == dim && s.contact.solid)
            .map(|s| s.bbox())
            .collect()
    }
}

impl BlockView for Settled<'_> {
    fn border(&self) -> Option<Edges> {
        self.world.edges()
    }

    fn solids(&self, area: &Aabb, _who: &Shaper, out: &mut Vec<Aabb>) {
        out.extend(self.bodies.iter().filter(|b| b.intersects(area)).copied());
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
