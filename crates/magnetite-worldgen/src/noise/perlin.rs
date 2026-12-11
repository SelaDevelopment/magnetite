use super::{GRADIENT, GradientBase, Noise, RandomSourceDyn, wrap};
use crate::density::DensityVolume;
use crate::math::{floor_i32, lerp3, smoothstep};

/// One octave of improved gradient noise, optionally with the legacy smear.
#[derive(Debug, Clone)]
pub struct PerlinNoise {
    base: GradientBase,
    fudge_y_scale: Option<f64>,
}

fn dot_f32(g: usize, x: f32, y: f32, z: f32) -> f32 {
    let gr = GRADIENT[g];
    gr[0] as f32 * x + gr[1] as f32 * y + gr[2] as f32 * z
}

fn dot_xz(g: usize, x: f32, z: f32) -> f32 {
    let gr = GRADIENT[g];
    gr[0] as f32 * x + gr[2] as f32 * z
}

impl PerlinNoise {
    /// Reads offsets and permutation from the random source.
    pub fn new<R: crate::random::RandomSource>(random: &mut R) -> Self {
        Self {
            base: GradientBase::new(random as &mut dyn RandomSourceDyn, 256.0),
            fudge_y_scale: None,
        }
    }

    /// Octave with the y smear used by the blended terrain noise.
    pub fn new_smeared<R: crate::random::RandomSource>(random: &mut R, fudge_y_scale: f64) -> Self {
        Self {
            base: GradientBase::new(random as &mut dyn RandomSourceDyn, 256.0),
            fudge_y_scale: Some(fudge_y_scale),
        }
    }

    fn compute_fudge_y(&self, scale: f64, original_y: f64, relative_y: f64) -> f64 {
        let limit = if original_y >= 0.0 && original_y < relative_y {
            original_y
        } else {
            relative_y
        };
        floor_i32(limit / scale + 1.0000000116860974E-7) as f64 * scale
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_and_lerp(
        &self,
        x: i32,
        y: i32,
        z: i32,
        rx: f32,
        ry: f32,
        rz: f32,
        original_ry: f32,
    ) -> f32 {
        let b = &self.base;
        let x0 = b.permute(x);
        let x1 = b.permute(x.wrapping_add(1));
        let xy00 = b.permute(x0.wrapping_add(y));
        let xy01 = b.permute(x0.wrapping_add(y).wrapping_add(1));
        let xy10 = b.permute(x1.wrapping_add(y));
        let xy11 = b.permute(x1.wrapping_add(y).wrapping_add(1));
        let g = |h: i32| (b.permute(h) & 15) as usize;
        let d000 = dot_f32(g(xy00.wrapping_add(z)), rx, ry, rz);
        let d100 = dot_f32(g(xy10.wrapping_add(z)), rx - 1.0, ry, rz);
        let d010 = dot_f32(g(xy01.wrapping_add(z)), rx, ry - 1.0, rz);
        let d110 = dot_f32(g(xy11.wrapping_add(z)), rx - 1.0, ry - 1.0, rz);
        let d001 = dot_f32(g(xy00.wrapping_add(z).wrapping_add(1)), rx, ry, rz - 1.0);
        let d101 = dot_f32(
            g(xy10.wrapping_add(z).wrapping_add(1)),
            rx - 1.0,
            ry,
            rz - 1.0,
        );
        let d011 = dot_f32(
            g(xy01.wrapping_add(z).wrapping_add(1)),
            rx,
            ry - 1.0,
            rz - 1.0,
        );
        let d111 = dot_f32(
            g(xy11.wrapping_add(z).wrapping_add(1)),
            rx - 1.0,
            ry - 1.0,
            rz - 1.0,
        );
        let xa = smoothstep(rx);
        let ya = smoothstep(original_ry);
        let za = smoothstep(rz);
        lerp3(xa, ya, za, d000, d100, d010, d110, d001, d101, d011, d111)
    }
}

impl Noise for PerlinNoise {
    fn get(&self, ux: f64, uy: f64, uz: f64) -> f32 {
        let b = &self.base;
        let x = wrap(ux) + b.off_x;
        let y = wrap(uy) + b.off_y;
        let z = wrap(uz) + b.off_z;
        let fx = floor_i32(x);
        let fy = floor_i32(y);
        let fz = floor_i32(z);
        let rx = (x - fx as f64) as f32;
        match self.fudge_y_scale {
            None => {
                let ry = (y - fy as f64) as f32;
                let rz = (z - fz as f64) as f32;
                self.sample_and_lerp(fx, fy, fz, rx, ry, rz, ry)
            }
            Some(scale) => {
                let rel_y = y - fy as f64;
                let rz = (z - fz as f64) as f32;
                let fudged = (rel_y - self.compute_fudge_y(scale, uy, rel_y)) as f32;
                self.sample_and_lerp(fx, fy, fz, rx, fudged, rz, rel_y as f32)
            }
        }
    }

    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        let b = &self.base;
        // The y terms are the same in every column, so they are worked out once.
        let ys: Vec<YTerm> = (0..volume.size_y)
            .map(|iy| {
                let original_y = volume.block_y(iy) as f64 * y_scale;
                let y = wrap(original_y) + b.off_y;
                let floor_y = floor_i32(y);
                let rel_y = y - floor_y as f64;
                let ry = rel_y as f32;
                let ry_used = match self.fudge_y_scale {
                    None => ry,
                    Some(scale) => (rel_y - self.compute_fudge_y(scale, original_y, rel_y)) as f32,
                };
                YTerm {
                    floor_y,
                    ay: smoothstep(ry),
                    ry_used,
                    ry_used_down: ry_used - 1.0,
                }
            })
            .collect();
        let mut d_xz = [0.0f32; 8];
        let mut g_y = [0.0f32; 8];
        let mut index = 0usize;
        for iz in 0..volume.size_z {
            let z = wrap(volume.block_z(iz) as f64 * xz_scale) + b.off_z;
            let floor_z = floor_i32(z);
            let rz = (z - floor_z as f64) as f32;
            let az = smoothstep(rz);
            for ix in 0..volume.size_x {
                let x = wrap(volume.block_x(ix) as f64 * xz_scale) + b.off_x;
                let floor_x = floor_i32(x);
                let rx = (x - floor_x as f64) as f32;
                let x0 = b.permute(floor_x);
                let x1 = b.permute(floor_x.wrapping_add(1));
                let ax = smoothstep(rx);
                let mut last_floor_y = i32::MIN;
                for t in &ys {
                    if last_floor_y != t.floor_y {
                        let floor_y = t.floor_y;
                        let xy00 = b.permute(x0.wrapping_add(floor_y));
                        let xy01 = b.permute(x0.wrapping_add(floor_y).wrapping_add(1));
                        let xy10 = b.permute(x1.wrapping_add(floor_y));
                        let xy11 = b.permute(x1.wrapping_add(floor_y).wrapping_add(1));
                        let corners = [
                            (xy00, 0i32, rx, rz),
                            (xy10, 0, rx - 1.0, rz),
                            (xy01, 0, rx, rz),
                            (xy11, 0, rx - 1.0, rz),
                            (xy00, 1, rx, rz - 1.0),
                            (xy10, 1, rx - 1.0, rz - 1.0),
                            (xy01, 1, rx, rz - 1.0),
                            (xy11, 1, rx - 1.0, rz - 1.0),
                        ];
                        for (i, (xy, dz, cx, cz)) in corners.iter().enumerate() {
                            let gi = b.grad_index(xy.wrapping_add(floor_z).wrapping_add(*dz));
                            d_xz[i] = dot_xz(gi, *cx, *cz);
                            g_y[i] = GRADIENT[gi][1] as f32;
                        }
                        last_floor_y = floor_y;
                    }
                    let v = lerp3(
                        ax,
                        t.ay,
                        az,
                        d_xz[0] + g_y[0] * t.ry_used,
                        d_xz[1] + g_y[1] * t.ry_used,
                        d_xz[2] + g_y[2] * t.ry_used_down,
                        d_xz[3] + g_y[3] * t.ry_used_down,
                        d_xz[4] + g_y[4] * t.ry_used,
                        d_xz[5] + g_y[5] * t.ry_used,
                        d_xz[6] + g_y[6] * t.ry_used_down,
                        d_xz[7] + g_y[7] * t.ry_used_down,
                    );
                    buffer[index] += amplitude * v;
                    index += 1;
                }
            }
        }
    }
}

struct YTerm {
    floor_y: i32,
    ay: f32,
    ry_used: f32,
    ry_used_down: f32,
}
