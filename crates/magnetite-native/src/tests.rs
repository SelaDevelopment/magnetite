use super::Runtime;
use magnetite_api::Result;
use magnetite_api::command::{CommandRegistry, CommandSource, SourceKind, literal};
use magnetite_api::entity::{EntityHandle, EntityId, PlayerHandle};
use magnetite_api::event::EventBus;
use magnetite_api::key::Key;
use magnetite_api::packet::PacketHooks;
use magnetite_api::plugin::{PluginId, PluginStats};
use magnetite_api::scheduler::SchedulerBackend;
use magnetite_api::server::{Server, ServerSettings, ServerVersion};
use magnetite_api::text::Component;
use magnetite_api::tick::ExecutionContext;
use magnetite_api::tile::{TileGeometry, TileInfo};
use magnetite_api::world::{BlockRegistry, Location, WorldHandle, WorldId};
use std::sync::Arc;
use uuid::Uuid;

const PLUGIN: PluginId = PluginId::from_raw(1);

/// A server without worlds and entities.
pub(crate) struct Empty;

impl Server for Empty {
    fn version(&self) -> ServerVersion {
        ServerVersion::magnetite("test")
    }
    fn settings(&self) -> ServerSettings {
        unimplemented!()
    }
    fn current_tick(&self) -> u64 {
        0
    }
    fn execution_context(&self) -> ExecutionContext {
        ExecutionContext::Foreign
    }
    fn online_players(&self) -> Vec<PlayerHandle> {
        Vec::new()
    }
    fn player(&self, _uuid: Uuid) -> Option<PlayerHandle> {
        None
    }
    fn player_by_name(&self, _name: &str) -> Option<PlayerHandle> {
        None
    }
    fn entity(&self, _id: EntityId) -> Option<EntityHandle> {
        None
    }
    fn worlds(&self) -> Vec<WorldHandle> {
        Vec::new()
    }
    fn world(&self, _id: WorldId) -> Option<WorldHandle> {
        None
    }
    fn world_by_key(&self, _key: &Key) -> Option<WorldHandle> {
        None
    }
    fn broadcast(&self, _message: &Component) {}
    fn tiles(&self) -> &dyn TileInfo {
        unimplemented!()
    }
    fn blocks(&self) -> &dyn BlockRegistry {
        unimplemented!()
    }
    fn events(&self) -> Arc<dyn EventBus> {
        unimplemented!()
    }
    fn scheduler(&self) -> Arc<dyn SchedulerBackend> {
        unimplemented!()
    }
    fn commands(&self) -> Arc<dyn CommandRegistry> {
        unimplemented!()
    }
    fn packets(&self) -> Arc<dyn PacketHooks> {
        unimplemented!()
    }
    fn plugin_stats(&self, _plugin: PluginId) -> Option<PluginStats> {
        None
    }
    fn shutdown(&self, _reason: &Component) {}
}

struct Console;

impl CommandSource for Console {
    fn name(&self) -> &str {
        "Console"
    }
    fn kind(&self) -> SourceKind {
        SourceKind::Console
    }
    fn player(&self) -> Option<PlayerHandle> {
        None
    }
    fn location(&self) -> Option<Location> {
        None
    }
    fn has_permission(&self, _permission: &str) -> bool {
        true
    }
    fn send_message(&self, _message: Component) {}
}

#[test]
fn a_panicking_command_fails_alone() -> Result<()> {
    let rt = Runtime::new(TileGeometry::default());
    let server: Arc<dyn Server> = Arc::new(Empty);
    rt.attach(&server);
    rt.cmds
        .register(PLUGIN, literal("broken").executes(|_| panic!("broken")))?;
    rt.cmds
        .register(PLUGIN, literal("fine").executes(|_| Ok(3)))?;
    assert!(rt.cmds.dispatch(&Console, "broken").is_err());
    assert_eq!(rt.cmds.dispatch(&Console, "fine").ok(), Some(3));
    Ok(())
}
