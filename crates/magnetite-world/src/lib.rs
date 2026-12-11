mod chunk;
mod flat;
mod light;
mod palette;

pub use chunk::{
    BlockEntity, Chunk, ChunkCell, ChunkMeta, ChunkPos, ScheduledTick, Section, local_key,
};
pub use flat::FlatGenerator;
pub use light::{ChunkLight, Layers, Nibbles};
pub use magnetite_protocol::types::BitMask;
pub use palette::{Kind, PalettedContainer};

use std::sync::OnceLock;

/// Overworld bottom. Other dimensions keep their own, read it from the chunk or the dimension type.
pub const MIN_Y: i32 = -64;
/// Overworld height. Other dimensions keep their own, read it from the chunk or the dimension type.
pub const HEIGHT: i32 = 384;

/// Number of synced biomes, data pack biomes included.
pub fn biome_count() -> usize {
    magnetite_data::biomes::count()
}

/// Network id of a biome.
pub fn biome_id(name: &str) -> u32 {
    magnetite_data::biomes::id_of(name).expect("known biome")
}

struct StateFlags {
    air: Vec<bool>,
    fluid: Vec<bool>,
}

fn state_flags() -> &'static StateFlags {
    static F: OnceLock<StateFlags> = OnceLock::new();
    F.get_or_init(|| {
        let n = magnetite_data::blocks::STATE_COUNT as usize;
        let mut air = vec![false; n];
        let mut fluid = vec![false; n];
        for b in magnetite_data::blocks::BLOCKS {
            let is_air = matches!(
                b.name,
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            );
            let is_fluid = matches!(b.name, "minecraft:water" | "minecraft:lava");
            let wl = b.properties.iter().position(|(k, _)| *k == "waterlogged");
            for s in 0..b.state_count {
                let id = (b.first_state + s) as usize;
                air[id] = is_air;
                fluid[id] = is_fluid || wl.is_some_and(|p| waterlogged(b, s, p));
            }
        }
        StateFlags { air, fluid }
    })
}

// True when the waterlogged property of this state is true.
fn waterlogged(b: &magnetite_data::blocks::BlockInfo, state: u32, prop: usize) -> bool {
    let mut stride = 1;
    for (_, vals) in &b.properties[prop + 1..] {
        stride *= vals.len() as u32;
    }
    let vals = b.properties[prop].1;
    vals[((state / stride) % vals.len() as u32) as usize] == "true"
}

/// True for air blocks.
pub fn is_air(state: u32) -> bool {
    state_flags().air[state as usize]
}

/// True for blocks holding a fluid.
pub fn has_fluid(state: u32) -> bool {
    state_flags().fluid[state as usize]
}
