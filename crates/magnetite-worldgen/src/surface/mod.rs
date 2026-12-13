// The surface stage, vanilla material system with its extensions.

mod rules;

pub(crate) use rules::{BiomeGetter, GenContext, NO_WATER};

use crate::biome::BiomeTable;
use crate::carver::CarvingMask;
use crate::density::{SamplerContext, SamplerRef};
use crate::grid::{BlockGrid, BlockSets};
use crate::math::floor_i32;
use crate::noise::{Noise, NoiseStack};
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::state::RandomState;
use crate::terrain::{AIR, NoiseChunk, NoiseColumn, SOLID};
use magnetite_world::ColumnBiomes;
use rules::{RuleSet, SurfaceCtx, SystemView};
use std::sync::Arc;

type Res<T> = Result<T, String>;

// A column of the chunk by local index and block coordinates.
#[derive(Clone, Copy)]
struct Column {
    x: i32,
    z: i32,
    bx: i32,
    bz: i32,
}

// Depths of one solid cell, what the material rules read.
#[derive(Clone, Copy)]
struct Depths {
    above: i32,
    below: i32,
    fluid: i32,
    y: i32,
}

// Inputs of the frozen ocean extension of one column.
#[derive(Clone, Copy)]
struct Iceberg {
    min_surface: i32,
    biome: u32,
    height: i32,
}

// Block biomes of the chunk being filled, with the distinct ones for quick misses.
struct ColumnGetter<'a> {
    biomes: &'a ColumnBiomes,
    present: Vec<bool>,
}

impl<'a> ColumnGetter<'a> {
    fn new(biomes: &'a ColumnBiomes) -> Self {
        let mut present = vec![false; magnetite_world::biome_count().max(1)];
        for b in biomes.distinct() {
            if let Some(p) = present.get_mut(b as usize) {
                *p = true;
            }
        }
        Self { biomes, present }
    }
}

impl BiomeGetter for ColumnGetter<'_> {
    fn biome(&mut self, x: i32, y: i32, z: i32) -> u32 {
        self.biomes.get(x, y, z)
    }

    fn may_contain(&mut self, ids: &[u32]) -> bool {
        ids.iter()
            .any(|&b| self.present.get(b as usize).copied().unwrap_or(true))
    }
}

/// Seed dependent surface data of one dimension.
pub(crate) struct SurfaceSystem {
    sea_level: i32,
    gctx: GenContext,
    bands: Vec<u32>,
    clay_offset: Arc<NoiseStack>,
    surface: Arc<NoiseStack>,
    secondary: Arc<NoiseStack>,
    pillar: Arc<NoiseStack>,
    pillar_roof: Arc<NoiseStack>,
    badlands_surface: Arc<NoiseStack>,
    iceberg_pillar: Arc<NoiseStack>,
    iceberg_roof: Arc<NoiseStack>,
    iceberg_surface: Arc<NoiseStack>,
    random: PositionalRandomFactory,
    prelim: SamplerRef,
    rules: RuleSet,
    biomes: &'static BiomeTable,
    water_first: u32,
    water_end: u32,
    packed_ice: u32,
    snow_block: u32,
    dirt: u32,
    eroded_badlands: u32,
    frozen_ocean: u32,
    deep_frozen_ocean: u32,
}

fn state_of(name: &str) -> Res<u32> {
    magnetite_data::blocks::default_state(name).ok_or_else(|| format!("unknown block {name}"))
}

fn make_bands(random: &mut impl RandomSource, bands: &mut [u32], base_width: i32, state: u32) {
    let count = random.next_int_between_inclusive(6, 15);
    for _ in 0..count {
        let width = base_width + random.next_int_bound(3);
        let start = random.next_int_bound(bands.len() as i32);
        let mut p = 0;
        while start + p < bands.len() as i32 && p < width {
            bands[(start + p) as usize] = state;
            p += 1;
        }
    }
}

fn generate_bands(random: &mut impl RandomSource) -> Res<Vec<u32>> {
    let terracotta = state_of("minecraft:terracotta")?;
    let orange = state_of("minecraft:orange_terracotta")?;
    let mut bands = vec![terracotta; 192];
    let len = bands.len() as i32;
    let mut i = 0;
    while i < len {
        i += random.next_int_bound(5) + 1;
        if i < len {
            bands[i as usize] = orange;
        }
        i += 1;
    }
    make_bands(
        random,
        &mut bands,
        1,
        state_of("minecraft:yellow_terracotta")?,
    );
    make_bands(
        random,
        &mut bands,
        2,
        state_of("minecraft:brown_terracotta")?,
    );
    make_bands(random, &mut bands, 1, state_of("minecraft:red_terracotta")?);
    let white_count = random.next_int_between_inclusive(9, 15);
    let white = state_of("minecraft:white_terracotta")?;
    let gray = state_of("minecraft:light_gray_terracotta")?;
    let mut i = 0;
    let mut start = 0;
    while i < white_count && start < len {
        bands[start as usize] = white;
        if start - 1 > 0 && random.next_bool() {
            bands[(start - 1) as usize] = gray;
        }
        if start + 1 < len && random.next_bool() {
            bands[(start + 1) as usize] = gray;
        }
        i += 1;
        start += random.next_int_bound(16) + 4;
    }
    Ok(bands)
}

impl SurfaceSystem {
    pub fn new(state: &RandomState, gctx: GenContext, rule_name: &str) -> Res<Self> {
        let settings = state.settings();
        let mut bands_random = state.root_factory().from_hash_of("minecraft:clay_bands");
        let water = magnetite_data::blocks::by_name("minecraft:water").ok_or("no water")?;
        let biome_state = |n: &str| magnetite_world::biome_id(n);
        Ok(Self {
            sea_level: settings.sea_level,
            gctx,
            bands: generate_bands(&mut bands_random)?,
            clay_offset: state.noise("minecraft:clay_bands_offset")?,
            surface: state.noise("minecraft:surface")?,
            secondary: state.noise("minecraft:surface_secondary")?,
            pillar: state.noise("minecraft:badlands_pillar")?,
            pillar_roof: state.noise("minecraft:badlands_pillar_roof")?,
            badlands_surface: state.noise("minecraft:badlands_surface")?,
            iceberg_pillar: state.noise("minecraft:iceberg_pillar")?,
            iceberg_roof: state.noise("minecraft:iceberg_pillar_roof")?,
            iceberg_surface: state.noise("minecraft:iceberg_surface")?,
            random: state.root_factory(),
            prelim: state.router().chunk_surface_level.clone(),
            rules: RuleSet::compile(state, gctx, rule_name)?,
            biomes: BiomeTable::get(),
            water_first: water.first_state,
            water_end: water.first_state + water.state_count,
            packed_ice: state_of("minecraft:packed_ice")?,
            snow_block: state_of("minecraft:snow_block")?,
            dirt: state_of("minecraft:dirt")?,
            eroded_badlands: biome_state("minecraft:eroded_badlands"),
            frozen_ocean: biome_state("minecraft:frozen_ocean"),
            deep_frozen_ocean: biome_state("minecraft:deep_frozen_ocean"),
        })
    }

    fn view(&self) -> SystemView<'_> {
        SystemView {
            sea_level: self.sea_level,
            bands: &self.bands,
            band_noise: &self.clay_offset,
            depth_noise: &self.surface,
            secondary_noise: &self.secondary,
            random: self.random,
            prelim: &self.prelim,
            biomes: self.biomes,
        }
    }

    fn is_water(&self, s: u32) -> bool {
        s >= self.water_first && s < self.water_end
    }

    /// Fills a chunk from its noise columns in one pass, the material rules with carving and the extensions.
    pub fn fill_chunk(
        &self,
        sampler: &mut SamplerContext,
        noise: &mut NoiseChunk,
        grid: &mut BlockGrid,
        biomes: &ColumnBiomes,
        mask: Option<&CarvingMask>,
    ) {
        self.fill_chunk_with(sampler, noise, (grid, biomes, mask), None);
    }

    /// Like fill_chunk, with a block that stands in for the material rules and extensions when given.
    pub fn fill_chunk_with(
        &self,
        sampler: &mut SamplerContext,
        noise: &mut NoiseChunk,
        (grid, biomes, mask): (&mut BlockGrid, &ColumnBiomes, Option<&CarvingMask>),
        plain: Option<u32>,
    ) {
        let expected = noise.volume_with_blocks();
        let mut getter = ColumnGetter::new(biomes);
        let mut ctx = SurfaceCtx::new(self.view(), &self.rules, sampler, &mut getter, expected);
        let v = noise.volume;
        for x in 0..v.size_x {
            let bx = v.block_x(x);
            for z in 0..v.size_z {
                let bz = v.block_z(z);
                noise.prepare_column(ctx.sampler(), x, z);
                let initial = noise.column.top_block_y() + 1;
                let surface_biome = biomes.get(bx, initial, bz);
                if plain.is_none() && surface_biome == self.eroded_badlands {
                    self.eroded_badlands_extension(&mut noise.column, bx, bz);
                }
                let column = Column { x, z, bx, bz };
                self.fill_column(&mut ctx, grid, noise, column, (mask, plain));
                let frozen =
                    surface_biome == self.frozen_ocean || surface_biome == self.deep_frozen_ocean;
                if plain.is_none() && frozen {
                    let min_surface = ctx.min_surface_level();
                    let ice = Iceberg {
                        min_surface,
                        biome: surface_biome,
                        height: initial,
                    };
                    self.frozen_ocean_extension(ice, grid, column, mask);
                }
            }
        }
    }

    fn eval_at(
        &self,
        ctx: &mut SurfaceCtx,
        at: Depths,
        limits: (i32, i32),
        prelim_y: i32,
        plain: Option<u32>,
    ) -> Option<u32> {
        if plain.is_some() {
            return plain;
        }
        ctx.update_y(at.above, at.below, at.fluid, at.y);
        let deep = at.above > limits.0 && at.below > limits.1;
        let bits = usize::from(deep) | usize::from(at.y < prelim_y) << 1;
        self.rules.variants[bits]
            .as_ref()
            .and_then(|rule| ctx.eval(rule))
    }

    fn fill_column(
        &self,
        ctx: &mut SurfaceCtx,
        grid: &mut BlockGrid,
        noise: &mut NoiseChunk,
        c: Column,
        (mask, plain): (Option<&CarvingMask>, Option<u32>),
    ) {
        let (min_gen, max_gen) = (grid.min_y, grid.min_y + grid.height - 1);
        let col = &noise.column;
        ctx.update_xz(c.bx, c.bz, col.gradient_x, col.gradient_z);
        let limits = ctx.depth_limits(&self.rules);
        let prelim_y = if self.rules.uses_prelim {
            ctx.min_surface_level()
        } else {
            i32::MIN
        };
        let uncarvable = &BlockSets::get().uncarvable;
        let mut above = 0;
        let mut fluid = NO_WATER;
        let mut next_ceiling = i32::MAX;
        let mut carved_top = false;
        for i in (0..=col.top_index()).rev() {
            let y = col.block_y(i);
            let in_range = y >= min_gen && y <= max_gen;
            let carved = mask.is_some_and(|m| m.is_carved(c.x, y, c.z));
            let b = col.at_index(i);
            if b == AIR {
                above = 0;
                fluid = NO_WATER;
                carved_top &= carved;
            } else if b != SOLID && !magnetite_world::has_fluid(b) {
                above += 1;
                if in_range {
                    grid.fill(c.x, y, c.z, b);
                    if col.fluid_update(i) {
                        grid.mark(c.x, y, c.z);
                    }
                }
            } else if b != SOLID {
                if fluid == NO_WATER {
                    fluid = y + 1;
                }
                if in_range {
                    grid.fill(c.x, y, c.z, b);
                    if col.fluid_update(i) {
                        grid.mark(c.x, y, c.z);
                    }
                }
                carved_top &= carved;
            } else {
                if i <= next_ceiling {
                    next_ceiling = col.ceiling_below(i);
                }
                above += 1;
                if !in_range {
                    continue;
                }
                let below = i - next_ceiling + 1;
                let at = Depths {
                    above,
                    below,
                    fluid,
                    y,
                };
                let mut block = self.eval_at(ctx, at, limits, prelim_y, plain);
                if carved && block.is_none_or(|s| !uncarvable[s as usize]) {
                    match noise
                        .aquifer
                        .compute_substance(ctx.sampler(), c.bx, y, c.bz, 0.0)
                    {
                        Some(AIR) => {
                            carved_top |= above == 1;
                            continue;
                        }
                        Some(f) => {
                            carved_top |= above == 1;
                            grid.fill(c.x, y, c.z, f);
                            if noise.aquifer.should_schedule_fluid_update() {
                                grid.mark(c.x, y, c.z);
                            }
                            continue;
                        }
                        None => {}
                    }
                }
                if carved_top {
                    if block == Some(self.dirt) {
                        let top = Depths { above: 1, ..at };
                        block = self.eval_at(ctx, top, limits, prelim_y, plain);
                    }
                    carved_top = false;
                }
                if let Some(s) = block {
                    grid.fill(c.x, y, c.z, s);
                    if magnetite_world::has_fluid(s) {
                        grid.mark(c.x, y, c.z);
                    }
                }
            }
        }
    }

    fn eroded_badlands_extension(&self, col: &mut NoiseColumn, bx: i32, bz: i32) {
        let a = (self.badlands_surface.get(bx as f64, 0.0, bz as f64) as f64 * 8.25).abs();
        let b = (self.pillar.get(bx as f64 * 0.2, 0.0, bz as f64 * 0.2) * 15.0f32) as f64;
        let buffer = a.min(b);
        if buffer <= 0.0 {
            return;
        }
        let floor = (self
            .pillar_roof
            .get(bx as f64 * 0.75, 0.0, bz as f64 * 0.75) as f64
            * 1.5)
            .abs();
        let top = 64.0 + (buffer * buffer * 2.5).min((floor * 50.0).ceil() + 24.0);
        let start = floor_i32(top).min(col.max_block_y());
        if col.top_block_y() + 1 > start {
            return;
        }
        for y in (col.min_y()..=start).rev() {
            let old = col.block(y);
            if old == SOLID {
                break;
            }
            if self.is_water(old) {
                return;
            }
        }
        let mut y = start;
        while y >= col.min_y() && col.is_empty(y) {
            col.set_solid(y);
            y -= 1;
        }
    }

    fn frozen_ocean_extension(
        &self,
        ice: Iceberg,
        grid: &mut BlockGrid,
        c: Column,
        mask: Option<&CarvingMask>,
    ) {
        let (bx, bz) = (c.bx, c.bz);
        let a = (self.iceberg_surface.get(bx as f64, 0.0, bz as f64) as f64 * 8.25).abs();
        let b = (self
            .iceberg_pillar
            .get(bx as f64 * 1.28, 0.0, bz as f64 * 1.28)
            * 15.0f32) as f64;
        let iceberg = a.min(b);
        if iceberg <= 1.8 {
            return;
        }
        let roof = (self
            .iceberg_roof
            .get(bx as f64 * 1.17, 0.0, bz as f64 * 1.17) as f64
            * 1.5)
            .abs();
        let mut top = (iceberg * iceberg * 1.2).min((roof * 40.0).ceil() + 14.0);
        if self.biomes.info(ice.biome).melts_iceberg_slightly(
            bx,
            self.sea_level,
            bz,
            self.sea_level,
        ) {
            top -= 2.0;
        }
        if top <= 2.0 {
            return;
        }
        let bottom = self.sea_level as f64 - top - 7.0;
        top += self.sea_level as f64;
        let ext_top = top;
        let mut random = self.random.at(bx, 0, bz);
        let max_snow_depth = 2 + random.next_int_bound(4);
        let min_snow_height = self.sea_level + 18 + random.next_int_bound(10);
        let mut snow_depth = 0;
        let mut y = ice.height.max(ext_top as i32 + 1);
        while y >= ice.min_surface {
            let s = grid.get(c.x, y, c.z);
            let is_air = magnetite_world::is_air(s);
            let hit = (is_air && y < ext_top as i32 && random.next_double() > 0.01)
                || (self.is_water(s)
                    && y > bottom as i32
                    && y < self.sea_level
                    && random.next_double() > 0.15);
            if hit {
                let state = if snow_depth <= max_snow_depth && y > min_snow_height {
                    snow_depth += 1;
                    self.snow_block
                } else {
                    self.packed_ice
                };
                if grid.contains_y(y) && !mask.is_some_and(|m| m.is_carved(c.x, y, c.z)) {
                    grid.set(c.x, y, c.z, state);
                    if magnetite_world::has_fluid(state) {
                        grid.mark(c.x, y, c.z);
                    }
                }
            }
            y -= 1;
        }
    }

    /// Generation context of the dimension.
    pub fn gctx(&self) -> GenContext {
        self.gctx
    }
}
