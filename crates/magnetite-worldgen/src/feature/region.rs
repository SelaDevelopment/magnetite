// A writable 3x3 chunk region with heightmaps, like a vanilla world gen region.

use super::block_states;
use super::pos::Pos;
use crate::biome::zoom_quart;
use crate::generator::TerrainBlocks;
use crate::random::{Random, RandomSource};
use std::sync::{Arc, OnceLock};

/// Heightmap kinds kept while decorating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hm {
    /// Highest non air block.
    WorldSurface = 0,
    /// Highest motion blocking block.
    OceanFloor = 1,
    /// Highest motion blocking block or fluid.
    MotionBlocking = 2,
    /// Like motion blocking but leaves do not count.
    MotionBlockingNoLeaves = 3,
    /// World surface as of the end of terrain generation.
    WorldSurfaceWg = 4,
    /// Ocean floor as of the end of terrain generation.
    OceanFloorWg = 5,
}

impl Hm {
    /// Parses the data pack name.
    pub fn parse(s: &str) -> Hm {
        match s {
            "WORLD_SURFACE" => Hm::WorldSurface,
            "WORLD_SURFACE_WG" => Hm::WorldSurfaceWg,
            "OCEAN_FLOOR" => Hm::OceanFloor,
            "OCEAN_FLOOR_WG" => Hm::OceanFloorWg,
            "MOTION_BLOCKING" => Hm::MotionBlocking,
            _ => Hm::MotionBlockingNoLeaves,
        }
    }
}

fn hm_flags() -> &'static [u8] {
    static F: OnceLock<Vec<u8>> = OnceLock::new();
    F.get_or_init(|| {
        let n = magnetite_data::blocks::STATE_COUNT as usize;
        let motion = block_states::tag("blocks_motion_in_heightmap");
        let no_leaves = block_states::tag("blocks_motion_in_heightmap_no_leaves");
        (0..n)
            .map(|s| {
                let st = s as u32;
                let mut f = 0u8;
                if !block_states::is_air(st) {
                    f |= 1;
                }
                if motion[s] {
                    f |= 2;
                }
                let fl = block_states::has_fluid(st);
                if motion[s] || fl {
                    f |= 4;
                }
                if no_leaves[s] || fl {
                    f |= 8;
                }
                f
            })
            .collect()
    })
}

struct RChunk {
    changed: bool,
    states: Vec<u32>,
    hm: [[i32; 256]; 4],
    wg: [Vec<i32>; 2],
    biomes: Arc<Vec<u32>>,
}

/// A 3x3 chunk region around a center chunk.
pub struct Region {
    /// Center chunk x.
    pub cx: i32,
    /// Center chunk z.
    pub cz: i32,
    /// Lowest block y.
    pub min_y: i32,
    /// Height in blocks.
    pub height: i32,
    pub sea_level: i32,
    /// Lowest y of the generator.
    pub gen_min_y: i32,
    /// Generator depth.
    pub gen_depth: i32,
    zoom_seed: i64,
    chunks: Vec<RChunk>,
    rand: Random,
    /// World seed.
    pub seed: i64,
    /// Dimension of the region.
    pub dim: crate::generator::Dimension,
    /// Block entities features placed, such as dungeon spawners and chests.
    pub block_entities: Vec<crate::structure::level::BlockEntity>,
}

impl Region {
    /// Builds a region from the terrain of the nine chunks, row major by z then x.
    pub fn new(
        cx: i32,
        cz: i32,
        sea_level: i32,
        zoom_seed: i64,
        terrain: Vec<(TerrainBlocks, Arc<Vec<u32>>)>,
    ) -> Region {
        assert_eq!(terrain.len(), 9);
        let min_y = terrain[0].0.blocks.min_y;
        let height = terrain[0].0.blocks.height;
        let flags = hm_flags();
        let chunks = terrain
            .into_iter()
            .map(|(t, biomes)| {
                let states = t.blocks.states;
                let wg = [t.world_surface_wg, t.ocean_floor_wg];
                let mut hm = [[min_y; 256]; 4];
                // Layers above the highest block hold only air, so the scans start below them.
                let air = block_states::ids().air.def;
                let top = states
                    .rchunks(256)
                    .position(|layer| layer.iter().any(|s| *s != air))
                    .map_or(0, |from_top| height - from_top as i32);
                // One layer at a time keeps the reads in order, every column stops once all four are found.
                let mut remaining = [0b1111u8; 256];
                let mut open = 256;
                for y in (0..top).rev() {
                    let layer = &states[y as usize * 256..y as usize * 256 + 256];
                    for (col, &st) in layer.iter().enumerate() {
                        if st == air || remaining[col] == 0 {
                            continue;
                        }
                        let f = flags[st as usize];
                        for k in 0..4 {
                            if remaining[col] & (1 << k) != 0 && f & (1 << k) != 0 {
                                hm[k][col] = y + min_y + 1;
                                remaining[col] &= !(1 << k);
                            }
                        }
                        if remaining[col] == 0 {
                            open -= 1;
                        }
                    }
                    if open == 0 {
                        break;
                    }
                }
                RChunk {
                    changed: false,
                    states,
                    hm,
                    wg,
                    biomes,
                }
            })
            .collect();
        Region {
            cx,
            cz,
            min_y,
            height,
            sea_level,
            gen_min_y: min_y,
            gen_depth: height,
            zoom_seed,
            chunks,
            rand: Random::new(false, 0),
            seed: 0,
            dim: crate::generator::Dimension::Overworld,
            block_entities: Vec::new(),
        }
    }

    fn slot(&self, x: i32, z: i32) -> Option<usize> {
        let dx = (x >> 4) - self.cx + 1;
        let dz = (z >> 4) - self.cz + 1;
        if (0..3).contains(&dx) && (0..3).contains(&dz) {
            Some((dz * 3 + dx) as usize)
        } else {
            None
        }
    }

    /// True when y is inside the build height.
    #[inline]
    pub fn in_height(&self, y: i32) -> bool {
        y >= self.min_y && y < self.min_y + self.height
    }

    /// Block state at a position, air outside the region.
    #[inline]
    pub fn get(&self, p: Pos) -> u32 {
        if !self.in_height(p.y) {
            return block_states::ids().void_air.def;
        }
        match self.slot(p.x, p.z) {
            Some(s) => {
                self.chunks[s].states[(((p.y - self.min_y) as usize * 16) + (p.z & 15) as usize)
                    * 16
                    + (p.x & 15) as usize]
            }
            None => block_states::ids().air.def,
        }
    }

    /// Writes a block state without touching heightmaps.
    pub fn set_raw(&mut self, p: Pos, state: u32) {
        let Some(s) = self.slot(p.x, p.z) else {
            return;
        };
        if !self.in_height(p.y) {
            return;
        }
        let idx =
            (((p.y - self.min_y) as usize * 16) + (p.z & 15) as usize) * 16 + (p.x & 15) as usize;
        self.chunks[s].changed = true;
        self.chunks[s].states[idx] = state;
    }

    /// Writes a block state, false when outside the writable area.
    pub fn set(&mut self, p: Pos, state: u32) -> bool {
        let Some(s) = self.slot(p.x, p.z) else {
            return false;
        };
        if !self.in_height(p.y) {
            return true;
        }
        let (lx, lz) = ((p.x & 15) as usize, (p.z & 15) as usize);
        let idx = (((p.y - self.min_y) as usize * 16) + lz) * 16 + lx;
        let min_y = self.min_y;
        let flags = hm_flags();
        let ch = &mut self.chunks[s];
        if ch.states[idx] == state {
            return true;
        }
        ch.changed = true;
        ch.states[idx] = state;
        let f = flags[state as usize];
        let col = lz * 16 + lx;
        for k in 0..4 {
            let first = ch.hm[k][col];
            if p.y <= first - 2 {
                continue;
            }
            if f & (1 << k) != 0 {
                if p.y >= first {
                    ch.hm[k][col] = p.y + 1;
                }
            } else if first - 1 == p.y {
                let mut found = min_y;
                let mut yy = p.y - 1;
                while yy >= min_y {
                    let st = ch.states[(((yy - min_y) as usize * 16) + lz) * 16 + lx];
                    if flags[st as usize] & (1 << k) != 0 {
                        found = yy + 1;
                        break;
                    }
                    yy -= 1;
                }
                ch.hm[k][col] = found;
            }
        }
        true
    }

    /// First free y of a heightmap column.
    pub fn height_at(&self, kind: Hm, x: i32, z: i32) -> i32 {
        let Some(s) = self.slot(x, z) else {
            return self.min_y;
        };
        let col = ((z & 15) * 16 + (x & 15)) as usize;
        match kind {
            Hm::WorldSurfaceWg => self.chunks[s].wg[0][col],
            Hm::OceanFloorWg => self.chunks[s].wg[1][col],
            _ => self.chunks[s].hm[kind as usize][col],
        }
    }

    /// Biome id at a block through the zoomed biome manager.
    pub fn biome_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let (qx, qy, qz) = zoom_quart(self.zoom_seed, x, y, z);
        self.noise_biome(qx, qy, qz)
    }

    /// Stored biome id at a quart position.
    pub fn noise_biome(&self, qx: i32, qy: i32, qz: i32) -> u32 {
        let min_q = self.min_y >> 2;
        let quarts = self.height >> 2;
        let qy = qy.clamp(min_q, min_q + quarts - 1);
        let Some(s) = self.slot(qx << 2, qz << 2) else {
            return self.chunks[4].biomes[0];
        };
        let (lx, lz, ly) = (qx & 3, qz & 3, qy - min_q);
        self.chunks[s].biomes[((ly * 4 + lz) * 4 + lx) as usize]
    }

    /// Distinct stored biome ids of the whole region.
    pub fn biome_ids(&self) -> Vec<u32> {
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.chunks {
            for b in c.biomes.iter() {
                seen.insert(*b);
            }
        }
        seen.into_iter().collect()
    }

    /// Consumes the region and returns the states of the nine chunks.
    pub fn into_states(self) -> Vec<Vec<u32>> {
        self.chunks.into_iter().map(|c| c.states).collect()
    }

    /// Consumes the region and returns the states of the nine chunks with a flag for each that was written.
    pub fn into_parts(self) -> (Vec<Vec<u32>>, Vec<bool>) {
        let changed = self.chunks.iter().map(|c| c.changed).collect();
        (self.chunks.into_iter().map(|c| c.states).collect(), changed)
    }

    /// True when the position lies in the loaded 3x3 area.
    pub fn contains(&self, p: Pos) -> bool {
        self.slot(p.x, p.z).is_some()
    }

    /// True when the block is air.
    #[inline]
    pub fn is_air(&self, p: Pos) -> bool {
        block_states::is_air(self.get(p))
    }
}

impl RandomSource for Region {
    fn fork(&mut self) -> Random {
        self.rand.fork()
    }
    fn fork_positional(&mut self) -> crate::random::PositionalRandomFactory {
        self.rand.fork_positional()
    }
    fn set_seed(&mut self, seed: i64) {
        self.rand.set_seed(seed);
    }
    fn next_int(&mut self) -> i32 {
        self.rand.next_int()
    }
    fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.rand.next_int_bound(bound)
    }
    fn next_long(&mut self) -> i64 {
        self.rand.next_long()
    }
    fn next_bool(&mut self) -> bool {
        self.rand.next_bool()
    }
    fn next_float(&mut self) -> f32 {
        self.rand.next_float()
    }
    fn next_double(&mut self) -> f64 {
        self.rand.next_double()
    }
    fn next_gaussian(&mut self) -> f64 {
        self.rand.next_gaussian()
    }
}

impl Region {
    /// Sets the world seed, dimension and the region random.
    pub fn configure(&mut self, seed: i64, dim: crate::generator::Dimension, rand: Random) {
        self.seed = seed;
        self.dim = dim;
        self.rand = rand;
    }
}
