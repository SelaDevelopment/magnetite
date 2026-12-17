// Terrain adaptation around structures.

use super::defs::Adaptation;
use super::jigsaw::{Junction, Projection};
use super::{BoundingBox, PieceData, StructureGenerator, StructureStart};
use crate::density::{DensityVolume, Sampler, SamplerContext, SamplerRef};
use crate::generator::{HeightmapKind, WorldGenerator};
use crate::math::floor_div;
use magnetite_world::ChunkPos;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

const RADIUS: i32 = 12;
const SIZE: i32 = 24;

fn kernel() -> &'static [f32] {
    static K: OnceLock<Vec<f32>> = OnceLock::new();
    K.get_or_init(|| {
        let mut k = vec![0f32; (SIZE * SIZE * SIZE) as usize];
        for zi in 0..SIZE {
            for xi in 0..SIZE {
                for yi in 0..SIZE {
                    let (dx, dy, dz) = (
                        (xi - RADIUS) as f64,
                        (yi - RADIUS) as f64 + 0.5,
                        (zi - RADIUS) as f64,
                    );
                    let d = dx * dx + dy * dy + dz * dz;
                    k[((zi * SIZE + xi) * SIZE + yi) as usize] =
                        std::f64::consts::E.powf(-d / 16.0) as f32;
                }
            }
        }
        k
    })
}

fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let i = x.to_bits() as i64;
    let i = 6910469410427058090i64.wrapping_sub(i >> 1);
    let y = f64::from_bits(i as u64);
    y * (1.5 - half * y * y)
}

fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let d = dx * dx + dy * dy + dz * dz;
    if d >= 36.0 {
        0.0
    } else {
        1.0 - (d as f64).sqrt() as f32 / 6.0
    }
}

fn beard(dx: i32, dy: i32, dz: i32, y_to_ground: i32) -> f32 {
    let (xi, yi, zi) = (dx + RADIUS, dy + RADIUS, dz + RADIUS);
    let ok = |v: i32| (0..SIZE).contains(&v);
    if !(ok(xi) && ok(yi) && ok(zi)) {
        return 0.0;
    }
    let dyo = y_to_ground as f32 + 0.5;
    let (fx, fz) = (dx as f32, dz as f32);
    let d = fx * fx + dyo * dyo + fz * fz;
    let v = -dyo * (fast_inv_sqrt((d / 2.0) as f64) as f32) / 2.0;
    v * kernel()[((zi * SIZE + xi) * SIZE + yi) as usize]
}

/// One rigid piece box with its adaptation.
#[derive(Debug, Clone)]
pub struct Rigid {
    /// Piece box.
    pub bbox: BoundingBox,
    /// Adaptation of the owning structure.
    pub adaptation: Adaptation,
    /// Ground level delta.
    pub ground_delta: i32,
}

/// Density contribution of nearby structures.
#[derive(Debug, Default)]
pub struct Beardifier {
    rigids: Vec<Rigid>,
    junctions: Vec<Junction>,
    affected: Option<BoundingBox>,
}

fn include(acc: &mut Option<BoundingBox>, b: BoundingBox) {
    match acc {
        Some(a) => a.encapsulate(&b),
        None => *acc = Some(b),
    }
}

impl Beardifier {
    /// Builds the sampler of a chunk from the starts that reference it.
    pub fn for_starts<'s>(
        starts: impl IntoIterator<Item = &'s StructureStart>,
        sg: &StructureGenerator<'_>,
        chunk: ChunkPos,
    ) -> Beardifier {
        let (cx, cz) = (chunk.x * 16, chunk.z * 16);
        let mut out = Beardifier::default();
        let mut acc: Option<BoundingBox> = None;
        for s in starts {
            let adaptation = sg.defs().structures[s.index].adaptation;
            if adaptation == Adaptation::None {
                continue;
            }
            for p in &s.pieces {
                if !p.bbox.intersects_xz(
                    cx - RADIUS,
                    cz - RADIUS,
                    cx + 15 + RADIUS,
                    cz + 15 + RADIUS,
                ) {
                    continue;
                }
                if let PieceData::Pool(pp) = &p.data {
                    if pp.element.projection() == Projection::Rigid {
                        out.rigids.push(Rigid {
                            bbox: p.bbox,
                            adaptation,
                            ground_delta: pp.ground_level_delta,
                        });
                        include(&mut acc, p.bbox);
                    }
                    for j in &pp.junctions {
                        if j.source_x > cx - RADIUS
                            && j.source_z > cz - RADIUS
                            && j.source_x < cx + 15 + RADIUS
                            && j.source_z < cz + 15 + RADIUS
                        {
                            out.junctions.push(*j);
                            include(
                                &mut acc,
                                BoundingBox::of_pos((j.source_x, j.source_ground_y, j.source_z)),
                            );
                        }
                    }
                } else {
                    out.rigids.push(Rigid {
                        bbox: p.bbox,
                        adaptation,
                        ground_delta: 0,
                    });
                    include(&mut acc, p.bbox);
                }
            }
        }
        out.affected = acc.map(|b| b.inflated_by(SIZE));
        out
    }

    /// True when no structure affects the terrain.
    pub fn is_empty(&self) -> bool {
        self.affected.is_none()
    }

    fn value(&self, x: i32, y: i32, z: i32) -> f32 {
        Self::value_of(self.rigids.iter(), self.junctions.iter(), x, y, z)
    }

    // Adds up the pieces and junctions in the order given.
    fn value_of<'r, 'j>(
        rigids: impl Iterator<Item = &'r Rigid>,
        junctions: impl Iterator<Item = &'j Junction>,
        x: i32,
        y: i32,
        z: i32,
    ) -> f32 {
        let mut v = 0.0f32;
        for r in rigids {
            let b = &r.bbox;
            let dx = 0.max((b.min_x - x).max(x - b.max_x));
            let dz = 0.max((b.min_z - z).max(z - b.max_z));
            let ground = b.min_y + r.ground_delta;
            let to_ground = y - ground;
            let dy = match r.adaptation {
                Adaptation::None => 0,
                Adaptation::Bury | Adaptation::BeardThin => to_ground,
                Adaptation::BeardBox => 0.max((ground - y).max(y - b.max_y)),
                Adaptation::Encapsulate => 0.max((b.min_y - y).max(y - b.max_y)),
            };
            v += match r.adaptation {
                Adaptation::None => 0.0,
                Adaptation::Bury => bury(dx as f32, dy as f32 / 2.0, dz as f32),
                Adaptation::BeardThin | Adaptation::BeardBox => beard(dx, dy, dz, to_ground) * 0.8,
                Adaptation::Encapsulate => {
                    bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8
                }
            };
        }
        for j in junctions {
            let dy = y - j.source_ground_y;
            v += beard(x - j.source_x, dy, z - j.source_z, dy) * 0.4;
        }
        v
    }

    // Pieces and junctions that can reach a column.
    fn column<'a>(
        &'a self,
        x: i32,
        z: i32,
        rigids: &mut Vec<&'a Rigid>,
        junctions: &mut Vec<&'a Junction>,
    ) {
        rigids.clear();
        junctions.clear();
        for r in &self.rigids {
            let b = &r.bbox;
            let dx = 0.max((b.min_x - x).max(x - b.max_x));
            let dz = 0.max((b.min_z - z).max(z - b.max_z));
            if dx < RADIUS && dz < RADIUS {
                rigids.push(r);
            }
        }
        for j in &self.junctions {
            let (dx, dz) = (x - j.source_x, z - j.source_z);
            if (-RADIUS..RADIUS).contains(&dx) && (-RADIUS..RADIUS).contains(&dz) {
                junctions.push(j);
            }
        }
    }
}

impl Sampler for Beardifier {
    fn sample_volume(&self, _: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        out.fill(0.0);
        let Some(a) = self.affected else { return };
        let vb = BoundingBox::new(
            v.min_x,
            v.min_y,
            v.min_z,
            v.max_block_x(),
            v.max_block_y(),
            v.max_block_z(),
        );
        if !vb.intersects(&a) {
            return;
        }
        let lo = |amin: i32, vmin: i32, step: i32| floor_div(0.max(amin - vmin), step);
        let hi = |amax: i32, vmin: i32, step: i32, size: i32| {
            (size - 1).min(floor_div(amax - vmin, step))
        };
        let (x0, y0, z0) = (
            lo(a.min_x, v.min_x, v.step_x),
            lo(a.min_y, v.min_y, v.step_y),
            lo(a.min_z, v.min_z, v.step_z),
        );
        let (x1, y1, z1) = (
            hi(a.max_x, v.min_x, v.step_x, v.size_x),
            hi(a.max_y, v.min_y, v.step_y, v.size_y),
            hi(a.max_z, v.min_z, v.step_z, v.size_z),
        );
        let (mut rigids, mut junctions) = (Vec::new(), Vec::new());
        for z in z0..=z1 {
            for x in x0..=x1 {
                self.column(v.block_x(x), v.block_z(z), &mut rigids, &mut junctions);
                if rigids.is_empty() && junctions.is_empty() {
                    continue;
                }
                for y in y0..=y1 {
                    out[v.index(x, y, z)] = Self::value_of(
                        rigids.iter().copied(),
                        junctions.iter().copied(),
                        v.block_x(x),
                        v.block_y(y),
                        v.block_z(z),
                    );
                }
            }
        }
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        match &self.affected {
            Some(a) if a.is_inside(x, y, z) => self.value(x, y, z),
            _ => 0.0,
        }
    }
}

impl StructureGenerator<'_> {
    /// Starts whose box reaches a chunk.
    pub fn starts_reaching(&self, chunk: ChunkPos) -> Vec<Arc<StructureStart>> {
        let (x0, z0) = (chunk.x * 16, chunk.z * 16);
        // One lock for every slot of the area.
        let slots: Vec<Arc<super::StartSlot>> = {
            let mut cache = self.cached_lists();
            (-8..=8)
                .flat_map(|dx| (-8..=8).map(move |dz| (chunk.x + dx, chunk.z + dz)))
                .map(|key| cache.entry(key).or_default().clone())
                .collect()
        };
        let at =
            |i: usize| ChunkPos::new(chunk.x + (i / 17) as i32 - 8, chunk.z + (i % 17) as i32 - 8);
        // Threads working on nearby chunks split the missing lists instead of each making all of them.
        for (i, slot) in slots.iter().enumerate() {
            if slot.list.get().is_none() && !slot.claimed.swap(true, Ordering::Relaxed) {
                slot.list.get_or_init(|| self.make_starts(at(i)));
            }
        }
        let mut out = Vec::new();
        for (i, slot) in slots.iter().enumerate() {
            // Waits for a list another thread is still making.
            let list = slot.list.get_or_init(|| self.make_starts(at(i)));
            for s in list.iter() {
                if s.bbox.intersects_xz(x0, z0, x0 + 15, z0 + 15) {
                    out.push(s.clone());
                }
            }
        }
        out
    }

    /// Starts that reference a chunk and adapt terrain.
    pub fn adapting_starts(&self, chunk: ChunkPos) -> Vec<Arc<StructureStart>> {
        let mut v = self.starts_reaching(chunk);
        v.retain(|s| self.defs().structures[s.index].adaptation != Adaptation::None);
        v
    }

    /// Beardifier sampler for a chunk.
    pub fn beardifier_for(&self, chunk: ChunkPos) -> Option<SamplerRef> {
        let starts = self.adapting_starts(chunk);
        let b = Beardifier::for_starts(starts.iter().map(|s| &**s), self, chunk);
        (!b.is_empty()).then(|| Arc::new(b) as SamplerRef)
    }
}

impl StructureGenerator<'_> {
    /// Noise stage chunk with the structure Beardifier installed.
    pub fn noise_chunk(
        &self,
        pos: ChunkPos,
        with_beardifier: bool,
    ) -> (magnetite_world::Chunk, super::level::ChunkHeights) {
        use crate::aquifer::{Aquifer, GlobalFluid};
        use crate::density::ContextKey;
        let g = self.generator();
        if let Some(flat) = g.flat() {
            return flat_chunk(g, pos, flat.terrain());
        }
        let state = g.random_state();
        let s = state.settings();
        let water = magnetite_data::blocks::default_state("minecraft:water").unwrap_or(0);
        let lava = magnetite_data::blocks::default_state("minecraft:lava").unwrap_or(0);
        let volume = DensityVolume::unit(16, s.height, 16, pos.x * 16, s.min_y, pos.z * 16);
        let mut ctx = SamplerContext::with_caches();
        if with_beardifier && let Some(b) = self.beardifier_for(pos) {
            ctx.set_user(ContextKey::Beardifier, b);
        }
        let mut aquifer = Aquifer::new(
            state,
            &mut ctx,
            &volume,
            GlobalFluid::new(s.sea_level, s.default_fluid, lava),
            water,
            lava,
        );
        let mut density = ctx.acquire(volume.size());
        state
            .router()
            .final_density
            .sample_volume(&mut ctx, &mut density, &volume);
        // The chunk spans the build height so structure pieces fit.
        let mut chunk = magnetite_world::Chunk::with_height(pos, 0, g.min_y(), g.height());
        let mut ws = vec![s.min_y; 256];
        let mut of = vec![s.min_y; 256];
        for z in 0..volume.size_z {
            let bz = volume.block_z(z);
            for x in 0..volume.size_x {
                let bx = volume.block_x(x);
                for y in (0..volume.size_y).rev() {
                    let by = volume.block_y(y);
                    let d = density[volume.index(x, y, z)];
                    let st = aquifer
                        .compute_substance(&mut ctx, bx, by, bz, d as f64)
                        .unwrap_or(s.solid_block);
                    if st == 0 {
                        continue;
                    }
                    chunk.set_block(x as usize, by, z as usize, st);
                    let i = (z * 16 + x) as usize;
                    if ws[i] == s.min_y {
                        ws[i] = by + 1;
                    }
                    if of[i] == s.min_y && st == s.solid_block {
                        of[i] = by + 1;
                    }
                }
            }
        }
        ctx.release(density);
        (
            chunk,
            super::level::ChunkHeights {
                world_surface_wg: ws,
                ocean_floor_wg: of,
            },
        )
    }
}

// A chunk of superflat layers.
fn flat_chunk(
    g: &WorldGenerator,
    pos: ChunkPos,
    layers: &[u32],
) -> (magnetite_world::Chunk, super::level::ChunkHeights) {
    let mut chunk = magnetite_world::Chunk::with_height(pos, 0, g.min_y(), g.height());
    for (i, &state) in (0..g.height()).zip(layers).filter(|(_, s)| **s != 0) {
        for c in 0..256 {
            chunk.set_block(c & 15, g.min_y() + i, c >> 4, state);
        }
    }
    let top = |kind| vec![g.base_height(pos.x * 16, pos.z * 16, kind); 256];
    let heights = super::level::ChunkHeights {
        world_surface_wg: top(HeightmapKind::WorldSurfaceWg),
        ocean_floor_wg: top(HeightmapKind::OceanFloorWg),
    };
    (chunk, heights)
}

/// Noise stage terrain of a chunk kept for neighbor reads.
pub struct TerrainCell {
    chunk: magnetite_world::Chunk,
    heights: Arc<super::level::ChunkHeights>,
}

impl StructureGenerator<'_> {
    fn terrain_cell(&self, chunk: ChunkPos) -> Arc<TerrainCell> {
        let key = (chunk.x, chunk.z);
        if let Some(h) = self
            .shared
            .heights
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return h.clone();
        }
        let (c, h) = self.noise_chunk(chunk, true);
        let cell = Arc::new(TerrainCell {
            chunk: c,
            heights: Arc::new(h),
        });
        let mut cache = self
            .shared
            .heights
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(key, cell.clone());
        cell
    }
}

impl super::level::HeightProvider for StructureGenerator<'_> {
    fn heights(&self, chunk: ChunkPos) -> Arc<super::level::ChunkHeights> {
        self.terrain_cell(chunk).heights.clone()
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let cell = self.terrain_cell(ChunkPos::new(x >> 4, z >> 4));
        cell.chunk.block((x & 15) as usize, y, (z & 15) as usize)
    }
}
