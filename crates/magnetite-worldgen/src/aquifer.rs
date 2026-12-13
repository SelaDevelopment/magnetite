use crate::density::{DensityVolume, SamplerContext, SamplerRef};
use crate::math::{clamped_map64, floor_div, floor_i32, jclamp_f64, map64, quantize};
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::state::{AquiferSamplers, RandomState};
use std::collections::HashMap;

const AIR: u32 = 0;
const WAY_BELOW_MIN_Y: i32 = -32512;

const SURFACE_OFFSETS: [[i32; 2]; 13] = [
    [0, 0],
    [-2, -1],
    [-1, -1],
    [0, -1],
    [1, -1],
    [-3, 0],
    [-2, 0],
    [-1, 0],
    [1, 0],
    [-2, 1],
    [-1, 1],
    [0, 1],
    [1, 1],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FluidStatus {
    level: i32,
    fluid: u32,
}

impl FluidStatus {
    fn at(&self, y: i32) -> u32 {
        if y < self.level { self.fluid } else { AIR }
    }
}

/// Fluid used where no aquifer applies.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GlobalFluid {
    lava: FluidStatus,
    sea: FluidStatus,
}

impl GlobalFluid {
    pub fn new(sea_level: i32, default_fluid: u32, lava_state: u32) -> Self {
        Self {
            lava: FluidStatus {
                level: -54,
                fluid: lava_state,
            },
            sea: FluidStatus {
                level: sea_level,
                fluid: default_fluid,
            },
        }
    }

    fn compute(&self, y: i32) -> FluidStatus {
        if y < (-54).min(self.sea.level) {
            self.lava
        } else {
            self.sea
        }
    }
}

fn similarity(d1: i32, d2: i32) -> f64 {
    1.0 - (d2.wrapping_sub(d1)) as f64 / 25.0
}

// Similarity of two aquifers ten and twelve blocks away, the point fluid ticks start to matter.
const FLOWING_UPDATE_SIMILARITY: f64 = 1.0 - (144 - 100) as f64 / 25.0;

/// Decides fluids and air for blocks below the surface.
pub(crate) enum Aquifer {
    Disabled(GlobalFluid),
    Noise(Box<NoiseAquifer>),
}

impl Aquifer {
    pub fn new(
        state: &RandomState,
        ctx: &mut SamplerContext,
        volume: &DensityVolume,
        global: GlobalFluid,
        water: u32,
        lava: u32,
    ) -> Self {
        match state.aquifer_samplers() {
            None => Aquifer::Disabled(global),
            Some(s) => Aquifer::Noise(Box::new(NoiseAquifer::new(
                s,
                state.aquifer_factory(),
                ctx,
                volume,
                global,
                water,
                lava,
            ))),
        }
    }

    /// None means keep the default block.
    pub fn compute_substance(
        &mut self,
        ctx: &mut SamplerContext,
        x: i32,
        y: i32,
        z: i32,
        density: f64,
    ) -> Option<u32> {
        match self {
            Aquifer::Disabled(g) => {
                if density > 0.0 {
                    None
                } else {
                    Some(g.compute(y).at(y))
                }
            }
            Aquifer::Noise(a) => a.compute_substance(ctx, x, y, z, density),
        }
    }

    /// True when the last fluid the aquifer gave should tick once the chunk is ready, like vanilla.
    pub fn should_schedule_fluid_update(&self) -> bool {
        match self {
            Aquifer::Disabled(_) => false,
            Aquifer::Noise(a) => a.schedule,
        }
    }
}

pub(crate) struct NoiseAquifer {
    barrier: SamplerRef,
    floodedness: SamplerRef,
    spread: SamplerRef,
    lava_noise: SamplerRef,
    exclusion: SamplerRef,
    surface: SamplerRef,
    factory: PositionalRandomFactory,
    cache: Vec<Option<FluidStatus>>,
    locations: Vec<Option<(i32, i32, i32)>>,
    global: GlobalFluid,
    water: u32,
    lava: u32,
    skip_above_y: i32,
    min_grid_x: i32,
    min_grid_y: i32,
    min_grid_z: i32,
    grid_size_x: i32,
    grid_size_z: i32,
    surface_cache: HashMap<(i32, i32), i32>,
    // Whether the last substance was a fluid next to a different aquifer.
    schedule: bool,
}

fn grid_x(b: i32) -> i32 {
    b >> 4
}
fn from_grid_x(g: i32, o: i32) -> i32 {
    (g << 4) + o
}
fn grid_y(b: i32) -> i32 {
    floor_div(b, 12)
}
fn from_grid_y(g: i32, o: i32) -> i32 {
    g * 12 + o
}

impl NoiseAquifer {
    #[allow(clippy::too_many_arguments)]
    fn new(
        s: &AquiferSamplers,
        factory: PositionalRandomFactory,
        ctx: &mut SamplerContext,
        volume: &DensityVolume,
        global: GlobalFluid,
        water: u32,
        lava: u32,
    ) -> Self {
        let min_grid_x = grid_x(volume.min_x - 5);
        let max_grid_x = grid_x(volume.max_block_x() - 5) + 1;
        let grid_size_x = max_grid_x - min_grid_x + 1;
        let min_grid_y = grid_y(volume.min_y + 1) - 1;
        let max_grid_y = grid_y(volume.max_block_y() + 1) + 1;
        let grid_size_y = max_grid_y - min_grid_y + 1;
        let min_grid_z = grid_x(volume.min_z - 5);
        let max_grid_z = grid_x(volume.max_block_z() - 5) + 1;
        let grid_size_z = max_grid_z - min_grid_z + 1;
        let total = (grid_size_x * grid_size_y * grid_size_z) as usize;
        let mut a = Self {
            barrier: s.barrier.clone(),
            floodedness: s.floodedness.clone(),
            spread: s.spread.clone(),
            lava_noise: s.lava.clone(),
            exclusion: s.exclusion.clone(),
            surface: s.surface_level.clone(),
            factory,
            cache: vec![None; total],
            locations: vec![None; total],
            global,
            water,
            lava,
            skip_above_y: 0,
            min_grid_x,
            min_grid_y,
            min_grid_z,
            grid_size_x,
            grid_size_z,
            surface_cache: HashMap::new(),
            schedule: false,
        };
        let max_surface = a.max_surface_level(
            ctx,
            from_grid_x(min_grid_x, 0),
            from_grid_x(min_grid_z, 0),
            from_grid_x(max_grid_x, 9),
            from_grid_x(max_grid_z, 9),
        );
        let max_adjusted = max_surface + 8;
        let skip_grid_y = grid_y(max_adjusted + 12) + 1;
        a.skip_above_y = from_grid_y(skip_grid_y, 11) - 1;
        a
    }

    fn surface_level(&mut self, ctx: &mut SamplerContext, bx: i32, bz: i32) -> i32 {
        let qx = (bx >> 2) << 2;
        let qz = (bz >> 2) << 2;
        if let Some(v) = self.surface_cache.get(&(qx, qz)) {
            return *v;
        }
        let v = floor_i32(self.surface.sample_value(ctx, qx, 0, qz) as f64);
        self.surface_cache.insert((qx, qz), v);
        v
    }

    fn max_surface_level(
        &mut self,
        ctx: &mut SamplerContext,
        min_x: i32,
        min_z: i32,
        max_x: i32,
        max_z: i32,
    ) -> i32 {
        let min_qx = min_x >> 2;
        let max_qx = max_x >> 2;
        let min_qz = min_z >> 2;
        let max_qz = max_z >> 2;
        let vol = DensityVolume::new(
            max_qx - min_qx + 1,
            1,
            max_qz - min_qz + 1,
            min_qx << 2,
            0,
            min_qz << 2,
            4,
            1,
            4,
        );
        let mut buf = ctx.acquire(vol.size());
        self.surface.sample_volume(ctx, &mut buf, &vol);
        let mut max_y = i32::MIN;
        for z in 0..vol.size_z {
            for x in 0..vol.size_x {
                let level = floor_i32(buf[vol.index(x, 0, z)] as f64);
                self.surface_cache
                    .insert((vol.block_x(x), vol.block_z(z)), level);
                if level > max_y {
                    max_y = level;
                }
            }
        }
        ctx.release(buf);
        max_y
    }

    fn index(&self, gx: i32, gy: i32, gz: i32) -> usize {
        let x = gx - self.min_grid_x;
        let y = gy - self.min_grid_y;
        let z = gz - self.min_grid_z;
        ((y * self.grid_size_z + z) * self.grid_size_x + x) as usize
    }

    fn compute_substance(
        &mut self,
        ctx: &mut SamplerContext,
        bx: i32,
        by: i32,
        bz: i32,
        density: f64,
    ) -> Option<u32> {
        self.schedule = false;
        if density > 0.0 {
            return None;
        }
        let global = self.global.compute(by);
        if by > self.skip_above_y {
            return Some(global.at(by));
        }
        if global.at(by) == self.lava {
            return Some(self.lava);
        }
        let x_anchor = grid_x(bx - 5);
        let y_anchor = grid_y(by + 1);
        let z_anchor = grid_x(bz - 5);
        let mut dist = [i32::MAX; 4];
        let mut closest = [0usize; 4];
        for x1 in 0..=1 {
            for y1 in -1..=1 {
                for z1 in 0..=1 {
                    let sgx = x_anchor + x1;
                    let sgy = y_anchor + y1;
                    let sgz = z_anchor + z1;
                    let index = self.index(sgx, sgy, sgz);
                    let loc = match self.locations[index] {
                        Some(l) => l,
                        None => {
                            let mut r = self.factory.at(sgx, sgy, sgz);
                            let lx = from_grid_x(sgx, r.next_int_bound(10));
                            let ly = from_grid_y(sgy, r.next_int_bound(9));
                            let lz = from_grid_x(sgz, r.next_int_bound(10));
                            self.locations[index] = Some((lx, ly, lz));
                            (lx, ly, lz)
                        }
                    };
                    let dx = loc.0 - bx;
                    let dy = loc.1 - by;
                    let dz = loc.2 - bz;
                    let nd = dx * dx + dy * dy + dz * dz;
                    if dist[0] >= nd {
                        closest = [index, closest[0], closest[1], closest[2]];
                        dist = [nd, dist[0], dist[1], dist[2]];
                    } else if dist[1] >= nd {
                        closest = [closest[0], index, closest[1], closest[2]];
                        dist = [dist[0], nd, dist[1], dist[2]];
                    } else if dist[2] >= nd {
                        closest = [closest[0], closest[1], index, closest[2]];
                        dist = [dist[0], dist[1], nd, dist[2]];
                    } else if dist[3] >= nd {
                        closest[3] = index;
                        dist[3] = nd;
                    }
                }
            }
        }
        let status1 = self.aquifer_status(ctx, closest[0]);
        let sim12 = similarity(dist[0], dist[1]);
        let fluid_state = status1.at(by);
        if sim12 <= 0.0 {
            if sim12 >= FLOWING_UPDATE_SIMILARITY {
                let status2 = self.aquifer_status(ctx, closest[1]);
                self.schedule = status1 != status2;
            }
            return Some(fluid_state);
        }
        if fluid_state == self.water && self.global.compute(by - 1).at(by - 1) == self.lava {
            self.schedule = true;
            return Some(fluid_state);
        }
        let mut barrier_value = f64::NAN;
        let status2 = self.aquifer_status(ctx, closest[1]);
        let barrier12 =
            sim12 * self.calculate_pressure(ctx, bx, by, bz, &mut barrier_value, status1, status2);
        if density + barrier12 > 0.0 {
            return None;
        }
        let status3 = self.aquifer_status(ctx, closest[2]);
        let sim13 = similarity(dist[0], dist[2]);
        if sim13 > 0.0 {
            let b13 = sim12
                * sim13
                * self.calculate_pressure(ctx, bx, by, bz, &mut barrier_value, status1, status3);
            if density + b13 > 0.0 {
                return None;
            }
        }
        let sim23 = similarity(dist[1], dist[2]);
        if sim23 > 0.0 {
            let b23 = sim12
                * sim23
                * self.calculate_pressure(ctx, bx, by, bz, &mut barrier_value, status2, status3);
            if density + b23 > 0.0 {
                return None;
            }
        }
        let flow12 = status1 != status2;
        let flow23 = sim23 >= FLOWING_UPDATE_SIMILARITY && status2 != status3;
        let flow13 = sim13 >= FLOWING_UPDATE_SIMILARITY && status1 != status3;
        self.schedule = if flow12 || flow23 || flow13 {
            true
        } else {
            sim13 >= FLOWING_UPDATE_SIMILARITY
                && similarity(dist[0], dist[3]) >= FLOWING_UPDATE_SIMILARITY
                && status1 != self.aquifer_status(ctx, closest[3])
        };
        Some(fluid_state)
    }

    #[allow(clippy::too_many_arguments, clippy::neg_cmp_op_on_partial_ord)]
    fn calculate_pressure(
        &self,
        ctx: &mut SamplerContext,
        bx: i32,
        by: i32,
        bz: i32,
        barrier_value: &mut f64,
        s1: FluidStatus,
        s2: FluidStatus,
    ) -> f64 {
        let type1 = s1.at(by);
        let type2 = s2.at(by);
        if (type1 == self.lava && type2 == self.water)
            || (type1 == self.water && type2 == self.lava)
        {
            return 2.0;
        }
        let diff = (s1.level - s2.level).abs();
        if diff == 0 {
            return 0.0;
        }
        let average = 0.5 * (s1.level + s2.level) as f64;
        let above = by as f64 + 0.5 - average;
        let base = diff as f64 / 2.0;
        let dist_to_middle = base - above.abs();
        let gradient = if above > 0.0 {
            let c = 0.0 + dist_to_middle;
            if c > 0.0 { c / 1.5 } else { c / 2.5 }
        } else {
            let c = 3.0 + dist_to_middle;
            if c > 0.0 { c / 3.0 } else { c / 10.0 }
        };
        let noise_value = if !(gradient < -2.0) && !(gradient > 2.0) {
            if barrier_value.is_nan() {
                let n = self.barrier.sample_value(ctx, bx, by, bz) as f64;
                *barrier_value = n;
                n
            } else {
                *barrier_value
            }
        } else {
            0.0
        };
        2.0 * (noise_value + gradient)
    }

    fn aquifer_status(&mut self, ctx: &mut SamplerContext, index: usize) -> FluidStatus {
        if let Some(s) = self.cache[index] {
            return s;
        }
        let (x, y, z) = self.locations[index].expect("location set");
        let s = self.compute_fluid(ctx, x, y, z);
        self.cache[index] = Some(s);
        s
    }

    fn compute_fluid(&mut self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> FluidStatus {
        let global = self.global.compute(y);
        let mut lowest = i32::MAX;
        let top = y + 12;
        let bottom = y - 12;
        let mut center_under_global = false;
        for off in SURFACE_OFFSETS {
            let sx = x + (off[0] << 4);
            let sz = z + (off[1] << 4);
            let surface = self.surface_level(ctx, sx, sz);
            let adjusted = surface + 8;
            let start = off[0] == 0 && off[1] == 0;
            if start && bottom > adjusted {
                return global;
            }
            let pokes_above = top > adjusted;
            if pokes_above || start {
                let at_surface = self.global.compute(adjusted);
                if at_surface.at(adjusted) != AIR {
                    if start {
                        center_under_global = true;
                    }
                    if pokes_above {
                        return at_surface;
                    }
                }
            }
            lowest = lowest.min(surface);
        }
        let level = self.compute_surface_level(ctx, x, y, z, global, lowest, center_under_global);
        FluidStatus {
            level,
            fluid: self.compute_fluid_type(ctx, x, y, z, global, level),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_surface_level(
        &self,
        ctx: &mut SamplerContext,
        x: i32,
        y: i32,
        z: i32,
        global: FluidStatus,
        lowest: i32,
        center_under_global: bool,
    ) -> i32 {
        let (partially, fully);
        if self.exclusion.sample_value(ctx, x, y, z) as f64 > 0.0 {
            partially = -1.0;
            fully = -1.0;
        } else {
            let below = (lowest + 8) - y;
            let factor = if center_under_global {
                clamped_map64(below as f64, 0.0, 64.0, 1.0, 0.0)
            } else {
                0.0
            };
            let noise = jclamp_f64(
                self.floodedness.sample_value(ctx, x, y, z) as f64,
                -1.0,
                1.0,
            );
            let fully_threshold = map64(factor, 1.0, 0.0, -0.3, 0.8);
            let partially_threshold = map64(factor, 1.0, 0.0, -0.8, 0.4);
            partially = noise - partially_threshold;
            fully = noise - fully_threshold;
        }
        if fully > 0.0 {
            global.level
        } else if partially > 0.0 {
            self.randomized_level(ctx, x, y, z, lowest)
        } else {
            WAY_BELOW_MIN_Y
        }
    }

    fn randomized_level(
        &self,
        ctx: &mut SamplerContext,
        x: i32,
        y: i32,
        z: i32,
        lowest: i32,
    ) -> i32 {
        let cx = floor_div(x, 16);
        let cy = floor_div(y, 40);
        let cz = floor_div(z, 16);
        let middle = cy * 40 + 20;
        let spread = (self.spread.sample_value(ctx, cx, cy, cz) * 10.0f32) as f64;
        let quantized = quantize(spread, 3);
        lowest.min(middle + quantized)
    }

    fn compute_fluid_type(
        &self,
        ctx: &mut SamplerContext,
        x: i32,
        y: i32,
        z: i32,
        global: FluidStatus,
        level: i32,
    ) -> u32 {
        let mut fluid = global.fluid;
        if level <= -10 && level != WAY_BELOW_MIN_Y && global.fluid != self.lava {
            let cx = floor_div(x, 64);
            let cy = floor_div(y, 40);
            let cz = floor_div(z, 64);
            let v = self.lava_noise.sample_value(ctx, cx, cy, cz) as f64;
            if v.abs() > 0.3 {
                fluid = self.lava;
            }
        }
        fluid
    }
}
