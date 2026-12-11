use magnetite_api::Result;
use magnetite_api::event::{
    ErasedHandler, EventBus, EventContext, EventFlags, EventKey, EventPriority, InlineHandler,
    ListenerRegistration, ListenerSpec,
};
use magnetite_api::plugin::PluginId;
use magnetite_api::server::Server;
use parking_lot::{Mutex, RwLock};
use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

enum Handler {
    Inline(InlineHandler),
    // Server thread listeners run on the calling thread, one at a time.
    Serial(Mutex<magnetite_api::event::SerialHandler>),
}

struct Entry {
    id: u64,
    plugin: PluginId,
    priority: EventPriority,
    handler: Arc<Handler>,
}

/// Which listeners a dispatch runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    /// Lowest to highest, the listeners that may change the event.
    Changing,
    /// Monitor only.
    Monitor,
    /// Everything.
    All,
}

/// Priority ordered event dispatch for native plugins.
pub struct EventDispatcher {
    listeners: RwLock<HashMap<&'static str, Vec<Entry>>>,
    next: AtomicU64,
    server: OnceLock<Weak<dyn Server>>,
    names: RwLock<HashMap<PluginId, String>>,
    timing: Arc<crate::timing::Timing>,
    me: Weak<EventDispatcher>,
}

impl EventDispatcher {
    pub(crate) fn new(timing: Arc<crate::timing::Timing>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            listeners: RwLock::new(HashMap::new()),
            next: AtomicU64::new(1),
            server: OnceLock::new(),
            names: RwLock::new(HashMap::new()),
            timing,
            me: me.clone(),
        })
    }

    pub(crate) fn set_server(&self, server: Weak<dyn Server>) {
        let _ = self.server.set(server);
    }

    pub(crate) fn name_plugin(&self, id: PluginId, name: &str) {
        self.names.write().insert(id, name.to_owned());
    }

    /// Removes every listener of a plugin and returns how many there were.
    pub fn remove_plugin(&self, plugin: PluginId) -> usize {
        let mut map = self.listeners.write();
        let mut n = 0;
        for list in map.values_mut() {
            let before = list.len();
            list.retain(|e| e.plugin != plugin);
            n += before - list.len();
        }
        n
    }

    /// Listeners a plugin registered.
    pub fn count(&self, plugin: PluginId) -> u32 {
        self.listeners
            .read()
            .values()
            .map(|l| l.iter().filter(|e| e.plugin == plugin).count() as u32)
            .sum()
    }

    /// True if anything listens in the band.
    pub fn has(&self, key: EventKey, band: Band) -> bool {
        self.listeners
            .read()
            .get(key.name())
            .is_some_and(|l| l.iter().any(|e| in_band(e.priority, band)))
    }

    /// Runs the listeners of a band in priority order.
    pub fn fire(&self, key: EventKey, event: &mut dyn Any, band: Band) {
        let Some(server) = self.server.get().and_then(Weak::upgrade) else {
            return;
        };
        // Handlers are copied out so a listener may register or fire without a lock held.
        let todo: Vec<(PluginId, Arc<Handler>)> = match self.listeners.read().get(key.name()) {
            Some(list) => list
                .iter()
                .filter(|e| in_band(e.priority, band))
                .map(|e| (e.plugin, e.handler.clone()))
                .collect(),
            None => return,
        };
        for (plugin, handler) in todo {
            let exec = server.execution_context();
            let cx = EventContext::new(&*server, plugin, exec);
            let run = AssertUnwindSafe(|| match &*handler {
                Handler::Inline(h) => h(event, &cx),
                Handler::Serial(h) => (h.lock())(event, &cx),
            });
            if self
                .timing
                .measure(plugin, exec, || catch_unwind(run))
                .is_err()
            {
                let name = self.names.read().get(&plugin).cloned().unwrap_or_default();
                tracing::error!("plugin {name} panicked in a {} listener", key.info().name);
            }
        }
    }
}

fn in_band(p: EventPriority, band: Band) -> bool {
    match band {
        Band::All => true,
        Band::Monitor => p == EventPriority::Monitor,
        Band::Changing => p != EventPriority::Monitor,
    }
}

impl EventBus for EventDispatcher {
    fn register(&self, listener: ListenerSpec) -> Result<ListenerRegistration> {
        self.add(listener)
    }

    fn dispatch(&self, key: EventKey, event: &mut dyn Any) -> Result<()> {
        self.fire(key, event, Band::All);
        Ok(())
    }

    fn flags(&self, key: EventKey) -> EventFlags {
        let map = self.listeners.read();
        let mut flags = EventFlags::empty();
        for e in map.get(key.name()).into_iter().flatten() {
            flags |= EventFlags::HAS_ANY;
            if matches!(*e.handler, Handler::Serial(_)) {
                flags |= EventFlags::HAS_LEGACY;
            }
            if e.priority != EventPriority::Monitor {
                flags |= EventFlags::NEEDS_RESULT;
            }
        }
        flags
    }
}

impl EventDispatcher {
    fn add(&self, spec: ListenerSpec) -> Result<ListenerRegistration> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let handler = match spec.handler {
            ErasedHandler::Inline(h) => Handler::Inline(h),
            ErasedHandler::ServerThread(h) => Handler::Serial(Mutex::new(h)),
        };
        let entry = Entry {
            id,
            plugin: spec.plugin,
            priority: spec.options.priority,
            handler: Arc::new(handler),
        };
        let type_id = spec.key.name();
        {
            let mut map = self.listeners.write();
            let list = map.entry(type_id).or_default();
            // Equal priorities keep registration order.
            let at = list.partition_point(|e| e.priority <= entry.priority);
            list.insert(at, entry);
        }
        let bus = self.me.clone();
        Ok(ListenerRegistration::new(id, move || {
            if let Some(bus) = bus.upgrade()
                && let Some(list) = bus.listeners.write().get_mut(type_id)
            {
                list.retain(|e| e.id != id);
            }
        }))
    }
}
