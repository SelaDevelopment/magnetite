// The surface stage, vanilla material system with its extensions.

mod rules;

pub(crate) use rules::{BiomeGetter, GenContext, NO_WATER};

use crate::biome::BiomeTable;
use crate::density::{DensityVolume, SamplerContext, SamplerRef};
use crate::grid::{BlockGrid, is_stone_like};
use crate::math::floor_i32;
use crate::noise::{Noise, NoiseStack};
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::state::RandomState;
use rules::{RuleSet, SurfaceCtx, SystemView};
use std::sync::Arc;

type Res<T> = Result<T, String>;

const WAY_BELOW_MIN_Y: i32 = -32512;

/// Seed dependent surface data of one dimension.
pub(crate) struct SurfaceSystem {
    default_block: u32,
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
            default_block: settings.default_block,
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

    fn gradient_x(grid: &BlockGrid, x: i32, z: i32) -> i32 {
        grid.surface_first_free((x + 1).min(15), z) - grid.surface_first_free((x - 1).max(0), z)
    }

    fn gradient_z(grid: &BlockGrid, x: i32, z: i32) -> i32 {
        grid.surface_first_free(x, (z + 1).min(15)) - grid.surface_first_free(x, (z - 1).max(0))
    }

    /// Builds the surface of a chunk column.
    pub fn build(
        &self,
        sampler: &mut SamplerContext,
        grid: &mut BlockGrid,
        getter: &mut dyn BiomeGetter,
        chunk_x: i32,
        chunk_z: i32,
        noise_min_y: i32,
    ) {
        let Some(top) = grid.highest_non_air() else {
            return;
        };
        let max_block_y = (top >> 4) * 16 + 15;
        let size_y = (max_block_y - noise_min_y + 1).max(1);
        let min_x = chunk_x * 16;
        let min_z = chunk_z * 16;
        let expected = DensityVolume::unit(16, size_y, 16, min_x, noise_min_y, min_z);
        let min_y = grid.min_y;
        let max_y = grid.min_y + grid.height - 1;
        let mut ctx = SurfaceCtx::new(self.view(), &self.rules, sampler, getter, expected);
        for x in 0..16 {
            for z in 0..16 {
                let bx = min_x + x;
                let bz = min_z + z;
                let starting = grid.surface_first_free(x, z);
                let surface_biome = ctx.biome_at(bx, starting, bz);
                if surface_biome == self.eroded_badlands {
                    self.eroded_badlands_extension(grid, bx, bz, starting);
                }
                let height = grid.surface_first_free(x, z);
                let gx = Self::gradient_x(grid, x, z);
                let gz = Self::gradient_z(grid, x, z);
                ctx.update_xz(bx, bz, gx, gz);
                let (limit_floor, limit_ceiling) = ctx.depth_limits(&self.rules);
                let prelim_y = if self.rules.uses_prelim {
                    ctx.min_surface_level()
                } else {
                    i32::MIN
                };
                let mut stone_above = 0;
                let mut water_height = NO_WATER;
                let mut next_ceiling = i32::MAX;
                for y in (min_y..=height).rev() {
                    let old = grid.get(x, y, z);
                    if magnetite_world::is_air(old) {
                        stone_above = 0;
                        water_height = NO_WATER;
                    } else if magnetite_world::has_fluid(old) {
                        if water_height == NO_WATER {
                            water_height = y + 1;
                        }
                    } else {
                        if next_ceiling >= y {
                            next_ceiling = WAY_BELOW_MIN_Y;
                            let mut look = y - 1;
                            while look >= min_y - 1 {
                                if !is_stone_like(grid.get(x, look, z)) {
                                    next_ceiling = look + 1;
                                    break;
                                }
                                look -= 1;
                            }
                        }
                        stone_above += 1;
                        let stone_below = y - next_ceiling + 1;
                        ctx.update_y(stone_above, stone_below, water_height, y);
                        if y >= min_y && y <= max_y {
                            let bits = usize::from(
                                stone_above > limit_floor && stone_below > limit_ceiling,
                            ) | usize::from(y < prelim_y) << 1;
                            let result = self.rules.variants[bits]
                                .as_ref()
                                .and_then(|rule| ctx.eval(rule));
                            if let Some(s) = result {
                                grid.set(x, y, z, s);
                            }
                        }
                    }
                }
                if surface_biome == self.frozen_ocean || surface_biome == self.deep_frozen_ocean {
                    let min_surface = ctx.min_surface_level();
                    self.frozen_ocean_extension(min_surface, surface_biome, grid, bx, bz, starting);
                }
            }
        }
    }

    /// The top material rule result for one block, used after carving.
    #[allow(clippy::too_many_arguments)]
    pub fn top_material(
        &self,
        sampler: &mut SamplerContext,
        grid: &BlockGrid,
        getter: &mut dyn BiomeGetter,
        x: i32,
        y: i32,
        z: i32,
        under_fluid: bool,
    ) -> Option<u32> {
        let expected = DensityVolume::unit(1, 1, 1, x, y, z);
        let mut ctx = SurfaceCtx::new(self.view(), &self.rules, sampler, getter, expected);
        let (lx, lz) = (x & 15, z & 15);
        let gx = Self::gradient_x(grid, lx, lz);
        let gz = Self::gradient_z(grid, lx, lz);
        ctx.update_xz(x, z, gx, gz);
        ctx.update_y(1, 1, if under_fluid { y + 1 } else { NO_WATER }, y);
        ctx.eval(&self.rules.root)
    }

    fn eroded_badlands_extension(&self, grid: &mut BlockGrid, bx: i32, bz: i32, height: i32) {
        let (x, z) = (bx & 15, bz & 15);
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
        let start = floor_i32(top);
        if height > start {
            return;
        }
        let mut y = start;
        while y >= grid.min_y {
            let old = grid.get(x, y, z);
            if old == self.default_block {
                break;
            }
            if self.is_water(old) {
                return;
            }
            y -= 1;
        }
        let mut y = start;
        while y >= grid.min_y && magnetite_world::is_air(grid.get(x, y, z)) {
            grid.set(x, y, z, self.default_block);
            y -= 1;
        }
    }

    fn frozen_ocean_extension(
        &self,
        min_surface: i32,
        biome: u32,
        grid: &mut BlockGrid,
        bx: i32,
        bz: i32,
        height: i32,
    ) {
        let (x, z) = (bx & 15, bz & 15);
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
        if self
            .biomes
            .info(biome)
            .melts_iceberg_slightly(bx, self.sea_level, bz, self.sea_level)
        {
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
        let mut y = height.max(ext_top as i32 + 1);
        while y >= min_surface {
            let s = grid.get(x, y, z);
            let is_air = magnetite_world::is_air(s);
            let hit = (is_air && y < ext_top as i32 && random.next_double() > 0.01)
                || (self.is_water(s)
                    && y > bottom as i32
                    && y < self.sea_level
                    && random.next_double() > 0.15);
            if hit {
                if snow_depth <= max_snow_depth && y > min_snow_height {
                    grid.set(x, y, z, self.snow_block);
                    snow_depth += 1;
                } else {
                    grid.set(x, y, z, self.packed_ice);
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
