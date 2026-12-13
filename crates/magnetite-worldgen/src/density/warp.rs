// The domain warp density function, which samples its input at offset positions.

use super::DensityVolume;
use super::sampler::{Sampler, SamplerContext, SamplerRef};

/// Warp by constant whole block offsets.
pub(crate) struct ConstWarpSampler {
    pub input: SamplerRef,
    pub offset: [i32; 3],
}

impl Sampler for ConstWarpSampler {
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        let shifted = DensityVolume::new(
            v.size_x,
            v.size_y,
            v.size_z,
            v.min_x.wrapping_add(self.offset[0]),
            v.min_y.wrapping_add(self.offset[1]),
            v.min_z.wrapping_add(self.offset[2]),
            v.step_x,
            v.step_y,
            v.step_z,
        );
        self.input.sample_volume(ctx, out, &shifted);
    }

    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        self.input.sample_value(
            ctx,
            x.wrapping_add(self.offset[0]),
            y.wrapping_add(self.offset[1]),
            z.wrapping_add(self.offset[2]),
        )
    }
}

/// Warp by sampled offsets, where a flat input ignores y.
pub(crate) struct WarpSampler {
    pub input: SamplerRef,
    pub offset_x: SamplerRef,
    pub offset_y: Option<SamplerRef>,
    pub offset_z: SamplerRef,
}

// Whether reading the warped box as one volume would cost more than sampling every point.
fn sample_naively(v: &DensityVolume, min: [i32; 3], max: [i32; 3]) -> bool {
    let size = |i: usize| max[i] as i64 - min[i] as i64 + 1;
    match size(0)
        .checked_mul(size(1))
        .and_then(|a| a.checked_mul(size(2)))
    {
        Some(count) => count > i32::MAX as i64 || count > v.size() as i64 * 16,
        None => false,
    }
}

impl Sampler for WarpSampler {
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        let n = v.size();
        let mut coords = vec![[0i32; 3]; n];
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        let mut note = |axis: usize, i: usize, c: i32, min: &mut [i32; 3], max: &mut [i32; 3]| {
            coords[i][axis] = c;
            min[axis] = min[axis].min(c);
            max[axis] = max[axis].max(c);
        };
        self.offset_x.sample_volume(ctx, out, v);
        for x in 0..v.size_x {
            for z in 0..v.size_z {
                for y in 0..v.size_y {
                    let i = v.index(x, y, z);
                    note(
                        0,
                        i,
                        v.block_x(x).wrapping_add(out[i] as i32),
                        &mut min,
                        &mut max,
                    );
                }
            }
        }
        match &self.offset_y {
            Some(oy) => {
                oy.sample_volume(ctx, out, v);
                for x in 0..v.size_x {
                    for z in 0..v.size_z {
                        for y in 0..v.size_y {
                            let i = v.index(x, y, z);
                            note(
                                1,
                                i,
                                v.block_y(y).wrapping_add(out[i] as i32),
                                &mut min,
                                &mut max,
                            );
                        }
                    }
                }
            }
            None => {
                min[1] = 0;
                max[1] = 0;
            }
        }
        self.offset_z.sample_volume(ctx, out, v);
        for x in 0..v.size_x {
            for z in 0..v.size_z {
                for y in 0..v.size_y {
                    let i = v.index(x, y, z);
                    note(
                        2,
                        i,
                        v.block_z(z).wrapping_add(out[i] as i32),
                        &mut min,
                        &mut max,
                    );
                }
            }
        }
        if sample_naively(v, min, max) {
            for (o, c) in out.iter_mut().zip(&coords) {
                *o = self.input.sample_value(ctx, c[0], c[1], c[2]);
            }
            return;
        }
        let iv = DensityVolume::unit(
            max[0] - min[0] + 1,
            max[1] - min[1] + 1,
            max[2] - min[2] + 1,
            min[0],
            min[1],
            min[2],
        );
        let mut ib = ctx.acquire(iv.size());
        self.input.sample_volume(ctx, &mut ib, &iv);
        for (o, c) in out.iter_mut().zip(&coords) {
            *o = ib[iv.index(c[0] - min[0], c[1] - min[1], c[2] - min[2])];
        }
        ctx.release(ib);
    }

    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let ox = self.offset_x.sample_value(ctx, x, y, z) as i32;
        let wy = match &self.offset_y {
            Some(s) => y.wrapping_add(s.sample_value(ctx, x, y, z) as i32),
            None => 0,
        };
        let oz = self.offset_z.sample_value(ctx, x, y, z) as i32;
        self.input
            .sample_value(ctx, x.wrapping_add(ox), wy, z.wrapping_add(oz))
    }
}
