use crate::aquifer::{Aquifer, GlobalFluid};
use crate::biome::{Biome, BiomeSource, BiomeTable, ParameterList, obfuscate_seed};
use crate::blending::Blender;
use crate::carver::{Carver, CarvingMask};
use crate::density::{DensityVolume, SamplerContext};
use crate::feature::{FeatureOrder, NoStructures, Region, StructureHook, WriteLimits};
use crate::grid::BlockGrid;
use crate::random::{LegacyRandomSource, Random, WorldgenRandom};
use crate::settings::NoiseGeneratorSettings;
use crate::shape::GenTick;
use crate::state::RandomState;
use crate::structure::StructureGenerator;
use crate::surface::SurfaceSystem;
use crate::terrain::{NoiseChunk, NoiseColumn, SOLID};
use magnetite_world::{BiomeUpscaler, Chunk, ChunkPos, ColumnBiomes};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

type Res<T> = Result<T, String>;

const BIOME_CACHE_CHUNKS: usize = 2048;

type ChunkBiomeMap = HashMap<(i32, i32), Arc<Vec<u32>>>;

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

/// A plugin terrain hook, given step bits, states from the dimension minimum and the block biomes.
pub type TerrainHook<'a> = dyn FnMut(u32, &mut [u32], &mut ColumnBiomes) + 'a;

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

impl TerrainBlocks {
    /// Block states by y, then z, then x from min_y with heightmaps found from them, like vanilla primes them for a loaded chunk.
    pub fn from_states(min_y: i32, states: Vec<u32>) -> TerrainBlocks {
        let height = (states.len() / 256) as i32;
        let motion = &crate::grid::BlockSets::get().motion_in_heightmap;
        let mut ws = vec![min_y; 256];
        let mut of = vec![min_y; 256];
        for (i, &s) in states.iter().enumerate().rev() {
            let (c, y) = (i & 255, min_y + (i >> 8) as i32 + 1);
            if ws[c] == min_y && !crate::feature::block_states::is_air(s) {
                ws[c] = y;
            }
            if of[c] == min_y && motion.get(s as usize).copied().unwrap_or(false) {
                of[c] = y;
            }
        }
        TerrainBlocks {
            blocks: NoiseBlocks {
                min_y,
                height,
                states,
            },
            world_surface_wg: ws,
            ocean_floor_wg: of,
        }
    }
}

/// Terrain of one chunk together with its block biomes, the input of decoration.
pub struct TerrainChunk {
    /// Block states and heightmaps after the terrain stage.
    pub blocks: TerrainBlocks,
    /// Block biomes upscaled from the noise biomes around the chunk.
    pub biomes: Arc<ColumnBiomes>,
    /// Noise biomes of the chunk by quart y, then z, then x, kept until it is decorated like vanilla.
    pub noise_biomes: Option<Arc<Vec<u32>>>,
    /// Block positions to post process once the chunk ticks, in the order vanilla marks them.
    pub post: Vec<[i32; 3]>,
}

/// World positions of the marks of a grid in a chunk.
fn world_marks(pos: ChunkPos, marks: &[[i32; 3]]) -> Vec<[i32; 3]> {
    marks
        .iter()
        .map(|&[x, y, z]| [pos.x * 16 + x, y, pos.z * 16 + z])
        .collect()
}

/// What the terrain step of a chunk reads besides the seed, from the biome steps before it.
pub struct TerrainInput {
    /// Block biomes from the biomes step.
    pub biomes: Arc<ColumnBiomes>,
    /// Noise biomes from the noise biomes step.
    pub noise_biomes: Arc<Vec<u32>>,
    /// Blending into old chunks nearby, none far from them.
    pub blender: Option<Arc<Blender>>,
}

/// The 3x3 chunks of a decorated region, row major by z then x from the north west chunk.
pub struct DecoratedRegion {
    /// Center chunk.
    pub center: ChunkPos,
    states: Vec<Vec<u32>>,
    changed: Vec<bool>,
    biomes: Vec<Arc<ColumnBiomes>>,
    block_entities: Vec<crate::structure::level::BlockEntity>,
    entities: Vec<crate::structure::level::EntitySpawn>,
    // Positions each chunk is marked at for post processing, the terrain marks first.
    post: Vec<Vec<[i32; 3]>>,
    // Ores that landed in complete chunks.
    landed: Vec<([i32; 3], u32)>,
    // Ticks scheduled in each chunk.
    ticks: Vec<Vec<GenTick>>,
}

/// What was grown into a square of nine chunks beside its blocks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grown {
    /// One bit per chunk whose blocks changed, in row major order from the north west.
    pub changed: u32,
    /// Ticks the new blocks asked for.
    pub ticks: Vec<GenTick>,
    /// Block entities of the new blocks.
    pub block_entities: Vec<crate::structure::level::BlockEntity>,
    /// Entities that came with the new blocks.
    pub entities: Vec<crate::structure::level::EntitySpawn>,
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
    biome_cache: Mutex<ChunkBiomeMap>,
    carver_biomes: Mutex<HashMap<(i32, i32), u32>>,
    feature_order: OnceLock<Result<FeatureOrder, String>>,
    structure_shared: OnceLock<Arc<crate::structure::Shared>>,
    plugin: OnceLock<Arc<dyn PluginHooks>>,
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
        let state = RandomState::for_height(seed, settings, min_y, height)?;
        let s = state.settings();
        let gctx = state.anchors();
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
            biome_cache: Mutex::new(HashMap::new()),
            carver_biomes: Mutex::new(HashMap::new()),
            feature_order: OnceLock::new(),
            structure_shared: OnceLock::new(),
            plugin: OnceLock::new(),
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
                        s.solid_block
                    } else {
                        aquifer
                            .compute_substance(ctx, bx, by, bz, d as f64)
                            .unwrap_or(s.solid_block)
                    };
                    match grid.as_deref_mut() {
                        Some(g) => {
                            g.fill(x, by, z, state);
                            if d <= 0.0 && state != 0 && aquifer.should_schedule_fluid_update() {
                                g.mark(x, by, z);
                            }
                        }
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

    /// Noise biome ids of a chunk by quart y, then z, then x, cached for nearby chunks.
    pub fn noise_biomes(&self, pos: ChunkPos) -> Arc<Vec<u32>> {
        self.stored_biomes(pos)
    }

    /// Noise biomes of a chunk as the vanilla noise biomes step makes them, blended into old chunks nearby.
    pub fn blended_noise_biomes(&self, pos: ChunkPos, blender: Option<&Blender>) -> Arc<Vec<u32>> {
        let base = self.stored_biomes(pos);
        let Some(b) = blender else {
            return base;
        };
        let min_q = self.min_y >> 2;
        let mut out = base.to_vec();
        for (i, id) in out.iter_mut().enumerate() {
            let (qx, qz, qy) = (i as i32 & 3, (i as i32 >> 2) & 3, i as i32 >> 4);
            if let Some(blended) = b.biome(pos.x * 4 + qx, min_q + qy, pos.z * 4 + qz) {
                *id = blended;
            }
        }
        Arc::new(out)
    }

    /// Seed of the biome zoom from noise biomes to block biomes.
    pub fn zoom_seed(&self) -> i64 {
        self.zoom_seed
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

    /// Block biomes of a chunk, upscaled from the noise biomes of it and its neighbours.
    pub fn block_biomes(&self, pos: ChunkPos) -> Arc<ColumnBiomes> {
        self.block_biomes_with(pos, &mut |p| self.stored_biomes(p))
    }

    /// Block biomes of a chunk upscaled from the noise biomes a lookup gives for it and its neighbours.
    pub fn block_biomes_with(
        &self,
        pos: ChunkPos,
        noise: &mut dyn FnMut(ChunkPos) -> Arc<Vec<u32>>,
    ) -> Arc<ColumnBiomes> {
        let min_q = self.min_y >> 2;
        let quarts = (self.height >> 2).max(1);
        let mut key = None;
        let mut ids = Arc::new(Vec::new());
        let up = BiomeUpscaler::new(
            pos.x,
            pos.z,
            self.min_y,
            self.height,
            self.zoom_seed,
            |qx, qy, qz| {
                let at = (qx >> 2, qz >> 2);
                if key != Some(at) {
                    key = Some(at);
                    ids = noise(ChunkPos::new(at.0, at.1));
                }
                let ly = (qy - min_q).clamp(0, quarts - 1);
                ids[((ly * 4 + (qz & 3)) * 4 + (qx & 3)) as usize]
            },
        );
        Arc::new(up.column())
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
        let biomes = (stage > TerrainStage::Noise).then(|| self.block_biomes(pos));
        let sg = adapt.then(|| StructureGenerator::new(self));
        self.terrain_blocks(pos, stage, sg.as_ref(), biomes.as_deref(), None)
            .0
    }

    // The terrain stage of a chunk with its block biomes, and the positions it marked for post processing.
    fn terrain_blocks(
        &self,
        pos: ChunkPos,
        stage: TerrainStage,
        structures: Option<&StructureGenerator>,
        biomes: Option<&ColumnBiomes>,
        blender: Option<&Arc<Blender>>,
    ) -> (TerrainBlocks, Vec<[i32; 3]>) {
        let mut grid = BlockGrid::new(self.min_y, self.height);
        let mut ctx = SamplerContext::with_caches();
        if let Some(b) = structures.and_then(|sg| sg.beardifier_for(pos)) {
            ctx.set_user(crate::density::ContextKey::Beardifier, b);
        }
        let volume = self.chunk_volume(pos);
        if let Some(b) = blender {
            b.install(&mut ctx, &volume);
        }
        match biomes {
            Some(biomes) if stage > TerrainStage::Noise => {
                if self.noise_range().1 > 0 {
                    let mut noise = self.noise_chunk(pos, &mut ctx);
                    let mask = if stage >= TerrainStage::Carvers {
                        self.carving_mask(pos, blender.map(|b| (b, &volume)))
                    } else {
                        None
                    };
                    self.surface
                        .fill_chunk(&mut ctx, &mut noise, &mut grid, biomes, mask.as_ref());
                    noise.release(&mut ctx);
                }
            }
            _ => {
                self.fill_noise(pos, &mut ctx, Some(&mut grid));
            }
        }
        let marks = world_marks(pos, &std::mem::take(&mut grid.post));
        (Self::finish_blocks(grid), marks)
    }

    // The density volume of a chunk over the noise range.
    fn chunk_volume(&self, pos: ChunkPos) -> DensityVolume {
        let (lo, height) = self.noise_range();
        DensityVolume::unit(16, height, 16, pos.x * 16, lo, pos.z * 16)
    }

    // Final density and aquifer of a chunk with the column tops.
    fn noise_chunk(&self, pos: ChunkPos, ctx: &mut SamplerContext) -> NoiseChunk {
        let (lo, height) = self.noise_range();
        let volume = DensityVolume::unit(16, height, 16, pos.x * 16, lo, pos.z * 16);
        let aquifer = Aquifer::new(
            &self.state,
            ctx,
            &volume,
            self.global_fluid(),
            self.water,
            self.lava,
        );
        NoiseChunk::new(ctx, volume, aquifer, &self.state.router().final_density)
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

    /// Terrain of a chunk in a plugin world. Planned vanilla stages run, then the plugin hook.
    pub fn terrain_chunk_hooked(
        &self,
        pos: ChunkPos,
        plan: StagePlan,
        structures: &StructureGenerator,
        input: TerrainInput,
        hook: &mut TerrainHook<'_>,
    ) -> TerrainChunk {
        let mut column = input.biomes.as_ref().clone();
        let mut grid = BlockGrid::new(self.min_y, self.height);
        let mut ctx = SamplerContext::with_caches();
        let chunk_volume = self.chunk_volume(pos);
        if let Some(b) = &input.blender {
            b.install(&mut ctx, &chunk_volume);
        }
        if plan.noise {
            if let Some(b) = structures.beardifier_for(pos) {
                ctx.set_user(crate::density::ContextKey::Beardifier, b);
            }
            self.fill_noise(pos, &mut ctx, Some(&mut grid));
        }
        let mut pending = steps::NOISE;
        if plan.surface || plan.carvers {
            hook(pending, &mut grid.states, &mut column);
            pending = 0;
            let solid = self.state.settings().solid_block;
            let states: Vec<u32> = grid
                .states
                .iter()
                .map(|&s| if s == solid { SOLID } else { s })
                .collect();
            // The fluid ticks the aquifer asked for go with the noise into the refill, which marks them again.
            let mut updates = vec![false; states.len()];
            for [x, y, z] in std::mem::take(&mut grid.post) {
                updates[(((y - grid.min_y) * 16 + z) * 16 + x) as usize] = true;
            }
            let volume =
                DensityVolume::unit(16, grid.height, 16, pos.x * 16, grid.min_y, pos.z * 16);
            let aquifer = Aquifer::new(
                &self.state,
                &mut ctx,
                &volume,
                self.global_fluid(),
                self.water,
                self.lava,
            );
            let mut noise = NoiseChunk::from_states(volume, aquifer, states, updates);
            let mask = if plan.carvers {
                self.carving_mask(pos, input.blender.as_ref().map(|b| (b, &chunk_volume)))
            } else {
                None
            };
            let mut filled = BlockGrid::new(self.min_y, self.height);
            let plain = (!plan.surface).then_some(solid);
            let fill = (&mut filled, &column, mask.as_ref());
            self.surface
                .fill_chunk_with(&mut ctx, &mut noise, fill, plain);
            noise.release(&mut ctx);
            grid = filled;
        }
        hook(
            pending | steps::SURFACE | steps::CAVES,
            &mut grid.states,
            &mut column,
        );
        grid.rescan();
        let post = world_marks(pos, &std::mem::take(&mut grid.post));
        TerrainChunk {
            blocks: Self::finish_blocks(grid),
            biomes: Arc::new(column),
            noise_biomes: Some(input.noise_biomes),
            post,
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

    // Blocks the carvers of the chunks around remove, none when no carver reaches the chunk.
    fn carving_mask(
        &self,
        pos: ChunkPos,
        blend: Option<(&Arc<Blender>, &DensityVolume)>,
    ) -> Option<CarvingMask> {
        if !self.has_carvers {
            return None;
        }
        let gctx = self.surface.gctx();
        let min_y = gctx.min_y.max(self.min_y) + 1;
        let max_y = (gctx.min_y + gctx.height - 1).min(self.min_y + self.height - 1) - 7;
        let mut mask = CarvingMask::new(min_y, max_y);
        let mut random = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(0)));
        let mut biome_ctx = SamplerContext::with_caches();
        // The climate that picks carver biomes reads the blended heights of the chunk being carved.
        if let Some((b, volume)) = blend {
            b.install(&mut biome_ctx, volume);
        }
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
        if let Some((b, _)) = blend.filter(|(b, _)| b.filters_carving()) {
            mask.apply_filter(|x, y, z| b.keeps_carving(x, y, z));
        }
        (!mask.is_empty()).then_some(mask)
    }

    /// Generates the noise stage including biomes into a chunk.
    pub fn generate_noise(&self, pos: ChunkPos) -> Chunk {
        let blocks = self.noise_blocks(pos);
        self.to_chunk(pos, &blocks, &self.block_biomes(pos))
    }

    /// Generates the terrain stage including biomes into a chunk.
    pub fn generate_terrain(&self, pos: ChunkPos) -> Chunk {
        let t = self.terrain_chunk(pos);
        self.to_chunk(pos, &t.blocks.blocks, &t.biomes)
    }

    fn to_chunk(&self, pos: ChunkPos, blocks: &NoiseBlocks, biomes: &ColumnBiomes) -> Chunk {
        let mut chunk = Chunk::with_height(pos, 0, self.min_y, self.height);
        for (section, b) in chunk.sections.iter_mut().zip(&biomes.sections) {
            section.biomes = b.clone();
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

    /// Finished chunk from its generation state, for one that needs no more decoration.
    pub fn chunk_from_terrain(&self, pos: ChunkPos, terrain: TerrainChunk) -> Chunk {
        let mut chunk = self.to_chunk(pos, &terrain.blocks.blocks, &terrain.biomes);
        crate::pool::recycle(terrain.blocks.blocks.states);
        chunk.meta.post_processing = terrain.post;
        chunk
    }

    /// First free height of a column, the y above the highest matching block.
    pub fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> i32 {
        if let Some(y) = self.plugin.get().and_then(|h| h.base_height(x, z, kind)) {
            return y;
        }
        let column = self.base_column(x, z);
        match kind {
            HeightmapKind::WorldSurfaceWg => column.top_block_y() + 1,
            HeightmapKind::OceanFloorWg => column.top_solid_y() + 1,
        }
    }

    /// Noise column at a position with solid cells unresolved, like the vanilla base column.
    pub(crate) fn base_column(&self, x: i32, z: i32) -> NoiseColumn {
        let (lo, height) = self.noise_range();
        let volume = DensityVolume::unit(1, height.max(0), 1, x, lo, z);
        if height <= 0 {
            return NoiseColumn::empty(lo);
        }
        let mut ctx = SamplerContext::with_caches();
        let aquifer = Aquifer::new(
            &self.state,
            &mut ctx,
            &volume,
            self.global_fluid(),
            self.water,
            self.lava,
        );
        let mut noise = NoiseChunk::new(
            &mut ctx,
            volume,
            aquifer,
            &self.state.router().final_density,
        );
        noise.prepare_column(&mut ctx, 0, 0);
        noise.release_column(&mut ctx)
    }

    /// Terrain and block biomes of one chunk, the unit a server caches for decoration.
    pub fn terrain_chunk(&self, pos: ChunkPos) -> TerrainChunk {
        self.terrain_chunk_with(pos, true)
    }

    /// Like terrain_chunk, with or without structure terrain adaptation.
    pub fn terrain_chunk_with(&self, pos: ChunkPos, adapt: bool) -> TerrainChunk {
        let sg = adapt.then(|| StructureGenerator::new(self));
        self.terrain_chunk_from(pos, sg.as_ref(), self.terrain_input(pos))
    }

    /// The terrain input of a chunk far from old chunks, from the generator alone.
    pub fn terrain_input(&self, pos: ChunkPos) -> TerrainInput {
        TerrainInput {
            biomes: self.block_biomes(pos),
            noise_biomes: self.stored_biomes(pos),
            blender: None,
        }
    }

    /// Terrain of a chunk from the biomes steps and the blender it was given, adapted to the structures when given.
    pub fn terrain_chunk_from(
        &self,
        pos: ChunkPos,
        structures: Option<&StructureGenerator>,
        input: TerrainInput,
    ) -> TerrainChunk {
        let (blocks, post) = self.terrain_blocks(
            pos,
            TerrainStage::Carvers,
            structures,
            Some(&input.biomes),
            input.blender.as_ref(),
        );
        TerrainChunk {
            blocks,
            biomes: input.biomes,
            noise_biomes: Some(input.noise_biomes),
            post,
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
        self.decorate_limited(center, terrain, structures, WriteLimits::default())
    }

    /// Decorates like decorate with limits on its writes, the vanilla features step of an upgrading chunk or next to complete ones.
    pub fn decorate_limited(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
        structures: Option<&StructureGenerator>,
        limits: WriteLimits,
    ) -> Res<DecoratedRegion> {
        if terrain.len() != 9 {
            return Err("decoration needs nine terrain chunks".to_owned());
        }
        let order = self.feature_order()?;
        let _scope = crate::feature::GeneratorScope::enter(self);
        let mut terrain = terrain;
        let mut post: Vec<Vec<[i32; 3]>> = terrain
            .iter_mut()
            .map(|t| std::mem::take(&mut t.post))
            .collect();
        let (mut region, biomes) = self.build_region(center, terrain);
        region.limit_writes(limits);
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
        entities.append(&mut region.entities);
        let lands = |p: &(i32, i32, i32)| region.may_write(p.1) && region.takes_writes(p.0, p.2);
        block_entities.retain(|b| lands(&b.pos));
        entities.retain(|e| lands(&e.pos));
        for (all, marks) in post.iter_mut().zip(region.take_post()) {
            all.extend(marks);
        }
        let landed = region.take_landed();
        let ticks = region.take_ticks();
        let (states, changed) = region.into_parts();
        Ok(DecoratedRegion {
            center,
            states,
            changed,
            biomes,
            block_entities,
            entities,
            post,
            landed,
            ticks,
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
        let mut post = Vec::with_capacity(9);
        let states = terrain
            .into_iter()
            .map(|t| {
                post.push(t.post);
                t.blocks.blocks.states
            })
            .collect();
        Ok(DecoratedRegion {
            center,
            states,
            changed: vec![false; 9],
            biomes,
            block_entities: Vec::new(),
            entities: Vec::new(),
            post,
            landed: Vec::new(),
            ticks: vec![Vec::new(); 9],
        })
    }

    fn build_region(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
    ) -> (Region, Vec<Arc<ColumnBiomes>>) {
        let s = self.state.settings();
        let biomes: Vec<Arc<ColumnBiomes>> = terrain.iter().map(|t| t.biomes.clone()).collect();
        let tiles = terrain.into_iter().map(|t| (t.blocks, t.biomes)).collect();
        let mut region = Region::new(center.x, center.z, s.sea_level, tiles);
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
        biomes: &[Arc<ColumnBiomes>],
        feature: &str,
        origin: (i32, i32, i32),
        seed: i64,
    ) -> Option<Grown> {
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
        let mut region = Region::new(center.x, center.z, s.sea_level, tiles);
        region.configure(self.state.seed(), self.dimension, Random::new(true, seed));
        let mut rng = WorldgenRandom::new(Random::new(true, seed));
        let (x, y, z) = origin;
        let placed = crate::feature::try_place_configured(
            &mut region,
            &mut rng,
            feature,
            crate::feature::Pos { x, y, z },
        );
        let ticks = region.take_ticks().into_iter().flatten().collect();
        let block_entities = std::mem::take(&mut region.block_entities);
        let entities = std::mem::take(&mut region.entities);
        let (out, changed) = region.into_parts();
        for (dst, src) in states.iter_mut().zip(out) {
            *dst = src;
        }
        placed?;
        let changed = changed
            .iter()
            .enumerate()
            .filter(|(_, c)| **c)
            .fold(0, |m, (i, _)| m | 1 << i);
        Some(Grown {
            changed,
            ticks,
            block_entities,
            entities,
        })
    }

    /// Places one configured feature at the center of a chunk surface, a debugging aid for oracle tests.
    pub fn decorate_forced(
        &self,
        center: ChunkPos,
        terrain: Vec<TerrainChunk>,
        placed_feature: &str,
    ) -> Res<DecoratedRegion> {
        let _scope = crate::feature::GeneratorScope::enter(self);
        let mut terrain = terrain;
        let mut post: Vec<Vec<[i32; 3]>> = terrain
            .iter_mut()
            .map(|t| std::mem::take(&mut t.post))
            .collect();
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
        for (all, marks) in post.iter_mut().zip(region.take_post()) {
            all.extend(marks);
        }
        let ticks = region.take_ticks();
        let (states, changed) = region.into_parts();
        Ok(DecoratedRegion {
            center,
            states,
            changed,
            biomes,
            block_entities: Vec::new(),
            entities: Vec::new(),
            post,
            landed: Vec::new(),
            ticks,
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
        let mut chunk = gen_.to_chunk(pos, &blocks, &self.biomes[i]);
        crate::pool::recycle(blocks.states);
        chunk.meta.post_processing = std::mem::take(&mut self.post[i]);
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
        let mut chunk = gen_.to_chunk(pos, &blocks, &self.biomes[i]);
        chunk.meta.post_processing = self.post[i].clone();
        chunk
    }

    /// Positions the chunk at an offset is marked at for post processing, the terrain marks first.
    pub fn post(&self, dx: i32, dz: i32) -> &[[i32; 3]] {
        &self.post[((dz + 1) * 3 + (dx + 1)) as usize]
    }

    /// Ticks scheduled in the chunk at an offset, due once it is ready.
    pub fn ticks(&self, dx: i32, dz: i32) -> &[GenTick] {
        &self.ticks[((dz + 1) * 3 + (dx + 1)) as usize]
    }

    /// Adds ticks of blocks plugin populators grew, each one once.
    pub fn add_ticks(&mut self, ticks: impl IntoIterator<Item = GenTick>) {
        for t in ticks {
            let (dx, dz) = (
                (t.pos[0] >> 4) - self.center.x,
                (t.pos[2] >> 4) - self.center.z,
            );
            if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dz) {
                continue;
            }
            let list = &mut self.ticks[((dz + 1) * 3 + (dx + 1)) as usize];
            if !list.iter().any(|o| o.is_same(&t)) {
                list.push(t);
            }
        }
    }

    /// Ores that landed in the complete chunks of the square, in write order.
    pub fn landed(&self) -> &[([i32; 3], u32)] {
        &self.landed
    }

    /// Takes the post processing marks of the chunk at an offset.
    pub fn take_post(&mut self, dx: i32, dz: i32) -> Vec<[i32; 3]> {
        std::mem::take(&mut self.post[((dz + 1) * 3 + (dx + 1)) as usize])
    }

    /// Marks positions of the chunk at an offset for post processing after the decoration.
    pub fn add_post(&mut self, dx: i32, dz: i32, marks: impl IntoIterator<Item = [i32; 3]>) {
        self.post[((dz + 1) * 3 + (dx + 1)) as usize].extend(marks);
    }

    /// States and block biomes of all nine chunks, for plugin populators that mark their writes.
    pub fn tiles_mut(&mut self) -> (&mut [Vec<u32>], &mut [Arc<ColumnBiomes>]) {
        (&mut self.states, &mut self.biomes)
    }

    /// Block biomes of a chunk at an offset, as plugin populators left them.
    pub fn biomes(&self, dx: i32, dz: i32) -> &Arc<ColumnBiomes> {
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
