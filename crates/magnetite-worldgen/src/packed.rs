// Compact storage of terrain chunks for servers that keep many of them.

use crate::generator::{NoiseBlocks, TerrainBlocks, TerrainChunk};
use std::sync::Arc;

thread_local! {
    // Maps a state to its palette slot, valid when the stamp part matches.
    static TABLE: std::cell::RefCell<StampTable> = std::cell::RefCell::new(StampTable::new());
}

struct StampTable {
    slots: Vec<u32>,
    stamp: u32,
}

impl StampTable {
    fn new() -> Self {
        Self {
            slots: vec![0; magnetite_data::blocks::STATE_COUNT as usize + 1],
            stamp: 0,
        }
    }
}

fn pack_section(t: &mut StampTable, s: &[u32]) -> Section {
    let first = s[0];
    if s.iter().all(|v| *v == first) {
        return Section::Uniform(first);
    }
    t.stamp = t.stamp.wrapping_add(1);
    if t.stamp == 0 || t.stamp > 0x00ff_ffff {
        t.slots.fill(0);
        t.stamp = 1;
    }
    let tag = t.stamp << 8;
    let mut palette: Vec<u16> = Vec::new();
    let mut index = Vec::with_capacity(4096);
    for v in s {
        let slot = t.slots[*v as usize];
        if slot >> 8 == t.stamp {
            index.push((slot & 0xff) as u8);
        } else if palette.len() < 256 {
            t.slots[*v as usize] = tag | palette.len() as u32;
            index.push(palette.len() as u8);
            palette.push(*v as u16);
        } else {
            return Section::Raw(s.iter().map(|x| *x as u16).collect());
        }
    }
    Section::Small { palette, index }
}

#[derive(Clone)]
enum Section {
    Uniform(u32),
    Small { palette: Vec<u16>, index: Vec<u8> },
    Raw(Vec<u16>),
}

/// A terrain chunk with sections stored as uniform, paletted or plain 16 bit blocks.
#[derive(Clone)]
pub struct PackedTerrain {
    min_y: i32,
    height: i32,
    sections: Vec<Section>,
    world_surface: Vec<i16>,
    ocean_floor: Vec<i16>,
    biomes: Arc<magnetite_world::ColumnBiomes>,
    noise_biomes: Option<Arc<Vec<u32>>>,
    post: Vec<[i32; 3]>,
}

impl PackedTerrain {
    /// Packs a terrain chunk.
    pub fn pack(t: &TerrainChunk) -> PackedTerrain {
        let b = &t.blocks.blocks;
        let sections = TABLE.with(|t| {
            let mut t = t.borrow_mut();
            b.states
                .chunks(4096)
                .map(|s| pack_section(&mut t, s))
                .collect()
        });
        PackedTerrain {
            min_y: b.min_y,
            height: b.height,
            sections,
            world_surface: t
                .blocks
                .world_surface_wg
                .iter()
                .map(|v| *v as i16)
                .collect(),
            ocean_floor: t.blocks.ocean_floor_wg.iter().map(|v| *v as i16).collect(),
            biomes: t.biomes.clone(),
            noise_biomes: t.noise_biomes.clone(),
            post: t.post.clone(),
        }
    }

    /// Restores the plain terrain chunk.
    pub fn unpack(&self) -> TerrainChunk {
        let mut states = crate::pool::take((self.height * 256) as usize);
        for s in &self.sections {
            match s {
                Section::Uniform(v) => states.extend(std::iter::repeat_n(*v, 4096)),
                Section::Small { palette, index } => {
                    states.extend(index.iter().map(|i| palette[*i as usize] as u32))
                }
                Section::Raw(r) => states.extend(r.iter().map(|v| *v as u32)),
            }
        }
        TerrainChunk {
            blocks: TerrainBlocks {
                blocks: NoiseBlocks {
                    min_y: self.min_y,
                    height: self.height,
                    states,
                },
                world_surface_wg: self.world_surface.iter().map(|v| *v as i32).collect(),
                ocean_floor_wg: self.ocean_floor.iter().map(|v| *v as i32).collect(),
            },
            biomes: self.biomes.clone(),
            noise_biomes: self.noise_biomes.clone(),
            post: self.post.clone(),
        }
    }

    /// Positions the chunk marked for post processing so far.
    pub fn post(&self) -> &[[i32; 3]] {
        &self.post
    }

    /// Block biomes of the chunk.
    pub fn biomes(&self) -> &Arc<magnetite_world::ColumnBiomes> {
        &self.biomes
    }

    /// Noise biomes the chunk keeps until it is decorated.
    pub fn noise_biomes(&self) -> Option<&Arc<Vec<u32>>> {
        self.noise_biomes.as_ref()
    }

    /// Drops the noise biomes once the chunk is decorated, like vanilla.
    pub fn drop_noise_biomes(&mut self) {
        self.noise_biomes = None;
    }

    /// Approximate heap bytes, the shared biome table not counted.
    pub fn heap_bytes(&self) -> usize {
        self.sections
            .iter()
            .map(|s| match s {
                Section::Uniform(_) => 4,
                Section::Small { palette, index } => palette.len() * 2 + index.len(),
                Section::Raw(r) => r.len() * 2,
            })
            .sum::<usize>()
            + (self.world_surface.len() + self.ocean_floor.len()) * 2
    }
}
