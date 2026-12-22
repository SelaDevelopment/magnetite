// Vanilla world generation. Each stage matches vanilla output for the same seed.

mod aquifer;
/// Biome sources and the climate search tree.
pub mod biome;
/// Blending of new terrain into chunks of older versions.
pub mod blending;
mod carver;
/// Density functions, samplers and compilation.
pub mod density;
/// Feature decoration.
pub mod feature;
/// Superflat worlds.
pub mod flat;
/// The world generator front end.
pub mod generator;
mod grid;
mod math;
/// Gradient, simplex and fractal noise.
pub mod noise;
/// Finds the chunk a world puts its spawn near.
pub mod origin;
/// Compact terrain chunk storage.
pub mod packed;
/// Reusable state buffers.
pub mod pool;
/// Random number generators and seeding helpers.
pub mod random;
/// Generation below zero of chunks saved before the build height grew.
pub mod retrogen;
/// Noise generator settings from the data pack.
pub mod settings;
/// Shape updates and scheduled ticks of generated blocks.
pub mod shape;
/// Seed dependent generation state.
pub mod state;
/// Structure starts, pieces and placement.
pub mod structure;
mod surface;
mod terrain;

/// Drops what was read from data packs so generators made next read it again.
pub fn forget_data() {
    feature::registry::forget();
    feature::block_states::forget_tags();
    carver::forget();
    structure::defs::forget();
    structure::jigsaw::forget_pools();
    structure::place::forget_tags();
    structure::template::Template::forget_all();
}

pub use generator::{
    DecoratedRegion, Dimension, Grown, HeightmapKind, NoiseBlocks, TerrainBlocks, TerrainChunk,
    TerrainStage, WorldGenerator,
};
