use crate::aquifer::{Aquifer, GlobalFluid};
use crate::biome::{
    Biome, BiomeSource, BiomeTable, ParameterList, ZoomTable, obfuscate_seed, zoom_quart,
};
use crate::carver::{Carver, CarvingMask};
use crate::density::{DensityVolume, SamplerContext};
use crate::feature::{FeatureOrder, NoStructures, Region, StructureHook};
use crate::grid::{BlockGrid, BlockSets};
use crate::random::{LegacyRandomSource, Random, WorldgenRandom};
use crate::settings::NoiseGeneratorSettings;
use crate::state::RandomState;
use crate::structure::StructureGenerator;
use crate::surface::{BiomeGetter, GenContext, SurfaceSystem};
use magnetite_world::{Chunk, ChunkPos};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

type Res<T> = Result<T, String>;

const BIOME_CACHE_CHUNKS: usize = 2048;

type ChunkBiomeMap = HashMap<(i32, i32), Arc<Vec<u32>>>;

type LastChunk = ((i32, i32), Arc<Vec<u32>>);

/// A world generation dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Dimension {
    /// Lowest block y of the dimension.
    pub fn min_y(self) -> i32 {
        match self {
            Dimension::Overworld => -64,
            _ => 0,
        }
    }

    /// Height of the dimension in blocks.
    pub fn height(self) -> i32 {
        match self {
            Dimension::Overworld => 384,
            _ => 256,
        }
    }

    /// Default noise settings name.
    pub fn default_settings(self) -> &'static str {
        match self {
            Dimension::Overworld => "overworld",
            Dimension::Nether => "nether",
            Dimension::End => "end",
        }
    }
}

/// Heightmap flavours usable for base height queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeightmapKind {
    /// Highest non air block.
    WorldSurfaceWg,
    /// Highest block that blocks motion.
    OceanFloorWg,
}

/// Raw block states of one generation stage for one chunk.
pub struct NoiseBlocks {
    /// Lowest generated y.
    pub min_y: i32,
    /// Number of generated layers.
    pub height: i32,
    /// States indexed by y, then z, then x, y relative to the minimum.
    pub states: Vec<u32>,
}

/// The terrain stage to stop after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TerrainStage {
    /// Density and aquifer only.
    Noise,
    /// Noise and surface rules.
    Surface,
    /// Noise, surface rules and carvers.
    Carvers,
}

/// The vanilla terrain stages a plugin world keeps for one chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StagePlan {
    /// Density and aquifer.
    pub noise: bool,
    /// Surface rules.
    pub surface: bool,
    pub carvers: bool,
}

/// A plugin terrain hook, given step bits, states from the dimension minimum and the biomes.
pub type TerrainHook<'a> = dyn FnMut(u32, &mut [u32], &mut Vec<u32>) + 'a;

/// Plugin terrain steps a hook runs, as bits.
pub mod steps {
    /// The step after the noise stage.
    pub const NOISE: u32 = 1;
    /// The steps after the surface stage, surface, bedrock and the old whole chunk call.
    pub const SURFACE: u32 = 2;
    /// The step after the carvers.
    pub const CAVES: u32 = 4;
}

/// Block states of a terrain stage together with the generation heightmaps.
pub struct TerrainBlocks {
    /// The block states over the whole dimension height.
    pub blocks: NoiseBlocks,
    /// First free y per column of the world surface heightmap, indexed z then x.
    pub world_surface_wg: Vec<i32>,
    /// First free y per column of the ocean floor heightmap, indexed z then x.
    pub ocean_floor_wg: Vec<i32>,
}

/// Terrain of one chunk together with its stored biomes, the input of decoration.
pub struct TerrainChunk {
    /// Block states and heightmaps after the carver stage.
    pub blocks: TerrainBlocks,
    /// Stored biome ids by quart y, then z, then x from the dimension minimum.
    pub biomes: Arc<Vec<u32>>,
}

/// The 3x3 chunks of a decorated region, row major by z then x from the north west chunk.
pub struct DecoratedRegion {
    /// Center chunk.
    pub center: ChunkPos,
    states: Vec<Vec<u32>>,
    changed: Vec<bool>,
    biomes: Vec<Arc<Vec<u32>>>,
    block_entities: Vec<crate::structure::level::BlockEntity>,
    entities: Vec<crate::structure::level::EntitySpawn>,
}

/// Answers a plugin chunk generator gives before the vanilla ones, like Paper, from many threads.
pub trait PluginHooks: Send + Sync {
    /// The first free y of a column, none keeps the vanilla height.
    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32>;
    /// True when structures may start in a chunk.
    fn structures(&self, pos: ChunkPos) -> bool;
}

/// Generates the terrain and biomes of one dimension.
pub struct WorldGenerator {
    dimension: Dimension,
    min_y: i32,
    height: i32,
    structures: bool,
    state: RandomState,
    biome_source: BiomeSource,
    water: u32,
    lava: u32,
    surface: SurfaceSystem,
    carvers: Vec<Vec<&'static Carver>>,
    has_carvers: bool,
    zoom_seed: i64,
    grass: (u32, u32),
    mycelium: (u32, u32),
    dirt: u32,
    biome_cache: Mutex<ChunkBiomeMap>,
    carver_biomes: Mutex<HashMap<(i32, i32), u32>>,
    feature_order: OnceLock<Result<FeatureOrder, String>>,
    structure_shared: OnceLock<Arc<crate::structure::Shared>>,
    plugin: OnceLock<Arc<dyn PluginHooks>>,
}

// Lookup of zoomed biomes around one chunk.
struct ChunkBiomes<'a> {
    wg: &'a WorldGenerator,
    // Stored chunk biomes by chunk when reading like a world region.
    chunks: Option<ChunkBiomeMap>,
    min_quart: i32,
    quarts: i32,
    extra: HashMap<(i32, i32, i32), u32>,
    ctx: SamplerContext,
    zoom: Option<ZoomTable>,
    last: Option<LastChunk>,
    present: Option<Vec<bool>>,
}

impl ChunkBiomes<'_> {
    fn noise_biome(&mut self, qx: i32, qy: i32, qz: i32) -> u32 {
        if let Some(chunks) = self.chunks.as_mut() {
            let qy = qy.clamp(self.min_quart, self.min_quart + self.quarts - 1);
            let key = (qx >> 2, qz >> 2);
            let wg = self.wg;
            let c = match &self.last {
                Some((k, c)) if *k == key => c,
                _ => {
                    let c = chunks
                        .entry(key)
                        .or_insert_with(|| wg.stored_biomes(ChunkPos::new(key.0, key.1)))
                        .clone();
                    &self.last.insert((key, c)).1
                }
            };
            let (lx, lz, ly) = (qx & 3, qz & 3, qy - self.min_quart);
            return c[((ly * 4 + lz) * 4 + lx) as usize];
        }
        let wg = self.wg;
        let ctx = &mut self.ctx;
        *self
            .extra
            .entry((qx, qy, qz))
            .or_insert_with(|| wg.biome_id_with(ctx, qx, qy, qz))
    }
}

impl BiomeGetter for ChunkBiomes<'_> {
    fn may_contain(&mut self, ids: &[u32]) -> bool {
        let Some(chunks) = &self.chunks else {
            return true;
        };
        let present = self.present.get_or_insert_with(|| {
            let mut seen = vec![false; magnetite_world::biome_count().max(1)];
            for c in chunks.values() {
                for &b in c.iter() {
                    if let Some(slot) = seen.get_mut(b as usize) {
                        *slot = true;
                    }
                }
            }
            seen
        });
        ids.iter()
            .any(|&b| present.get(b as usize).copied().unwrap_or(true))
    }

    fn biome(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let (qx, qy, qz) = match &self.zoom {
            Some(t) => t.quart(x, y, z),
            None => zoom_quart(self.wg.zoom_seed, x, y, z),
        };
        self.noise_biome(qx, qy, qz)
    }
}

fn state_range(name: &str) -> Res<(u32, u32)> {
    let b = magnetite_data::blocks::by_name(name).ok_or_else(|| format!("no block {name}"))?;
    Ok((b.first_state, b.first_state + b.state_count))
}

impl WorldGenerator {
    /// Generator with the default noise settings of a dimension.
    pub fn new(dimension: Dimension, seed: i64) -> Res<Self> {
        Self::with_settings(dimension, seed, dimension.default_settings())
    }

    /// Generator with named noise settings such as large_biomes or amplified.
    pub fn with_settings(dimension: Dimension, seed: i64, settings: &str) -> Res<Self> {
        let settings = NoiseGeneratorSettings::load(settings)?;
        let biome_source = match dimension {
            Dimension::Overworld => BiomeSource::MultiNoise(ParameterList::preset("overworld")?),
            Dimension::Nether => BiomeSource::MultiNoise(ParameterList::preset("nether")?),
            Dimension::End => BiomeSource::end(),
        };
        Self::custom(
            dimension,
            seed,
            settings,
            biome_source,
            (dimension.min_y(), dimension.height()),
        )
    }

    /// Generator of a data pack dimension, which says what vanilla dimension it resembles.
    pub fn custom(
        dimension: Dimension,
        seed: i64,
        settings: NoiseGeneratorSettings,
        biome_source: BiomeSource,
        range: (i32, i32),
    ) -> Res<Self> {
        let (min_y, height) = range;
        let state = RandomState::new(seed, settings)?;
        let s = state.settings();
        let gctx = GenContext {
            min_y: min_y.max(s.min_y),
            height: height.min(s.height),
            sea_level: s.sea_level,
        };
        let surface = SurfaceSystem::new(&state, gctx, &s.material_rule)?;
        let biomes = BiomeTable::get();
        // Only biomes the source makes carve, so a data pack biome never changes another world.
        let possible = biome_source.possible_biome_ids();
        let mut carvers = Vec::new();
        for id in 0..magnetite_world::biome_count() as u32 {
            let mut list = Vec::new();
            if possible.contains(&id) {
                for name in &biomes.info(id).carvers {
                    list.push(Carver::named(name)?);
                }
            }
            carvers.push(list);
        }
        let has_carvers = carvers.iter().any(|l: &Vec<&Carver>| !l.is_empty());
        Ok(Self {
            dimension,
            min_y,
            height,
            structures: true,
            biome_source,
            has_carvers,
            water: magnetite_data::blocks::default_state("minecraft:water").ok_or("no water")?,
            lava: magnetite_data::blocks::default_state("minecraft:lava").ok_or("no lava")?,
            surface,
            carvers,
            zoom_seed: obfuscate_seed(seed),
            grass: state_range("minecraft:grass_block")?,
            mycelium: state_range("minecraft:mycelium")?,
            biome_cache: Mutex::new(HashMap::new()),
            carver_biomes: Mutex::new(HashMap::new()),
            feature_order: OnceLock::new(),
            structure_shared: OnceLock::new(),
            plugin: OnceLock::new(),
            dirt: magnetite_data::blocks::default_state("minecraft:dirt").ok_or("no dirt")?,
            state,
        })
    }

    pub fn dimension(&self) -> Dimension {
        self.dimension
    }

    /// Lowest block y of the build range.
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// Height of the build range in blocks.
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Where the biomes come from.
    pub fn biome_source(&self) -> &BiomeSource {
        &self.biome_source
    }

    /// Turns structure generation on or off, before the first chunk.
    pub fn set_structures(&mut self, on: bool) {
        self.structures = on;
    }

    /// True when structures generate.
    pub fn structures(&self) -> bool {
        self.structures
    }

    /// Lets a plugin chunk generator answer base heights and structure chunks, once.
    pub fn set_plugin_hooks(&self, hooks: Arc<dyn PluginHooks>) {
        let _ = self.plugin.set(hooks);
    }

    /// True unless a plugin chunk generator keeps structures out of a chunk.
    pub fn plugin_allows_structures(&self, pos: ChunkPos) -> bool {
        self.plugin.get().is_none_or(|h| h.structures(pos))
    }

    /// The seed dependent state.
    pub fn random_state(&self) -> &RandomState {
        &self.state
    }

    fn global_fluid(&self) -> GlobalFluid {
        let s = self.state.settings();
        GlobalFluid::new(s.sea_level, s.default_fluid, self.lava)
    }

    // Fills the noise stage of a chunk into a grid and returns the aquifer for later stages.
    fn fill_noise(
        &self,
        pos: ChunkPos,
        ctx: &mut SamplerContext,
        grid: Option<&mut BlockGrid>,
    ) -> (Vec<u32>, Aquifer) {
        let s = self.state.settings();
        let (lo, height) = self.noise_range();
        let volume = DensityVolume::unit(16, height, 16, pos.x * 16, lo, pos.z * 16);
        let mut aquifer = Aquifer::new(
            &self.state,
            ctx,
            &volume,
            self.global_fluid(),
            self.water,
            self.lava,
        );
        let mut density = ctx.acquire(volume.size());
        self.state
            .router()
            .final_density
            .sample_volume(ctx, &mut density, &volume);
        let mut states = Vec::new();
        let mut grid = grid;
        if grid.is_none() {
            states = vec![0u32; (height * 256) as usize];
        }
        for z in 0..volume.size_z {
            let bz = volume.block_z(z);
            for x in 0..volume.size_x {
                let bx = volume.block_x(x);
                for y in (0..volume.size_y).rev() {
                    let by = volume.block_y(y);
                    let d = density[volume.index(x, y, z)];
                    // Solid density keeps the default block, so the aquifer is only asked below it.
                    let state = if d > 0.0 {
                        s.default_block
                    } else {
                        aquifer
                            .compute_substance(ctx, bx, by, bz, d as f64)
                            .unwrap_or(s.default_block)
                    };
                    match grid.as_deref_mut() {
                        Some(g) => g.fill(x, by, z, state),
                        None => states[((y * 16 + z) * 16 + x) as usize] = state,
                    }
                }
            }
        }
        ctx.release(density);
        (states, aquifer)
    }

    /// Runs the density and aquifer stage for a chunk.
    pub fn noise_blocks(&self, pos: ChunkPos) -> NoiseBlocks {
        let (min_y, height) = self.noise_range();
        let mut ctx = SamplerContext::with_caches();
        let (states, _) = self.fill_noise(pos, &mut ctx, None);
        NoiseBlocks {
            min_y,
            height,
            states,
        }
    }

    // Lowest y and height the noise fills, the settings range cut to the build range.
    fn noise_range(&self) -> (i32, i32) {
        let s = self.state.settings();
        let lo = s.min_y.max(self.min_y);
        let hi = (s.min_y + s.height).min(self.min_y + self.height);
        (lo, (hi - lo).max(0))
    }

    /// Biomes of a chunk indexed by quart y, then z, then x from the dimension minimum.
    pub fn chunk_biomes(&self, pos: ChunkPos) -> Vec<Biome> {
        self.biome_source
            .fill_chunk(self.state.router(), pos.x, pos.z, self.min_y, self.height)
    }

    /// Biome ids of a chunk indexed like chunk_biomes.
    pub fn chunk_biome_ids(&self, pos: ChunkPos) -> Vec<u32> {
        self.biome_source
            .fill_chunk_ids(self.state.router(), pos.x, pos.z, self.min_y, self.height)
    }

    // Biome ids of a chunk as stored once, shared between nearby chunks.
    fn stored_biomes(&self, pos: ChunkPos) -> Arc<Vec<u32>> {
        let key = (pos.x, pos.z);
        if let Some(b) = self
            .biome_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return b.clone();
        }
        let ids: Arc<Vec<u32>> = Arc::new(self.chunk_biome_ids(pos));
        let mut cache = self.biome_cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= BIOME_CACHE_CHUNKS {
            cache.clear();
        }
        cache.entry(key).or_insert(ids).clone()
    }

    /// Biome at a quart position.
    pub fn biome_at(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> Biome {
        let mut ctx = SamplerContext::with_caches();
        self.biome_source
            .biome_at(self.state.router(), &mut ctx, quart_x, quart_y, quart_z)
    }

    /// Biome at a quart position from the vanilla source, also in worlds with a plugin provider.
    pub fn vanilla_biome_at(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> Biome {
        let source = match &self.biome_source {
            BiomeSource::Plugin(p) => p.vanilla.as_ref(),
            other => other,
        };
        let mut ctx = SamplerContext::with_caches();
        source.biome_at(self.state.router(), &mut ctx, quart_x, quart_y, quart_z)
    }

    fn biome_id_with(&self, ctx: &mut SamplerContext, qx: i32, qy: i32, qz: i32) -> u32 {
        self.biome_source
            .biome_at(self.state.router(), ctx, qx, qy, qz)
            .id
    }

    /// Runs the terrain stages up to a stage and returns the raw states and heightmaps.
    pub fn generate_terrain_blocks(&self, pos: ChunkPos, stage: TerrainStage) -> TerrainBlocks {
        self.generate_terrain_blocks_with(pos, stage, true)
    }

    /// Like generate_terrain_blocks, with or without structure terrain adaptation.
    pub fn generate_terrain_blocks_with(
        &self,
        pos: ChunkPos,
        stage: TerrainStage,
        adapt: bool,
    ) -> TerrainBlocks {
        let min_y = self.min_y;
        let mut grid = BlockGrid::new(min_y, self.height);
        let mut ctx = SamplerContext::with_caches();
        if adapt && let Some(b) = StructureGenerator::new(self).beardifier_for(pos) {
            ctx.set_user(crate::density::ContextKey::Beardifier, b);
        }
        let (_, mut aquifer) = self.fill_noise(pos, &mut ctx, Some(&mut grid));
        if stage >= TerrainStage::Surface {
            self.surface_stage(pos, &mut ctx, &mut grid);
        }
        if stage >= TerrainStage::Carvers {
            self.carve(pos, &mut ctx, &mut aquifer, &mut grid);
        }
        Self::finish_blocks(grid)
    }

    // The generation heightmaps of a grid and its states.
    fn finish_blocks(grid: BlockGrid) -> TerrainBlocks {
        let mut ws = Vec::with_capacity(256);
        let mut of = Vec::with_capacity(256);
        for z in 0..16 {
            for x in 0..16 {
                ws.push(grid.surface_first_free(x, z));
                of.push(grid.floor_first_free(x, z));
            }
        }
        TerrainBlocks {
            blocks: NoiseBlocks {
                min_y: grid.min_y,
                height: grid.height,
                states: grid.states,
            },
            world_surface_wg: ws,
            ocean_floor_wg: of,
        }
    }

    // Applies the surface rules to a chunk grid.
    fn surface_stage(&self, pos: ChunkPos, ctx: &mut SamplerContext, grid: &mut BlockGrid) {
        let min_y = self.min_y;
        let mut chunks = HashMap::new();
        for (cx, cz) in std::iter::once((0, 0)).chain(
            (-1..=1)
                .flat_map(|dx| (-1..=1).map(move |dz| (dx, dz)))
                .filter(|d| *d != (0, 0)),
        ) {
            let p = ChunkPos::new(pos.x + cx, pos.z + cz);
            chunks.insert((p.x, p.z), self.stored_biomes(p));
        }
        let mut getter = ChunkBiomes {
            wg: self,
            chunks: Some(chunks),
            min_quart: min_y >> 2,
            quarts: self.height >> 2,
            extra: HashMap::new(),
            ctx: SamplerContext::with_caches(),
            zoom: Some(ZoomTable::new(
                self.zoom_seed,
                pos.x,
                pos.z,
                min_y,
                min_y + self.height,
            )),
            last: None,
            present: None,
        };
        let noise_min = self.state.settings().min_y;
        self.surface
            .build(ctx, grid, &mut getter, pos.x, pos.z, noise_min);
    }

    /// Terrain of a chunk in a plugin world. Planned vanilla stages run, then the plugin hook.
    pub fn terrain_chunk_hooked(
        &self,
        pos: ChunkPos,
        plan: StagePlan,
        hook: &mut TerrainHook<'_>,
    ) -> TerrainChunk {
        let mut biomes = self.stored_biomes(pos).as_ref().clone();
        let mut grid = BlockGrid::new(self.min_y, self.height);
        let mut ctx = SamplerContext::with_caches();
        let mut aquifer = if plan.noise {
            if let Some(b) = StructureGenerator::new(self).beardifier_for(pos) {
                ctx.set_user(crate::density::ContextKey::Beardifier, b);
            }
            self.fill_noise(pos, &mut ctx, Some(&mut grid)).1
        } else {
            let (lo, height) = self.noise_range();
            let volume = DensityVolume::unit(16, height, 16, pos.x * 16, lo, pos.z * 16);
            Aquifer::new(
                &self.state,
                &mut ctx,
                &volume,
                self.global_fluid(),
                self.water,
                self.lava,
            )
        };
        let mut flush = |pending: &mut u32, grid: &mut BlockGrid, biomes: &mut Vec<u32>| {
            if *pending != 0 {
                hook(*pending, &mut grid.states, biomes);
                grid.rescan();
                *pending = 0;
            }
        };
        let mut pending = steps::NOISE;
        if plan.surface {
            flush(&mut pending, &mut grid, &mut biomes);
            self.surface_stage(pos, &mut ctx, &mut grid);
        }
        pending |= steps::SURFACE;
        if plan.carvers {
            flush(&mut pending, &mut grid, &mut biomes);
            self.carve(pos, &mut ctx, &mut aquifer, &mut grid);
        }
        pending |= steps::CAVES;
        flush(&mut pending, &mut grid, &mut biomes);
        TerrainChunk {
            blocks: Self::finish_blocks(grid),
            biomes: Arc::new(biomes),
        }
    }

    // Biome that picks the carvers of a chunk, kept because 289 chunks ask for each one.
    fn carver_biome(&self, ctx: &mut SamplerContext, sx: i32, sz: i32) -> u32 {
        let key = (sx, sz);
        if let Some(id) = self
            .carver_biomes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return *id;
        }
        let id = self.biome_id_with(ctx, (sx * 16) >> 2, 0, (sz * 16) >> 2);
        let mut cache = self.carver_biomes.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 1 << 16 {
            cache.clear();
        }
        cache.insert(key, id);
        id
    }

    fn carve(
        &self,
        pos: ChunkPos,
        ctx: &mut SamplerContext,
        aquifer: &mut Aquifer,
        grid: &mut BlockGrid,
    ) {
        if !self.has_carvers {
            return;
        }
        let gctx = self.surface.gctx();
        let max_y = gctx.min_y + gctx.height - 1 - 7;
        let mut mask = CarvingMask::new(gctx.min_y + 1, max_y);
        let mut random = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(0)));
        let mut biome_ctx = SamplerContext::with_caches();
        let seed = self.state.seed();
        for dx in -8..=8 {
            for dz in -8..=8 {
                let (sx, sz) = (pos.x + dx, pos.z + dz);
                let id = self.carver_biome(&mut biome_ctx, sx, sz);
                for (index, carver) in self.carvers[id as usize].iter().enumerate() {
                    random.set_large_feature_seed(seed.wrapping_add(index as i64), sx, sz);
                    if carver.is_start_chunk(&mut random) {
                        carver.carve(&gctx, &mut random, (pos.x, pos.z), (sx, sz), &mut mask);
                    }
                }
            }
        }
        if mask.is_empty() {
            return;
        }
        let sets = BlockSets::get();
        let mut getter = ChunkBiomes {
            wg: self,
            chunks: None,
            min_quart: 0,
            quarts: 0,
            extra: HashMap::new(),
            ctx: SamplerContext::with_caches(),
            zoom: None,
            last: None,
            present: None,
        };
        let (grass, mycelium, dirt) = (self.grass, self.mycelium, self.dirt);
        mask.visit(|x, z, bottom, top| {
            let (wx, wz) = (pos.x * 16 + x, pos.z * 16 + z);
            let mut has_grass = false;
            for wy in (bottom..=top).rev() {
                let old = grid.get(x, wy, z);
                if sets.uncarvable[old as usize] {
                    continue;
                }
                if (old >= grass.0 && old < grass.1) || (old >= mycelium.0 && old < mycelium.1) {
                    has_grass = true;
                }
                let Some(new) = aquifer.compute_substance(ctx, wx, wy, wz, 0.0) else {
                    continue;
                };
                grid.set(x, wy, z, new);
                if has_grass && grid.get(x, wy - 1, z) == dirt {
                    let under_fluid = magnetite_world::has_fluid(new);
                    if let Some(top_state) = self.surface.top_material(
                        ctx,
                        grid,
                        &mut getter,
                        wx,
                        wy - 1,
                        wz,
                        under_fluid,
                    ) {
                        grid.set(x, wy - 1, z, top_state);
                    }
                }
            }
        });
    }

    /// Generates the noise stage including biomes into a chunk.
    pub fn generate_noise(&self, pos: ChunkPos) -> Chunk {
        let blocks = self.noise_blocks(pos);
        let ids: Vec<u32> = self.chunk_biome_ids(pos);
        self.to_chunk(pos, &blocks, &ids)
    }

    /// Generates noise, surface and carvers including biomes into a chunk.
    pub fn generate_terrain(&self, pos: ChunkPos) -> Chunk {
        let t = self.generate_terrain_blocks(pos, TerrainStage::Carvers);
        let ids = self.stored_biomes(pos);
        self.to_chunk(pos, &t.blocks, &ids)
    }

    fn to_chunk(&self, pos: ChunkPos, blocks: &NoiseBlocks, biomes: &[u32]) -> Chunk {
        let default_biome = biomes.first().copied().unwrap_or(0);
        let mut chunk = Chunk::with_height(pos, default_biome, self.min_y, self.height);
        for s in 0..(self.height >> 4) {
            let section = &mut chunk.sections[s as usize];
            for qy in 0..4 {
                for z in 0..4 {
                    for x in 0..4 {
                        let b = biomes[(((s * 4 + qy) * 4 + z) * 4 + x) as usize];
                        section.biomes.set(((qy * 4 + z) * 4 + x) as usize, b);
                    }
                }
            }
        }
        for y in 0..blocks.height {
            for z in 0..16 {
                for x in 0..16 {
                    let st = blocks.states[((y * 16 + z) * 16 + x) as usize];
                    if st != 0 {
                        chunk.set_block(x as usize, blocks.min_y + y, z as usize, st);
                    }
                }
            }
        }
        chunk
    }

    /// First free height of a column, the y above the highest matching block.
    pub fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> i32 {
        if let Some(y) = self.plugin.get().and_then(|h| h.base_height(x, z, kind)) {
            return y;
        }
        let s = self.state.settings();
        let volume = DensityVolume::unit(1, s.height, 1, x, s.min_y, z);
        let mut ctx = SamplerContext::with_caches();
        let mut aquifer = Aquifer::new(
            &self.state,
            &mut ctx,
            &volume,
            self.global_fluid(),
            self.water,
            self.lava,
        );
        let mut density = ctx.acquire(volume.size());
        self.state
            .router()
            .final_density
            .sample_volume(&mut ctx, &mut density, &volume);
        for y in (0..volume.size_y).rev() {
            let by = volume.block_y(y);
            let d = density[volume.index(0, y, 0)];
            let state = aquifer
                .compute_substance(&mut ctx, x, by, z, d as f64)
                .unwrap_or(s.default_block);
            let hit = match kind {
                HeightmapKind::WorldSurfaceWg => state != 0,
                HeightmapKind::OceanFloorWg => state == s.default_block,
            };
            if hit {
                return by + 1;
            }
        }
        s.min_y
    }

    /// Terrain and stored biomes of one chunk, the unit a server caches for decoration.
    pub fn terrain_chunk(&self, pos: ChunkPos) -> TerrainChunk {
        self.terrain_chunk_with(pos, true)
    }

    /// Like terrain_chunk, with or without structure terrain adaptation.
    pub fn terrain_chunk_with(&self, pos: ChunkPos, adapt: bool) -> TerrainChunk {
        TerrainChunk {
            blocks: self.generate_terrain_blocks_with(pos, TerrainStage::Carvers, adapt),
            biomes: self.stored_biomes(pos),
        }
    }

    /// Structure data shared by all structure generators of this world generator.
    pub fn structure_shared(&self) -> Arc<crate::structure::Shared> {
        self.structure_shared
            .get_or_init(|| Arc::new(crate::structure::Shared::new(self)))
            .clone()
    }

    /// Feature order of the dimension, built once.
    pub fn feature_order(&self) -> Result<&FeatureOrder, String> {
        self.feature_order
            .get_or_init(|| FeatureOrder::build(&self.biome_source.possible_biome_ids()))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Decorates a center chunk from the 3x3 terrain around it. Writes may reach its neighbours.
    pub fn decorate(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
        structures: Option<&StructureGenerator>,
    ) -> Res<DecoratedRegion> {
        if terrain.len() != 9 {
            return Err("decoration needs nine terrain chunks".to_owned());
        }
        let order = self.feature_order()?;
        let _scope = crate::feature::GeneratorScope::enter(self);
        let (mut region, biomes) = self.build_region(center, terrain);
        let (mut block_entities, mut entities) = (Vec::new(), Vec::new());
        match structures {
            Some(sg) => {
                let mut hook = StructureHook::new(sg);
                crate::feature::apply(&mut region, order, self.state.seed(), &mut hook);
                block_entities = hook.block_entities;
                entities = hook.entities;
            }
            None => crate::feature::apply(&mut region, order, self.state.seed(), &mut NoStructures),
        }
        block_entities.append(&mut region.block_entities);
        let (states, changed) = region.into_parts();
        Ok(DecoratedRegion {
            center,
            states,
            changed,
            biomes,
            block_entities,
            entities,
        })
    }

    /// The nine terrain chunks as a region without features, for plugin worlds with decoration off.
    pub fn undecorated(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
    ) -> Res<DecoratedRegion> {
        if terrain.len() != 9 {
            return Err("decoration needs nine terrain chunks".to_owned());
        }
        let biomes = terrain.iter().map(|t| t.biomes.clone()).collect();
        let states = terrain
            .into_iter()
            .map(|t| t.blocks.blocks.states)
            .collect();
        Ok(DecoratedRegion {
            center,
            states,
            changed: vec![false; 9],
            biomes,
            block_entities: Vec::new(),
            entities: Vec::new(),
        })
    }

    fn build_region(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
    ) -> (Region, Vec<Arc<Vec<u32>>>) {
        let s = self.state.settings();
        let biomes: Vec<Arc<Vec<u32>>> = terrain.iter().map(|t| t.biomes.clone()).collect();
        let tiles = terrain.into_iter().map(|t| (t.blocks, t.biomes)).collect();
        let mut region = Region::new(center.x, center.z, s.sea_level, self.zoom_seed, tiles);
        region.gen_min_y = self.min_y.max(s.min_y);
        region.gen_depth = self.height.min(s.height);
        let rand = self
            .state
            .positional_for("minecraft:worldgen_region_random")
            .at(center.x * 16, 0, center.z * 16);
        region.configure(self.state.seed(), self.dimension, rand);
        (region, biomes)
    }

    /// Places a configured feature such as a tree into a decoration square, for plugin populators.
    pub fn place_feature_in(
        &self,
        center: ChunkPos,
        states: &mut [Vec<u32>],
        biomes: &[Arc<Vec<u32>>],
        feature: &str,
        origin: (i32, i32, i32),
        seed: i64,
    ) -> Option<u32> {
        if states.len() != 9 || biomes.len() != 9 {
            return None;
        }
        let _scope = crate::feature::GeneratorScope::enter(self);
        let s = self.state.settings();
        let min_y = self.min_y.max(s.min_y);
        let tiles = states
            .iter_mut()
            .zip(biomes)
            .map(|(st, b)| {
                let blocks = NoiseBlocks {
                    min_y,
                    height: self.height,
                    states: std::mem::take(st),
                };
                let wg = vec![min_y; 256];
                (
                    TerrainBlocks {
                        blocks,
                        world_surface_wg: wg.clone(),
                        ocean_floor_wg: wg,
                    },
                    b.clone(),
                )
            })
            .collect();
        let mut region = Region::new(center.x, center.z, s.sea_level, self.zoom_seed, tiles);
        region.configure(self.state.seed(), self.dimension, Random::new(true, seed));
        let mut rng = WorldgenRandom::new(Random::new(true, seed));
        let (x, y, z) = origin;
        let placed = crate::feature::try_place_configured(
            &mut region,
            &mut rng,
            feature,
            crate::feature::Pos { x, y, z },
        );
        let (out, changed) = region.into_parts();
        for (dst, src) in states.iter_mut().zip(out) {
            *dst = src;
        }
        placed?;
        Some(
            changed
                .iter()
                .enumerate()
                .filter(|(_, c)| **c)
                .fold(0, |m, (i, _)| m | 1 << i),
        )
    }

    /// Places one configured feature at the center of a chunk surface, a debugging aid for oracle tests.
    pub fn decorate_forced(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
        placed_feature: &str,
    ) -> Res<DecoratedRegion> {
        let _scope = crate::feature::GeneratorScope::enter(self);
        let (mut region, biomes) = self.build_region(center, terrain);
        let seed = self.state.seed();
        let mut rng = WorldgenRandom::new(Random::Xoroshiro(
            crate::random::XoroshiroRandomSource::new(0),
        ));
        let ds = rng.set_decoration_seed(seed, center.x * 16, center.z * 16);
        rng.set_feature_seed(ds, 0, 0);
        let (x, z) = (center.x * 16 + 8, center.z * 16 + 8);
        let y = region.height_at(crate::feature::Hm::WorldSurfaceWg, x, z);
        crate::feature::place_configured(
            &mut region,
            &mut rng,
            placed_feature,
            crate::feature::Pos { x, y, z },
        );
        let (states, changed) = region.into_parts();
        Ok(DecoratedRegion {
            center,
            states,
            changed,
            biomes,
            block_entities: Vec::new(),
            entities: Vec::new(),
        })
    }

    /// Terrain of the 3x3 neighbourhood of a chunk, generated in parallel.
    pub fn neighbourhood_terrain(&self, center: ChunkPos) -> Vec<TerrainChunk> {
        let mut out: Vec<Option<TerrainChunk>> = (0..9).map(|_| None).collect();
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..9)
                .map(|i| {
                    let pos = ChunkPos::new(center.x + (i % 3) - 1, center.z + (i / 3) - 1);
                    scope.spawn(move || self.terrain_chunk(pos))
                })
                .collect();
            for (slot, h) in out.iter_mut().zip(handles) {
                *slot = h.join().ok();
            }
        });
        out.into_iter().flatten().collect()
    }

    /// Generates a finished chunk with all features, thread safe. A caching server calls decorate.
    pub fn generate_full(&self, pos: ChunkPos) -> Chunk {
        let sg = StructureGenerator::new(self);
        self.generate_full_with(pos, Some(&sg))
    }

    /// Like generate_full with an optional shared structure generator.
    pub fn generate_full_with(
        &self,
        pos: ChunkPos,
        structures: Option<&StructureGenerator>,
    ) -> Chunk {
        let terrain = self.neighbourhood_terrain(pos);
        match self.decorate(pos, terrain, structures) {
            Ok(region) => region.chunk(self, 0, 0),
            Err(_) => self.generate_terrain(pos),
        }
    }
}

impl Drop for DecoratedRegion {
    fn drop(&mut self) {
        for s in self.states.drain(..) {
            crate::pool::recycle(s);
        }
    }
}

impl DecoratedRegion {
    /// Like chunk, but moves the block states out, so the offset must not be read again.
    pub fn take_chunk(&mut self, gen_: &WorldGenerator, dx: i32, dz: i32) -> Chunk {
        let i = ((dz + 1) * 3 + (dx + 1)) as usize;
        let pos = ChunkPos::new(self.center.x + dx, self.center.z + dz);
        // Terrain states cover the whole build height.
        let blocks = NoiseBlocks {
            min_y: gen_.min_y,
            height: gen_.height,
            states: std::mem::take(&mut self.states[i]),
        };
        let chunk = gen_.to_chunk(pos, &blocks, &self.biomes[i]);
        crate::pool::recycle(blocks.states);
        chunk
    }

    /// Chunk at an offset from the center, from minus one to one on each axis.
    pub fn chunk(&self, gen_: &WorldGenerator, dx: i32, dz: i32) -> Chunk {
        let i = ((dz + 1) * 3 + (dx + 1)) as usize;
        let pos = ChunkPos::new(self.center.x + dx, self.center.z + dz);
        let blocks = NoiseBlocks {
            min_y: gen_.min_y,
            height: gen_.height,
            states: self.states[i].clone(),
        };
        gen_.to_chunk(pos, &blocks, &self.biomes[i])
    }

    /// States and stored biomes of all nine chunks, for plugin populators that mark their writes.
    pub fn tiles_mut(&mut self) -> (&mut [Vec<u32>], &mut [Arc<Vec<u32>>]) {
        (&mut self.states, &mut self.biomes)
    }

    /// Stored biomes of a chunk at an offset, as plugin populators left them.
    pub fn biomes(&self, dx: i32, dz: i32) -> &Arc<Vec<u32>> {
        &self.biomes[((dz + 1) * 3 + (dx + 1)) as usize]
    }

    /// Marks chunks as written, one bit per chunk in row major order from the north west.
    pub fn mark_changed(&mut self, mask: u32) {
        for (i, c) in self.changed.iter_mut().enumerate() {
            if mask & (1 << i) != 0 {
                *c = true;
            }
        }
    }

    /// True when decoration wrote to the chunk at an offset, so its states differ from the input terrain.
    pub fn changed(&self, dx: i32, dz: i32) -> bool {
        self.changed[((dz + 1) * 3 + (dx + 1)) as usize]
    }

    /// Block states of a chunk at an offset, indexed by y, then z, then x from the dimension minimum.
    pub fn states(&self, dx: i32, dz: i32) -> &[u32] {
        &self.states[((dz + 1) * 3 + (dx + 1)) as usize]
    }

    /// Block entities of structures inside a chunk at an offset.
    pub fn block_entities(&self, dx: i32, dz: i32) -> Vec<&crate::structure::level::BlockEntity> {
        let (cx, cz) = (self.center.x + dx, self.center.z + dz);
        self.block_entities
            .iter()
            .filter(|b| (b.pos.0 >> 4) == cx && (b.pos.2 >> 4) == cz)
            .collect()
    }

    /// Entities of structures spawned inside a chunk at an offset.
    pub fn entities(&self, dx: i32, dz: i32) -> Vec<&crate::structure::level::EntitySpawn> {
        let (cx, cz) = (self.center.x + dx, self.center.z + dz);
        self.entities
            .iter()
            .filter(|e| (e.pos.0 >> 4) == cx && (e.pos.2 >> 4) == cz)
            .collect()
    }
}
