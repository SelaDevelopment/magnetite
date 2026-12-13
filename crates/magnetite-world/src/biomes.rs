// Block biomes of a chunk column and the vanilla upscale from noise biomes.

use crate::palette::{Kind, PalettedContainer};

/// Index of a block in a section biome container from local coordinates.
pub fn biome_index(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

/// Block biomes of a chunk column, one container per section from the lowest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnBiomes {
    /// Lowest block y.
    pub min_y: i32,
    /// Biome containers by section.
    pub sections: Vec<PalettedContainer>,
}

impl ColumnBiomes {
    /// One biome everywhere.
    pub fn uniform(min_y: i32, height: i32, biome: u32) -> Self {
        Self {
            min_y,
            sections: (0..height >> 4)
                .map(|_| PalettedContainer::single(Kind::Biomes, biome))
                .collect(),
        }
    }

    /// Height in blocks.
    pub fn height(&self) -> i32 {
        self.sections.len() as i32 * 16
    }

    /// Biome at a block, y clamped to the column and x and z wrapped like a vanilla chunk.
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        if self.sections.is_empty() {
            return 0;
        }
        let y = y.clamp(self.min_y, self.min_y + self.height() - 1) - self.min_y;
        self.sections[(y >> 4) as usize].get(biome_index(
            (x & 15) as usize,
            (y & 15) as usize,
            (z & 15) as usize,
        ))
    }

    /// Sets the biome of a block inside the column.
    pub fn set(&mut self, x: i32, y: i32, z: i32, biome: u32) {
        let y = y - self.min_y;
        if y < 0 || y >= self.height() {
            return;
        }
        self.sections[(y >> 4) as usize].set(
            biome_index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize),
            biome,
        );
    }

    /// Biome at each quart corner by quart y, then z, then x from the lowest quart.
    pub fn quarts(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.sections.len() * 64);
        for s in &self.sections {
            for qy in 0..4 {
                for qz in 0..4 {
                    for qx in 0..4 {
                        out.push(s.get(biome_index(qx * 4, qy * 4, qz * 4)));
                    }
                }
            }
        }
        out
    }

    /// Fills every quart whose value changed from the first list to the second, as written by a plugin.
    pub fn apply_quarts(&mut self, before: &[u32], after: &[u32]) {
        for (i, (&b, &a)) in before.iter().zip(after).enumerate() {
            if a == b {
                continue;
            }
            let (s, q) = (i / 64, i % 64);
            let Some(section) = self.sections.get_mut(s) else {
                continue;
            };
            let (qx, qz, qy) = (q % 4 * 4, q / 4 % 4 * 4, q / 16 * 4);
            section.fill_box(16, [qx, qy, qz], [qx + 3, qy + 3, qz + 3], a);
        }
    }

    /// Column filled from quart biomes by quart y, then z, then x, each quart covering four blocks a side.
    pub fn from_quarts(min_y: i32, quarts: &[u32]) -> Self {
        let sections = quarts
            .chunks(64)
            .map(|q| {
                let values: Vec<u32> = (0..4096)
                    .map(|i| {
                        let (x, z, y) = (i & 15, i >> 4 & 15, i >> 8);
                        q[((y >> 2) * 4 + (z >> 2)) * 4 + (x >> 2)]
                    })
                    .collect();
                PalettedContainer::from_values(Kind::Biomes, &values)
            })
            .collect();
        Self { min_y, sections }
    }

    /// Distinct biomes in sorted order.
    pub fn distinct(&self) -> Vec<u32> {
        let mut seen = std::collections::BTreeSet::new();
        for s in &self.sections {
            match s.palette() {
                Some(p) => seen.extend(p.iter().copied()),
                None => s.for_each_where(
                    |_| true,
                    |_, v| {
                        seen.insert(v);
                    },
                ),
            }
        }
        seen.into_iter().collect()
    }
}

fn lcg_next(r: i64, c: i64) -> i64 {
    r.wrapping_mul(
        r.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407),
    )
    .wrapping_add(c)
}

fn fiddle(r: i64) -> f64 {
    let uniform = (r >> 24).rem_euclid(1024) as f64 / 1024.0;
    (uniform - 0.5) * 0.9
}

/// Noise biomes around one chunk with their zoom fiddles, like the vanilla cached chunk biome resolver.
pub struct BiomeUpscaler {
    min_qx: i32,
    min_qy: i32,
    min_qz: i32,
    min_y: i32,
    height: i32,
    y_size: i32,
    noise: Vec<u32>,
    fiddle: Vec<[f64; 3]>,
}

impl BiomeUpscaler {
    /// Reads the noise biomes of the chunk and a one quart margin through a lookup by quart position.
    pub fn new(
        chunk_x: i32,
        chunk_z: i32,
        min_y: i32,
        height: i32,
        zoom_seed: i64,
        mut noise: impl FnMut(i32, i32, i32) -> u32,
    ) -> Self {
        let y_size = (height >> 4) * 4 + 2;
        let (min_qx, min_qy, min_qz) = (chunk_x * 4 - 1, (min_y >> 4) * 4 - 1, chunk_z * 4 - 1);
        let n = (36 * y_size) as usize;
        let mut out = Self {
            min_qx,
            min_qy,
            min_qz,
            min_y,
            height,
            y_size,
            noise: vec![0; n],
            fiddle: vec![[0.0; 3]; n],
        };
        for x in 0..6 {
            for z in 0..6 {
                for y in 0..y_size {
                    let i = out.index(x, y, z);
                    let (qx, qy, qz) = (min_qx + x, min_qy + y, min_qz + z);
                    out.noise[i] = noise(qx, qy, qz);
                    let mut r = zoom_seed;
                    for c in [qx, qy, qz, qx, qy, qz] {
                        r = lcg_next(r, c as i64);
                    }
                    let fx = fiddle(r);
                    r = lcg_next(r, zoom_seed);
                    let fy = fiddle(r);
                    r = lcg_next(r, zoom_seed);
                    out.fiddle[i] = [fx, fy, fiddle(r)];
                }
            }
        }
        out
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * 6 + z) * self.y_size + y) as usize
    }

    fn noise_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.noise[self.index(x, y, z)]
    }

    /// Zoomed biome at a block of the chunk.
    pub fn biome(&self, x: i32, y: i32, z: i32) -> u32 {
        let (ax, ay, az) = (x - 2, y - 2, z - 2);
        let (px, py, pz) = (
            (ax >> 2) - self.min_qx,
            (ay >> 2) - self.min_qy,
            (az >> 2) - self.min_qz,
        );
        let (fx, fy, fz) = (
            (ax & 3) as f64 / 4.0,
            (ay & 3) as f64 / 4.0,
            (az & 3) as f64 / 4.0,
        );
        let mut best = 0;
        let mut min = f64::INFINITY;
        for i in 0..8 {
            let (xe, ye, ze) = (i & 4 == 0, i & 2 == 0, i & 1 == 0);
            let cx = if xe { px } else { px + 1 };
            let cy = if ye { py } else { py + 1 };
            let cz = if ze { pz } else { pz + 1 };
            let f = self.fiddle[self.index(cx, cy, cz)];
            let dx = if xe { fx } else { fx - 1.0 } + f[0];
            let dy = if ye { fy } else { fy - 1.0 } + f[1];
            let dz = if ze { fz } else { fz - 1.0 } + f[2];
            let d = dx * dx + dy * dy + dz * dz;
            if min > d {
                best = i;
                min = d;
            }
        }
        let bx = if best & 4 == 0 { px } else { px + 1 };
        let by = if best & 2 == 0 { py } else { py + 1 };
        let bz = if best & 1 == 0 { pz } else { pz + 1 };
        self.noise_at(bx, by, bz)
    }

    /// Block biomes of every section of the chunk.
    pub fn column(&self) -> ColumnBiomes {
        let min_x = (self.min_qx + 1) * 4;
        let min_z = (self.min_qz + 1) * 4;
        let sections = (0..self.height >> 4)
            .map(|s| self.section(min_x, (self.min_y >> 4) * 16 + s * 16, min_z))
            .collect();
        ColumnBiomes {
            min_y: self.min_y,
            sections,
        }
    }

    fn section(&self, min_x: i32, min_y: i32, min_z: i32) -> PalettedContainer {
        let base = (min_y >> 2) - self.min_qy;
        let mut distinct: Vec<u32> = Vec::with_capacity(4);
        for x in 0..6 {
            for z in 0..6 {
                for y in 0..6 {
                    let b = self.noise_at(x, base + y - 1, z);
                    if !distinct.contains(&b) {
                        distinct.push(b);
                    }
                }
            }
        }
        let first = self.noise_at(1, base, 1);
        let bits = (usize::BITS - (distinct.len() - 1).leading_zeros()) as u8;
        let mut out = PalettedContainer::with_bits(Kind::Biomes, first, bits);
        if distinct.len() > 1 {
            self.fill_upscaled(&mut out, min_x, min_y, min_z, base - 1);
        }
        out
    }

    fn fill_upscaled(
        &self,
        out: &mut PalettedContainer,
        min_x: i32,
        min_y: i32,
        min_z: i32,
        below: i32,
    ) {
        let start = |q: i32| (q * 4 - 2).max(0) as usize;
        let end = |q: i32| ((q * 4 + 2).min(16) - 1) as usize;
        for qx in 0..5 {
            for qz in 0..5 {
                for qy in 0..5 {
                    let (from, to) = (
                        [start(qx), start(qy), start(qz)],
                        [end(qx), end(qy), end(qz)],
                    );
                    if self.uniform_cell(qx, below + qy, qz) {
                        out.fill_box(16, from, to, self.noise_at(qx, below + qy, qz));
                        continue;
                    }
                    for x in from[0]..=to[0] {
                        for z in from[2]..=to[2] {
                            for y in from[1]..=to[1] {
                                let b = self.biome(
                                    min_x + x as i32,
                                    min_y + y as i32,
                                    min_z + z as i32,
                                );
                                out.set(biome_index(x, y, z), b);
                            }
                        }
                    }
                }
            }
        }
    }

    fn uniform_cell(&self, x: i32, y: i32, z: i32) -> bool {
        let first = self.noise_at(x, y, z);
        (0..8).all(|i| self.noise_at(x + (i >> 2), y + (i >> 1 & 1), z + (i & 1)) == first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_noise_gives_single_sections() {
        let up = BiomeUpscaler::new(3, -2, -64, 384, 99, |_, _, _| 7);
        let c = up.column();
        assert_eq!(c.sections.len(), 24);
        assert!(c.sections.iter().all(|s| s.palette() == Some(&[7][..])));
        assert_eq!(c.get(5, 1000, 5), 7);
    }

    #[test]
    fn quarts_round_trip() {
        let quarts: Vec<u32> = (0..128).map(|i| i % 5).collect();
        let c = ColumnBiomes::from_quarts(0, &quarts);
        assert_eq!(c.quarts(), quarts);
        let mut d = c.clone();
        let mut after = quarts.clone();
        after[70] = 9;
        d.apply_quarts(&quarts, &after);
        assert_eq!(d.quarts(), after);
        assert_eq!(d.get(9, 17, 4), 9);
    }

    #[test]
    fn mixed_noise_stays_near_its_quarts() {
        let up = BiomeUpscaler::new(0, 0, 0, 32, 1234, |qx, _, _| u32::from(qx >= 2));
        let c = up.column();
        assert_eq!(c.get(0, 5, 0), 0);
        assert_eq!(c.get(15, 5, 15), 1);
    }
}
