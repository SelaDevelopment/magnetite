// A writable 3x3 chunk region with heightmaps.

use super::block_states;
use super::pos::Pos;
use crate::generator::TerrainBlocks;
use crate::random::{Random, RandomSource};
use crate::shape::{GenTick, GenTicks, ShapeWorld};
use magnetite_world::{Chunk, ColumnBiomes};
use std::collections::BTreeMap;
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
    /// The highest motion blocking block.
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

/// Where a written state asks for post processing.
pub fn post_process_kind(state: u32) -> u8 {
    static K: OnceLock<Vec<u8>> = OnceLock::new();
    let k = K.get_or_init(|| {
        let mut k = vec![0u8; magnetite_data::blocks::STATE_COUNT as usize];
        for (name, kind) in [
            ("minecraft:brown_mushroom", 1),
            ("minecraft:red_mushroom", 1),
            ("minecraft:soul_sand", 2),
            ("minecraft:magma_block", 2),
        ] {
            let r = block_states::block(name);
            for s in r.first..r.first + r.count {
                k[s as usize] = kind;
            }
        }
        k
    });
    k.get(state as usize).copied().unwrap_or(0)
}

/// What keeps the writes of a decoration in bounds.
#[derive(Debug, Clone, Copy, Default)]
pub struct WriteLimits {
    /// Lowest y and one past the highest y.
    pub cap: Option<(i32, i32)>,
    /// Chunks of the square that are complete.
    pub complete: [bool; 9],
}

// A chunk of the world that keeps what a feature writes apart.
struct Live<'a> {
    chunk: &'a Chunk,
    // Written states by cell.
    written: BTreeMap<usize, u32>,
}

impl Live<'_> {
    fn before(&self, cell: usize) -> u32 {
        let y = self.chunk.min_y() + (cell >> 8) as i32;
        self.chunk.block(cell & 15, y, (cell >> 4) & 15)
    }

    fn get(&self, cell: usize) -> u32 {
        let new = self.written.get(&cell).copied();
        new.unwrap_or_else(|| self.before(cell))
    }

    fn set(&mut self, cell: usize, state: u32) -> bool {
        let differs = self.get(cell) != state;
        if differs {
            self.written.insert(cell, state);
        }
        differs
    }

    // First free y of a column.
    fn height_at(&self, kind: Hm, column: usize) -> i32 {
        let sections = &self.chunk.sections;
        let filled = sections.iter().rposition(|s| !s.is_empty());
        let mut layers = filled.map_or(0, |i| (i + 1) * 16);
        let worldgen = matches!(kind, Hm::WorldSurfaceWg | Hm::OceanFloorWg);
        if !worldgen && let Some((cell, _)) = self.written.last_key_value() {
            layers = layers.max((cell >> 8) + 1);
        }
        let flags = hm_flags();
        let counts = |layer: &usize| {
            let cell = layer << 8 | column;
            if worldgen {
                flags[self.before(cell) as usize] & 1 != 0
            } else {
                flags[self.get(cell) as usize] & (1 << kind as usize) != 0
            }
        };
        let top = (0..layers).rev().find(counts);
        self.chunk.min_y() + top.map_or(0, |layer| layer as i32 + 1)
    }
}

struct RChunk<'a> {
    changed: bool,
    // A complete chunk.
    complete: bool,
    // Positions marked for post processing.
    post: Vec<[i32; 3]>,
    ticks: GenTicks,
    // Empty for a live chunk.
    states: Vec<u32>,
    hm: [[i32; 256]; 4],
    wg: [Vec<i32>; 2],
    // Empty for a live chunk.
    biomes: Option<Arc<ColumnBiomes>>,
    live: Option<Live<'a>>,
}

impl RChunk<'_> {
    #[inline]
    fn get(&self, cell: usize) -> u32 {
        match self.states.get(cell) {
            Some(s) => *s,
            None => self.get_live(cell),
        }
    }

    #[cold]
    fn get_live(&self, cell: usize) -> u32 {
        self.live.as_ref().map_or(0, |l| l.get(cell))
    }

    // Writes a state and tells whether the block changed.
    #[inline]
    fn put(&mut self, cell: usize, state: u32) -> bool {
        match self.states.get_mut(cell) {
            Some(s) => std::mem::replace(s, state) != state,
            None => self.live.as_mut().is_some_and(|l| l.set(cell, state)),
        }
    }
}

/// A 3x3 chunk region around a center chunk.
pub struct Region<'a> {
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
    chunks: Vec<RChunk<'a>>,
    rand: Random,
    /// World seed.
    pub seed: i64,
    /// Dimension of the region.
    pub dim: crate::generator::Dimension,
    /// Features of a superflat biome.
    pub own: Option<Arc<crate::flat::OwnFeatures>>,
    /// Block entities features placed.
    pub block_entities: Vec<crate::structure::level::BlockEntity>,
    /// Entities features spawned.
    pub entities: Vec<crate::structure::level::EntitySpawn>,
    // Lowest y and one past the highest y writes may reach.
    write_cap: Option<(i32, i32)>,
    // Ores that landed in complete chunks.
    landed: Vec<([i32; 3], u32)>,
}

impl<'a> Region<'a> {
    /// Builds a region over nine loaded chunks that stay as they are.
    pub fn live(cx: i32, cz: i32, sea_level: i32, chunks: [&'a Chunk; 9]) -> Region<'a> {
        let (min_y, height) = (chunks[0].min_y(), chunks[0].height());
        let chunks = chunks.map(|chunk| RChunk {
            changed: false,
            complete: false,
            post: Vec::new(),
            ticks: GenTicks::default(),
            states: Vec::new(),
            hm: [[min_y; 256]; 4],
            wg: [Vec::new(), Vec::new()],
            biomes: None,
            live: Some(Live {
                chunk,
                written: BTreeMap::new(),
            }),
        });
        Self::of(cx, cz, sea_level, [min_y, height], chunks.into())
    }

    /// Takes the blocks that differ from the loaded chunks.
    pub fn take_written(&mut self) -> Vec<([i32; 3], u32)> {
        let mut out = Vec::new();
        for (i, c) in self.chunks.iter_mut().enumerate() {
            let Some(live) = &mut c.live else { continue };
            let (x, z) = (self.cx - 1 + i as i32 % 3, self.cz - 1 + i as i32 / 3);
            for (cell, state) in std::mem::take(&mut live.written) {
                if live.before(cell) != state {
                    let (dx, dy, dz) = (cell & 15, cell >> 8, (cell >> 4) & 15);
                    let at = [
                        x * 16 + dx as i32,
                        self.min_y + dy as i32,
                        z * 16 + dz as i32,
                    ];
                    out.push((at, state));
                }
            }
        }
        out
    }

    /// Builds a region from the terrain of the nine chunks.
    pub fn new(
        cx: i32,
        cz: i32,
        sea_level: i32,
        terrain: Vec<(TerrainBlocks, Arc<ColumnBiomes>)>,
    ) -> Region<'a> {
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
                // Layers above the highest block hold only air.
                let air = block_states::ids().air.def;
                let top = states
                    .rchunks(256)
                    .position(|layer| layer.iter().any(|s| *s != air))
                    .map_or(0, |from_top| height - from_top as i32);
                // One layer at a time keeps the reads in order.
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
                    complete: false,
                    post: Vec::new(),
                    ticks: GenTicks::default(),
                    states,
                    hm,
                    wg,
                    biomes: Some(biomes),
                    live: None,
                }
            })
            .collect();
        Self::of(cx, cz, sea_level, [min_y, height], chunks)
    }

    fn of(
        cx: i32,
        cz: i32,
        sea_level: i32,
        [min_y, height]: [i32; 2],
        chunks: Vec<RChunk<'a>>,
    ) -> Region<'a> {
        Region {
            cx,
            cz,
            min_y,
            height,
            sea_level,
            gen_min_y: min_y,
            gen_depth: height,
            chunks,
            rand: Random::new(false, 0),
            seed: 0,
            dim: crate::generator::Dimension::Overworld,
            own: None,
            block_entities: Vec::new(),
            entities: Vec::new(),
            write_cap: None,
            landed: Vec::new(),
        }
    }

    /// Applies the limits to every later write.
    pub fn limit_writes(&mut self, limits: WriteLimits) {
        self.write_cap = limits.cap;
        for (c, complete) in self.chunks.iter_mut().zip(limits.complete) {
            c.complete = complete;
        }
    }

    /// True when the chunk of a column takes writes.
    pub fn takes_writes(&self, x: i32, z: i32) -> bool {
        self.slot(x, z).is_some_and(|s| !self.chunks[s].complete)
    }

    /// Takes the ores that landed in complete chunks.
    pub fn take_landed(&mut self) -> Vec<([i32; 3], u32)> {
        std::mem::take(&mut self.landed)
    }

    /// True when a write to y may happen.
    pub fn may_write(&self, y: i32) -> bool {
        self.write_cap.is_none_or(|(lo, hi)| (lo..hi).contains(&y))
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

    /// Block state at a position.
    #[inline]
    pub fn get(&self, p: Pos) -> u32 {
        if !self.in_height(p.y) {
            return block_states::ids().void_air.def;
        }
        match self.slot(p.x, p.z) {
            Some(s) => self.chunks[s].get(
                (((p.y - self.min_y) as usize * 16) + (p.z & 15) as usize) * 16
                    + (p.x & 15) as usize,
            ),
            None => block_states::ids().air.def,
        }
    }

    /// Writes a block state without touching heightmaps.
    pub fn set_raw(&mut self, p: Pos, state: u32) {
        let Some(s) = self.slot(p.x, p.z) else {
            return;
        };
        if !self.in_height(p.y) || !self.may_write(p.y) {
            return;
        }
        let idx =
            (((p.y - self.min_y) as usize * 16) + (p.z & 15) as usize) * 16 + (p.x & 15) as usize;
        if self.chunks[s].complete {
            self.landed.push(([p.x, p.y, p.z], state));
        }
        self.chunks[s].changed = true;
        self.chunks[s].put(idx, state);
    }

    /// Marks a position for post processing.
    pub fn mark(&mut self, p: Pos) {
        if let Some(s) = self.slot(p.x, p.z)
            && self.in_height(p.y)
            && !self.chunks[s].complete
        {
            self.chunks[s].post.push([p.x, p.y, p.z]);
        }
    }

    /// Schedules a tick for when the chunk is ready.
    pub fn schedule(&mut self, tick: GenTick) {
        let [x, _, z] = tick.pos;
        if let Some(s) = self.slot(x, z)
            && !self.chunks[s].complete
        {
            self.chunks[s].ticks.push(tick);
        }
    }

    /// Schedules a tick of the fluid at a position.
    pub fn schedule_fluid(&mut self, p: Pos) {
        if let Some(tick) = GenTick::fluid([p.x, p.y, p.z], self.get(p)) {
            self.schedule(tick);
        }
    }

    /// True when a tick waits already.
    pub fn is_scheduled(&self, tick: &GenTick) -> bool {
        self.slot(tick.pos[0], tick.pos[2])
            .is_some_and(|s| self.chunks[s].ticks.contains(tick))
    }

    /// Marks up to two blocks above a placed one until air.
    pub fn mark_above(&mut self, p: Pos) {
        for dy in 1..=2 {
            let q = Pos { y: p.y + dy, ..p };
            if self.is_air(q) {
                return;
            }
            self.mark(q);
        }
    }

    // Marks what a written state asks for.
    fn mark_written(&mut self, p: Pos, state: u32) {
        match post_process_kind(state) {
            1 => self.mark(p),
            2 => self.mark(Pos { y: p.y + 1, ..p }),
            _ => {}
        }
    }

    /// Writes a block state like a vanilla feature.
    pub fn set(&mut self, p: Pos, state: u32) -> bool {
        let ok = self.set_known_shape(p, state);
        if ok {
            self.mark_written(p, state);
        }
        ok
    }

    /// Sets a block and asks for no post processing.
    pub fn set_known_shape(&mut self, p: Pos, state: u32) -> bool {
        let Some(s) = self.slot(p.x, p.z) else {
            return false;
        };
        if !self.may_write(p.y) {
            return false;
        }
        if !self.in_height(p.y) {
            return true;
        }
        let (lx, lz) = ((p.x & 15) as usize, (p.z & 15) as usize);
        let idx = (((p.y - self.min_y) as usize * 16) + lz) * 16 + lx;
        let min_y = self.min_y;
        let flags = hm_flags();
        let ch = &mut self.chunks[s];
        // A complete chunk drops the write and still reports success.
        if ch.complete || !ch.put(idx, state) {
            return true;
        }
        ch.changed = true;
        if ch.live.is_some() {
            return true;
        }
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
        if let Some(live) = &self.chunks[s].live {
            return live.height_at(kind, col);
        }
        match kind {
            Hm::WorldSurfaceWg => self.chunks[s].wg[0][col],
            Hm::OceanFloorWg => self.chunks[s].wg[1][col],
            _ => self.chunks[s].hm[kind as usize][col],
        }
    }

    /// Biome id stored for a block.
    pub fn biome_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let s = self.slot(x, z).unwrap_or(4);
        let c = &self.chunks[s];
        match (&c.biomes, &c.live) {
            (Some(biomes), _) => biomes.get(x, y, z),
            (None, Some(l)) => l.chunk.biome((x & 15) as usize, y, (z & 15) as usize),
            (None, None) => 0,
        }
    }

    /// Distinct biome ids the palettes of the whole region list.
    pub fn biome_ids(&self) -> Vec<u32> {
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.chunks {
            match (&c.biomes, &c.live) {
                (Some(biomes), _) => seen.extend(biomes.distinct()),
                (None, Some(l)) => seen.extend(l.chunk.column_biomes().distinct()),
                (None, None) => {}
            }
        }
        seen.into_iter().collect()
    }

    /// Consumes the region and returns the states of the nine chunks with a flag for each that was written.
    pub fn into_parts(self) -> (Vec<Vec<u32>>, Vec<bool>) {
        let changed = self.chunks.iter().map(|c| c.changed).collect();
        (self.chunks.into_iter().map(|c| c.states).collect(), changed)
    }

    /// Takes the positions each of the nine chunks was marked at for post processing.
    pub fn take_post(&mut self) -> Vec<Vec<[i32; 3]>> {
        self.chunks
            .iter_mut()
            .map(|c| std::mem::take(&mut c.post))
            .collect()
    }

    /// Takes the ticks scheduled in each of the nine chunks.
    pub fn take_ticks(&mut self) -> Vec<Vec<GenTick>> {
        self.chunks
            .iter_mut()
            .map(|c| std::mem::take(&mut c.ticks).into_vec())
            .collect()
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

impl ShapeWorld for Region<'_> {
    fn block_at(&self, [x, y, z]: [i32; 3]) -> u32 {
        self.get(Pos { x, y, z })
    }
    fn reshape(&mut self, [x, y, z]: [i32; 3], state: u32) {
        self.set(Pos { x, y, z }, state);
    }
    fn schedule(&mut self, tick: GenTick) {
        Region::schedule(self, tick);
    }
    fn is_scheduled(&self, tick: &GenTick) -> bool {
        Region::is_scheduled(self, tick)
    }
    fn random_below(&mut self, bound: i32) -> i32 {
        self.rand.next_int_bound(bound)
    }
    fn dimension(&self) -> crate::generator::Dimension {
        self.dim
    }
}

impl RandomSource for Region<'_> {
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

impl Region<'_> {
    /// Sets the world seed, dimension and the region random.
    pub fn configure(&mut self, seed: i64, dim: crate::generator::Dimension, rand: Random) {
        self.seed = seed;
        self.dim = dim;
        self.rand = rand;
    }
}
