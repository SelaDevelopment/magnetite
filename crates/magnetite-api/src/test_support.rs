use std::any::Any;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::command::CommandRegistry;
use crate::entity::{EntityHandle, EntityId, PlayerHandle};
use crate::error::Result;
use crate::event::{
    ErasedHandler, Event, EventBus, EventContext, EventFlags, EventKey, ListenerOptions,
    ListenerRegistration, ListenerSpec,
};
use crate::key::Key;
use crate::packet::PacketHooks;
use crate::plugin::{PluginId, PluginStats};
use crate::scheduler::{SchedulerBackend, TaskContext, TaskHandle, TaskSpec, TaskTarget};
use crate::server::{Server, ServerSettings, ServerVersion};
use crate::text::Component;
use crate::tick::ExecutionContext;
use crate::tile::TileInfo;
use crate::world::{BlockRegistry, WorldHandle, WorldId};

pub struct NullServer;

impl Server for NullServer {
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

type Entry = (EventKey, PluginId, ListenerOptions, ErasedHandler);

#[derive(Default)]
pub struct RecordingBus {
    listeners: Mutex<Vec<Entry>>,
}

impl RecordingBus {
    pub fn clear(&self) {
        self.listeners.lock().unwrap().clear();
    }

    pub fn fire<E: Event>(&self, _server: &dyn Server, event: &mut E) {
        self.dispatch(EventKey::of::<E>(), event).unwrap();
    }
}

impl EventBus for RecordingBus {
    fn register(&self, spec: ListenerSpec) -> Result<ListenerRegistration> {
        let mut listeners = self.listeners.lock().unwrap();
        let id = listeners.len() as u64;
        listeners.push((spec.key, spec.plugin, spec.options, spec.handler));
        Ok(ListenerRegistration::new(id, || {}))
    }

    fn dispatch(&self, key: EventKey, event: &mut dyn Any) -> Result<()> {
        let mut listeners = self.listeners.lock().unwrap();
        let mut order: Vec<usize> = (0..listeners.len())
            .filter(|i| listeners[*i].0 == key)
            .collect();
        order.sort_by_key(|i| listeners[*i].2.priority);
        for i in order {
            let entry = &mut listeners[i];
            let cx = EventContext::new(&NullServer, entry.1, ExecutionContext::Foreign);
            match &mut entry.3 {
                ErasedHandler::Inline(h) => h(event, &cx)?,
                ErasedHandler::ServerThread(h) => h(event, &cx)?,
            }
        }
        Ok(())
    }

    fn flags(&self, key: EventKey) -> EventFlags {
        let listeners = self.listeners.lock().unwrap();
        let mut flags = EventFlags::empty();
        for entry in listeners.iter().filter(|e| e.0 == key) {
            flags |= EventFlags::HAS_ANY;
            if matches!(entry.3, ErasedHandler::ServerThread(_)) {
                flags |= EventFlags::HAS_LEGACY;
            }
        }
        flags
    }
}

#[derive(Default)]
pub struct QueueBackend {
    tasks: Mutex<Vec<(TaskHandle, TaskSpec)>>,
}

impl QueueBackend {
    // Gives the messages of the panics.
    pub fn run_all(&self, server: &dyn Server, rounds: u32) -> Vec<String> {
        let mut tasks = self.tasks.lock().unwrap();
        let mut panics = Vec::new();
        for tick in 0..rounds {
            for (handle, spec) in tasks.iter_mut() {
                let cx =
                    TaskContext::new(server, handle, u64::from(tick), ExecutionContext::Foreign);
                panics.extend((spec.task)(&cx).err().map(|p| p.0));
            }
        }
        panics
    }

    pub fn targets(&self) -> Vec<TaskTarget> {
        self.tasks
            .lock()
            .unwrap()
            .iter()
            .map(|(_, spec)| spec.target)
            .collect()
    }
}

impl SchedulerBackend for QueueBackend {
    fn submit(&self, spec: TaskSpec) -> Result<TaskHandle> {
        let mut tasks = self.tasks.lock().unwrap();
        let handle = TaskHandle::new(tasks.len() as u64, spec.plugin);
        tasks.push((handle.clone(), spec));
        Ok(handle)
    }
}
