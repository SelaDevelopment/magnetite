use crate::math::{floor_div, floor_mod};

/// A regular grid of block positions sampled together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DensityVolume {
    /// Samples along x.
    pub size_x: i32,
    /// Samples along y.
    pub size_y: i32,
    /// Samples along z.
    pub size_z: i32,
    /// First block x.
    pub min_x: i32,
    /// First block y.
    pub min_y: i32,
    /// First block z.
    pub min_z: i32,
    /// Block step along x.
    pub step_x: i32,
    /// Block step along y.
    pub step_y: i32,
    /// Block step along z.
    pub step_z: i32,
}

impl DensityVolume {
    /// Volume with explicit steps.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        size_x: i32,
        size_y: i32,
        size_z: i32,
        min_x: i32,
        min_y: i32,
        min_z: i32,
        step_x: i32,
        step_y: i32,
        step_z: i32,
    ) -> Self {
        assert!(
            size_x > 0 && size_y > 0 && size_z > 0,
            "size must be positive"
        );
        assert!(
            step_x > 0 && step_y > 0 && step_z > 0,
            "step must be positive"
        );
        Self {
            size_x,
            size_y,
            size_z,
            min_x,
            min_y,
            min_z,
            step_x,
            step_y,
            step_z,
        }
    }

    /// Volume with one block steps.
    pub fn unit(size_x: i32, size_y: i32, size_z: i32, min_x: i32, min_y: i32, min_z: i32) -> Self {
        Self::new(size_x, size_y, size_z, min_x, min_y, min_z, 1, 1, 1)
    }

    /// Index of a sample, y varies fastest and x slowest.
    pub fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (y + (z + x * self.size_z) * self.size_y) as usize
    }

    /// Distance between neighbouring x samples in a buffer.
    pub fn stride_x(&self) -> usize {
        (self.size_z * self.size_y) as usize
    }

    /// Distance between neighbouring z samples in a buffer.
    pub fn stride_z(&self) -> usize {
        self.size_y as usize
    }

    /// Whether every sample lies on a grid with these steps.
    pub fn fits_on_grid(&self, step_x: i32, step_y: i32, step_z: i32) -> bool {
        (self.size_x == 1 || self.step_x % step_x == 0)
            && (self.size_y == 1 || self.step_y % step_y == 0)
            && (self.size_z == 1 || self.step_z % step_z == 0)
            && floor_mod(self.min_x, step_x) == 0
            && floor_mod(self.min_y, step_y) == 0
            && floor_mod(self.min_z, step_z) == 0
    }

    /// Block x of a sample.
    pub fn block_x(&self, x: i32) -> i32 {
        self.min_x + x * self.step_x
    }

    /// Block y of a sample.
    pub fn block_y(&self, y: i32) -> i32 {
        self.min_y + y * self.step_y
    }

    /// Block z of a sample.
    pub fn block_z(&self, z: i32) -> i32 {
        self.min_z + z * self.step_z
    }

    /// Block x of the last sample.
    pub fn max_block_x(&self) -> i32 {
        self.block_x(self.size_x - 1)
    }

    /// Block y of the last sample.
    pub fn max_block_y(&self) -> i32 {
        self.block_y(self.size_y - 1)
    }

    /// Block z of the last sample.
    pub fn max_block_z(&self) -> i32 {
        self.block_z(self.size_z - 1)
    }

    /// Number of samples.
    pub fn size(&self) -> usize {
        (self.size_x * self.size_y * self.size_z) as usize
    }

    fn contains_relative(&self, rx: i32, ry: i32, rz: i32) -> bool {
        rx >= 0
            && ry >= 0
            && rz >= 0
            && rx < self.size_x * self.step_x
            && ry < self.size_y * self.step_y
            && rz < self.size_z * self.step_z
            && floor_mod(rx, self.step_x) == 0
            && floor_mod(ry, self.step_y) == 0
            && floor_mod(rz, self.step_z) == 0
    }

    /// Index of a block position or none when it is not a sample.
    pub fn index_of_block(&self, bx: i32, by: i32, bz: i32) -> Option<usize> {
        let rx = bx.wrapping_sub(self.min_x);
        let ry = by.wrapping_sub(self.min_y);
        let rz = bz.wrapping_sub(self.min_z);
        if self.step_x == 1 && self.step_y == 1 && self.step_z == 1 {
            if rx >= 0
                && ry >= 0
                && rz >= 0
                && rx < self.size_x
                && ry < self.size_y
                && rz < self.size_z
            {
                return Some(self.index(rx, ry, rz));
            }
        } else if self.contains_relative(rx, ry, rz) {
            return Some(self.index(
                floor_div(rx, self.step_x),
                floor_div(ry, self.step_y),
                floor_div(rz, self.step_z),
            ));
        }
        None
    }
}
