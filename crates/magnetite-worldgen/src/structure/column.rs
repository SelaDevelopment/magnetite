// Raw noise columns used by structure placement.

use crate::aquifer::{Aquifer, GlobalFluid};
use crate::density::{DensityVolume, SamplerContext};
use crate::generator::WorldGenerator;

/// Block states of one column from the noise stage.
pub struct Column {
    /// Lowest y of the column.
    pub min_y: i32,
    /// Default block of the dimension.
    pub default_block: u32,
    states: Vec<u32>,
}

impl Column {
    /// State at a y, air outside the column.
    pub fn block(&self, y: i32) -> u32 {
        let i = y - self.min_y;
        if i < 0 || i as usize >= self.states.len() {
            0
        } else {
            self.states[i as usize]
        }
    }
}

/// Computes the raw column at a position.
pub fn column(g: &WorldGenerator, x: i32, z: i32) -> Column {
    let state = g.random_state();
    let s = state.settings();
    let water = magnetite_data::blocks::default_state("minecraft:water").unwrap_or(0);
    let lava = magnetite_data::blocks::default_state("minecraft:lava").unwrap_or(0);
    let volume = DensityVolume::unit(1, s.height, 1, x, s.min_y, z);
    let mut ctx = SamplerContext::with_caches();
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
    let mut states = vec![0u32; s.height as usize];
    for y in (0..volume.size_y).rev() {
        let by = volume.block_y(y);
        let d = density[volume.index(0, y, 0)];
        let st = aquifer
            .compute_substance(&mut ctx, x, by, z, d as f64)
            .unwrap_or(s.default_block);
        states[y as usize] = st;
    }
    Column {
        min_y: s.min_y,
        default_block: s.default_block,
        states,
    }
}
