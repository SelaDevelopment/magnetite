// Biome zoom used by the biome manager when blocks read quart biomes.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

// Sha 256 of a short message that fits one block.
fn sha256_short(msg: &[u8]) -> [u8; 32] {
    assert!(msg.len() < 56);
    let mut block = [0u8; 64];
    block[..msg.len()].copy_from_slice(msg);
    block[msg.len()] = 0x80;
    block[56..].copy_from_slice(&((msg.len() as u64) * 8).to_be_bytes());
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut v = h;
    for i in 0..64 {
        let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
        let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
        let t1 = v[7]
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K[i])
            .wrapping_add(w[i]);
        let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
        let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
        let t2 = s0.wrapping_add(maj);
        v[7] = v[6];
        v[6] = v[5];
        v[5] = v[4];
        v[4] = v[3].wrapping_add(t1);
        v[3] = v[2];
        v[2] = v[1];
        v[1] = v[0];
        v[0] = t1.wrapping_add(t2);
    }
    for i in 0..8 {
        h[i] = h[i].wrapping_add(v[i]);
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

/// Obfuscated seed used by the biome manager.
pub fn obfuscate_seed(seed: i64) -> i64 {
    let d = sha256_short(&seed.to_le_bytes());
    i64::from_le_bytes(d[..8].try_into().unwrap())
}

fn lcg_next(rval: i64, c: i64) -> i64 {
    rval.wrapping_mul(
        rval.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407),
    )
    .wrapping_add(c)
}

fn fiddle(rval: i64) -> f64 {
    let uniform = (rval >> 24).rem_euclid(1024) as f64 / 1024.0;
    (uniform - 0.5) * 0.9
}

#[allow(clippy::too_many_arguments)]
fn fiddled_distance(seed: i64, xr: i32, yr: i32, zr: i32, dx: f64, dy: f64, dz: f64) -> f64 {
    let mut r = seed;
    r = lcg_next(r, xr as i64);
    r = lcg_next(r, yr as i64);
    r = lcg_next(r, zr as i64);
    r = lcg_next(r, xr as i64);
    r = lcg_next(r, yr as i64);
    r = lcg_next(r, zr as i64);
    let fx = fiddle(r);
    r = lcg_next(r, seed);
    let fy = fiddle(r);
    r = lcg_next(r, seed);
    let fz = fiddle(r);
    let a = dz + fz;
    let b = dy + fy;
    let c = dx + fx;
    a * a + b * b + c * c
}

fn fiddles(seed: i64, xr: i32, yr: i32, zr: i32) -> [f64; 3] {
    let mut r = seed;
    r = lcg_next(r, xr as i64);
    r = lcg_next(r, yr as i64);
    r = lcg_next(r, zr as i64);
    r = lcg_next(r, xr as i64);
    r = lcg_next(r, yr as i64);
    r = lcg_next(r, zr as i64);
    let fx = fiddle(r);
    r = lcg_next(r, seed);
    let fy = fiddle(r);
    r = lcg_next(r, seed);
    let fz = fiddle(r);
    [fx, fy, fz]
}

/// Lattice offsets of one chunk column range, so zooming many blocks does not redo the hashing.
pub struct ZoomTable {
    seed: i64,
    cx0: i32,
    cz0: i32,
    cy0: i32,
    ny: i32,
    data: Vec<[f64; 3]>,
}

const ZOOM_CELLS: i32 = 6;

impl ZoomTable {
    /// Table for the blocks of one chunk between two heights.
    pub fn new(seed: i64, chunk_x: i32, chunk_z: i32, min_y: i32, max_y: i32) -> ZoomTable {
        let cx0 = (chunk_x * 16 - 2) >> 2;
        let cz0 = (chunk_z * 16 - 2) >> 2;
        let cy0 = (min_y - 2) >> 2;
        let ny = ((max_y - 2) >> 2) + 2 - cy0 + 1;
        let mut data = Vec::with_capacity((ZOOM_CELLS * ZOOM_CELLS * ny) as usize);
        for x in 0..ZOOM_CELLS {
            for z in 0..ZOOM_CELLS {
                for y in 0..ny {
                    data.push(fiddles(seed, cx0 + x, cy0 + y, cz0 + z));
                }
            }
        }
        ZoomTable {
            seed,
            cx0,
            cz0,
            cy0,
            ny,
            data,
        }
    }

    /// Same result as zoom_quart.
    pub fn quart(&self, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
        let ax = x - 2;
        let ay = y - 2;
        let az = z - 2;
        let px = ax >> 2;
        let py = ay >> 2;
        let pz = az >> 2;
        if px < self.cx0
            || px + 1 >= self.cx0 + ZOOM_CELLS
            || pz < self.cz0
            || pz + 1 >= self.cz0 + ZOOM_CELLS
            || py < self.cy0
            || py + 1 >= self.cy0 + self.ny
        {
            return zoom_quart(self.seed, x, y, z);
        }
        let fx = (ax & 3) as f64 / 4.0;
        let fy = (ay & 3) as f64 / 4.0;
        let fz = (az & 3) as f64 / 4.0;
        let mut min_i = 0;
        let mut min_d = f64::INFINITY;
        for i in 0..8 {
            let xe = (i & 4) == 0;
            let ye = (i & 2) == 0;
            let ze = (i & 1) == 0;
            let ix = px - self.cx0 + i32::from(!xe);
            let iy = py - self.cy0 + i32::from(!ye);
            let iz = pz - self.cz0 + i32::from(!ze);
            let f = self.data[((ix * ZOOM_CELLS + iz) * self.ny + iy) as usize];
            let dx = if xe { fx } else { fx - 1.0 };
            let dy = if ye { fy } else { fy - 1.0 };
            let dz = if ze { fz } else { fz - 1.0 };
            let a = dz + f[2];
            let b = dy + f[1];
            let c = dx + f[0];
            let d = a * a + b * b + c * c;
            if min_d > d {
                min_i = i;
                min_d = d;
            }
        }
        (
            if (min_i & 4) == 0 { px } else { px + 1 },
            if (min_i & 2) == 0 { py } else { py + 1 },
            if (min_i & 1) == 0 { pz } else { pz + 1 },
        )
    }
}

/// Quart position the zoomed biome of a block is read from.
pub fn zoom_quart(seed: i64, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
    let ax = x - 2;
    let ay = y - 2;
    let az = z - 2;
    let px = ax >> 2;
    let py = ay >> 2;
    let pz = az >> 2;
    let fx = (ax & 3) as f64 / 4.0;
    let fy = (ay & 3) as f64 / 4.0;
    let fz = (az & 3) as f64 / 4.0;
    let mut min_i = 0;
    let mut min_d = f64::INFINITY;
    for i in 0..8 {
        let xe = (i & 4) == 0;
        let ye = (i & 2) == 0;
        let ze = (i & 1) == 0;
        let cx = if xe { px } else { px + 1 };
        let cy = if ye { py } else { py + 1 };
        let cz = if ze { pz } else { pz + 1 };
        let dx = if xe { fx } else { fx - 1.0 };
        let dy = if ye { fy } else { fy - 1.0 };
        let dz = if ze { fz } else { fz - 1.0 };
        let d = fiddled_distance(seed, cx, cy, cz, dx, dy, dz);
        if min_d > d {
            min_i = i;
            min_d = d;
        }
    }
    (
        if (min_i & 4) == 0 { px } else { px + 1 },
        if (min_i & 2) == 0 { py } else { py + 1 },
        if (min_i & 1) == 0 { pz } else { pz + 1 },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_plain_zoom() {
        let seed = obfuscate_seed(12345);
        for (cx, cz) in [(0, 0), (-3, 7), (100, -50)] {
            let t = ZoomTable::new(seed, cx, cz, -64, 319);
            for x in cx * 16..cx * 16 + 16 {
                for z in cz * 16..cz * 16 + 16 {
                    for y in (-64..=320).step_by(7) {
                        assert_eq!(t.quart(x, y, z), zoom_quart(seed, x, y, z));
                    }
                }
            }
        }
    }

    #[test]
    fn sha256_known_vector() {
        let d = sha256_short(b"abc");
        assert_eq!(
            d[..4],
            [0xba, 0x78, 0x16, 0xbf],
            "sha256 of abc starts with ba7816bf"
        );
    }
}
