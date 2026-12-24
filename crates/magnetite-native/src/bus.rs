use magnetite_api::Result;
use magnetite_api::event::{
    ErasedHandler, EventBus, EventContext, EventFlags, EventKey, EventPriority, InlineHandler,
    ListenerRegistration, ListenerSpec,
};
use magnetite_api::plugin::PluginId;
use magnetite_api::server::Server;
use parking_lot::{ReentrantMutex, RwLock};
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

enum Handler {
    Inline(InlineHandler),
    // Serial listeners run on the calling thread one at a time.
    Serial(ReentrantMutex<RefCell<magnetite_api::event::SerialHandler>>),
}

impl Handler {
    // False when a serial listener is asked while it still runs on this thread.
    fn call(&self, event: &mut dyn Any, cx: &EventContext<'_>) -> bool {
        match self {
            Handler::Inline(h) => h(event, cx),
            Handler::Serial(h) => {
                let h = h.lock();
                let Ok(mut run) = h.try_borrow_mut() else {
                    return false;
                };
                run(event, cx);
            }
        }
        true
    }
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
    /// Lowest to highest.
    Changing,
    /// Monitor only.
    Monitor,
    /// Everything.
    All,
}

/// Priority ordered event dispatch for native plugins.
pub struct EventDispatcher {
    listeners: RwLock<HashMap<EventKey, Vec<Entry>>>,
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
            .get(&key)
            .is_some_and(|l| l.iter().any(|e| in_band(e.priority, band)))
    }

    /// Runs the listeners of a band in priority order.
    pub fn fire(&self, key: EventKey, event: &mut dyn Any, band: Band) {
        let Some(server) = self.server.get().and_then(Weak::upgrade) else {
            return;
        };
        // Handlers are copied out so a listener may register or fire without a lock held.
        let todo: Vec<(PluginId, Arc<Handler>)> = match self.listeners.read().get(&key) {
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
            let run = AssertUnwindSafe(|| handler.call(event, &cx));
            let fault = match self.timing.measure(plugin, exec, || catch_unwind(run)) {
                Ok(true) => continue,
                Ok(false) => "fired its own event",
                Err(_) => "panicked",
            };
            let name = self.names.read().get(&plugin).cloned().unwrap_or_default();
            tracing::error!("plugin {name} {fault} in a {} listener", key.name());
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
        for e in map.get(&key).into_iter().flatten() {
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
            ErasedHandler::ServerThread(h) => Handler::Serial(ReentrantMutex::new(RefCell::new(h))),
        };
        let entry = Entry {
            id,
            plugin: spec.plugin,
            priority: spec.options.priority,
            handler: Arc::new(handler),
        };
        let key = spec.key;
        {
            let mut map = self.listeners.write();
            let list = map.entry(key).or_default();
            // Equal priorities keep registration order.
            let at = list.partition_point(|e| e.priority <= entry.priority);
            list.insert(at, entry);
        }
        let bus = self.me.clone();
        Ok(ListenerRegistration::new(id, move || {
            if let Some(bus) = bus.upgrade()
                && let Some(list) = bus.listeners.write().get_mut(&key)
            {
                list.retain(|e| e.id != id);
            }
        }))
    }
}
