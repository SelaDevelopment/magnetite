use crate::{Chunk, ChunkPos, HEIGHT, MIN_Y, biome_id};
use magnetite_data::blocks::default_state;

/// Classic superflat generator with bedrock, two dirt layers and grass, and the debug world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatGenerator {
    layers: Vec<u32>,
    biome: u32,
    min_y: i32,
    height: i32,
    debug: bool,
}

impl Default for FlatGenerator {
    fn default() -> Self {
        let s = |n| default_state(n).expect("vanilla block");
        Self {
            layers: vec![s("bedrock"), s("dirt"), s("dirt"), s("grass_block")],
            biome: biome_id("minecraft:plains"),
            min_y: MIN_Y,
            height: HEIGHT,
            debug: false,
        }
    }
}

// Block of the debug grid at a column, like DebugLevelSource.
fn debug_state(x: i32, z: i32) -> u32 {
    let total = magnetite_data::blocks::STATE_COUNT as i32;
    let width = (total as f32).sqrt().ceil() as i32;
    let height = (total as f32 / width as f32).ceil() as i32;
    if x <= 0 || z <= 0 || x % 2 == 0 || z % 2 == 0 {
        return 0;
    }
    let (x, z) = (x / 2, z / 2);
    if x > width || z > height {
        return 0;
    }
    let index = (x * width + z).abs();
    if index < total { index as u32 } else { 0 }
}

impl FlatGenerator {
    /// Layers of block states from the dimension bottom up, in one biome, over a build height.
    pub fn new(layers: Vec<u32>, biome: u32, min_y: i32, height: i32) -> Self {
        Self {
            layers,
            biome,
            min_y,
            height,
            debug: false,
        }
    }

    /// The same generator for a dimension with another build height, layers start at its bottom.
    pub fn with_height(mut self, min_y: i32, height: i32) -> Self {
        self.min_y = min_y;
        self.height = height;
        self
    }

    /// Lowest block y of the chunks it makes.
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// Height of the chunks it makes.
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Biome id of every cell it makes.
    pub fn biome(&self) -> u32 {
        self.biome
    }

    /// The debug world, a barrier floor at y 60 and every block state at y 70.
    pub fn debug() -> Self {
        Self {
            layers: Vec::new(),
            biome: biome_id("minecraft:plains"),
            min_y: MIN_Y,
            height: HEIGHT,
            debug: true,
        }
    }

    /// True for the debug world.
    pub fn is_debug(&self) -> bool {
        self.debug
    }

    /// Y the player stands on.
    pub fn surface_y(&self) -> i32 {
        if self.debug {
            return 61;
        }
        self.min_y + self.layers.len() as i32
    }

    /// Generates one chunk.
    pub fn generate(&self, pos: ChunkPos) -> Chunk {
        let mut c = Chunk::with_height(pos, self.biome, self.min_y, self.height);
        if self.debug {
            let barrier = default_state("barrier").expect("vanilla block");
            for z in 0..16 {
                for x in 0..16 {
                    c.set_block(x, 60, z, barrier);
                    let st = debug_state(pos.x * 16 + x as i32, pos.z * 16 + z as i32);
                    c.set_block(x, 70, z, st);
                }
            }
            return c;
        }
        for (i, &state) in self.layers.iter().enumerate() {
            for z in 0..16 {
                for x in 0..16 {
                    c.set_block(x, self.min_y + i as i32, z, state);
                }
            }
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_chunk_packet() {
        let g = FlatGenerator::default();
        let c = g.generate(ChunkPos::new(0, 0));
        assert_eq!(g.surface_y(), -60);
        assert_eq!(c.block(0, -61, 0), default_state("grass_block").unwrap());
        assert!(c.sections[0].blocks.get(0) != 0);
        let p = c.to_packet();
        assert_eq!(p.heightmaps.len(), 3);
        assert_eq!(p.light.sky.len() as u32, p.light.sky_mask.count_ones());
        assert!(!c.packet_bytes().is_empty());
    }

    #[test]
    fn flat_chunks_follow_the_build_height() {
        let stone = default_state("stone").unwrap();
        for (min_y, height) in [(-128, 512), (0, 256)] {
            let g = FlatGenerator::new(vec![stone; 3], 0, min_y, height);
            let c = g.generate(ChunkPos::new(1, 2));
            assert_eq!(
                (c.min_y(), c.height(), c.sections.len()),
                (min_y, height, height as usize / 16)
            );
            assert_eq!(c.light.sections(), height as usize / 16 + 2);
            assert_eq!(c.block(0, min_y + 2, 0), stone);
            assert_eq!(c.block(0, min_y + 3, 0), 0);
            assert_eq!(g.surface_y(), min_y + 3);
        }
    }

    #[test]
    fn debug_grid_lists_states() {
        let g = FlatGenerator::debug();
        let c = g.generate(ChunkPos::new(0, 0));
        assert_eq!(c.block(0, 60, 0), default_state("barrier").unwrap());
        assert_eq!(c.block(0, 70, 0), 0);
        assert_eq!(c.block(1, 70, 1), debug_state(1, 1));
        assert_ne!(debug_state(3, 1), 0);
    }
}
