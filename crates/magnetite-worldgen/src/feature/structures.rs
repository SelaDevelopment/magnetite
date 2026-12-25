// Structure piece placement between feature steps.

use super::block_states;
use super::decorate::StepHook;
use super::pos::p;
use super::region::{Hm, Region};
use super::registry::placed;
use crate::random::{RandomSource, WorldgenRandom};
use crate::shape::GenTick;
use crate::structure::StructureGenerator;
use crate::structure::level::{
    BlockEntity, ChunkHeights, EntitySpawn, FeatureRunner, HeightProvider, Level, Placed,
};
use magnetite_world::{Chunk, ChunkPos};
use std::cell::RefCell;
use std::sync::Arc;

/// Places structure pieces of the center chunk through the structure module.
pub struct StructureHook<'a, 'b> {
    sg: &'b StructureGenerator<'a>,
    /// Block entities created by structures.
    pub block_entities: Vec<BlockEntity>,
    /// Entities created by structures.
    pub entities: Vec<EntitySpawn>,
    reaching: Option<Vec<Arc<crate::structure::StructureStart>>>,
}

impl<'a, 'b> StructureHook<'a, 'b> {
    /// Builds a hook for a structure generator.
    pub fn new(sg: &'b StructureGenerator<'a>) -> Self {
        Self {
            sg,
            block_entities: Vec::new(),
            entities: Vec::new(),
            reaching: None,
        }
    }
}

type Cell<'r, 'a> = RefCell<&'r mut Region<'a>>;

struct View<'c, 'r, 'a> {
    cell: &'c Cell<'r, 'a>,
}

impl HeightProvider for View<'_, '_, '_> {
    fn heights(&self, chunk: ChunkPos) -> Arc<ChunkHeights> {
        let r = self.cell.borrow();
        let (bx, bz) = (chunk.x * 16, chunk.z * 16);
        let mut ws = Vec::with_capacity(256);
        let mut of = Vec::with_capacity(256);
        for z in 0..16 {
            for x in 0..16 {
                ws.push(r.height_at(Hm::WorldSurfaceWg, bx + x, bz + z));
                of.push(r.height_at(Hm::OceanFloorWg, bx + x, bz + z));
            }
        }
        Arc::new(ChunkHeights {
            world_surface_wg: ws,
            ocean_floor_wg: of,
        })
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.cell.borrow().get(p(x, y, z))
    }

    fn takes_writes(&self, x: i32, z: i32) -> bool {
        self.cell.borrow().takes_writes(x, z)
    }

    fn may_write(&self, y: i32) -> bool {
        self.cell.borrow().may_write(y)
    }

    fn is_scheduled(&self, tick: &GenTick) -> bool {
        self.cell.borrow().is_scheduled(tick)
    }

    fn random_below(&self, bound: i32) -> i32 {
        self.cell.borrow_mut().next_int_bound(bound)
    }
}

struct Runner<'c, 'r, 'a> {
    cell: &'c Cell<'r, 'a>,
}

impl FeatureRunner for Runner<'_, '_, '_> {
    fn run(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        feature: &str,
        pos: (i32, i32, i32),
    ) -> bool {
        let mut r = self.cell.borrow_mut();
        flush(&mut r, level.chunk, level.out);
        let ok = placed(feature).place(&mut r, random, p(pos.0, pos.1, pos.2), false);
        pull(&r, level.chunk);
        ok
    }
}

impl StepHook for StructureHook<'_, '_> {
    fn structures(
        &mut self,
        region: &mut Region,
        step: usize,
        _rng: &mut WorldgenRandom,
        _decoration_seed: i64,
    ) {
        let defs = self.sg.defs();
        let sg = self.sg;
        let reaching = self
            .reaching
            .get_or_insert_with(|| sg.starts_reaching(ChunkPos::new(region.cx, region.cz)));
        if reaching.is_empty() {
            return;
        }
        let reaching: &[Arc<crate::structure::StructureStart>] = reaching;
        let cell: Cell = RefCell::new(region);
        let mut chunk: Option<Chunk> = None;
        for si in 0..defs.structures.len() {
            if defs.step_ordinal(&defs.structures[si].step) as usize != step
                || !reaching.iter().any(|s| s.index == si)
            {
                continue;
            }
            let c = chunk.get_or_insert_with(|| to_chunk(&cell.borrow()));
            let view = View { cell: &cell };
            let runner = Runner { cell: &cell };
            let mut out = Placed::default();
            self.sg
                .place_structure_with(si, c, &view, &mut out, Some(&runner));
            flush(&mut cell.borrow_mut(), c, &mut out);
            self.block_entities.extend(out.block_entities);
            self.entities.extend(out.entities);
        }
    }
}

fn to_chunk(region: &Region) -> Chunk {
    let pos = ChunkPos::new(region.cx, region.cz);
    let mut chunk = Chunk::with_height(pos, 0, region.min_y, region.height);
    let air = block_states::ids().air.def;
    for y in region.min_y..region.min_y + region.height {
        for z in 0..16 {
            for x in 0..16 {
                let s = region.get(p(region.cx * 16 + x, y, region.cz * 16 + z));
                if s != air {
                    chunk.set_block(x as usize, y, z as usize, s);
                }
            }
        }
    }
    chunk
}

// Writes the chunk differences, the pending neighbour writes, the post processing marks and the ticks into the region.
fn flush(region: &mut Region, chunk: &Chunk, out: &mut Placed) {
    for y in region.min_y..region.min_y + region.height {
        for z in 0..16 {
            for x in 0..16 {
                let pos = p(region.cx * 16 + x, y, region.cz * 16 + z);
                let s = chunk.block(x as usize, y, z as usize);
                if s != region.get(pos) {
                    region.set_known_shape(pos, s);
                }
            }
        }
    }
    for ((x, y, z), s) in out.spill.drain(..) {
        region.set_known_shape(p(x, y, z), s);
    }
    for (x, y, z) in out.post.drain(..) {
        region.mark(p(x, y, z));
    }
    for tick in out.ticks.drain(..) {
        region.schedule(tick);
    }
}

// Copies the region center into the chunk.
fn pull(region: &Region, chunk: &mut Chunk) {
    for y in region.min_y..region.min_y + region.height {
        for z in 0..16 {
            for x in 0..16 {
                let s = region.get(p(region.cx * 16 + x, y, region.cz * 16 + z));
                if s != chunk.block(x as usize, y, z as usize) {
                    chunk.set_block(x as usize, y, z as usize, s);
                }
            }
        }
    }
}
