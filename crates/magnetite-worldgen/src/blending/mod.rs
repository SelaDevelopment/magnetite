// Blends new terrain into chunks that an older version generated, like the vanilla blender.

mod data;
mod order;

pub use data::{BlendingData, COLUMNS, NO_VALUE, OldChunk, Side};

use crate::density::{DensityVolume, Sampler, SamplerContext, SamplerRef};
use crate::noise::{Noise, NoiseStack, create_parity};
use crate::random::XoroshiroRandomSource;
use magnetite_world::ChunkPos;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Chunks around a new chunk whose heights and biomes reach it.
pub const HEIGHT_RANGE_CHUNKS: i32 = 7;
const HEIGHT_RANGE_CELLS: i32 = 27;
const DENSITY_RANGE_CHUNKS: i32 = 1;

fn shift_noise() -> &'static NoiseStack {
    static N: OnceLock<NoiseStack> = OnceLock::new();
    N.get_or_init(|| {
        create_parity(-3, &[1.0, 1.0, 1.0, 0.0]).create(&mut XoroshiroRandomSource::new(42))
    })
}

/// What a blender reads about the chunks around the one it serves.
pub trait BlendSource {
    /// True when a chunk in the square range around a center was saved by an older version.
    fn old_around(&self, center: ChunkPos, range: i32) -> bool;
    /// Blending data of an old chunk that has its noise biomes, sampled for the new chunks around it.
    fn blending_data(&self, pos: ChunkPos) -> Option<Arc<BlendingData>>;
    /// Lowest section and one past the highest of a chunk that keeps blending data.
    fn old_sections(&self, pos: ChunkPos) -> Option<(i32, i32)>;
}

// The box an old chunk generated, as seen from the chunk being carved.
struct OldBox {
    offset_x: f64,
    offset_z: f64,
    radius_y: f64,
    center_y: f64,
}

impl OldBox {
    fn distance(&self, x: f64, y: f64, z: f64) -> f64 {
        let dx = (x - 8.0 - self.offset_x).abs() - 8.0;
        let dy = (y - self.center_y).abs() - self.radius_y;
        let dz = (z - 8.0 - self.offset_z).abs() - 8.0;
        let (dx, dy, dz) = (dx.max(0.0), dy.max(0.0), dz.max(0.0));
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

fn length2(x: f32, z: f32) -> f32 {
    ((x * x + z * z) as f64).sqrt() as f32
}

fn length3(x: f32, y: f32, z: f32) -> f32 {
    ((x * x + y * y + z * z) as f64).sqrt() as f32
}

fn height_to_offset(height: f64) -> f64 {
    let y = height + 0.5;
    let m = (y % 8.0 + 8.0) % 8.0;
    1.0 * (32.0 * (y - 128.0) - 3.0 * (y - 120.0) * m + 3.0 * m * m) / (128.0 * (32.0 - 3.0 * m))
}

type Entries = Vec<(ChunkPos, Arc<BlendingData>)>;

/// Blending around one new chunk, absent when no old chunk is near.
pub struct Blender {
    heights: Entries,
    lookup: HashMap<ChunkPos, usize>,
    densities: Entries,
    carving: Option<Vec<OldBox>>,
}

// Orders entries the way vanilla visits its map of them.
fn visited(list: Entries) -> Entries {
    let keys: Vec<i64> = list
        .iter()
        .map(|(p, _)| order::chunk_key(p.x, p.z))
        .collect();
    let mut slots: Vec<Option<(ChunkPos, Arc<BlendingData>)>> =
        list.into_iter().map(Some).collect();
    order::visit_order(&keys)
        .into_iter()
        .filter_map(|i| slots[i].take())
        .collect()
}

impl Blender {
    /// The blender of a chunk, none when it would leave everything unchanged.
    pub fn of(center: ChunkPos, source: &dyn BlendSource) -> Option<Arc<Blender>> {
        if !source.old_around(center, HEIGHT_RANGE_CHUNKS) {
            return None;
        }
        let mut heights = Vec::new();
        let mut densities = Vec::new();
        let max_sq = (HEIGHT_RANGE_CHUNKS + 1) * (HEIGHT_RANGE_CHUNKS + 1);
        for dx in -HEIGHT_RANGE_CHUNKS..=HEIGHT_RANGE_CHUNKS {
            for dz in -HEIGHT_RANGE_CHUNKS..=HEIGHT_RANGE_CHUNKS {
                if dx * dx + dz * dz > max_sq {
                    continue;
                }
                let pos = ChunkPos::new(center.x + dx, center.z + dz);
                if let Some(d) = source.blending_data(pos) {
                    if dx.abs() <= DENSITY_RANGE_CHUNKS && dz.abs() <= DENSITY_RANGE_CHUNKS {
                        densities.push((pos, d.clone()));
                    }
                    heights.push((pos, d));
                }
            }
        }
        let carving = Self::carving_boxes(center, source);
        if heights.is_empty() && densities.is_empty() && carving.is_none() {
            return None;
        }
        let heights = visited(heights);
        let lookup = heights.iter().enumerate().map(|(i, e)| (e.0, i)).collect();
        Some(Arc::new(Blender {
            heights,
            lookup,
            densities: visited(densities),
            carving,
        }))
    }

    fn carving_boxes(center: ChunkPos, source: &dyn BlendSource) -> Option<Vec<OldBox>> {
        let at = |dx: i32, dz: i32| {
            source
                .old_sections(ChunkPos::new(center.x + dx, center.z + dz))
                .map(|(lo, hi)| {
                    let radius_y = ((hi - lo) << 4) as f64 / 2.0;
                    OldBox {
                        offset_x: (dx * 16) as f64,
                        offset_z: (dz * 16) as f64,
                        radius_y,
                        center_y: (lo << 4) as f64 + radius_y,
                    }
                })
        };
        let boxes: Vec<OldBox> = std::iter::once((0, 0))
            .chain(Side::ALL.iter().map(|s| s.step()))
            .filter_map(|(dx, dz)| at(dx, dz))
            .collect();
        (!boxes.is_empty()).then_some(boxes)
    }

    fn value_in(
        &self,
        chunk: (i32, i32),
        cell: (i32, i32, i32),
        get: fn(&BlendingData, i32, i32, i32) -> f32,
    ) -> f32 {
        match self.lookup.get(&ChunkPos::new(chunk.0, chunk.1)) {
            Some(&i) => get(
                &self.heights[i].1,
                cell.0 - chunk.0 * 4,
                cell.1,
                cell.2 - chunk.1 * 4,
            ),
            None => NO_VALUE,
        }
    }

    fn value(
        &self,
        cx: i32,
        cy: i32,
        cz: i32,
        get: fn(&BlendingData, i32, i32, i32) -> f32,
    ) -> f32 {
        let (chunk_x, chunk_z) = (cx >> 2, cz >> 2);
        let (min_x, min_z) = (cx & 3 == 0, cz & 3 == 0);
        let cell = (cx, cy, cz);
        let mut v = self.value_in((chunk_x, chunk_z), cell, get);
        if v == NO_VALUE {
            if min_x && min_z {
                v = self.value_in((chunk_x - 1, chunk_z - 1), cell, get);
            }
            if v == NO_VALUE {
                if min_x {
                    v = self.value_in((chunk_x - 1, chunk_z), cell, get);
                }
                if v == NO_VALUE && min_z {
                    v = self.value_in((chunk_x, chunk_z - 1), cell, get);
                }
            }
        }
        v
    }

    /// Weight of the noise height and the offset it blends towards, at a block column.
    pub fn offset_and_factor(&self, block_x: i32, block_z: i32) -> (f32, f32) {
        let (cx, cz) = (block_x >> 2, block_z >> 2);
        let fixed = self.value(cx, 0, cz, BlendingData::height_cell);
        if fixed != NO_VALUE {
            return (0.0, height_to_offset(fixed as f64) as f32);
        }
        let mut total = 0.0f64;
        let mut weighted = 0.0f64;
        let mut closest = f64::INFINITY;
        for (pos, data) in &self.heights {
            data.each_height(pos.x * 4, pos.z * 4, |tx, tz, h| {
                let d = length2((cx - tx) as f32, (cz - tz) as f32) as f64;
                if d > HEIGHT_RANGE_CELLS as f64 {
                    return;
                }
                if d < closest {
                    closest = d;
                }
                let w = 1.0 / (d * d * d * d);
                weighted += h as f64 * w;
                total += w;
            });
        }
        if closest == f64::INFINITY {
            return (1.0, 0.0);
        }
        let average = weighted / total;
        let a = (closest / (HEIGHT_RANGE_CELLS + 1) as f64).clamp(0.0, 1.0);
        let a = 3.0 * a * a - 2.0 * a * a * a;
        (a as f32, height_to_offset(average) as f32)
    }

    /// The noise density at a block blended towards the old chunks nearby.
    pub fn density(&self, block_x: i32, block_y: i32, block_z: i32, noise: f32) -> f32 {
        let (cx, cy, cz) = (block_x >> 2, block_y / 8, block_z >> 2);
        let fixed = self.value(cx, cy, cz, BlendingData::density_cell);
        if fixed != NO_VALUE {
            return fixed;
        }
        let mut total = 0.0f64;
        let mut weighted = 0.0f64;
        let mut closest = f64::INFINITY;
        for (pos, data) in &self.densities {
            data.each_density((pos.x * 4, pos.z * 4), cy - 1, cy + 1, |tx, ty, tz, v| {
                let d = length3((cx - tx) as f32, ((cy - ty) * 2) as f32, (cz - tz) as f32) as f64;
                if d > 2.0 {
                    return;
                }
                if d < closest {
                    closest = d;
                }
                let w = 1.0 / (d * d * d * d);
                weighted += v as f64 * w;
                total += w;
            });
        }
        if closest == f64::INFINITY {
            return noise;
        }
        let average = weighted / total;
        let a = (closest / 3.0).clamp(0.0, 1.0);
        (average + a * (noise as f64 - average)) as f32
    }

    /// Biome of the nearest old column when it is close enough to win over the noise biome.
    pub fn biome(&self, qx: i32, qy: i32, qz: i32) -> Option<u32> {
        let mut closest = f32::INFINITY;
        let mut best = None;
        for (pos, data) in &self.heights {
            data.each_biome(pos.x * 4, qy, pos.z * 4, |tx, tz, b| {
                let d = length2((qx - tx) as f32, (qz - tz) as f32);
                if d > HEIGHT_RANGE_CELLS as f32 {
                    return;
                }
                if d < closest {
                    best = Some(b);
                    closest = d;
                }
            });
        }
        if closest == f32::INFINITY {
            return None;
        }
        let shift = shift_noise().get(qx as f64, 0.0, qz as f64) * 12.0;
        let a = ((closest + shift) / (HEIGHT_RANGE_CELLS + 1) as f32).clamp(0.0, 1.0);
        if a > 0.5 { None } else { best }
    }

    /// True when a carver may keep a block at chunk local x and z and a world y.
    pub fn keeps_carving(&self, x: i32, y: i32, z: i32) -> bool {
        let Some(boxes) = &self.carving else {
            return true;
        };
        let n = shift_noise();
        let (fx, fy, fz) = (x as f64, y as f64, z as f64);
        let sx = fx + 0.5 + (n.get(fx, fy, fz) * 4.0) as f64;
        let sy = fy + 0.5 + (n.get(fy, fz, fx) * 4.0) as f64;
        let sz = fz + 0.5 + (n.get(fz, fx, fy) * 4.0) as f64;
        let closest = boxes
            .iter()
            .map(|b| b.distance(sx, sy, sz))
            .fold(f64::INFINITY, |a, d| if d < a { d } else { a });
        closest < 4.0
    }

    /// True when the blender filters carving.
    pub fn filters_carving(&self) -> bool {
        self.carving.is_some()
    }

    /// Installs the blender and its height samplers for a chunk volume in a sampler context.
    pub fn install(self: &Arc<Self>, ctx: &mut SamplerContext, volume: &DensityVolume) {
        let buffer = Arc::new(OutputBuffer::new(self.clone(), volume));
        ctx.set_blender(Some(self.clone()));
        let alpha: SamplerRef = Arc::new(BufferSampler {
            buffer: buffer.clone(),
            alpha: true,
        });
        let offset: SamplerRef = Arc::new(BufferSampler {
            buffer,
            alpha: false,
        });
        ctx.set_user(crate::density::ContextKey::BlendAlpha, alpha);
        ctx.set_user(crate::density::ContextKey::BlendOffset, offset);
    }
}

// Height blending of every cell column of a chunk volume, computed once.
struct OutputBuffer {
    blender: Arc<Blender>,
    min_x: i32,
    min_z: i32,
    count_x: i32,
    count_z: i32,
    alphas: Vec<f32>,
    offsets: Vec<f32>,
}

impl OutputBuffer {
    fn new(blender: Arc<Blender>, v: &DensityVolume) -> Self {
        let (min_x, min_z) = (v.min_x >> 2, v.min_z >> 2);
        let count_x = (v.max_block_x() >> 2) + 1 - min_x + 1;
        let count_z = (v.max_block_z() >> 2) + 1 - min_z + 1;
        let mut alphas = vec![0.0; (count_x * count_z) as usize];
        let mut offsets = alphas.clone();
        for cz in 0..count_z {
            for cx in 0..count_x {
                let i = (cx + cz * count_x) as usize;
                let (a, o) = blender.offset_and_factor((min_x + cx) << 2, (min_z + cz) << 2);
                alphas[i] = a;
                offsets[i] = o;
            }
        }
        Self {
            blender,
            min_x,
            min_z,
            count_x,
            count_z,
            alphas,
            offsets,
        }
    }

    fn get(&self, x: i32, z: i32, alpha: bool) -> f32 {
        let (rx, rz) = ((x >> 2) - self.min_x, (z >> 2) - self.min_z);
        if rx >= 0 && rz >= 0 && rx < self.count_x && rz < self.count_z {
            let i = (rx + rz * self.count_x) as usize;
            if alpha {
                self.alphas[i]
            } else {
                self.offsets[i]
            }
        } else {
            let (a, o) = self.blender.offset_and_factor(x, z);
            if alpha { a } else { o }
        }
    }
}

struct BufferSampler {
    buffer: Arc<OutputBuffer>,
    alpha: bool,
}

impl Sampler for BufferSampler {
    fn sample_volume(&self, _: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        let mut i = 0;
        for x in 0..v.size_x {
            let bx = v.block_x(x);
            for z in 0..v.size_z {
                let value = self.buffer.get(bx, v.block_z(z), self.alpha);
                for _ in 0..v.size_y {
                    out[i] = value;
                    i += 1;
                }
            }
        }
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, _: i32, z: i32) -> f32 {
        self.buffer.get(x, z, self.alpha)
    }
}

/// Blends the density of its input with the blender of the context.
pub(crate) struct BlendDensitySampler {
    pub input: SamplerRef,
}

impl Sampler for BlendDensitySampler {
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        self.input.sample_volume(ctx, out, v);
        let Some(b) = ctx.blender().cloned() else {
            return;
        };
        let mut i = 0;
        for x in 0..v.size_x {
            let bx = v.block_x(x);
            for z in 0..v.size_z {
                let bz = v.block_z(z);
                for y in 0..v.size_y {
                    out[i] = b.density(bx, v.block_y(y), bz, out[i]);
                    i += 1;
                }
            }
        }
    }

    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let v = self.input.sample_value(ctx, x, y, z);
        match ctx.blender() {
            Some(b) => b.density(x, y, z, v),
            None => v,
        }
    }
}

/// A chunk that may keep blending data, as border ticks read it.
pub trait BorderChunk {
    /// Block state at chunk local x and z and a world y.
    fn block(&self, x: i32, y: i32, z: i32) -> u32;
    /// Highest block of the motion blocking heightmap.
    fn motion_blocking(&self, x: i32, z: i32) -> i32;
}

/// Block states of a chunk by y, then z, then x from its lowest y, as border ticks read them.
pub struct StatesChunk<'a> {
    /// The block states.
    pub states: &'a [u32],
    /// Lowest y.
    pub min_y: i32,
}

impl BorderChunk for StatesChunk<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let i = y - self.min_y;
        if i < 0 || i >= (self.states.len() / 256) as i32 {
            return 0;
        }
        self.states[((i * 16 + z) * 16 + x) as usize]
    }

    fn motion_blocking(&self, x: i32, z: i32) -> i32 {
        let motion = &crate::grid::BlockSets::get().motion_in_heightmap;
        let height = (self.states.len() / 256) as i32;
        for i in (0..height).rev() {
            let s = self.states[((i * 16 + z) * 16 + x) as usize];
            if motion.get(s as usize).copied().unwrap_or(false)
                || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
            {
                return self.min_y + i;
            }
        }
        self.min_y - 1
    }
}

/// Positions of an old chunk whose leaves and fluids get a shape update once it is full, like vanilla, with the old neighbours north, east, south and west.
pub fn border_ticks(
    chunk: &dyn BorderChunk,
    data: &BlendingData,
    old_neighbours: [bool; 4],
) -> Vec<(i32, i32, i32)> {
    let mut out = Vec::new();
    let (lo, hi) = (data.min_y(), data.max_y());
    let mut mark = |x: i32, y: i32, z: i32| {
        let s = chunk.block(x, y, z);
        if crate::feature::block_states::in_tag("leaves", s)
            || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
        {
            out.push((x, y, z));
        }
    };
    for x in 0..16 {
        for z in 0..16 {
            for y in [lo - 1, lo, hi, hi + 1] {
                mark(x, y, z);
            }
        }
    }
    // Neighbours in the order north, east, south and west, like the vanilla horizontal directions.
    for (i, (min_x, max_x, min_z, max_z)) in [
        (0, 15, 0, 0),
        (15, 15, 0, 15),
        (0, 15, 15, 15),
        (0, 0, 0, 15),
    ]
    .into_iter()
    .enumerate()
    {
        if old_neighbours[i] {
            continue;
        }
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                let top = hi.min(chunk.motion_blocking(x, z)) + 1;
                for y in lo..top {
                    mark(x, y, z);
                }
            }
        }
    }
    out
}
