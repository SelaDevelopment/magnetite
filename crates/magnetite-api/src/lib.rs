#![doc = include_str!("../README.md")]
#![deny(missing_docs)]
// The export macro needs no_mangle, an unsafe attribute, so unsafe is denied not forbidden.
#![deny(unsafe_code)]

/// Bulk block edits applied natively.
pub mod batch;
/// Brigadier style command trees.
pub mod command;
/// Typed plugin configuration in TOML.
pub mod config;
/// Entities, players and their handles.
pub mod entity;
/// The shared error type.
pub mod error;
/// Typed events, priorities and listeners.
pub mod event;
/// Namespaced keys.
pub mod key;
/// Raw packet hooks.
pub mod packet;
/// Plugin trait, context, descriptor and ABI stamp.
pub mod plugin;
/// Common imports for plugin crates.
pub mod prelude;
/// Tile, entity, global, main window and async schedulers.
pub mod scheduler;
/// The server facade.
pub mod server;
/// Thread safe read views.
pub mod snapshot;
/// The plugin facing text model.
pub mod text;
/// Tick phases, execution contexts and write outcomes.
pub mod tick;
/// Tiles, colors, leases and tile metrics.
pub mod tile;
/// Worlds, positions, block states and locations.
pub mod world;

#[cfg(test)]
mod test_support;

pub use error::{Error, Result};
pub use uuid::Uuid;

/// Version of this crate.
pub const API_VERSION: &str = env!("CARGO_PKG_VERSION");

/// API revision. Bumped on any change that affects plugin binaries.
pub const API_REVISION: u32 = 3;

/// Minecraft version the server speaks.
pub const MINECRAFT_VERSION: &str = "26.3";

/// Network protocol version.
pub const PROTOCOL_VERSION: i32 = 777;

/// World data version.
pub const DATA_VERSION: i32 = 5023;
