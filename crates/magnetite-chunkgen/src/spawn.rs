// The first spawn of a world.

use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::feature::block_states::tag;
use std::sync::OnceLock;

/// Chunks searched along one side.
const SIDE: i32 = 11;

/// Where the search starts and what it looks for.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    /// Chunk tried first.
    pub origin: ChunkPos,
    /// Height used without a good block.
    pub height: i32,
    /// True for a world with a ceiling.
    pub ceiling: bool,
}

// Blocks that stop motion in the heightmap.
fn stops_motion(state: u32) -> bool {
    static TAG: OnceLock<&'static [bool]> = OnceLock::new();
    TAG.get_or_init(|| tag("blocks_motion_in_heightmap"))[state as usize]
}

// The first free height above the top block that passes a test.
fn top(c: &Chunk, x: usize, z: usize, hit: impl Fn(u32) -> bool) -> i32 {
    (c.min_y()..c.min_y() + c.height())
        .rev()
        .find(|&y| hit(c.block(x, y, z)))
        .map_or(c.min_y(), |y| y + 1)
}

fn in_column(c: &Chunk, x: usize, z: usize, site: &Site) -> Option<i32> {
    let wet = |s: u32| magnetite_world::has_fluid(s);
    let start = if site.ceiling {
        site.height
    } else {
        top(c, x, z, |s| stops_motion(s) || wet(s))
    };
    if start < c.min_y() {
        return None;
    }
    let surface = top(c, x, z, |s| !magnetite_world::is_air(s));
    if surface <= start && surface > top(c, x, z, stops_motion) {
        return None;
    }
    for y in (c.min_y()..=start + 1).rev() {
        let s = c.block(x, y, z);
        if wet(s) {
            return None;
        }
        if magnetite_data::blocks::face_full(s, 1) {
            return Some(y + 1);
        }
    }
    None
}

/// The first place to stand in a chunk.
pub fn in_chunk(c: &Chunk, site: &Site) -> Option<[i32; 3]> {
    (0..16usize)
        .flat_map(|x| (0..16usize).map(move |z| (x, z)))
        .find_map(|(x, z)| {
            let y = in_column(c, x, z, site)?;
            Some([c.pos.x * 16 + x as i32, y, c.pos.z * 16 + z as i32])
        })
}

/// Walks outward from the origin until a chunk has a place to stand.
pub fn find(site: &Site, mut test: impl FnMut(ChunkPos) -> Option<[i32; 3]>) -> [i32; 3] {
    let (mut x, mut z, mut dx, mut dz) = (0i32, 0i32, 0i32, -1i32);
    for _ in 0..SIDE * SIDE {
        if x.abs().max(z.abs()) <= SIDE / 2
            && let Some(p) = test(ChunkPos::new(site.origin.x + x, site.origin.z + z))
        {
            return p;
        }
        if x == z || (x < 0 && x == -z) || (x > 0 && x == 1 - z) {
            (dx, dz) = (-dz, dx);
        }
        x += dx;
        z += dz;
    }
    [site.origin.x * 16 + 8, site.height, site.origin.z * 16 + 8]
}

#[cfg(test)]
mod tests {}
