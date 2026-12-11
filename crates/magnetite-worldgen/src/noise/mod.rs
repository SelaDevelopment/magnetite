mod normal;
mod perlin;
mod simplex;
mod stack;

pub use normal::{NormalNoise, Normalization, create_for_legacy_nether_biome, create_parity};
pub use perlin::PerlinNoise;
pub use simplex::SimplexNoise;
pub use stack::{NoiseStack, blended_fbm_set, create_fbm};

use crate::density::DensityVolume;
use crate::random::RandomSource;

pub(crate) const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
    [1, 1, 0],
    [0, -1, 1],
    [-1, 1, 0],
    [0, -1, -1],
];

const HALF_ROUND_OFF: f64 = 16777215.999999998;

/// A noise source that can be sampled singly or over a volume.
pub trait Noise: Send + Sync {
    /// Value at a point.
    fn get(&self, x: f64, y: f64, z: f64) -> f32;

    /// Adds scaled samples of a volume to a buffer.
    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        let mut index = 0;
        for iz in 0..volume.size_z {
            let z = volume.block_z(iz) as f64 * xz_scale;
            for ix in 0..volume.size_x {
                let x = volume.block_x(ix) as f64 * xz_scale;
                for iy in 0..volume.size_y {
                    let y = volume.block_y(iy) as f64 * y_scale;
                    buffer[index] += amplitude * self.get(x, y, z);
                    index += 1;
                }
            }
        }
    }
}

// Shared permutation table and offsets of gradient noises.
#[derive(Debug, Clone)]
pub(crate) struct GradientBase {
    pub perms: [u8; 256],
    pub off_x: f64,
    pub off_y: f64,
    pub off_z: f64,
}

impl GradientBase {
    pub fn new(random: &mut dyn RandomSourceDyn, offset_scale: f64) -> Self {
        let off_x = random.next_double_dyn() * offset_scale;
        let off_y = random.next_double_dyn() * offset_scale;
        let off_z = random.next_double_dyn() * offset_scale;
        let mut perms = [0u8; 256];
        for (i, p) in perms.iter_mut().enumerate() {
            *p = i as u8;
        }
        for i in 0..256 {
            let offset = random.next_int_bound_dyn(256 - i as i32) as usize;
            perms.swap(i, offset + i);
        }
        Self {
            perms,
            off_x,
            off_y,
            off_z,
        }
    }

    pub fn permute(&self, x: i32) -> i32 {
        self.perms[(x & 0xFF) as usize] as i32
    }

    pub fn grad_index(&self, x: i32) -> usize {
        (self.permute(x) & 15) as usize
    }
}

// Object safe view of the random source methods noise creation needs.
pub(crate) trait RandomSourceDyn {
    fn next_double_dyn(&mut self) -> f64;
    fn next_int_bound_dyn(&mut self, bound: i32) -> i32;
}

impl<T: RandomSource> RandomSourceDyn for T {
    fn next_double_dyn(&mut self) -> f64 {
        self.next_double()
    }

    fn next_int_bound_dyn(&mut self, bound: i32) -> i32 {
        self.next_int_bound(bound)
    }
}

pub(crate) fn wrap(x: f64) -> f64 {
    if (-HALF_ROUND_OFF..HALF_ROUND_OFF).contains(&x) {
        x
    } else {
        x - (x / 3.3554432E7 + 0.5).floor() * 3.3554432E7
    }
}
