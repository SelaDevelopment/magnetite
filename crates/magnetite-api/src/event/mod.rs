mod builtin;

pub use builtin::*;

use std::alloc::Layout;
use std::any::Any;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bitflags::bitflags;

use crate::error::{Ran, Result};
use crate::guard::{Held, guard};
use crate::plugin::PluginId;
use crate::server::Server;
use crate::tick::{Affinity, ExecutionContext, Phase};

/// Listener priority shared with Bukkit. Lowest runs first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum EventPriority {
    /// Runs first.
    Lowest,
    /// Runs early.
    Low,
    /// The default.
    #[default]
    Normal,
    /// Runs late.
    High,
    /// Runs last among listeners that may change the event.
    Highest,
    /// Observes the final result only.
    Monitor,
}

impl EventPriority {
    /// All priorities in dispatch order.
    pub const ALL: [EventPriority; 6] = [
        EventPriority::Lowest,
        EventPriority::Low,
        EventPriority::Normal,
        EventPriority::High,
        EventPriority::Highest,
        EventPriority::Monitor,
    ];

    /// Matching Bukkit enum constant name.
    pub const fn java_name(self) -> &'static str {
        match self {
            EventPriority::Lowest => "LOWEST",
            EventPriority::Low => "LOW",
            EventPriority::Normal => "NORMAL",
            EventPriority::High => "HIGH",
            EventPriority::Highest => "HIGHEST",
            EventPriority::Monitor => "MONITOR",
        }
    }
}

/// Where an event fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiredOn {
    /// Inside a tile lease during the listed phases.
    Tile(&'static [Phase]),
    /// On the Server thread during one phase.
    ServerThread(Phase),
    /// Wherever the caller fires it. Used by custom plugin events.
    Caller,
}

/// Static metadata of an event type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventInfo {
    /// Event name.
    pub name: &'static str,
    /// Java event classes this event is bridged to.
    pub java_classes: &'static [&'static str],
    /// True if listeners can cancel it.
    pub cancellable: bool,
    /// Where it fires.
    pub fired_on: FiredOn,
}

impl EventInfo {
    /// Metadata for a custom event fired by a plugin.
    pub const fn custom(name: &'static str, cancellable: bool) -> Self {
        Self {
            name,
            java_classes: &[],
            cancellable,
            fired_on: FiredOn::Caller,
        }
    }
}

/// An event type that plugins listen to and fire.
pub trait Event: Send + 'static {
    /// Metadata for this event type.
    const INFO: EventInfo;

    /// Whether the event is cancelled. Always false for events that cannot be cancelled.
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// An event whose action listeners can prevent.
pub trait Cancellable: Event {
    /// Sets the cancelled flag.
    fn set_cancelled(&mut self, cancelled: bool);

    /// Cancels the event.
    fn cancel(&mut self) {
        self.set_cancelled(true);
    }
}

bitflags! {
    /// Listener summary per event type.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct EventFlags: u8 {
        /// At least one listener exists.
        const HAS_ANY = 1;
        /// A listener needs the Server thread.
        const HAS_LEGACY = 1 << 1;
        /// A listener may change the outcome.
        const NEEDS_RESULT = 1 << 2;
    }
}

/// Runtime identity of an event type.
#[derive(Clone, Copy)]
pub struct EventKey {
    info: EventInfo,
    // The path and layout of the event type tell equal names apart.
    path: &'static str,
    layout: Layout,
}

// Casts an event back to its type. A type id differs between the plugin and server copies of this crate.
#[allow(unsafe_code)]
fn cast_event<E: Event>(event: &mut dyn Any) -> &mut E {
    // Safe because a listener only gets events with an equal key.
    unsafe { &mut *(event as *mut dyn Any as *mut E) }
}

impl EventKey {
    /// Key for an event type.
    pub fn of<E: Event>() -> Self {
        Self {
            info: E::INFO,
            path: std::any::type_name::<E>(),
            layout: Layout::new::<E>(),
        }
    }

    /// Event name.
    pub fn name(&self) -> &'static str {
        self.info.name
    }

    /// Event metadata.
    pub fn info(&self) -> &EventInfo {
        &self.info
    }
}

impl PartialEq for EventKey {
    fn eq(&self, other: &Self) -> bool {
        self.info.name == other.info.name && self.path == other.path && self.layout == other.layout
    }
}

impl Eq for EventKey {}

impl Hash for EventKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.info.name.hash(state);
    }
}

impl fmt::Debug for EventKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EventKey({})", self.info.name)
    }
}

/// Options for one listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListenerOptions {
    /// Dispatch priority.
    pub priority: EventPriority,
    /// Skip the listener when an earlier one cancelled the event.
    pub ignore_cancelled: bool,
}

impl ListenerOptions {
    /// Options with a priority.
    pub const fn new(priority: EventPriority) -> Self {
        Self {
            priority,
            ignore_cancelled: false,
        }
    }

    /// Sets whether cancelled events are skipped.
    pub const fn ignore_cancelled(mut self, ignore: bool) -> Self {
        self.ignore_cancelled = ignore;
        self
    }
}

impl From<EventPriority> for ListenerOptions {
    fn from(priority: EventPriority) -> Self {
        Self::new(priority)
    }
}

/// Context passed to every handler.
pub struct EventContext<'a> {
    server: &'a dyn Server,
    plugin: PluginId,
    execution: ExecutionContext,
}

impl<'a> EventContext<'a> {
    /// Creates a context. Used by the server.
    pub fn new(server: &'a dyn Server, plugin: PluginId, execution: ExecutionContext) -> Self {
        Self {
            server,
            plugin,
            execution,
        }
    }

    /// The server.
    pub fn server(&self) -> &'a dyn Server {
        self.server
    }

    /// Plugin that owns the running listener.
    pub fn plugin(&self) -> PluginId {
        self.plugin
    }

    /// Where the listener runs.
    pub fn execution(&self) -> ExecutionContext {
        self.execution
    }
}

/// Type erased inline listener body.
pub type InlineHandler = Box<dyn Fn(&mut dyn Any, &EventContext<'_>) -> Ran + Send + Sync>;

/// Type erased Server thread listener body.
pub type SerialHandler = Box<dyn FnMut(&mut dyn Any, &EventContext<'_>) -> Ran + Send>;

/// A type erased listener body.
pub enum ErasedHandler {
    /// Runs on the firing thread.
    Inline(InlineHandler),
    /// Runs on the Server thread.
    ServerThread(SerialHandler),
}

impl ErasedHandler {
    /// Thread affinity of this handler.
    pub fn affinity(&self) -> Affinity {
        match self {
            ErasedHandler::Inline(_) => Affinity::Inline,
            ErasedHandler::ServerThread(_) => Affinity::ServerThread,
        }
    }
}

impl fmt::Debug for ErasedHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ErasedHandler({:?})", self.affinity())
    }
}

/// A listener ready for the event bus.
#[derive(Debug)]
#[non_exhaustive]
pub struct ListenerSpec {
    /// Owning plugin.
    pub plugin: PluginId,
    /// Event type.
    pub key: EventKey,
    /// Priority and cancel handling.
    pub options: ListenerOptions,
    /// The body.
    pub handler: ErasedHandler,
}

/// Handle to a registered listener. Dropping it keeps the listener and unregister removes it early.
pub struct ListenerRegistration {
    id: u64,
    unregister: Option<Box<dyn FnOnce() + Send>>,
}

impl ListenerRegistration {
    /// Creates a registration with its removal action. Used by the server.
    pub fn new(id: u64, unregister: impl FnOnce() + Send + 'static) -> Self {
        Self {
            id,
            unregister: Some(Box::new(unregister)),
        }
    }

    /// Registration id.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Removes the listener.
    pub fn unregister(mut self) {
        if let Some(f) = self.unregister.take() {
            f();
        }
    }
}

impl fmt::Debug for ListenerRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ListenerRegistration({})", self.id)
    }
}

/// Event dispatch. Implemented by the server.
pub trait EventBus: Send + Sync {
    /// Adds a listener.
    fn register(&self, listener: ListenerSpec) -> Result<ListenerRegistration>;

    /// Runs all listeners of an event in priority order on the calling thread or by lending.
    fn dispatch(&self, key: EventKey, event: &mut dyn Any) -> Result<()>;

    /// Listener summary for an event type.
    fn flags(&self, key: EventKey) -> EventFlags;
}

/// Typed listener registration for one plugin.
#[derive(Clone)]
pub struct EventRegistry {
    bus: Arc<dyn EventBus>,
    plugin: PluginId,
}

impl EventRegistry {
    /// Creates a registry for a plugin.
    pub fn new(bus: Arc<dyn EventBus>, plugin: PluginId) -> Self {
        Self { bus, plugin }
    }

    /// Adds an inline listener that runs on the firing thread.
    pub fn listen<E: Event>(
        &self,
        options: impl Into<ListenerOptions>,
        handler: impl Fn(&mut E, &EventContext<'_>) + Send + Sync + 'static,
    ) -> Result<ListenerRegistration> {
        let options = options.into();
        let skip = options.ignore_cancelled;
        let handler = Held::new(handler);
        let body: InlineHandler = Box::new(move |event, cx| {
            let event = cast_event::<E>(event);
            guard(|| {
                if !(skip && event.is_cancelled()) {
                    handler.get()(event, cx);
                }
            })
        });
        self.register::<E>(options, ErasedHandler::Inline(body))
    }

    /// Adds a listener whose calls never overlap.
    pub fn listen_serial<E: Event>(
        &self,
        options: impl Into<ListenerOptions>,
        handler: impl FnMut(&mut E, &EventContext<'_>) + Send + 'static,
    ) -> Result<ListenerRegistration> {
        let options = options.into();
        let skip = options.ignore_cancelled;
        let mut handler = Held::new(handler);
        let body: SerialHandler = Box::new(move |event, cx| {
            let event = cast_event::<E>(event);
            guard(|| {
                if !(skip && event.is_cancelled()) {
                    handler.get_mut()(event, cx);
                }
            })
        });
        self.register::<E>(options, ErasedHandler::ServerThread(body))
    }

    fn register<E: Event>(
        &self,
        options: ListenerOptions,
        handler: ErasedHandler,
    ) -> Result<ListenerRegistration> {
        self.bus.register(ListenerSpec {
            plugin: self.plugin,
            key: EventKey::of::<E>(),
            options,
            handler,
        })
    }

    /// Fires an event and returns once every listener has run.
    pub fn call<E: Event>(&self, event: &mut E) -> Result<()> {
        self.bus.dispatch(EventKey::of::<E>(), event)
    }

    /// True if anything listens to this event type. Lets you skip building costly events.
    pub fn has_listeners<E: Event>(&self) -> bool {
        self.bus
            .flags(EventKey::of::<E>())
            .contains(EventFlags::HAS_ANY)
    }
}

impl fmt::Debug for EventRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EventRegistry({:?})", self.plugin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{NullServer, RecordingBus};
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Ping {
        hits: u32,
        cancelled: bool,
    }

    impl Event for Ping {
        const INFO: EventInfo = EventInfo::custom("Ping", true);
        fn is_cancelled(&self) -> bool {
            self.cancelled
        }
    }

    impl Cancellable for Ping {
        fn set_cancelled(&mut self, cancelled: bool) {
            self.cancelled = cancelled;
        }
    }

    #[test]
    fn typed_listeners_run_in_priority_order() {
        let bus = Arc::new(RecordingBus::default());
        let events = EventRegistry::new(bus.clone(), PluginId::from_raw(1));
        let seen = Arc::new(AtomicU32::new(0));

        let s = seen.clone();
        events
            .listen::<Ping>(EventPriority::High, move |e, _| {
                assert!(e.hits == 1);
                s.fetch_add(1, Ordering::SeqCst);
                e.hits += 1;
            })
            .unwrap();
        events
            .listen_serial::<Ping>(EventPriority::Low, |e, _| {
                e.hits += 1;
                e.cancel();
            })
            .unwrap();
        events
            .listen::<Ping>(
                ListenerOptions::new(EventPriority::Highest).ignore_cancelled(true),
                |e, _| {
                    e.hits += 100;
                },
            )
            .unwrap();

        assert!(events.has_listeners::<Ping>());
        let mut ping = Ping {
            hits: 0,
            cancelled: false,
        };
        bus.fire(&NullServer, &mut ping);
        assert_eq!(ping.hits, 2);
        assert!(ping.is_cancelled());
        assert_eq!(seen.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn priorities_match_bukkit_order() {
        assert!(EventPriority::Lowest < EventPriority::Monitor);
        assert_eq!(
            EventPriority::ALL.map(|p| p.java_name()).join(","),
            "LOWEST,LOW,NORMAL,HIGH,HIGHEST,MONITOR"
        );
    }

    #[test]
    fn a_panic_of_a_listener_is_handed_to_the_bus() {
        let bus = Arc::new(RecordingBus::default());
        let events = EventRegistry::new(bus.clone(), PluginId::from_raw(1));
        let fired = |inline: bool| {
            let options = EventPriority::Normal;
            let added = if inline {
                events.listen::<Ping>(options, |_, _| panic!("inline"))
            } else {
                events.listen_serial::<Ping>(options, |_, _| panic!("serial"))
            };
            added.unwrap();
            let mut ping = Ping {
                hits: 0,
                cancelled: false,
            };
            let failed = events.call(&mut ping).unwrap_err();
            bus.clear();
            failed.to_string()
        };
        assert_eq!(fired(true), "the plugin panicked: inline");
        assert_eq!(fired(false), "the plugin panicked: serial");
    }
}
