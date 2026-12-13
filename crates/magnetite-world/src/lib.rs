mod biomes;
mod chunk;
mod flat;
mod light;
mod palette;

pub use biomes::{BiomeUpscaler, ColumnBiomes, biome_index};
pub use chunk::{
    BlockEntity, Chunk, ChunkCell, ChunkMeta, ChunkPos, ScheduledTick, Section, is_border_sample,
    local_key,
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
            for s in 0..b.state_count {
                let id = b.first_state + s;
                air[id as usize] = is_air;
                // Kelp, seagrass and bubble columns hold water too, like the vanilla fluid state.
                fluid[id as usize] =
                    magnetite_data::blocks::fluid(id) != magnetite_data::blocks::Fluid::None;
            }
        }
        StateFlags { air, fluid }
    })
}

/// True for air blocks.
pub fn is_air(state: u32) -> bool {
    state_flags().air[state as usize]
}

/// True for blocks holding a fluid.
pub fn has_fluid(state: u32) -> bool {
    state_flags().fluid[state as usize]
}
