use std::sync::Arc;

use uuid::Uuid;

use crate::command::CommandRegistry;
use crate::entity::{EntityHandle, EntityId, PlayerHandle};
use crate::event::EventBus;
use crate::key::Key;
use crate::packet::PacketHooks;
use crate::plugin::{PluginId, PluginStats};
use crate::scheduler::SchedulerBackend;
use crate::text::Component;
use crate::tick::ExecutionContext;
use crate::tile::{TileGeometry, TileInfo};
use crate::world::{BlockRegistry, WorldHandle, WorldId};
use crate::{API_REVISION, API_VERSION, DATA_VERSION, MINECRAFT_VERSION, PROTOCOL_VERSION};

/// Version information.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerVersion {
    /// Implementation name.
    pub implementation: &'static str,
    /// Implementation version.
    pub version: &'static str,
    /// Minecraft version.
    pub minecraft: &'static str,
    /// Protocol version.
    pub protocol: i32,
    /// World data version.
    pub data_version: i32,
    /// API crate version.
    pub api_version: &'static str,
    /// API revision.
    pub api_revision: u32,
}

impl ServerVersion {
    /// Version info for Magnetite at the given version.
    pub const fn magnetite(version: &'static str) -> Self {
        Self {
            implementation: "Magnetite",
            version,
            minecraft: MINECRAFT_VERSION,
            protocol: PROTOCOL_VERSION,
            data_version: DATA_VERSION,
            api_version: API_VERSION,
            api_revision: API_REVISION,
        }
    }
}

/// Read only view of the main settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerSettings {
    /// Player limit.
    pub max_players: u32,
    /// True when players are authenticated with Mojang.
    pub online_mode: bool,
    /// View distance in chunks.
    pub view_distance: u8,
    /// Simulation distance in chunks.
    pub simulation_distance: u8,
    /// Server list message.
    pub motd: String,
    /// Tile geometry used by every world.
    pub tile_geometry: TileGeometry,
}

/// The server facade. Implemented by the server and safe from any thread.
pub trait Server: Send + Sync {
    /// Version information.
    fn version(&self) -> ServerVersion;

    /// Main settings.
    fn settings(&self) -> ServerSettings;

    /// Current tick number.
    fn current_tick(&self) -> u64;

    /// Where the calling code runs.
    fn execution_context(&self) -> ExecutionContext;

    /// All online players.
    fn online_players(&self) -> Vec<PlayerHandle>;

    /// Online player by UUID.
    fn player(&self, uuid: Uuid) -> Option<PlayerHandle>;

    /// Online player by exact name, ignoring case.
    fn player_by_name(&self, name: &str) -> Option<PlayerHandle>;

    /// Entity by id. None if it is gone.
    fn entity(&self, id: EntityId) -> Option<EntityHandle>;

    /// Loaded worlds.
    fn worlds(&self) -> Vec<WorldHandle>;

    /// World by id.
    fn world(&self, id: WorldId) -> Option<WorldHandle>;

    /// World by dimension key.
    fn world_by_key(&self, key: &Key) -> Option<WorldHandle>;

    /// Sends a message to every player and the console.
    fn broadcast(&self, message: &Component);

    /// Tile queries and metrics.
    fn tiles(&self) -> &dyn TileInfo;

    /// Block state lookup.
    fn blocks(&self) -> &dyn BlockRegistry;

    /// Event dispatch.
    fn events(&self) -> Arc<dyn EventBus>;

    /// Task scheduling.
    fn scheduler(&self) -> Arc<dyn SchedulerBackend>;

    /// Command registry.
    fn commands(&self) -> Arc<dyn CommandRegistry>;

    /// Packet hooks.
    fn packets(&self) -> Arc<dyn PacketHooks>;

    /// Thread time used by a plugin.
    fn plugin_stats(&self, plugin: PluginId) -> Option<PluginStats>;

    /// Starts a clean shutdown at the end of the current tick.
    fn shutdown(&self, reason: &Component);
}
