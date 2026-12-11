use super::{GRADIENT, GradientBase, RandomSourceDyn};
use crate::math::floor_i32;
use crate::random::RandomSource;

const SQRT_3: f64 = 1.7320508075688772;
const F2: f64 = 0.5 * (SQRT_3 - 1.0);
const G2: f64 = (3.0 - SQRT_3) / 6.0;

#[derive(Debug, Clone)]
pub struct SimplexNoise {
    base: GradientBase,
}

fn dot(index: usize, x: f64, y: f64, z: f64) -> f64 {
    let g = GRADIENT[index];
    g[0] as f64 * x + g[1] as f64 * y + g[2] as f64 * z
}

fn corner(index: usize, x: f64, y: f64, z: f64, base: f64) -> f64 {
    let mut t0 = base - x * x - y * y - z * z;
    if t0 < 0.0 {
        0.0
    } else {
        t0 *= t0;
        t0 * t0 * dot(index, x, y, z)
    }
}

impl SimplexNoise {
    /// With the random noise offset.
    pub fn new<R: RandomSource>(random: &mut R) -> Self {
        Self::with_offset(random, false)
    }

    /// Optionally discards the noise offset.
    pub fn with_offset<R: RandomSource>(random: &mut R, discard_offset: bool) -> Self {
        let scale = if discard_offset { 0.0 } else { 256.0 };
        Self {
            base: GradientBase::new(random as &mut dyn RandomSourceDyn, scale),
        }
    }

    fn perm(&self, x: i32) -> i32 {
        self.base.permute(x)
    }

    /// Two dimensional value.
    pub fn get2(&self, xin: f64, yin: f64) -> f32 {
        let xin = xin + self.base.off_x;
        let yin = yin + self.base.off_y;
        let s = (xin + yin) * F2;
        let i = floor_i32(xin + s);
        let j = floor_i32(yin + s);
        let t = (i.wrapping_add(j)) as f64 * G2;
        let x0 = xin - (i as f64 - t);
        let y0 = yin - (j as f64 - t);
        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let x1 = x0 - i1 as f64 + G2;
        let y1 = y0 - j1 as f64 + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let y2 = y0 - 1.0 + 2.0 * G2;
        let ii = i & 0xFF;
        let jj = j & 0xFF;
        let gi0 = (self.perm(ii + self.perm(jj)) % 12) as usize;
        let gi1 = (self.perm(ii + i1 + self.perm(jj + j1)) % 12) as usize;
        let gi2 = (self.perm(ii + 1 + self.perm(jj + 1)) % 12) as usize;
        let n0 = corner(gi0, x0, y0, 0.0, 0.5);
        let n1 = corner(gi1, x1, y1, 0.0, 0.5);
        let n2 = corner(gi2, x2, y2, 0.0, 0.5);
        (70.0 * (n0 + n1 + n2)) as f32
    }

    /// Three dimensional value.
    pub fn get3(&self, xin: f64, yin: f64, zin: f64) -> f32 {
        let xin = xin + self.base.off_x;
        let yin = yin + self.base.off_y;
        let zin = zin + self.base.off_z;
        let s = (xin + yin + zin) * 0.3333333333333333;
        let i = floor_i32(xin + s);
        let j = floor_i32(yin + s);
        let k = floor_i32(zin + s);
        let t = (i.wrapping_add(j).wrapping_add(k)) as f64 * 0.16666666666666666;
        let x0 = xin - (i as f64 - t);
        let y0 = yin - (j as f64 - t);
        let z0 = zin - (k as f64 - t);
        let (i1, j1, k1, i2, j2, k2);
        if x0 >= y0 {
            if y0 >= z0 {
                (i1, j1, k1, i2, j2, k2) = (1, 0, 0, 1, 1, 0);
            } else if x0 >= z0 {
                (i1, j1, k1, i2, j2, k2) = (1, 0, 0, 1, 0, 1);
            } else {
                (i1, j1, k1, i2, j2, k2) = (0, 0, 1, 1, 0, 1);
            }
        } else if y0 < z0 {
            (i1, j1, k1, i2, j2, k2) = (0, 0, 1, 0, 1, 1);
        } else if x0 < z0 {
            (i1, j1, k1, i2, j2, k2) = (0, 1, 0, 0, 1, 1);
        } else {
            (i1, j1, k1, i2, j2, k2) = (0, 1, 0, 1, 1, 0);
        }
        let x1 = x0 - i1 as f64 + 0.16666666666666666;
        let y1 = y0 - j1 as f64 + 0.16666666666666666;
        let z1 = z0 - k1 as f64 + 0.16666666666666666;
        let x2 = x0 - i2 as f64 + 0.3333333333333333;
        let y2 = y0 - j2 as f64 + 0.3333333333333333;
        let z2 = z0 - k2 as f64 + 0.3333333333333333;
        let x3 = x0 - 1.0 + 0.5;
        let y3 = y0 - 1.0 + 0.5;
        let z3 = z0 - 1.0 + 0.5;
        let ii = i & 0xFF;
        let jj = j & 0xFF;
        let kk = k & 0xFF;
        let p = |v: i32| self.perm(v);
        let gi0 = (p(ii + p(jj + p(kk))) % 12) as usize;
        let gi1 = (p(ii + i1 + p(jj + j1 + p(kk + k1))) % 12) as usize;
        let gi2 = (p(ii + i2 + p(jj + j2 + p(kk + k2))) % 12) as usize;
        let gi3 = (p(ii + 1 + p(jj + 1 + p(kk + 1))) % 12) as usize;
        let n0 = corner(gi0, x0, y0, z0, 0.6);
        let n1 = corner(gi1, x1, y1, z1, 0.6);
        let n2 = corner(gi2, x2, y2, z2, 0.6);
        let n3 = corner(gi3, x3, y3, z3, 0.6);
        (32.0 * (n0 + n1 + n2 + n3)) as f32
    }
}
