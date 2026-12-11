// Vanilla world generation. Each stage matches vanilla output for the same seed.

mod aquifer;
/// Biome sources and the climate search tree.
pub mod biome;
mod carver;
/// Density functions, samplers and compilation.
pub mod density;
/// Feature decoration.
pub mod feature;
/// The world generator front end.
pub mod generator;
mod grid;
mod math;
/// Gradient, simplex and fractal noise.
pub mod noise;
/// Compact terrain chunk storage.
pub mod packed;
/// Reusable state buffers.
pub mod pool;
/// Random number generators and seeding helpers.
pub mod random;
/// Noise generator settings from the data pack.
pub mod settings;
/// Seed dependent generation state.
pub mod state;
/// Structure starts, pieces and placement.
pub mod structure;
mod surface;

pub use generator::{
    DecoratedRegion, Dimension, HeightmapKind, NoiseBlocks, TerrainBlocks, TerrainChunk,
    TerrainStage, WorldGenerator,
};
