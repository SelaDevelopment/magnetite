use crate::light::ChunkLight;
use crate::palette::{Kind, PalettedContainer};
use crate::{HEIGHT, MIN_Y, has_fluid, is_air};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    ChunkBlockEntity, Heightmap, LevelChunkWithLight, LightData,
};
use magnetite_protocol::types::{BitMask, ByteArray, VarInt};
use parking_lot::Mutex;
use std::cell::UnsafeCell;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Chunk coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    /// New position.
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Chunk containing a block position.
    pub fn of_block(x: f64, z: f64) -> Self {
        Self {
            x: (x.floor() as i32) >> 4,
            z: (z.floor() as i32) >> 4,
        }
    }

    /// Chebyshev distance in chunks.
    pub fn distance(self, o: ChunkPos) -> i32 {
        (self.x - o.x).abs().max((self.z - o.z).abs())
    }
}

/// One 16 block tall section.
#[derive(Debug, Clone)]
pub struct Section {
    /// Block states.
    pub blocks: PalettedContainer,
    pub biomes: PalettedContainer,
    non_air: u16,
    fluids: u16,
}

impl Section {
    /// Empty section with one biome.
    pub fn empty(biome: u32) -> Self {
        Self {
            blocks: PalettedContainer::single(Kind::Blocks, 0),
            biomes: PalettedContainer::single(Kind::Biomes, biome),
            non_air: 0,
            fluids: 0,
        }
    }

    /// Section from loaded containers.
    pub fn from_parts(blocks: PalettedContainer, biomes: PalettedContainer) -> Self {
        let (mut non_air, mut fluids) = (0u16, 0u16);
        blocks.for_each_where(
            |_| true,
            |_, s| {
                non_air += !is_air(s) as u16;
                fluids += has_fluid(s) as u16;
            },
        );
        Self {
            blocks,
            biomes,
            non_air,
            fluids,
        }
    }

    fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    /// Biome at local coordinates.
    pub fn biome(&self, x: usize, y: usize, z: usize) -> u32 {
        self.biomes.get(Self::index(x, y, z))
    }

    /// Block state at local coordinates.
    pub fn get(&self, x: usize, y: usize, z: usize) -> u32 {
        self.blocks.get(Self::index(x, y, z))
    }

    /// Sets a block state at local coordinates.
    pub fn set(&mut self, x: usize, y: usize, z: usize, state: u32) -> u32 {
        let old = self.blocks.set(Self::index(x, y, z), state);
        if old != state {
            self.non_air = self.non_air + (!is_air(state)) as u16 - (!is_air(old)) as u16;
            self.fluids = self.fluids + has_fluid(state) as u16 - has_fluid(old) as u16;
        }
        old
    }

    /// True if all blocks are air.
    pub fn is_empty(&self) -> bool {
        self.non_air == 0
    }

    /// Writes the network form.
    pub fn write(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(&(self.non_air as i16).to_be_bytes());
        w.extend_from_slice(&(self.fluids as i16).to_be_bytes());
        self.blocks.write(w);
        self.biomes.write(w);
    }
}

/// A block entity.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEntity {
    /// Type name with its namespace.
    pub kind: String,
    /// Saved data in the vanilla format.
    pub data: Compound,
}

impl BlockEntity {
    /// Empty block entity of a type.
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            data: Compound::new(),
        }
    }
}

/// A pending block or fluid tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledTick {
    /// Block position.
    pub pos: [i32; 3],
    /// Block or fluid registry id.
    pub kind: u32,
    /// Game time when it runs.
    pub due: i64,
    /// Lower runs first among ticks due together.
    pub priority: i8,
    /// Scheduling order among ticks due together.
    pub sub: i64,
}

// Offset that keeps the y of every vanilla build height positive in a block entity key.
const KEY_Y: i32 = 2048;

/// True for the sixteen columns at the edge of a chunk that terrain blending samples.
pub fn is_border_sample(x: usize, z: usize) -> bool {
    let sampled = |v: usize| v & 3 == 0 || v == 15;
    let edge = |v: usize| v == 0 || v == 15;
    sampled(x) && sampled(z) && (edge(x) || edge(z))
}

/// Key of a block inside its chunk. Keys sort by y.
pub fn local_key(x: i32, y: i32, z: i32) -> u32 {
    ((x & 15) as u32) | (((z & 15) as u32) << 4) | (((y + KEY_Y) as u32) << 8)
}

fn key_parts(key: u32) -> (i32, i32, i32) {
    (
        (key & 15) as i32,
        (key >> 8) as i32 - KEY_Y,
        ((key >> 4) & 15) as i32,
    )
}

// Fields a client needs per block entity.
fn update_tag(be: &BlockEntity, state: u32) -> Compound {
    const KEEP: &[&str] = &[
        "front_text",
        "back_text",
        "is_waxed",
        "patterns",
        "profile",
        "note_block_sound",
        "custom_name",
        "CustomName",
        "SpawnData",
        "spawn_data",
        "Items",
        "RecordItem",
        "item",
        "sherds",
        "Book",
        "Levels",
        "primary_effect",
        "secondary_effect",
        "bees",
        "hit_direction",
        "ominous",
        "shared_data",
        "Age",
        "ExactTeleport",
        "exit_portal",
        "Rotation",
        "trial_spawner_config",
        "sealed",
        "pending_requests",
    ];
    // Game master blocks send everything they save.
    if matches!(
        be.kind.as_str(),
        "minecraft:structure_block"
            | "minecraft:jigsaw"
            | "minecraft:test_block"
            | "minecraft:test_instance_block"
    ) {
        return be.data.clone();
    }
    // A spawner shows all but its potentials and a command block nothing.
    match be.kind.as_str() {
        "minecraft:mob_spawner" => {
            let mut out = be.data.clone();
            out.shift_remove("SpawnPotentials");
            return out;
        }
        "minecraft:conduit" => return be.data.clone(),
        "minecraft:command_block" => return Compound::new(),
        _ => {}
    }
    // Campfires and pots show their items.
    let shows_items = matches!(
        be.kind.as_str(),
        "minecraft:campfire" | "minecraft:decorated_pot" | "minecraft:chiseled_bookshelf"
    );
    let mut out: Compound = be
        .data
        .iter()
        .filter(|(k, _)| KEEP.contains(&k.as_str()) && (k.as_str() != "Items" || shows_items))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    // An active trial spawner tells when its next mob comes.
    if be.kind == "minecraft:trial_spawner"
        && state_prop(state, "trial_spawner_state") == Some("active")
        && let Some(t) = be.data.get("next_mob_spawns_at")
    {
        out.insert("next_mob_spawns_at".into(), t.clone());
    }
    out
}

// A property value of a block state.
fn state_prop(state: u32, key: &str) -> Option<&'static str> {
    let b = magnetite_data::blocks::block_of_state(state)?;
    let mut idx = state.checked_sub(b.first_state)?;
    for (name, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *name == key {
            return vals.get((idx % n) as usize).copied();
        }
        idx /= n;
    }
    None
}

/// Saved fields the game keeps without using.
#[derive(Debug, Clone, Default)]
pub struct ChunkMeta {
    /// Ticks players spent near the chunk.
    pub inhabited_time: i64,
    /// Saved structure starts and references.
    pub structures: Compound,
    /// Plugin data of the chunk.
    pub plugin_values: Compound,
    /// Section range of old terrain that vanilla blends new chunks against.
    pub blending_data: Option<Compound>,
    /// Blocks vanilla updates once the chunk starts ticking.
    pub post_processing: Vec<[i32; 3]>,
}

// The packet of a chunk while players ask for it.
#[derive(Debug, Default)]
struct PacketSlot {
    bytes: Option<Arc<Vec<u8>>>,
    // Asked for since the last rest.
    asked: bool,
}

/// A loaded chunk column.
pub struct Chunk {
    /// Position.
    pub pos: ChunkPos,
    /// Sections from bottom to top over the build height of the dimension.
    pub sections: Vec<Section>,
    /// Network ids of entities inside.
    pub entities: Vec<i32>,
    /// Sky and block light.
    pub light: ChunkLight,
    /// Block entities by local key.
    pub block_entities: BTreeMap<u32, BlockEntity>,
    /// Pending block ticks.
    pub block_ticks: Vec<ScheduledTick>,
    /// Pending fluid ticks.
    pub fluid_ticks: Vec<ScheduledTick>,
    /// Changed since the last save.
    pub unsaved: bool,
    /// True for a chunk whose generation just finished.
    pub generated: bool,
    /// Saved fields the game does not use.
    pub meta: ChunkMeta,
    /// Dimension id. Packets carry sky light when it has some.
    pub dim: u8,
    // Section y of the lowest section.
    min_section: i32,
    packet: Mutex<PacketSlot>,
    // Block writes so far into the columns blending samples.
    border_edits: u64,
}

impl Chunk {
    /// Chunk with empty sections over the overworld build height.
    pub fn new(pos: ChunkPos, biome: u32) -> Self {
        Self::with_height(pos, biome, MIN_Y, HEIGHT)
    }

    /// Chunk with empty sections over a build height.
    pub fn with_height(pos: ChunkPos, biome: u32, min_y: i32, height: i32) -> Self {
        Self {
            pos,
            sections: (0..height >> 4).map(|_| Section::empty(biome)).collect(),
            entities: Vec::new(),
            light: ChunkLight::new(min_y, height),
            block_entities: BTreeMap::new(),
            block_ticks: Vec::new(),
            fluid_ticks: Vec::new(),
            unsaved: false,
            generated: false,
            meta: ChunkMeta::default(),
            dim: 0,
            min_section: min_y >> 4,
            packet: Mutex::default(),
            border_edits: 0,
        }
    }

    /// Chunk with empty sections over the build height of a dimension.
    pub fn for_dim(pos: ChunkPos, biome: u32, dim: u8) -> Self {
        let (min_y, height) = magnetite_data::dims::height_of(dim);
        let mut c = Self::with_height(pos, biome, min_y, height);
        c.dim = dim;
        c
    }

    /// Lowest block y.
    #[inline]
    pub fn min_y(&self) -> i32 {
        self.min_section << 4
    }

    /// Height in blocks.
    #[inline]
    pub fn height(&self) -> i32 {
        self.sections.len() as i32 * 16
    }

    /// Highest block y.
    #[inline]
    pub fn max_y(&self) -> i32 {
        self.min_y() + self.height() - 1
    }

    /// Section y of the lowest section.
    #[inline]
    pub fn min_section(&self) -> i32 {
        self.min_section
    }

    /// Index into sections of the section holding a block y.
    #[inline]
    pub fn section_index(&self, y: i32) -> Option<usize> {
        // One unsigned compare covers both ends.
        let i = (y >> 4).wrapping_sub(self.min_section) as u32 as usize;
        (i < self.sections.len()).then_some(i)
    }

    /// Lowest block y of a section index.
    #[inline]
    pub fn section_y(&self, index: usize) -> i32 {
        (self.min_section + index as i32) << 4
    }

    /// True when a block y is inside the build height.
    #[inline]
    pub fn in_height(&self, y: i32) -> bool {
        self.section_index(y).is_some()
    }

    /// Block entity at world y and local x.
    pub fn block_entity(&self, x: i32, y: i32, z: i32) -> Option<&BlockEntity> {
        self.block_entities.get(&local_key(x, y, z))
    }

    /// Mutable block entity.
    pub fn block_entity_mut(&mut self, x: i32, y: i32, z: i32) -> Option<&mut BlockEntity> {
        let be = self.block_entities.get_mut(&local_key(x, y, z))?;
        self.unsaved = true;
        self.packet.get_mut().bytes = None;
        Some(be)
    }

    /// Adds or replaces a block entity.
    pub fn set_block_entity(&mut self, x: i32, y: i32, z: i32, be: BlockEntity) {
        self.unsaved = true;
        self.packet.get_mut().bytes = None;
        self.block_entities.insert(local_key(x, y, z), be);
    }

    /// Removes a block entity.
    pub fn remove_block_entity(&mut self, x: i32, y: i32, z: i32) -> Option<BlockEntity> {
        let be = self.block_entities.remove(&local_key(x, y, z))?;
        self.unsaved = true;
        self.packet.get_mut().bytes = None;
        Some(be)
    }

    /// World position of a block entity key.
    pub fn key_pos(&self, key: u32) -> [i32; 3] {
        let (x, y, z) = key_parts(key);
        [self.pos.x * 16 + x, y, self.pos.z * 16 + z]
    }

    /// Block entity type id and the data a client sees for the block state it sits in.
    pub fn block_entity_update(be: &BlockEntity, state: u32) -> Option<(i32, Compound)> {
        let kind = magnetite_data::registries::BLOCK_ENTITY_TYPE.id(&be.kind)? as i32;
        Some((kind, update_tag(be, state)))
    }

    /// Block state at world y and local x.
    #[inline]
    pub fn block(&self, x: usize, y: i32, z: usize) -> u32 {
        match self.section_index(y) {
            Some(i) => self.sections[i].get(x, (y & 15) as usize, z),
            None => 0,
        }
    }

    /// Biome at world y and local x.
    pub fn biome(&self, x: usize, y: i32, z: usize) -> u32 {
        if self.sections.is_empty() {
            return 0;
        }
        let y = y.clamp(self.min_y(), self.max_y());
        match self.section_index(y) {
            Some(i) => self.sections[i].biome(x & 15, (y & 15) as usize, z & 15),
            None => 0,
        }
    }

    /// Block biomes of the whole chunk.
    pub fn column_biomes(&self) -> crate::ColumnBiomes {
        crate::ColumnBiomes {
            min_y: self.min_y(),
            sections: self.sections.iter().map(|s| s.biomes.clone()).collect(),
        }
    }

    /// Sets a block and drops the cached packet.
    pub fn set_block(&mut self, x: usize, y: i32, z: usize, state: u32) -> u32 {
        let Some(i) = self.section_index(y) else {
            return 0;
        };
        self.packet.get_mut().bytes = None;
        self.unsaved = true;
        self.border_edits += u64::from(is_border_sample(x, z));
        self.sections[i].set(x, (y & 15) as usize, z, state)
    }

    /// Puts new blocks into a section and returns the old ones.
    pub fn swap_blocks(&mut self, section: usize, blocks: PalettedContainer) -> PalettedContainer {
        self.clear_packet();
        self.unsaved = true;
        self.border_edits += 1;
        let s = &mut self.sections[section];
        let biomes = std::mem::replace(&mut s.biomes, PalettedContainer::single(Kind::Biomes, 0));
        let made = Section::from_parts(blocks, biomes);
        std::mem::replace(s, made).blocks
    }

    /// Writes a block like a vanilla ore that lands in a complete chunk.
    pub fn land_block(&mut self, x: usize, y: i32, z: usize, state: u32) {
        let unsaved = self.unsaved;
        self.set_block(x, y, z, state);
        self.unsaved = unsaved;
    }

    /// Count of block writes so far into the columns blending samples.
    pub fn border_edits(&self) -> u64 {
        self.border_edits
    }

    /// Drops the cached packet after a light change.
    pub fn clear_packet(&mut self) {
        self.packet.get_mut().bytes = None;
    }

    /// The world surface.
    fn heights(&self) -> [[u16; 256]; 3] {
        let flags = heightmap_flags();
        // Clients get no ocean floor.
        let client = [height::SURFACE, height::MOTION, height::NO_LEAVES];
        let mut h = [[0u16; 256]; 3];
        for col in 0..256 {
            let (x, z) = (col & 15, col >> 4);
            let mut left = client.iter().fold(0, |all, bit| all | bit);
            'col: for (si, s) in self.sections.iter().enumerate().rev() {
                if s.is_empty() {
                    continue;
                }
                for y in (0..16).rev() {
                    let hit = flags[s.get(x, y, z) as usize] & left;
                    if hit == 0 {
                        continue;
                    }
                    for (bit, map) in client.iter().zip(&mut h) {
                        if hit & bit != 0 {
                            map[col] = (si * 16 + y + 1) as u16;
                        }
                    }
                    left &= !hit;
                    if left == 0 {
                        break 'col;
                    }
                }
            }
        }
        h
    }

    fn heightmap(heights: &[u16; 256], height: u32) -> Vec<i64> {
        let bits = (u32::BITS - height.leading_zeros()) as usize;
        let per = 64 / bits;
        let mut out = vec![0i64; 256usize.div_ceil(per)];
        for (i, &v) in heights.iter().enumerate() {
            out[i / per] |= (v as i64) << ((i % per) * bits);
        }
        out
    }

    // Straight down sky light for a chunk that was never lit.
    fn fallback_light(&self, heights: &[u16; 256]) -> LightData {
        let mut light = LightData::default();
        for i in 0..self.sections.len() + 2 {
            let base = i as i32 * 16 - 16;
            let mut arr = vec![0u8; 2048];
            let mut any = false;
            for y in 0..16 {
                let h = base + y;
                for z in 0..16 {
                    for x in 0..16 {
                        if h >= heights[z * 16 + x] as i32 {
                            let idx = (y as usize) << 8 | z << 4 | x;
                            arr[idx >> 1] |= 15 << ((idx & 1) * 4);
                            any = true;
                        }
                    }
                }
            }
            if any {
                light.sky_mask.set(i);
                light.sky.push(ByteArray(arr));
            } else {
                light.empty_sky_mask.set(i);
            }
            light.empty_block_mask.set(i);
        }
        light
    }

    /// Network light data for the light sections in the filters.
    pub fn light_data(&self, sky_filter: BitMask, block_filter: BitMask) -> LightData {
        let light = self.light.data(sky_filter, block_filter);
        self.crop_light(light)
    }

    // Drops the sky light of a dimension without any.
    fn crop_light(&self, mut light: LightData) -> LightData {
        if !magnetite_data::dims::type_of(self.dim).has_skylight {
            light.sky_mask = BitMask::EMPTY;
            light.empty_sky_mask = BitMask::EMPTY;
            light.sky.clear();
        }
        light
    }

    /// Builds the chunk packet.
    pub fn to_packet(&self) -> LevelChunkWithLight {
        let mut sections = Vec::with_capacity(4096);
        self.sections.iter().for_each(|s| s.write(&mut sections));
        let heights = self.heights();
        LevelChunkWithLight {
            x: self.pos.x,
            z: self.pos.z,
            // Vanilla sends the client heightmaps by type id.
            heightmaps: [1, 4, 5]
                .iter()
                .zip(&heights)
                .map(|(&k, h)| Heightmap {
                    kind: VarInt(k),
                    data: Self::heightmap(h, self.height() as u32),
                })
                .collect(),
            sections: ByteArray(sections),
            block_entities: self
                .block_entities
                .iter()
                .filter_map(|(&key, be)| {
                    let (x, y, z) = key_parts(key);
                    let state = self.block(x as usize, y, z as usize);
                    let (kind, tag) = Self::block_entity_update(be, state)?;
                    Some(ChunkBlockEntity {
                        packed_xz: ((x << 4) | z) as u8,
                        y: y as i16,
                        kind,
                        tag: Tag::Compound(tag),
                    })
                })
                .collect(),
            light: if self.light.lit {
                let all = self.light.all_sections();
                self.light_data(all, all)
            } else {
                self.crop_light(self.fallback_light(&heights[0]))
            },
        }
    }

    /// Cached packet bytes with id.
    pub fn packet_bytes(&self) -> Arc<Vec<u8>> {
        let mut slot = self.packet.lock();
        slot.asked = true;
        slot.bytes
            .get_or_insert_with(|| {
                let mut bytes = self.to_packet().to_bytes();
                bytes.shrink_to_fit();
                Arc::new(bytes)
            })
            .clone()
    }

    /// Forgets the packet bytes when nobody asked for them since the last call.
    pub fn rest_packet(&mut self) {
        let slot = self.packet.get_mut();
        if !std::mem::take(&mut slot.asked) {
            slot.bytes = None;
        }
    }
}

/// Bits of the heightmaps a block counts for.
pub mod height {
    /// The world surface.
    pub const SURFACE: u8 = 1;
    /// The ocean floor.
    pub const FLOOR: u8 = 2;
    /// Blocks that stop motion and fluids.
    pub const MOTION: u8 = 4;
    /// Blocks that stop motion and fluids without leaves.
    pub const NO_LEAVES: u8 = 8;
}

/// The heightmap bits of every block state.
pub fn heightmap_flags() -> Arc<Vec<u8>> {
    use magnetite_data::blocks::{Fluid, STATE_COUNT, by_name, fluid};
    use magnetite_data::network::{tags, tags_generation};
    static CACHE: Mutex<Option<(u64, Arc<Vec<u8>>)>> = Mutex::new(None);
    let generation = tags_generation();
    let mut cache = CACHE.lock();
    if let Some((g, flags)) = cache.as_ref()
        && *g == generation
    {
        return flags.clone();
    }
    let n = STATE_COUNT as usize;
    // Data pack tags count too.
    let tagged = |name: &str| {
        let mut out = vec![false; n];
        let ids = tags().get("minecraft:block").and_then(|t| t.get(name));
        for &id in ids.into_iter().flatten() {
            let block = magnetite_data::registries::BLOCK
                .name(id as u32)
                .and_then(by_name);
            if let Some(b) = block {
                out[b.first_state as usize..(b.first_state + b.state_count) as usize].fill(true);
            }
        }
        out
    };
    let motion = tagged("minecraft:blocks_motion_in_heightmap");
    let no_leaves = tagged("minecraft:blocks_motion_in_heightmap_no_leaves");
    let flags: Vec<u8> = (0..n)
        .map(|s| {
            let wet = fluid(s as u32) != Fluid::None;
            [
                (!is_air(s as u32), height::SURFACE),
                (motion[s], height::FLOOR),
                (motion[s] || wet, height::MOTION),
                (no_leaves[s] || wet, height::NO_LEAVES),
            ]
            .iter()
            .filter(|(counts, _)| *counts)
            .fold(0, |all, (_, bit)| all | bit)
        })
        .collect();
    let flags = Arc::new(flags);
    *cache = Some((generation, flags.clone()));
    flags
}

/// Chunk storage cell. Access rules are enforced by the Lattice scheduler.
pub struct ChunkCell {
    data: UnsafeCell<Chunk>,
}

// Safe because the scheduler gives one thread mutable access at a time and no readers meanwhile.
unsafe impl Sync for ChunkCell {}

impl ChunkCell {
    /// Wraps a chunk.
    pub fn new(chunk: Chunk) -> Self {
        Self {
            data: UnsafeCell::new(chunk),
        }
    }

    /// # Safety
    pub unsafe fn get(&self) -> &Chunk {
        // Shared access.
        unsafe { &*self.data.get() }
    }

    /// # Safety
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get_mut(&self) -> &mut Chunk {
        // Exclusive access.
        unsafe { &mut *self.data.get() }
    }

    /// Exclusive access through a unique borrow.
    pub fn inner_mut(&mut self) -> &mut Chunk {
        self.data.get_mut()
    }

    /// Raw pointer for callers that prove exclusive access themselves.
    pub fn as_ptr(&self) -> *mut Chunk {
        self.data.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::blocks::default_state;

    #[test]
    fn packets_nobody_asks_for_are_forgotten() {
        let mut c = Chunk::new(ChunkPos::new(0, 0), 0);
        let first = c.packet_bytes();
        c.rest_packet();
        assert!(Arc::ptr_eq(&first, &c.packet_bytes()));
        c.rest_packet();
        c.rest_packet();
        assert!(c.packet.lock().bytes.is_none());
        assert_eq!(first, c.packet_bytes());
    }

    #[test]
    fn plants_under_water_count_as_fluid_like_vanilla() {
        for name in [
            "minecraft:water",
            "minecraft:kelp",
            "minecraft:seagrass",
            "minecraft:bubble_column",
        ] {
            assert!(has_fluid(default_state(name).unwrap()), "{name}");
        }
        let stairs = magnetite_data::blocks::by_name("minecraft:oak_stairs").unwrap();
        let wet = stairs.state_with(&[("waterlogged", "true")]).unwrap();
        let dry = stairs.state_with(&[("waterlogged", "false")]).unwrap();
        assert!(has_fluid(wet) && !has_fluid(dry));
        assert!(!has_fluid(default_state("minecraft:stone").unwrap()));
        let mut s = Section::empty(0);
        s.set(1, 2, 3, default_state("minecraft:kelp_plant").unwrap());
        assert_eq!(s.fluids, 1);
    }

    // Reads one heightmap entry of a packed long array.
    fn entry(data: &[i64], bits: usize, i: usize) -> i64 {
        let per = 64 / bits;
        (data[i / per] >> ((i % per) * bits)) & ((1 << bits) - 1)
    }

    #[test]
    fn chunks_keep_their_own_build_height() {
        let stone = default_state("stone").unwrap();
        for (min_y, height, bits) in [
            (-128, 512, 10),
            (0, 256, 9),
            (-64, 384, 9),
            (-2032, 4064, 12),
        ] {
            let mut c = Chunk::with_height(ChunkPos::new(3, -4), 0, min_y, height);
            let max_y = min_y + height - 1;
            let n = (height / 16) as usize;
            assert_eq!((c.min_y(), c.max_y(), c.height()), (min_y, max_y, height));
            assert_eq!((c.sections.len(), c.light.sections()), (n, n + 2));
            assert_eq!(c.light.min_section(), (min_y >> 4) - 1);
            assert_eq!(c.light.source_below_world(), min_y - 1);
            for y in [min_y, max_y] {
                assert_eq!(c.set_block(1, y, 2, stone), 0);
                assert_eq!(c.block(1, y, 2), stone);
            }
            for y in [min_y - 1, max_y + 1] {
                assert_eq!(c.set_block(1, y, 2, stone), 0);
                assert_eq!(c.block(1, y, 2), 0);
                assert!(!c.in_height(y) && c.section_index(y).is_none());
            }
            assert_eq!(c.section_index(max_y), Some(n - 1));
            assert_eq!(c.section_y(n - 1), max_y - 15);
            // Block entities at both limits keep their place and sort by y.
            c.set_block_entity(1, max_y, 2, BlockEntity::new("minecraft:chest"));
            c.set_block_entity(1, min_y, 2, BlockEntity::new("minecraft:chest"));
            let at: Vec<[i32; 3]> = c.block_entities.keys().map(|&k| c.key_pos(k)).collect();
            assert_eq!(at, vec![[49, min_y, -62], [49, max_y, -62]]);
            // Packets carry every section, wide enough heightmaps and bits for every light section.
            let p = c.to_packet();
            let mut sections = Vec::new();
            c.sections.iter().for_each(|s| s.write(&mut sections));
            assert_eq!(p.sections.0, sections);
            let hm = &p.heightmaps[0].data;
            assert_eq!(hm.len(), 256usize.div_ceil(64 / bits));
            assert_eq!(entry(hm, bits, 2 * 16 + 1), i64::from(height));
            assert_eq!(entry(hm, bits, 0), 0);
            let light = &p.light;
            assert_eq!(
                (light.sky_mask | light.empty_sky_mask).count_ones() as usize,
                n + 2
            );
            assert!(light.empty_block_mask.ones().all(|i| i < n + 2));
            let y = |c: &Chunk| {
                c.to_packet()
                    .block_entities
                    .iter()
                    .map(|b| b.y)
                    .collect::<Vec<_>>()
            };
            assert_eq!(y(&c), vec![min_y as i16, max_y as i16]);
        }
    }

    #[test]
    fn short_dimensions_send_no_sky_without_sky_light() {
        let mut c = Chunk::for_dim(ChunkPos::new(0, 0), 0, magnetite_data::dims::NETHER);
        assert_eq!((c.min_y(), c.sections.len()), (0, 16));
        c.light.lit = true;
        c.light.sky[3] = Some(crate::Nibbles::Uniform(15));
        c.light.block[17] = Some(crate::Nibbles::Uniform(7));
        let p = c.to_packet();
        assert!(p.light.sky_mask.is_empty() && p.light.sky.is_empty());
        assert_eq!(p.light.block_mask, BitMask::from_u64(1 << 17));
    }
}
