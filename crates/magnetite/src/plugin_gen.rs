// Plugin chunk generators, biome providers and block populators, like Paper.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_ops::NOT_NOW;
use crate::worlds::{Gen, WorldDef, saved_spawn};
use magnetite_chunkgen::{ChunkGen, Plan, Stages};
use magnetite_data::dims;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_protocol::{Decode, Encode};
use magnetite_world::{BlockEntity, Chunk, ChunkPos, FlatGenerator};
use magnetite_worldgen::HeightmapKind;
use magnetite_worldgen::biome::{BiomeSource, PluginBiomes, PluginSource};
use magnetite_worldgen::generator::{PluginHooks, WorldGenerator};
use magnetite_worldgen::settings::NoiseGeneratorSettings;
use parking_lot::Mutex;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Flag bit of a world with a plugin chunk generator.
pub(crate) const GENERATOR: u32 = 1;
/// Flag bit of a world with a plugin biome provider.
pub(crate) const PROVIDER: u32 = 2;
/// Flag bit of a biome provider that reads the climate values.
pub(crate) const CLIMATE: u32 = 4;

// Operations of the generator upcall, see jvm-abi.md.
const UP_PLAN: i32 = 0;
const UP_TERRAIN: i32 = 1;
const UP_POPULATE: i32 = 2;
const UP_BIOMES: i32 = 3;
const UP_BIOME_LIST: i32 = 4;
const UP_BASE_HEIGHT: i32 = 5;
const UP_BIOME_AT: i32 = 6;
const UP_STRUCTURES: i32 = 7;

// Plan bits of the plan upcall.
const PLAN_NOISE: i32 = 1;
const PLAN_MOBS: i32 = 16;
const PLAN_ALL: i32 = 31;

// Answer of the base height upcall when the plugin keeps the vanilla height.
const NO_HEIGHT: i32 = i32::MIN;

const FAILED: i32 = -4;

type GenFn = extern "C" fn(i32, i32, i32, i32, *mut u8, i32, *mut u8, i32) -> i32;

static UPCALL: AtomicUsize = AtomicUsize::new(0);

// World generators of plugin worlds by world id, for vanilla biome lookups.
static GENERATORS: Mutex<Option<HashMap<u8, &'static WorldGenerator>>> = Mutex::new(None);

// A buffer pointer and its element count.
type Buf = (*mut u8, i32);

const NONE: Buf = (std::ptr::null_mut(), 0);

// Calls the Java generator upcall, none before Java installed it.
fn call(op: i32, world: u8, x: i32, z: i32, a: Buf, b: Buf) -> Option<i32> {
    let addr = UPCALL.load(Ordering::Acquire);
    if addr == 0 {
        return None;
    }
    // Safe because Java installs a global upcall stub with exactly this signature and keeps it.
    let f = unsafe { std::mem::transmute::<usize, GenFn>(addr) };
    Some(f(op, i32::from(world), x, z, a.0, a.1, b.0, b.1))
}

// One bit per world id.
struct WorldBits([AtomicU64; 4]);

impl WorldBits {
    const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 4])
    }

    fn set(&self, dim: u8, on: bool) {
        let bit = 1u64 << (dim & 63);
        let word = &self.0[dim as usize >> 6];
        if on {
            word.fetch_or(bit, Ordering::Relaxed);
        } else {
            word.fetch_and(!bit, Ordering::Relaxed);
        }
    }

    fn get(&self, dim: u8) -> bool {
        self.0[dim as usize >> 6].load(Ordering::Relaxed) & (1 << (dim & 63)) != 0
    }
}

// Worlds with plugin flags, which Java fills and whose generation needs Java.
static PLUGIN_WORLDS: WorldBits = WorldBits::new();
// Worlds whose Bukkit world has block populators, which then run in every decoration.
static POPULATED: WorldBits = WorldBits::new();
// Worlds whose populators left block entities or entities for chunks that are not final yet.
static WITH_EXTRAS: WorldBits = WorldBits::new();

fn mark(dim: u8, on: bool) {
    PLUGIN_WORLDS.set(dim, on);
}

/// True when a world generates through Java, so leaf downcalls must not wait on it.
pub(crate) fn generates(dim: u8) -> bool {
    PLUGIN_WORLDS.get(dim) || POPULATED.get(dim)
}

/// True when the plugin generator wants the first vanilla mobs, like shouldGenerateMobs.
pub(crate) fn generates_mobs(dim: u8, pos: ChunkPos) -> bool {
    match call(UP_PLAN, dim, pos.x, pos.z, NONE, NONE) {
        Some(bits) if bits >= 0 => bits & PLAN_MOBS != 0,
        _ => true,
    }
}

/// Gives a new world definition its plugin flags and notes the world.
pub(crate) fn adopt(def: &mut WorldDef, flags: u32) {
    wrap(&mut def.generator, flags);
    mark(def.id, matches!(def.generator, Gen::Plugin { .. }));
}

/// Puts plugin flags around a generator, keeping the vanilla one as the base.
pub(crate) fn wrap(generator: &mut Gen, flags: u32) {
    if flags == 0 {
        return;
    }
    let base = match std::mem::replace(generator, Gen::Debug) {
        Gen::Plugin { base, .. } => base,
        other => Box::new(other),
    };
    *generator = Gen::Plugin { base, flags };
}

// Keeps a state id inside the block state table.
fn valid_state(s: u32) -> u32 {
    if s < magnetite_data::blocks::STATE_COUNT {
        s
    } else {
        0
    }
}

fn biome_count() -> u32 {
    magnetite_world::biome_count() as u32
}

fn plains() -> u32 {
    magnetite_data::network::registry("minecraft:worldgen/biome")
        .and_then(|r| r.id_of("minecraft:plains"))
        .unwrap_or(0)
}

/// Block entity data a populator gave a block, saved with the chunk once it is final.
#[derive(Debug, Clone)]
struct RegionBlockEntity {
    pos: [i32; 3],
    be: BlockEntity,
}

/// What populators left in a chunk that is not final yet.
#[derive(Debug, Default)]
struct Extras {
    block_entities: Vec<RegionBlockEntity>,
    entities: Vec<Compound>,
}

// Extras by world and chunk. Overlapping decorations never run at once.
static EXTRAS: Mutex<Option<HashMap<(u8, ChunkPos), Extras>>> = Mutex::new(None);

/// The square a populator on this thread works on, for trees the plugin asks Rust to grow.
#[derive(Clone, Copy)]
struct Square {
    world: u8,
    center: ChunkPos,
    states: *mut Vec<u32>,
    biomes: *const Arc<Vec<u32>>,
}

thread_local! {
    static SQUARE: Cell<Option<Square>> = const { Cell::new(None) };
    // Plan bits of the chunk whose terrain this worker builds, for flat and debug bases.
    static PLAN_BITS: Cell<Option<(u8, ChunkPos, i32)>> = const { Cell::new(None) };
}

/// The vanilla generator a plugin generator runs around.
enum Base {
    /// Vanilla noise terrain.
    Noise,
    /// Superflat layers from the lowest y, which stand in for the noise step.
    Flat(Vec<u32>),
    /// The debug world, whose plugin worlds keep only vanilla decoration.
    Debug,
}

/// The Java stages of a world, a plugin generator or only the block populators of its world.
struct JavaStages {
    world: u8,
    /// Terrain and decoration stay vanilla, only populators and the finish step run.
    vanilla: bool,
    base: Base,
}

/// Populator stages of a vanilla world, one atomic load per decoration until a plugin adds one.
pub(crate) fn populate_only(world: u8, generator: &'static WorldGenerator) -> Arc<dyn Stages> {
    // Trees populators grow and vanilla biome lookups use the generator.
    GENERATORS
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(world, generator);
    Arc::new(JavaStages {
        world,
        vanilla: true,
        base: Base::Noise,
    })
}

impl Stages for JavaStages {
    fn plan(&self, pos: ChunkPos) -> Plan {
        if self.vanilla {
            return Plan::VANILLA;
        }
        let bits = match call(UP_PLAN, self.world, pos.x, pos.z, NONE, NONE) {
            Some(bits) if bits >= 0 => bits,
            _ => PLAN_ALL,
        };
        PLAN_BITS.with(|p| p.set(Some((self.world, pos, bits))));
        let decorations = bits & 8 != 0;
        match self.base {
            Base::Noise => Plan {
                noise: bits & PLAN_NOISE != 0,
                surface: bits & 2 != 0,
                carvers: bits & 4 != 0,
                decorations,
            },
            // Superflat has no surface, caves or features, its layers fill the noise step.
            Base::Flat(_) => Plan {
                noise: false,
                surface: false,
                carvers: false,
                decorations: false,
            },
            // Like Paper, a debug world with a plugin generator keeps only the plains features.
            Base::Debug => Plan {
                noise: false,
                surface: false,
                carvers: false,
                decorations,
            },
        }
    }

    fn terrain(
        &self,
        pos: ChunkPos,
        steps: u32,
        min_y: i32,
        states: &mut [u32],
        biomes: &mut Vec<u32>,
    ) {
        if let Base::Flat(layers) = &self.base
            && steps & magnetite_worldgen::generator::steps::NOISE != 0
            && PLAN_BITS
                .with(Cell::get)
                .is_some_and(|(w, p, bits)| w == self.world && p == pos && bits & PLAN_NOISE != 0)
        {
            for (y, &s) in layers.iter().enumerate() {
                if let Some(layer) = states.get_mut(y * 256..(y + 1) * 256) {
                    layer.fill(s);
                }
            }
        }
        let height = (states.len() / 256) as i32;
        let mut meta: Vec<i32> = vec![steps as i32, min_y, height, biomes.len() as i32];
        meta.extend(biomes.iter().map(|&b| b as i32));
        let r = call(
            UP_TERRAIN,
            self.world,
            pos.x,
            pos.z,
            (states.as_mut_ptr().cast(), states.len() as i32),
            (meta.as_mut_ptr().cast(), meta.len() as i32),
        );
        for s in states.iter_mut() {
            *s = valid_state(*s);
        }
        if r.is_some_and(|r| r > 0 && r & 1 != 0) {
            let count = biome_count();
            for (b, &m) in biomes.iter_mut().zip(&meta[4..]) {
                if (m as u32) < count {
                    *b = m as u32;
                }
            }
        }
    }

    fn populate(
        &self,
        center: ChunkPos,
        min_y: i32,
        states: &mut [Vec<u32>],
        biomes: &mut [Arc<Vec<u32>>],
    ) -> u32 {
        if self.vanilla && !POPULATED.get(self.world) {
            return 0;
        }
        let Some(len) = states.first().map(Vec::len) else {
            return 0;
        };
        if states.len() != 9 || biomes.len() != 9 || states.iter().any(|s| s.len() != len) {
            return 0;
        }
        let quarts = biomes[0].len();
        if biomes.iter().any(|b| b.len() != quarts) {
            return 0;
        }
        // Populators may set biomes, so each chunk gets biomes of its own to write.
        let mut pointers: Vec<i64> = states.iter_mut().map(|s| s.as_mut_ptr() as i64).collect();
        for b in biomes.iter_mut() {
            pointers.push(Arc::make_mut(b).as_mut_ptr() as i64);
        }
        let mut meta = [min_y, (len / 256) as i32, quarts as i32];
        SQUARE.with(|s| {
            s.set(Some(Square {
                world: self.world,
                center,
                states: states.as_mut_ptr(),
                biomes: biomes.as_ptr(),
            }))
        });
        let r = call(
            UP_POPULATE,
            self.world,
            center.x,
            center.z,
            (pointers.as_mut_ptr().cast(), pointers.len() as i32),
            (meta.as_mut_ptr().cast(), meta.len() as i32),
        );
        SQUARE.with(|s| s.set(None));
        let mask = match r {
            Some(m) if m > 0 => (m as u32) & 0x1ff,
            _ => return 0,
        };
        let (count, fallback) = (biome_count(), plains());
        for i in (0..9).filter(|i| mask & (1 << i) != 0) {
            for v in states[i].iter_mut() {
                *v = valid_state(*v);
            }
            for b in Arc::make_mut(&mut biomes[i]).iter_mut() {
                if *b >= count {
                    *b = fallback;
                }
            }
        }
        mask
    }

    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
        if self.vanilla {
            return None;
        }
        java_base_height(self.world, x, z, kind)
    }

    fn populate_only(&self) -> bool {
        self.vanilla
    }

    fn finish(&self, chunk: &mut Chunk) -> Vec<Compound> {
        if self.vanilla && !POPULATED.get(self.world) && !WITH_EXTRAS.get(self.world) {
            return Vec::new();
        }
        let extras = EXTRAS
            .lock()
            .as_mut()
            .and_then(|m| m.remove(&(self.world, chunk.pos)));
        if self.vanilla && extras.is_none() && !POPULATED.get(self.world) {
            return Vec::new();
        }
        let extras = extras.unwrap_or_default();
        add_block_entities(chunk, extras.block_entities);
        extras.entities
    }
}

// Like Paper, generated blocks with a block entity get one when the chunk is final.
fn add_block_entities(chunk: &mut Chunk, given: Vec<RegionBlockEntity>) {
    let mut given: HashMap<[i32; 3], BlockEntity> =
        given.into_iter().map(|b| (b.pos, b.be)).collect();
    let mut found = Vec::new();
    let min_y = chunk.min_y();
    for (si, section) in chunk.sections.iter().enumerate() {
        let base_y = min_y + (si as i32) * 16;
        section.blocks.for_each_where(
            |s| magnetite_data::block_data::block_entity(s).is_some(),
            |i, s| {
                let (x, y, z) = (
                    (i & 15) as i32,
                    base_y + (i >> 8) as i32,
                    ((i >> 4) & 15) as i32,
                );
                found.push((x, y, z, s));
            },
        );
    }
    let (cx, cz) = (chunk.pos.x * 16, chunk.pos.z * 16);
    for (x, y, z, state) in found {
        let at = [cx + x, y, cz + z];
        if chunk.block_entity(x, y, z).is_some() && !given.contains_key(&at) {
            continue;
        }
        let kind = magnetite_data::block_data::block_entity(state);
        let be = match given.remove(&at) {
            Some(be) if Some(be.kind.as_str()) == kind => Some(be),
            _ => magnetite_block::behaviour(state).new_block_entity(state),
        };
        if let Some(be) = be {
            chunk.set_block_entity(x, y, z, be);
        }
    }
}

// Asks the plugin generator for the base height of a column.
fn java_base_height(world: u8, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
    let k = match kind {
        HeightmapKind::WorldSurfaceWg => 0,
        HeightmapKind::OceanFloorWg => 1,
    };
    let r = call(UP_BASE_HEIGHT, world, x, z, (std::ptr::null_mut(), k), NONE)?;
    (r != NO_HEIGHT).then_some(r)
}

/// Plugin answers the vanilla generator asks first, base heights and structure starts.
struct JavaHooks {
    world: u8,
}

impl PluginHooks for JavaHooks {
    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
        java_base_height(self.world, x, z, kind)
    }

    fn structures(&self, pos: ChunkPos) -> bool {
        call(UP_STRUCTURES, self.world, pos.x, pos.z, NONE, NONE).is_none_or(|r| r != 0)
    }
}

/// The Java side of a plugin biome provider.
struct JavaBiomes {
    world: u8,
    climate: bool,
}

impl PluginBiomes for JavaBiomes {
    fn wants_climate(&self) -> bool {
        self.climate
    }

    fn biome(&self, qx: i32, qy: i32, qz: i32, climate: Option<[f32; 6]>) -> u32 {
        let mut q = [qx, qy, qz];
        let mut c = climate.unwrap_or_default();
        let n = if climate.is_some() { 6 } else { 0 };
        match call(
            UP_BIOME_AT,
            self.world,
            qx,
            qz,
            (c.as_mut_ptr().cast(), n),
            (q.as_mut_ptr().cast(), 3),
        ) {
            Some(id) if id >= 0 && (id as u32) < biome_count() => id as u32,
            _ => plains(),
        }
    }

    fn chunk(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        min_qy: i32,
        quarts_y: i32,
        climate: Option<&[[f32; 6]]>,
    ) -> Vec<u32> {
        let n = (quarts_y.max(0) * 16) as usize;
        let mut out = vec![0i32; n + 2];
        out[0] = min_qy;
        out[1] = quarts_y;
        let mut flat: Vec<f32> = climate
            .map(|c| c.iter().flatten().copied().collect())
            .unwrap_or_default();
        let r = call(
            UP_BIOMES,
            self.world,
            chunk_x,
            chunk_z,
            (flat.as_mut_ptr().cast(), flat.len() as i32),
            (out.as_mut_ptr().cast(), out.len() as i32),
        );
        let fallback = plains();
        if r != Some(0) {
            return vec![fallback; n];
        }
        let count = biome_count();
        out[2..]
            .iter()
            .map(|&id| {
                if id >= 0 && (id as u32) < count {
                    id as u32
                } else {
                    fallback
                }
            })
            .collect()
    }

    fn possible(&self) -> Vec<u32> {
        let mut out = vec![0i32; 256];
        for _ in 0..2 {
            let cap = out.len() as i32;
            let Some(n) = call(
                UP_BIOME_LIST,
                self.world,
                0,
                0,
                NONE,
                (out.as_mut_ptr().cast(), cap),
            ) else {
                break;
            };
            if n < 0 {
                break;
            }
            if n <= cap {
                let count = biome_count();
                let mut list: Vec<u32> = Vec::new();
                for &id in &out[..n as usize] {
                    if id >= 0 && (id as u32) < count && !list.contains(&(id as u32)) {
                        list.push(id as u32);
                    }
                }
                return list;
            }
            out = vec![0i32; n as usize];
        }
        vec![plains()]
    }
}

// Superflat layer states from the lowest y, cut to the world height.
fn flat_states(layers: &[(String, i32)], min_y: i32, max_y: i32) -> Result<Vec<u32>, String> {
    let mut states = Vec::new();
    for (block, height) in layers {
        let s = magnetite_data::blocks::default_state(block)
            .ok_or_else(|| format!("unknown block {block}"))?;
        states.extend(std::iter::repeat_n(s, (*height).max(0) as usize));
    }
    states.truncate((max_y - min_y + 1).max(0) as usize);
    Ok(states)
}

/// Chunk sources of a world with plugin flags, like the Paper custom generator.
pub(crate) fn build(
    def: &WorldDef,
    base: &Gen,
    flags: u32,
    threads: usize,
) -> Result<(Option<ChunkGen>, FlatGenerator), String> {
    let (min_y, max_y) = dims::y_range(def.id);
    let env_noise = || match Gen::vanilla(def.env.stem()) {
        Gen::Noise { settings, .. } => Ok(settings),
        _ => Err("no vanilla generator for the environment".to_owned()),
    };
    let fixed = |biome: &str| serde_json::json!({ "type": "minecraft:fixed", "biome": biome });
    let (settings, biomes, stage_base, structures) = match base {
        Gen::Noise { settings, biomes } => (
            settings.clone(),
            biomes.clone(),
            Base::Noise,
            def.structures,
        ),
        // Like Paper, a debug world ignores a biome provider without a generator.
        Gen::Debug if flags & GENERATOR == 0 => {
            tracing::warn!(
                "{} has a plugin biome provider on a DEBUG world, which keeps its vanilla biomes",
                def.name
            );
            let plain = WorldDef {
                generator: base.clone(),
                ..def.clone()
            };
            return crate::worldgen::build(&plain, threads);
        }
        // Magnetite superflat has no structures or features, so a plugin flat world has none.
        Gen::Flat { layers, biome } => (
            env_noise()?,
            fixed(biome),
            Base::Flat(flat_states(layers, min_y, max_y)?),
            false,
        ),
        Gen::Debug => (
            env_noise()?,
            fixed("minecraft:plains"),
            Base::Debug,
            def.structures,
        ),
        Gen::Plugin { base, .. } => return build(def, base, flags, threads),
    };
    let kind = match stage_base {
        Base::Noise => "noise",
        Base::Flat(_) => "flat",
        Base::Debug => "debug",
    };
    let key = format!(
        "plugin/{}/{}/{}/{structures}/{flags}/{kind}/{settings}/{biomes}",
        def.id, def.key, def.seed
    );
    let world = def.id;
    let generator = magnetite_chunkgen::cached_generator(&key, || {
        let s = match &settings {
            serde_json::Value::String(name) => NoiseGeneratorSettings::load(name)?,
            inline => NoiseGeneratorSettings::from_json(&def.key, inline)?,
        };
        let mut source = BiomeSource::from_json(&biomes)?;
        if flags & PROVIDER != 0 {
            source = BiomeSource::Plugin(PluginSource {
                provider: Arc::new(JavaBiomes {
                    world,
                    climate: flags & CLIMATE != 0,
                }),
                vanilla: Box::new(source),
            });
        }
        let mut g = WorldGenerator::custom(
            crate::worldgen::flavor(def),
            def.seed,
            s,
            source,
            (min_y, max_y - min_y + 1),
        )?;
        g.set_structures(structures);
        Ok(g)
    })?;
    if flags & GENERATOR != 0 {
        generator.set_plugin_hooks(Arc::new(JavaHooks { world }));
    }
    GENERATORS
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(world, generator);
    // A provider alone keeps vanilla stages, a flat base still needs its layers from the stages.
    let vanilla = flags & GENERATOR == 0 && matches!(stage_base, Base::Noise);
    let stages: Arc<dyn Stages> = Arc::new(JavaStages {
        world,
        vanilla,
        base: stage_base,
    });
    let cg = ChunkGen::with_stages(generator, threads, world, stages)?;
    Ok((Some(cg), FlatGenerator::default()))
}

/// Sub operations of the generator host call.
mod sub {
    pub const INSTALL: i32 = 0;
    pub const SPAWN: i32 = 1;
    pub const ATTACH: i32 = 2;
    pub const VANILLA_BIOME: i32 = 3;
    pub const LOAD: i32 = 4;
    pub const POPULATORS: i32 = 5;
    pub const REGION_READ: i32 = 6;
    pub const REGION_WRITE: i32 = 7;
    pub const TREE: i32 = 8;
}

fn read_compound(r: &mut WireReader<'_>) -> Result<Compound, i32> {
    let mut b = r.bytes().ok_or(-1)?;
    match magnetite_nbt::read_network(&mut b) {
        Ok(Some(Tag::Compound(c))) => Ok(c),
        Ok(None) => Ok(Compound::new()),
        _ => Err(-1),
    }
}

fn write_compound(w: &mut WireWriter, c: &Compound) {
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(c.clone())));
    w.bytes(&bytes);
}

fn chunk_list(r: &mut WireReader<'_>) -> Result<Vec<ChunkPos>, i32> {
    let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    let mut out = Vec::with_capacity(n.min(9));
    for _ in 0..n {
        out.push(ChunkPos::new(r.int().ok_or(-1)?, r.int().ok_or(-1)?));
    }
    Ok(out)
}

// Block entities as x, y, z, kind, data, then container slots. Entities as saved data.
fn write_extras(w: &mut WireWriter, e: Option<&Extras>) {
    let (bes, ents) = e.map_or((&[][..], &[][..]), |e| {
        (&e.block_entities[..], &e.entities[..])
    });
    w.int(bes.len() as i32);
    for b in bes {
        w.int(b.pos[0]).int(b.pos[1]).int(b.pos[2]).str(&b.be.kind);
        write_compound(w, &b.be.data);
        match magnetite_block::redstone::container::container_size(&b.be.kind) {
            Some(size) => {
                w.int(size as i32);
                for s in magnetite_block::redstone::container::read_items(&b.be, size) {
                    let mut bytes = Vec::new();
                    if !s.is_empty() {
                        s.encode(&mut bytes);
                    }
                    w.bytes(&bytes);
                }
            }
            None => {
                w.int(-1);
            }
        }
    }
    w.int(ents.len() as i32);
    for c in ents {
        write_compound(w, c);
    }
}

fn read_extras(r: &mut WireReader<'_>, chunk: ChunkPos) -> Result<Extras, i32> {
    let mut out = Extras::default();
    for _ in 0..r.int().ok_or(-1)? {
        let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
        let kind = r.str().ok_or(-1)?.to_owned();
        let mut be = BlockEntity {
            kind,
            data: read_compound(r)?,
        };
        let slots = r.int().ok_or(-1)?;
        if slots >= 0 {
            let mut items = Vec::with_capacity(slots as usize);
            for _ in 0..slots {
                let mut b = r.bytes().ok_or(-1)?;
                items.push(if b.is_empty() {
                    ItemStack::empty()
                } else {
                    ItemStack::decode(&mut b).map_err(|_| -1)?
                });
            }
            magnetite_block::redstone::container::write_items(&mut be, &items);
        }
        if (pos[0] >> 4, pos[2] >> 4) == (chunk.x, chunk.z) {
            out.block_entities.push(RegionBlockEntity { pos, be });
        }
    }
    for _ in 0..r.int().ok_or(-1)? {
        let mut tag = read_compound(r)?;
        resolve_equipment(&mut tag);
        out.entities.push(tag);
    }
    Ok(out)
}

// Java sends equipment it set as item codec bytes, saved here as vanilla item data.
fn resolve_equipment(tag: &mut Compound) {
    let Some(Tag::Compound(eq)) = tag.get_mut("equipment") else {
        return;
    };
    for (_, v) in eq.iter_mut() {
        let Tag::Compound(item) = v else {
            continue;
        };
        let Some(Tag::ByteArray(b)) = item.get("magnetite:item") else {
            continue;
        };
        let bytes: Vec<u8> = b.iter().map(|x| *x as u8).collect();
        if let Ok(stack) = ItemStack::decode(&mut bytes.as_slice()) {
            *v = Tag::Compound(magnetite_entity::item_to_nbt(&stack));
        }
    }
}

/// The generator host call.
pub(crate) fn host_op(
    host: &GameHost,
    world: i32,
    r: &mut WireReader<'_>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    match r.int().ok_or(-1)? {
        sub::INSTALL => {
            let addr = usize::try_from(r.long().ok_or(-1)?).map_err(|_| -1)?;
            if addr == 0 {
                return Err(-1);
            }
            UPCALL.store(addr, Ordering::Release);
        }
        sub::SPAWN => {
            let dim = host.world_dim(world).ok_or(-1)?;
            let fixed = if r.int().ok_or(-1)? != 0 {
                let p = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
                Some((p, r.float().ok_or(-1)?))
            } else {
                None
            };
            let (p, yaw) = crate::world_access::game_mut(|g| g.plugin_world_spawn(dim, fixed))
                .ok_or(NOT_NOW)??;
            w.int(p[0]).int(p[1]).int(p[2]).int(yaw.to_bits() as i32);
        }
        sub::ATTACH => {
            let dim = host.world_dim(world).ok_or(-1)?;
            let flags = r.int().ok_or(-1)? as u32;
            let needs =
                crate::world_access::game_mut(|g| g.plugin_attach(dim, flags)).ok_or(NOT_NOW)??;
            w.int(i32::from(needs));
        }
        sub::VANILLA_BIOME => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let g = GENERATORS
                .lock()
                .as_ref()
                .and_then(|m| m.get(&dim).copied())
                .ok_or(NOT_NOW)?;
            let (qx, qy, qz) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?);
            w.int(g.vanilla_biome_at(qx, qy, qz).id as i32);
        }
        sub::LOAD => {
            // Block reads of plugin worlds load their chunks here, outside any leaf downcall.
            let dim = host.world_dim(world).ok_or(-1)?;
            let chunks = chunk_list(r)?;
            if !crate::world_access::load_chunks(dim, &chunks) {
                return Err(NOT_NOW);
            }
        }
        sub::POPULATORS => {
            // Java reports when the populator list of a world becomes empty or not.
            let dim = u8::try_from(world).map_err(|_| -1)?;
            POPULATED.set(dim, r.int().ok_or(-1)? != 0);
        }
        sub::REGION_READ => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let chunks = chunk_list(r)?;
            let extras = EXTRAS.lock();
            for c in chunks {
                write_extras(w, extras.as_ref().and_then(|m| m.get(&(dim, c))));
            }
        }
        sub::REGION_WRITE => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let n = r.int().ok_or(-1)?;
            let mut list = Vec::new();
            for _ in 0..n {
                let c = ChunkPos::new(r.int().ok_or(-1)?, r.int().ok_or(-1)?);
                list.push((c, read_extras(r, c)?));
            }
            store_extras(dim, list);
        }
        sub::TREE => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let origin = (r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?);
            let feature = r.str().ok_or(-1)?.to_owned();
            let seed = r.long().ok_or(-1)?;
            // A captured tree comes back as changed blocks and leaves the square as it was.
            if r.int().unwrap_or(0) != 0 {
                let changes = grow_captured(dim, origin, &feature, seed)?;
                w.int(changes.len() as i32);
                for (p, s) in changes {
                    w.int(p[0]).int(p[1]).int(p[2]).int(s as i32);
                }
                return Ok(());
            }
            let mask = grow(dim, origin, &feature, seed)?;
            w.int(mask as i32);
        }
        _ => return Err(-1),
    }
    Ok(())
}

// Keeps what populators left in chunks until the chunks are final, replacing earlier lists.
fn store_extras(dim: u8, list: Vec<(ChunkPos, Extras)>) {
    let mut extras = EXTRAS.lock();
    let map = extras.get_or_insert_with(HashMap::new);
    for (c, e) in list {
        if e.block_entities.is_empty() && e.entities.is_empty() {
            map.remove(&(dim, c));
        } else {
            WITH_EXTRAS.set(dim, true);
            map.insert((dim, c), e);
        }
    }
}

// Grows a configured feature on a copy of the square and returns the changed blocks.
fn grow_captured(
    dim: u8,
    origin: (i32, i32, i32),
    feature: &str,
    seed: i64,
) -> Result<Vec<([i32; 3], u32)>, i32> {
    let sq = SQUARE
        .with(Cell::get)
        .filter(|s| s.world == dim)
        .ok_or(NOT_NOW)?;
    let g = GENERATORS
        .lock()
        .as_ref()
        .and_then(|m| m.get(&dim).copied())
        .ok_or(NOT_NOW)?;
    // Safe because the populate call lent these slices to this thread and waits for Java.
    let (states, biomes) = unsafe {
        (
            std::slice::from_raw_parts(sq.states, 9),
            std::slice::from_raw_parts(sq.biomes, 9),
        )
    };
    let mut copy: Vec<Vec<u32>> = states.to_vec();
    g.place_feature_in(sq.center, &mut copy, biomes, feature, origin, seed)
        .ok_or(-1)?;
    let min_y = g.min_y().max(g.random_state().settings().min_y);
    let mut out = Vec::new();
    for (i, (before, after)) in states.iter().zip(&copy).enumerate() {
        let (dx, dz) = ((i % 3) as i32 - 1, (i / 3) as i32 - 1);
        let (bx, bz) = ((sq.center.x + dx) * 16, (sq.center.z + dz) * 16);
        for (k, (a, b)) in before.iter().zip(after).enumerate() {
            if a != b {
                let k = k as i32;
                out.push(([bx + (k & 15), min_y + k / 256, bz + ((k >> 4) & 15)], *b));
            }
        }
    }
    Ok(out)
}

// Grows a configured feature into the square the populator on this thread works on.
fn grow(dim: u8, origin: (i32, i32, i32), feature: &str, seed: i64) -> Result<u32, i32> {
    let sq = SQUARE
        .with(Cell::get)
        .filter(|s| s.world == dim)
        .ok_or(NOT_NOW)?;
    let g = GENERATORS
        .lock()
        .as_ref()
        .and_then(|m| m.get(&dim).copied())
        .ok_or(NOT_NOW)?;
    // Safe because the populate call lent these slices to this thread and waits for Java.
    let (states, biomes) = unsafe {
        (
            std::slice::from_raw_parts_mut(sq.states, 9),
            std::slice::from_raw_parts(sq.biomes, 9),
        )
    };
    let mask = g
        .place_feature_in(sq.center, states, biomes, feature, origin, seed)
        .ok_or(-1)?;
    Ok(mask)
}

impl Game {
    /// Sets the spawn of a new plugin generator world, fixed or by a vanilla style search.
    pub(crate) fn plugin_world_spawn(
        &mut self,
        dim: u8,
        fixed: Option<([i32; 3], f32)>,
    ) -> Result<([i32; 3], f32), i32> {
        if dim == dims::OVERWORLD {
            let (p, yaw) = match fixed {
                Some(s) => s,
                None => self.with_dim(dim, |g| g.find_world_spawn()).ok_or(FAILED)?,
            };
            self.world.spawn = p;
            self.world.spawn_rot = [yaw, 0.0];
            self.spawn = [
                f64::from(p[0]) + 0.5,
                f64::from(p[1]),
                f64::from(p[2]) + 0.5,
            ];
            self.store.save_level(&self.world);
            return Ok((p, yaw));
        }
        match fixed {
            Some(s) => {
                // Loaded like any world a plugin just created.
                self.with_dim(dim, |_| ()).ok_or(FAILED)?;
                let d = self.worlds.get_mut(dim).ok_or(-1)?;
                d.spawn = Some(s);
                self.worlds.generation += 1;
                self.save_world_data();
                self.publish_worlds();
                Ok(s)
            }
            None => {
                if !self.ensure_spawn(dim) {
                    return Err(FAILED);
                }
                self.worlds.get(dim).and_then(|d| d.spawn).ok_or(FAILED)
            }
        }
    }

    /// Gives an existing world a plugin generator. True when it still needs its first spawn.
    pub(crate) fn plugin_attach(&mut self, dim: u8, flags: u32) -> Result<bool, i32> {
        let d = self.worlds.get_mut(dim).ok_or(-1)?;
        wrap(&mut d.generator, flags);
        mark(dim, true);
        let key = d.key.clone();
        let has_spawn = d.spawn.is_some();
        self.worlds.generation += 1;
        let needs = if dim == dims::OVERWORLD {
            !self.store.existed
        } else {
            !has_spawn && saved_spawn(&self.store.root, &self.store.files, &key).is_none()
        };
        if self.dims.active == dim || dim == dims::OVERWORLD {
            self.with_dim(dim, |g| g.rebuild_sources());
        } else if self.loaded_dims().contains(&dim) {
            // The world loads again with the new generator.
            let before = self.dims.active;
            self.unload_dim(dim);
            self.enter(before);
        }
        self.publish_worlds();
        tracing::info!("{} generates with a plugin generator", dims::key_of(dim));
        Ok(needs)
    }

    // Makes the chunk sources of the active world again from its definition.
    fn rebuild_sources(&mut self) {
        let Some(def) = self.worlds.get(self.dims.active).cloned() else {
            return;
        };
        let all = crate::worldgen::threads(&self.config);
        let threads = if def.id == dims::OVERWORLD {
            all
        } else {
            (all / 2).max(1)
        };
        match crate::worldgen::build(&def, threads) {
            Ok((cg, flat)) => {
                if let Some(cg) = &cg {
                    cg.set_storage(self.store.chunks.clone(), self.store.time.clone());
                }
                self.chunkgen = cg;
                self.generator = flat;
            }
            Err(e) => tracing::error!("cannot start the generator of {}: {e}", def.key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_flags_wrap_the_vanilla_generator_once() {
        let mut g = Gen::flat_default();
        wrap(&mut g, 0);
        assert_eq!(g, Gen::flat_default());
        wrap(&mut g, GENERATOR);
        wrap(&mut g, GENERATOR | PROVIDER);
        assert_eq!(
            g,
            Gen::Plugin {
                base: Box::new(Gen::flat_default()),
                flags: GENERATOR | PROVIDER
            }
        );
        // Saved like the base, so a restart without the plugin keeps the vanilla terrain.
        assert_eq!(g.to_json(), Gen::flat_default().to_json());
        assert_eq!(g.world_type(), "FLAT");
    }

    #[test]
    fn calls_without_java_keep_vanilla() {
        // Tests never install the upcall, so every stage falls back to vanilla.
        let stages = JavaStages {
            world: 200,
            vanilla: false,
            base: Base::Noise,
        };
        assert_eq!(stages.plan(ChunkPos::new(0, 0)), Plan::VANILLA);
        assert_eq!(
            stages.base_height(0, 0, HeightmapKind::WorldSurfaceWg),
            None
        );
        assert!(JavaHooks { world: 200 }.structures(ChunkPos::new(3, 4)));
        let biomes = JavaBiomes {
            world: 200,
            climate: false,
        };
        assert_eq!(biomes.possible(), vec![plains()]);
        assert_eq!(biomes.chunk(0, 0, -16, 2, None), vec![plains(); 32]);
    }

    #[test]
    fn flat_and_debug_bases_turn_vanilla_terrain_off() {
        let bedrock = magnetite_data::blocks::default_state("minecraft:bedrock").unwrap();
        let layers = flat_states(
            &[
                ("minecraft:bedrock".into(), 1),
                ("minecraft:dirt".into(), 2),
            ],
            -64,
            319,
        )
        .unwrap();
        assert_eq!(layers.len(), 3);
        let flat = JavaStages {
            world: 201,
            vanilla: false,
            base: Base::Flat(layers),
        };
        let off = Plan {
            noise: false,
            surface: false,
            carvers: false,
            decorations: false,
        };
        assert_eq!(flat.plan(ChunkPos::new(1, 1)), off);
        // Without Java the plan keeps every stage, so the flat layers fill the noise step.
        let mut states = vec![0u32; 384 * 256];
        let mut biomes = vec![0u32; 96 * 16];
        flat.terrain(ChunkPos::new(1, 1), 1, -64, &mut states, &mut biomes);
        assert_eq!(states[0], bedrock);
        assert_eq!(
            states[2 * 256 + 17],
            magnetite_data::blocks::default_state("minecraft:dirt").unwrap()
        );
        assert_eq!(states[3 * 256], 0);
        // Another chunk on this worker without its own plan keeps the states.
        let mut other = vec![0u32; 384 * 256];
        flat.terrain(ChunkPos::new(2, 1), 1, -64, &mut other, &mut biomes);
        assert_eq!(other[0], 0);
        let debug = JavaStages {
            world: 202,
            vanilla: false,
            base: Base::Debug,
        };
        assert_eq!(
            debug.plan(ChunkPos::new(0, 0)),
            Plan {
                decorations: true,
                ..off
            }
        );
    }

    #[test]
    fn populators_only_run_on_marked_worlds_and_extras_reach_the_final_chunk() {
        let stages = JavaStages {
            world: 203,
            vanilla: true,
            base: Base::Noise,
        };
        assert!(stages.populate_only());
        let mut states: Vec<Vec<u32>> = vec![vec![0; 16 * 256]; 9];
        let mut biomes: Vec<Arc<Vec<u32>>> = (0..9).map(|_| Arc::new(vec![0; 64])).collect();
        assert_eq!(
            stages.populate(ChunkPos::new(0, 0), 0, &mut states, &mut biomes),
            0
        );
        let chest = magnetite_data::blocks::default_state("minecraft:chest").unwrap();
        let mut chunk = Chunk::new(ChunkPos::new(2, -1), 0);
        chunk.set_block(3, 70, 4, chest);
        chunk.set_block(5, 71, 6, chest);
        assert!(stages.finish(&mut chunk).is_empty());
        assert!(
            chunk.block_entity(3, 70, 4).is_none(),
            "a plain vanilla world stays as is"
        );

        // A populator gave one chest a loot table and spawned a pig in the chunk.
        let mut data = Compound::new();
        data.insert(
            "LootTable".into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        );
        let mut pig = Compound::new();
        pig.insert("id".into(), Tag::String("minecraft:pig".into()));
        let mut w = WireWriter::new();
        w.int(1).int(2).int(-1);
        w.int(1).int(35).int(70).int(-12).str("minecraft:chest");
        write_compound(&mut w, &data);
        w.int(27);
        let mut gem = Vec::new();
        magnetite_inventory::stack::make("minecraft:diamond", 3).encode(&mut gem);
        w.bytes(&gem);
        for _ in 1..27 {
            w.bytes(&[]);
        }
        w.int(1);
        write_compound(&mut w, &pig);
        let bytes = w.finish();
        let mut r = WireReader::new(&bytes);
        let n = r.int().unwrap();
        assert_eq!(n, 1);
        let c = ChunkPos::new(r.int().unwrap(), r.int().unwrap());
        let extras = read_extras(&mut r, c).unwrap();
        store_extras(203, vec![(c, extras)]);
        let mut back = WireWriter::new();
        write_extras(&mut back, EXTRAS.lock().as_ref().unwrap().get(&(203, c)));
        let back = back.finish();
        let mut br = WireReader::new(&back);
        assert_eq!(br.int(), Some(1), "one block entity reads back");

        let ents = stages.finish(&mut chunk);
        assert_eq!(ents.len(), 1);
        let given = chunk.block_entity(3, 70, 4).expect("the given chest");
        assert_eq!(given.kind, "minecraft:chest");
        assert!(given.data.get("LootTable").is_some());
        let slots = magnetite_block::redstone::container::read_items(given, 27);
        assert_eq!(slots[0].count, 3);
        let plain = chunk.block_entity(5, 71, 6).expect("a default chest");
        assert!(plain.data.get("LootTable").is_none());
        assert!(EXTRAS.lock().as_ref().unwrap().get(&(203, c)).is_none());

        // Marked worlds create default block entities even without extras.
        POPULATED.set(203, true);
        let mut more = Chunk::new(ChunkPos::new(9, 9), 0);
        more.set_block(0, 0, 0, chest);
        assert!(stages.finish(&mut more).is_empty());
        assert!(more.block_entity(0, 0, 0).is_some());
        assert!(generates(203));
        POPULATED.set(203, false);
        assert!(!generates(203));
    }
}
