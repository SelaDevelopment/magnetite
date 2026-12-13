// Block access used while placing structure pieces into one chunk.

use super::StructureGenerator;
use super::geom::Pos;
use crate::generator::HeightmapKind;
use crate::random::WorldgenRandom;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{Chunk, ChunkPos};
use std::sync::Arc;

/// First free y per column of the generation heightmaps, indexed z then x.
#[derive(Debug, Clone)]
pub struct ChunkHeights {
    /// World surface heightmap.
    pub world_surface_wg: Vec<i32>,
    /// Ocean floor heightmap.
    pub ocean_floor_wg: Vec<i32>,
}

/// Supplies terrain data of chunks around the one being placed, such as from the terrain stage.
pub trait HeightProvider {
    /// Heightmaps of a chunk.
    fn heights(&self, chunk: ChunkPos) -> Arc<ChunkHeights>;
    /// Block state of the terrain at a position outside the chunk being placed.
    fn block_at(&self, x: i32, y: i32, z: i32) -> u32;
}

/// Runs placed features for jigsaw feature elements.
pub trait FeatureRunner {
    /// Places a placed feature at a position with the shared random, returns true when it placed.
    fn run(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        feature: &str,
        pos: Pos,
    ) -> bool;
}

/// A block entity created by a structure.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEntity {
    /// Block position.
    pub pos: Pos,
    /// Block entity type id such as minecraft:chest.
    pub id: String,
    /// Full data including id, position, loot table and loot seed or spawner data.
    pub nbt: Compound,
}

impl BlockEntity {
    /// Block entity with data holding only the id and position.
    pub fn new(pos: Pos, id: &str) -> BlockEntity {
        let mut nbt = Compound::new();
        nbt.insert("id".into(), Tag::String(id.into()));
        nbt.insert("x".into(), Tag::Int(pos.0));
        nbt.insert("y".into(), Tag::Int(pos.1));
        nbt.insert("z".into(), Tag::Int(pos.2));
        BlockEntity {
            pos,
            id: id.into(),
            nbt,
        }
    }

    /// Loot table of a container.
    pub fn loot_table(&self) -> Option<&str> {
        self.nbt.get("LootTable").and_then(Tag::as_str)
    }

    /// Loot seed of a container.
    pub fn loot_seed(&self) -> Option<i64> {
        self.nbt.get("LootTableSeed").and_then(Tag::as_i64)
    }

    /// Entity type a spawner spawns.
    pub fn spawner_entity(&self) -> Option<&str> {
        match self.nbt.get("SpawnData") {
            Some(Tag::Compound(d)) => match d.get("entity") {
                Some(Tag::Compound(e)) => e.get("id").and_then(Tag::as_str),
                _ => None,
            },
            _ => None,
        }
    }

    /// Sets the loot table and seed.
    pub fn set_loot(&mut self, table: &str, seed: i64) {
        self.nbt
            .insert("LootTable".into(), Tag::String(table.into()));
        self.nbt.insert("LootTableSeed".into(), Tag::Long(seed));
    }

    /// Sets the spawned entity of a spawner. A fresh spawner has no potentials, like setEntityId.
    pub fn set_spawner_entity(&mut self, entity: &str) {
        let mut e = Compound::new();
        e.insert("id".into(), Tag::String(entity.into()));
        let mut d = Compound::new();
        d.insert("entity".into(), Tag::Compound(e));
        self.nbt.insert("SpawnData".into(), Tag::Compound(d));
        self.nbt
            .insert("SpawnPotentials".into(), Tag::List(Vec::new()));
    }
}

/// An entity a structure asks to spawn.
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySpawn {
    /// Entity type id.
    pub id: String,
    /// Block position.
    pub pos: Pos,
    /// Extra data from a template or marker.
    pub nbt: Option<Compound>,
}

impl EntitySpawn {
    /// Saved form of the entity, standing in the middle of its block when its data holds no position.
    pub fn to_nbt(&self) -> Compound {
        let mut c = self.nbt.clone().unwrap_or_default();
        c.insert("id".into(), Tag::String(self.id.clone()));
        let (x, y, z) = self.pos;
        c.entry("Pos".into()).or_insert_with(|| {
            let at = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
            Tag::List(at.map(Tag::Double).to_vec())
        });
        c
    }
}

/// Block entities and entities collected while placing structures in a chunk.
#[derive(Debug, Default, Clone)]
pub struct Placed {
    /// Block entities in creation order.
    pub block_entities: Vec<BlockEntity>,
    /// Entities to spawn.
    pub entities: Vec<EntitySpawn>,
    /// Block writes into the eight chunks around the chunk being placed, in write order.
    pub spill: Vec<(Pos, u32)>,
}

impl Placed {
    /// Block entity at a position.
    pub fn block_entity_mut(&mut self, p: Pos) -> Option<&mut BlockEntity> {
        self.block_entities.iter_mut().find(|b| b.pos == p)
    }

    /// Adds or replaces the block entity at its position.
    pub fn put_block_entity(&mut self, be: BlockEntity) {
        match self.block_entities.iter().position(|b| b.pos == be.pos) {
            Some(i) => self.block_entities[i] = be,
            None => self.block_entities.push(be),
        }
    }

    /// Drops the block entity at a position.
    pub fn remove_block_entity(&mut self, p: Pos) {
        self.block_entities.retain(|b| b.pos != p);
    }
}

/// Reads and writes blocks of one chunk with world coordinates.
pub struct Level<'a, 'g> {
    /// The structure generator.
    pub sg: &'a StructureGenerator<'g>,
    /// The chunk being written.
    pub chunk: &'a mut Chunk,
    /// Heightmaps of chunks.
    pub heights: &'a dyn HeightProvider,
    own: Arc<ChunkHeights>,
    /// Collected block entities and entities.
    pub out: &'a mut Placed,
    /// Runner for feature elements, none places nothing for them.
    pub features: Option<&'a dyn FeatureRunner>,
    /// Jigsaw blocks stay instead of turning into their final state, for the jigsaw block.
    pub keep_jigsaws: bool,
    bx: i32,
    bz: i32,
    min_y: i32,
    max_y: i32,
}

impl<'a, 'g> Level<'a, 'g> {
    /// Level over a chunk.
    pub fn new(
        sg: &'a StructureGenerator<'g>,
        chunk: &'a mut Chunk,
        heights: &'a dyn HeightProvider,
        out: &'a mut Placed,
    ) -> Self {
        let g = sg.generator();
        let own = heights.heights(chunk.pos);
        Level {
            own,
            sg,
            bx: chunk.pos.x * 16,
            bz: chunk.pos.z * 16,
            min_y: g.min_y(),
            max_y: g.min_y() + g.height() - 1,
            chunk,
            heights,
            out,
            features: None,
            keep_jigsaws: false,
        }
    }

    /// Lowest y of the dimension.
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// Highest y of the dimension.
    pub fn max_y(&self) -> i32 {
        self.max_y
    }

    /// Sea level of the dimension.
    pub fn sea_level(&self) -> i32 {
        self.sg.generator().random_state().settings().sea_level
    }

    /// True when the column belongs to the chunk.
    pub fn inside(&self, x: i32, z: i32) -> bool {
        (self.bx..self.bx + 16).contains(&x) && (self.bz..self.bz + 16).contains(&z)
    }

    /// Block state, read from the terrain provider outside the chunk.
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        if y < self.min_y || y > self.max_y {
            return 0;
        }
        if self.inside(x, z) {
            self.chunk
                .block((x - self.bx) as usize, y, (z - self.bz) as usize)
        } else {
            if let Some((_, s)) = self.out.spill.iter().rev().find(|(p, _)| *p == (x, y, z)) {
                return *s;
            }
            self.heights.block_at(x, y, z)
        }
    }

    /// True when the column is in the chunk or one of the eight around it.
    pub fn in_region(&self, x: i32, z: i32) -> bool {
        ((x >> 4) - (self.bx >> 4)).abs() <= 1 && ((z >> 4) - (self.bz >> 4)).abs() <= 1
    }

    /// Like set but keeps the block entity, for state updates of the same block.
    pub fn update_state(&mut self, x: i32, y: i32, z: i32, s: u32) -> bool {
        self.write(x, y, z, s, false)
    }

    /// Sets a block in the chunk or records it for a neighbour chunk, returns false outside the region.
    pub fn set(&mut self, x: i32, y: i32, z: i32, s: u32) -> bool {
        self.write(x, y, z, s, true)
    }

    fn write(&mut self, x: i32, y: i32, z: i32, s: u32, drop_entity: bool) -> bool {
        if y < self.min_y || y > self.max_y {
            return false;
        }
        if self.inside(x, z) {
            self.chunk
                .set_block((x - self.bx) as usize, y, (z - self.bz) as usize, s);
        } else if self.in_region(x, z) {
            self.out.spill.push(((x, y, z), s));
        } else {
            return false;
        }
        if (drop_entity || s == 0) && !self.out.block_entities.is_empty() {
            self.out.remove_block_entity((x, y, z));
        }
        true
    }

    /// First free height of a column of a generation heightmap.
    pub fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        let pick = |h: &ChunkHeights| {
            let i = (((z & 15) * 16) + (x & 15)) as usize;
            match kind {
                HeightmapKind::WorldSurfaceWg => h.world_surface_wg[i],
                HeightmapKind::OceanFloorWg => h.ocean_floor_wg[i],
            }
        };
        if self.inside(x, z) {
            return pick(&self.own);
        }
        pick(&self.heights.heights(ChunkPos::new(x >> 4, z >> 4)))
    }
}
