// Noise columns of a chunk with solid and air sentinels.

use crate::aquifer::Aquifer;
use crate::density::{DensityVolume, SamplerContext, SamplerRef};
use crate::feature::block_states::{ids, is_air};

/// Marks a solid noise cell that the material rules fill.
pub(crate) const SOLID: u32 = u32::MAX;
/// Marks an empty noise cell.
pub(crate) const AIR: u32 = 0;

const WAY_BELOW_MIN_Y: i32 = -32512;

/// Substances of one column from the noise.
pub(crate) struct NoiseColumn {
    min_y: i32,
    blocks: Vec<u32>,
    // Fluid cells the aquifer wants ticked once the chunk is ready.
    updates: Vec<bool>,
    top: i32,
    pub gradient_x: i32,
    pub gradient_z: i32,
}

impl NoiseColumn {
    /// A column without cells.
    pub fn empty(min_y: i32) -> Self {
        Self::new(min_y, 0)
    }

    fn new(min_y: i32, size_y: i32) -> Self {
        Self {
            min_y,
            blocks: vec![AIR; size_y.max(0) as usize],
            updates: vec![false; size_y.max(0) as usize],
            top: -1,
            gradient_x: 0,
            gradient_z: 0,
        }
    }

    /// A column of fixed layers from the bottom up.
    pub fn of_layers(min_y: i32, layers: &[u32]) -> Self {
        let mut column = Self::new(min_y, layers.len() as i32);
        for (i, &state) in (0..).zip(layers) {
            if is_air(state) {
                continue;
            }
            if ids().water.is(state) || ids().lava.is(state) {
                column.blocks[i as usize] = state;
                column.top = i;
            } else {
                column.set_solid(min_y + i);
            }
        }
        column
    }

    /// Lowest block y.
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// Block y of an index.
    pub fn block_y(&self, index: i32) -> i32 {
        index + self.min_y
    }

    /// Substance at an index.
    pub fn at_index(&self, index: i32) -> u32 {
        self.blocks[index as usize]
    }

    /// Highest index that may hold anything.
    pub fn top_index(&self) -> i32 {
        self.top
    }

    /// Block y of the highest index that may hold anything.
    pub fn top_block_y(&self) -> i32 {
        self.min_y + self.top
    }

    /// Highest block y of the column.
    pub fn max_block_y(&self) -> i32 {
        self.min_y + self.blocks.len() as i32 - 1
    }

    /// Substance at a block y.
    pub fn block(&self, y: i32) -> u32 {
        let i = y - self.min_y;
        if i >= 0 && (i as usize) < self.blocks.len() {
            self.blocks[i as usize]
        } else {
            AIR
        }
    }

    /// True when the fluid at an index should tick once the chunk is ready.
    pub fn fluid_update(&self, index: i32) -> bool {
        self.updates[index as usize]
    }

    /// True for a solid cell.
    pub fn is_solid(&self, y: i32) -> bool {
        self.block(y) == SOLID
    }

    /// True for an empty cell.
    pub fn is_empty(&self, y: i32) -> bool {
        self.block(y) == AIR
    }

    /// Marks a cell solid.
    pub fn set_solid(&mut self, y: i32) {
        let i = y - self.min_y;
        self.blocks[i as usize] = SOLID;
        self.top = self.top.max(i);
    }

    /// Index above the first non solid cell under an index.
    pub fn ceiling_below(&self, index: i32) -> i32 {
        (0..index)
            .rev()
            .find(|&i| self.blocks[i as usize] != SOLID)
            .map_or(WAY_BELOW_MIN_Y, |i| i + 1)
    }

    /// Highest solid block y.
    pub fn top_solid_y(&self) -> i32 {
        (0..=self.top)
            .rev()
            .find(|&i| self.blocks[i as usize] == SOLID)
            .map_or(self.min_y - 1, |i| self.min_y + i)
    }
}

// Where the substances of the columns come from.
enum Source {
    Density(Vec<f32>),
    // Substances already resolved by y.
    States(Vec<u32>, Vec<bool>),
}

/// Final density and aquifer of a chunk volume with the highest filled cell of each column.
pub(crate) struct NoiseChunk {
    pub volume: DensityVolume,
    source: Source,
    pub aquifer: Aquifer,
    max_ys: Vec<i32>,
    pub column: NoiseColumn,
}

impl NoiseChunk {
    /// Samples the final density over the volume and finds each column top.
    pub fn new(
        ctx: &mut SamplerContext,
        volume: DensityVolume,
        mut aquifer: Aquifer,
        final_density: &SamplerRef,
    ) -> Self {
        let mut density = ctx.acquire(volume.size());
        final_density.sample_volume(ctx, &mut density, &volume);
        let mut max_ys = vec![-1; (volume.size_x * volume.size_z) as usize];
        for z in 0..volume.size_z {
            for x in 0..volume.size_x {
                let (bx, bz) = (volume.block_x(x), volume.block_z(z));
                let top = (0..volume.size_y).rev().find(|&y| {
                    let d = density[volume.index(x, y, z)] as f64;
                    aquifer.compute_substance(ctx, bx, volume.block_y(y), bz, d) != Some(AIR)
                });
                max_ys[(x + z * volume.size_x) as usize] = top.unwrap_or(-1);
            }
        }
        Self {
            column: NoiseColumn::new(volume.min_y, volume.size_y),
            volume,
            source: Source::Density(density),
            aquifer,
            max_ys,
        }
    }

    /// Columns from resolved substances over a unit volume sixteen wide.
    pub fn from_states(
        volume: DensityVolume,
        aquifer: Aquifer,
        states: Vec<u32>,
        updates: Vec<bool>,
    ) -> Self {
        let mut max_ys = vec![-1; (volume.size_x * volume.size_z) as usize];
        for z in 0..volume.size_z {
            for x in 0..volume.size_x {
                let top = (0..volume.size_y)
                    .rev()
                    .find(|&y| states[((y * 16 + z) * 16 + x) as usize] != AIR);
                max_ys[(x + z * volume.size_x) as usize] = top.unwrap_or(-1);
            }
        }
        Self {
            column: NoiseColumn::new(volume.min_y, volume.size_y),
            volume,
            source: Source::States(states, updates),
            aquifer,
            max_ys,
        }
    }

    fn max_y(&self, x: i32, z: i32) -> i32 {
        self.max_ys[(x + z * self.volume.size_x) as usize]
    }

    /// Fills the shared column with the substances of one volume column.
    pub fn prepare_column(&mut self, ctx: &mut SamplerContext, x: i32, z: i32) {
        let v = self.volume;
        let max = self.max_y(x, z);
        let gx = self.max_y((x + 1).min(v.size_x - 1), z) - self.max_y((x - 1).max(0), z);
        let gz = self.max_y(x, (z + 1).min(v.size_z - 1)) - self.max_y(x, (z - 1).max(0));
        let col = &mut self.column;
        col.blocks.fill(AIR);
        col.updates.fill(false);
        col.top = max;
        col.gradient_x = gx;
        col.gradient_z = gz;
        let (bx, bz) = (v.block_x(x), v.block_z(z));
        match &self.source {
            Source::Density(density) => {
                for y in 0..=max {
                    let d = density[v.index(x, y, z)] as f64;
                    let b = self
                        .aquifer
                        .compute_substance(ctx, bx, v.block_y(y), bz, d)
                        .unwrap_or(SOLID);
                    col.blocks[y as usize] = b;
                    col.updates[y as usize] =
                        b != SOLID && b != AIR && self.aquifer.should_schedule_fluid_update();
                }
            }
            Source::States(states, updates) => {
                for y in 0..=max {
                    let i = ((y * 16 + z) * 16 + x) as usize;
                    col.blocks[y as usize] = states[i];
                    col.updates[y as usize] = updates.get(i).copied().unwrap_or(false);
                }
            }
        }
    }

    /// The volume up to the highest filled cell.
    pub fn volume_with_blocks(&self) -> DensityVolume {
        let v = self.volume;
        let max = self.max_ys.iter().copied().max().unwrap_or(-1);
        let max_block = v.block_y(max);
        DensityVolume::unit(
            v.size_x,
            (max_block - v.min_y + 1).max(1),
            v.size_z,
            v.min_x,
            v.min_y,
            v.min_z,
        )
    }

    /// Returns the density buffer to the context.
    pub fn release(self, ctx: &mut SamplerContext) -> Aquifer {
        if let Source::Density(d) = self.source {
            ctx.release(d);
        }
        self.aquifer
    }

    /// Returns the buffers and keeps the last prepared column.
    pub fn release_column(self, ctx: &mut SamplerContext) -> NoiseColumn {
        if let Source::Density(d) = self.source {
            ctx.release(d);
        }
        self.column
    }
}
