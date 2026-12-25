use std::alloc::Layout;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::command::CommandNode;
use crate::error::Result;
use crate::event::{EventRegistry, ListenerRegistration};
use crate::guard::{Held, guard};
use crate::packet::{PacketFilter, PacketHandler, PacketListener};
use crate::scheduler::{
    AsyncScheduler, EntityScheduler, GlobalScheduler, MainWindowScheduler, TileScheduler,
};
use crate::server::Server;
use crate::{API_REVISION, API_VERSION, config};

/// Runtime id of a loaded plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PluginId(u32);

impl PluginId {
    /// Wraps a raw id. Used by the server.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The raw id.
    pub const fn raw(self) -> u32 {
        self.0
    }
}

/// When a plugin is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LoadOrder {
    /// Before the other plugins.
    Startup,
    /// After the Startup plugins.
    #[default]
    PostWorld,
}

/// Static plugin metadata exported by the magnetite_plugin macro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PluginDescriptor {
    /// Unique plugin name.
    pub name: &'static str,
    /// Plugin version.
    pub version: &'static str,
    /// One line description.
    pub description: &'static str,
    /// Authors, separated by commas or by colons.
    pub authors: &'static str,
    /// Plugins that must load first.
    pub depend: &'static [&'static str],
    /// Plugins that load first when present.
    pub soft_depend: &'static [&'static str],
    /// Plugins this one must load before.
    pub load_before: &'static [&'static str],
    /// When the plugin is enabled.
    pub load: LoadOrder,
}

impl PluginDescriptor {
    /// Descriptor with a name and version.
    pub const fn new(name: &'static str, version: &'static str) -> Self {
        Self {
            name,
            version,
            description: "",
            authors: "",
            depend: &[],
            soft_depend: &[],
            load_before: &[],
            load: LoadOrder::PostWorld,
        }
    }

    /// Descriptor from Cargo package metadata. Used by the macro.
    pub const fn from_cargo(
        name: &'static str,
        version: &'static str,
        description: &'static str,
        authors: &'static str,
    ) -> Self {
        Self::new(name, version)
            .description(description)
            .authors(authors)
    }

    /// Sets the description.
    pub const fn description(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    /// Sets the authors.
    pub const fn authors(mut self, authors: &'static str) -> Self {
        self.authors = authors;
        self
    }

    /// Sets hard dependencies.
    pub const fn depend(mut self, plugins: &'static [&'static str]) -> Self {
        self.depend = plugins;
        self
    }

    /// Sets soft dependencies.
    pub const fn soft_depend(mut self, plugins: &'static [&'static str]) -> Self {
        self.soft_depend = plugins;
        self
    }

    /// Sets plugins this one loads before.
    pub const fn load_before(mut self, plugins: &'static [&'static str]) -> Self {
        self.load_before = plugins;
        self
    }

    /// Sets the load order.
    pub const fn load(mut self, load: LoadOrder) -> Self {
        self.load = load;
        self
    }

    /// Author names, split on commas and colons.
    pub fn author_list(&self) -> impl Iterator<Item = &'static str> {
        self.authors
            .split([',', ':'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

/// A native plugin. All three hooks run on the Server thread.
pub trait Plugin: Send + 'static {
    /// Called once after loading.
    fn on_load(&mut self, _ctx: &PluginContext) -> Result<()> {
        Ok(())
    }

    /// Called when the plugin is enabled. Register listeners, commands and tasks here.
    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()>;

    /// Called on shutdown or unload. Listeners and tasks are removed afterwards.
    fn on_disable(&mut self, _ctx: &PluginContext) -> Result<()> {
        Ok(())
    }
}

// A plugin whose panics come back as errors.
struct Guarded<P>(Held<P>);

impl<P: Plugin> Plugin for Guarded<P> {
    fn on_load(&mut self, ctx: &PluginContext) -> Result<()> {
        guard(|| self.0.get_mut().on_load(ctx))?
    }

    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()> {
        guard(|| self.0.get_mut().on_enable(ctx))?
    }

    fn on_disable(&mut self, ctx: &PluginContext) -> Result<()> {
        guard(|| self.0.get_mut().on_disable(ctx))?
    }
}

/// Builds a plugin for the server. Used by the macro.
pub fn build<P: Plugin>(constructor: impl FnOnce() -> P) -> Result<Box<dyn Plugin>> {
    let plugin = guard(constructor)?;
    Ok(Box::new(Guarded(Held::new(plugin))))
}

/// Log severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LogLevel {
    /// Verbose diagnostics.
    Debug,
    /// Normal information.
    Info,
    /// Something unexpected.
    Warn,
    /// A failure.
    Error,
}

/// Receives plugin log lines. Implemented by the server.
pub trait LogSink: Send + Sync {
    /// Writes one line.
    fn log(&self, plugin: &str, level: LogLevel, message: &str);
}

struct StderrSink;

impl LogSink for StderrSink {
    fn log(&self, plugin: &str, level: LogLevel, message: &str) {
        eprintln!("[{level:?}] [{plugin}] {message}");
    }
}

/// Plugin logger. Global tracing or log loggers do not cross the cdylib boundary.
#[derive(Clone)]
pub struct Logger {
    plugin: Arc<str>,
    sink: Arc<dyn LogSink>,
}

impl Logger {
    /// Logger writing to a sink. Used by the server.
    pub fn new(plugin: &str, sink: Arc<dyn LogSink>) -> Self {
        Self {
            plugin: plugin.into(),
            sink,
        }
    }

    /// Logger writing to standard error. Handy in tests.
    pub fn stderr(plugin: &str) -> Self {
        Self::new(plugin, Arc::new(StderrSink))
    }

    /// Logs at a level.
    pub fn log(&self, level: LogLevel, message: impl fmt::Display) {
        self.sink.log(&self.plugin, level, &message.to_string());
    }

    /// Logs at debug level.
    pub fn debug(&self, message: impl fmt::Display) {
        self.log(LogLevel::Debug, message);
    }

    /// Logs at info level.
    pub fn info(&self, message: impl fmt::Display) {
        self.log(LogLevel::Info, message);
    }

    /// Logs at warn level.
    pub fn warn(&self, message: impl fmt::Display) {
        self.log(LogLevel::Warn, message);
    }

    /// Logs at error level.
    pub fn error(&self, message: impl fmt::Display) {
        self.log(LogLevel::Error, message);
    }
}

impl fmt::Debug for Logger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Logger({})", self.plugin)
    }
}

/// Everything a plugin gets from the server. Cheap to clone and safe to store.
#[derive(Clone)]
pub struct PluginContext {
    id: PluginId,
    descriptor: PluginDescriptor,
    server: Arc<dyn Server>,
    data_dir: PathBuf,
    logger: Logger,
}

impl PluginContext {
    /// Creates a context. Used by the server.
    pub fn new(
        id: PluginId,
        descriptor: PluginDescriptor,
        server: Arc<dyn Server>,
        data_dir: PathBuf,
        logger: Logger,
    ) -> Self {
        Self {
            id,
            descriptor,
            server,
            data_dir,
            logger,
        }
    }

    /// This plugin's id.
    pub fn id(&self) -> PluginId {
        self.id
    }

    /// This plugin's descriptor.
    pub fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }

    /// The server.
    pub fn server(&self) -> &Arc<dyn Server> {
        &self.server
    }

    /// This plugin's logger.
    pub fn logger(&self) -> &Logger {
        &self.logger
    }

    /// This plugin's data folder.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Typed event registration.
    pub fn events(&self) -> EventRegistry {
        EventRegistry::new(self.server.events(), self.id)
    }

    /// Scheduler for tasks in the tile that owns a chunk.
    pub fn tile_scheduler(&self) -> TileScheduler {
        TileScheduler::new(self.server.scheduler(), self.id)
    }

    /// Scheduler for tasks that follow an entity.
    pub fn entity_scheduler(&self) -> EntityScheduler {
        EntityScheduler::new(self.server.scheduler(), self.id)
    }

    /// Scheduler for global tasks.
    pub fn global_scheduler(&self) -> GlobalScheduler {
        GlobalScheduler::new(self.server.scheduler(), self.id)
    }

    /// Scheduler for main window tasks.
    pub fn main_window_scheduler(&self) -> MainWindowScheduler {
        MainWindowScheduler::new(self.server.scheduler(), self.id)
    }

    /// Scheduler for background work off the tick.
    pub fn async_scheduler(&self) -> AsyncScheduler {
        AsyncScheduler::new(self.server.scheduler(), self.id)
    }

    /// Registers a command tree.
    pub fn register_command(&self, command: CommandNode) -> Result<()> {
        self.server.commands().register(self.id, command)
    }

    /// Adds a raw packet listener.
    pub fn listen_packets(
        &self,
        filter: PacketFilter,
        listener: impl PacketListener + 'static,
    ) -> Result<ListenerRegistration> {
        self.server
            .packets()
            .register(self.id, filter, PacketHandler::new(listener))
    }

    /// Loads config.toml from the data folder.
    pub fn load_config<T>(&self) -> Result<T>
    where
        T: DeserializeOwned + Serialize + Default,
    {
        Ok(config::load_or_create(self.data_dir.join("config.toml"))?)
    }
}

impl fmt::Debug for PluginContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginContext")
            .field("id", &self.id)
            .field("name", &self.descriptor.name)
            .field("data_dir", &self.data_dir)
            .finish()
    }
}

/// Server thread time used by one plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginStats {
    /// The plugin.
    pub plugin: PluginId,
    /// Server thread time in the last tick.
    pub server_thread_last_tick: Duration,
    /// Moving average of Server thread time per tick.
    pub server_thread_avg: Duration,
    /// Time spent in inline listeners and tile tasks in the last tick.
    pub inline_last_tick: Duration,
    /// Registered listeners.
    pub listeners: u32,
    /// Scheduled tasks.
    pub tasks: u32,
}

/// Symbol names the loader looks up in a plugin library.
pub mod symbols {
    /// The ABI stamp static.
    pub const ABI_STAMP: &str = "__MAGNETITE_PLUGIN_ABI";
    /// The descriptor static.
    pub const DESCRIPTOR: &str = "__MAGNETITE_PLUGIN_DESCRIPTOR";
    /// The plugin constructor function.
    pub const CREATE: &str = "__magnetite_plugin_create";
    /// The function that takes the memory functions of the server.
    pub const MEMORY: &str = "__magnetite_plugin_memory";
}

const RUSTC_VERSION: &str = env!("MAGNETITE_API_RUSTC_VERSION");

const fn fnv1a(mut hash: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    hash
}

const fn parse_u16(s: &str) -> u16 {
    let bytes = s.as_bytes();
    let mut value: u32 = 0;
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        value = value * 10 + (bytes[i] - b'0') as u32;
        if value > u16::MAX as u32 {
            return u16::MAX;
        }
        i += 1;
    }
    value as u16
}

const fn fixed_str<const N: usize>(s: &str) -> [u8; N] {
    let mut out = [0u8; N];
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && i + 1 < N {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

/// Hash of the API version, API revision and rustc version.
pub const ABI_HASH: u64 = {
    let h = fnv1a(0xcbf2_9ce4_8422_2325, API_VERSION.as_bytes());
    let h = fnv1a(h, &API_REVISION.to_le_bytes());
    fnv1a(h, RUSTC_VERSION.as_bytes())
};

/// The memory functions plugins share with the server.
#[derive(Debug, Clone, Copy)]
pub struct HostMemory {
    /// Reserves memory.
    pub alloc: unsafe fn(Layout) -> *mut u8,
    /// Reserves memory filled with zeros.
    pub alloc_zeroed: unsafe fn(Layout) -> *mut u8,
    /// Changes the size of reserved memory.
    pub realloc: unsafe fn(*mut u8, Layout, usize) -> *mut u8,
    /// Gives memory back.
    pub dealloc: unsafe fn(*mut u8, Layout),
}

impl HostMemory {
    /// The memory functions of the binary that reads this.
    pub const CURRENT: HostMemory = HostMemory {
        alloc: std::alloc::alloc,
        alloc_zeroed: std::alloc::alloc_zeroed,
        realloc: std::alloc::realloc,
        dealloc: std::alloc::dealloc,
    };
}

/// Fixed layout stamp read before anything else.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiStamp {
    /// Always the bytes of MAGNETIT.
    pub magic: [u8; 8],
    /// Layout version of this struct.
    pub layout: u32,
    /// API revision.
    pub api_revision: u32,
    /// API version as major, minor and patch.
    pub api_version: [u16; 3],
    /// Reserved.
    pub reserved: u16,
    /// rustc version text.
    pub rustc: [u8; 64],
    /// The ABI hash.
    pub hash: u64,
}

impl AbiStamp {
    /// Expected magic bytes.
    pub const MAGIC: [u8; 8] = *b"MAGNETIT";

    /// Current layout version.
    pub const LAYOUT: u32 = 1;

    /// Stamp of this build of the API.
    pub const CURRENT: AbiStamp = AbiStamp {
        magic: Self::MAGIC,
        layout: Self::LAYOUT,
        api_revision: API_REVISION,
        api_version: [
            parse_u16(env!("CARGO_PKG_VERSION_MAJOR")),
            parse_u16(env!("CARGO_PKG_VERSION_MINOR")),
            parse_u16(env!("CARGO_PKG_VERSION_PATCH")),
        ],
        reserved: 0,
        rustc: fixed_str::<64>(RUSTC_VERSION),
        hash: ABI_HASH,
    };

    /// API version as text.
    pub fn api_version_string(&self) -> String {
        let [major, minor, patch] = self.api_version;
        format!("{major}.{minor}.{patch} rev {}", self.api_revision)
    }

    /// rustc version text.
    pub fn rustc_version(&self) -> &str {
        let len = self
            .rustc
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(self.rustc.len());
        std::str::from_utf8(&self.rustc[..len]).unwrap_or("invalid rustc version")
    }

    /// Checks a plugin's stamp against this one.
    pub fn check_plugin(&self, plugin: &AbiStamp) -> Result<(), AbiMismatch> {
        if plugin.magic != Self::MAGIC {
            return Err(AbiMismatch::NotAPlugin);
        }
        if plugin.layout != self.layout {
            return Err(AbiMismatch::StampLayout {
                plugin: plugin.layout,
                server: self.layout,
            });
        }
        if plugin.api_version != self.api_version || plugin.api_revision != self.api_revision {
            return Err(AbiMismatch::ApiVersion {
                plugin: plugin.api_version_string(),
                server: self.api_version_string(),
            });
        }
        if plugin.rustc != self.rustc {
            return Err(AbiMismatch::Rustc {
                plugin: plugin.rustc_version().to_owned(),
                server: self.rustc_version().to_owned(),
            });
        }
        if plugin.hash != self.hash {
            return Err(AbiMismatch::Hash {
                plugin: plugin.hash,
                server: self.hash,
            });
        }
        Ok(())
    }
}

/// Why a plugin library was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AbiMismatch {
    /// The stamp has the wrong magic bytes.
    #[error("not a Magnetite plugin: bad ABI stamp")]
    NotAPlugin,
    /// The stamp layout is unknown.
    #[error("unsupported ABI stamp layout {plugin}, server uses {server}")]
    StampLayout {
        /// Plugin value.
        plugin: u32,
        /// Server value.
        server: u32,
    },
    /// Different API version or revision.
    #[error(
        "plugin built against magnetite-api {plugin}, server provides {server}; rebuild the plugin"
    )]
    ApiVersion {
        /// Plugin value.
        plugin: String,
        /// Server value.
        server: String,
    },
    /// Different compiler.
    #[error(
        "plugin built with {plugin}, server built with {server}; rebuild with the same toolchain"
    )]
    Rustc {
        /// Plugin value.
        plugin: String,
        /// Server value.
        server: String,
    },
    /// Hash differs although the fields match.
    #[error("ABI hash {plugin:#x} does not match server {server:#x}")]
    Hash {
        /// Plugin value.
        plugin: u64,
        /// Server value.
        server: u64,
    },
}

/// Exports a plugin from a cdylib crate. The plugin crate should deny unsafe code.
#[macro_export]
macro_rules! magnetite_plugin {
    ($plugin:ty $(,)?) => {
        $crate::magnetite_plugin!(
            $plugin,
            descriptor = $crate::plugin::PluginDescriptor::from_cargo(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION"),
                env!("CARGO_PKG_DESCRIPTION"),
                env!("CARGO_PKG_AUTHORS"),
            ),
        );
    };
    ($plugin:ty, descriptor = $descriptor:expr $(,)?) => {
        $crate::magnetite_plugin!(
            $plugin,
            descriptor = $descriptor,
            constructor = <$plugin as ::core::default::Default>::default(),
        );
    };
    ($plugin:ty, descriptor = $descriptor:expr, constructor = $constructor:expr $(,)?) => {
        #[doc(hidden)]
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub static __MAGNETITE_PLUGIN_ABI: $crate::plugin::AbiStamp =
            $crate::plugin::AbiStamp::CURRENT;

        #[doc(hidden)]
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub static __MAGNETITE_PLUGIN_DESCRIPTOR: $crate::plugin::PluginDescriptor = $descriptor;

        #[doc(hidden)]
        static __MAGNETITE_HOST_MEMORY: ::std::sync::OnceLock<$crate::plugin::HostMemory> =
            ::std::sync::OnceLock::new();

        #[doc(hidden)]
        struct __MagnetitePluginMemory;

        // Values cross between plugin and server so both sides use the same memory functions.
        #[allow(unsafe_code)]
        unsafe impl ::std::alloc::GlobalAlloc for __MagnetitePluginMemory {
            unsafe fn alloc(&self, layout: ::std::alloc::Layout) -> *mut u8 {
                match __MAGNETITE_HOST_MEMORY.get() {
                    Some(host) => unsafe { (host.alloc)(layout) },
                    None => unsafe { ::std::alloc::System.alloc(layout) },
                }
            }

            unsafe fn alloc_zeroed(&self, layout: ::std::alloc::Layout) -> *mut u8 {
                match __MAGNETITE_HOST_MEMORY.get() {
                    Some(host) => unsafe { (host.alloc_zeroed)(layout) },
                    None => unsafe { ::std::alloc::System.alloc_zeroed(layout) },
                }
            }

            unsafe fn realloc(
                &self,
                at: *mut u8,
                layout: ::std::alloc::Layout,
                size: usize,
            ) -> *mut u8 {
                match __MAGNETITE_HOST_MEMORY.get() {
                    Some(host) => unsafe { (host.realloc)(at, layout, size) },
                    None => unsafe { ::std::alloc::System.realloc(at, layout, size) },
                }
            }

            unsafe fn dealloc(&self, at: *mut u8, layout: ::std::alloc::Layout) {
                match __MAGNETITE_HOST_MEMORY.get() {
                    Some(host) => unsafe { (host.dealloc)(at, layout) },
                    None => unsafe { ::std::alloc::System.dealloc(at, layout) },
                }
            }
        }

        #[global_allocator]
        static __MAGNETITE_PLUGIN_ALLOCATOR: __MagnetitePluginMemory = __MagnetitePluginMemory;

        #[doc(hidden)]
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub fn __magnetite_plugin_memory(host: $crate::plugin::HostMemory) {
            // The first call counts.
            let _ = __MAGNETITE_HOST_MEMORY.set(host);
        }

        #[doc(hidden)]
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub fn __magnetite_plugin_create()
        -> $crate::Result<::std::boxed::Box<dyn $crate::plugin::Plugin>> {
            $crate::plugin::build::<$plugin>(|| $constructor)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Demo;

    impl Plugin for Demo {
        fn on_enable(&mut self, _ctx: &PluginContext) -> Result<()> {
            Ok(())
        }
    }

    crate::magnetite_plugin!(
        Demo,
        descriptor = PluginDescriptor::new("demo", "1.0.0")
            .authors("Alice, Bob")
            .soft_depend(&["Economy"]),
    );

    #[test]
    fn macro_exports_symbols() {
        assert_eq!(__MAGNETITE_PLUGIN_ABI, AbiStamp::CURRENT);
        assert_eq!(__MAGNETITE_PLUGIN_DESCRIPTOR.name, "demo");
        assert_eq!(
            __MAGNETITE_PLUGIN_DESCRIPTOR
                .author_list()
                .collect::<Vec<_>>(),
            ["Alice", "Bob"]
        );
        assert!(__magnetite_plugin_create().is_ok());
    }

    #[test]
    fn stamp_checks_report_the_first_difference() {
        let server = AbiStamp::CURRENT;
        assert!(server.check_plugin(&server).is_ok());
        assert!(server.rustc_version().starts_with("rustc"));

        let mut bad = server;
        bad.magic = *b"NOTAPLUG";
        assert_eq!(server.check_plugin(&bad), Err(AbiMismatch::NotAPlugin));

        let mut old = server;
        old.api_revision += 1;
        assert!(matches!(
            server.check_plugin(&old),
            Err(AbiMismatch::ApiVersion { .. })
        ));

        let mut other = server;
        other.rustc = fixed_str::<64>("rustc 1.0.0");
        let err = server.check_plugin(&other).unwrap_err();
        assert!(err.to_string().contains("rustc 1.0.0"));

        let mut hashed = server;
        hashed.hash ^= 1;
        assert!(matches!(
            server.check_plugin(&hashed),
            Err(AbiMismatch::Hash { .. })
        ));
    }

    #[test]
    fn stamp_layout_is_fixed() {
        assert_eq!(std::mem::size_of::<AbiStamp>(), 96);
    }

    #[test]
    fn panics_of_a_plugin_come_back_as_errors() {
        struct Broken;
        impl Plugin for Broken {
            fn on_load(&mut self, _ctx: &PluginContext) -> Result<()> {
                panic!("load")
            }
            fn on_enable(&mut self, _ctx: &PluginContext) -> Result<()> {
                panic!("enable")
            }
            fn on_disable(&mut self, _ctx: &PluginContext) -> Result<()> {
                panic!("disable")
            }
        }
        let ctx = PluginContext::new(
            PluginId::from_raw(1),
            PluginDescriptor::new("broken", "1.0.0"),
            Arc::new(crate::test_support::NullServer),
            PathBuf::new(),
            Logger::stderr("broken"),
        );
        let text = |r: Result<()>| r.unwrap_err().to_string();
        let mut plugin = build(|| Broken).ok().unwrap();
        assert_eq!(text(plugin.on_load(&ctx)), "the plugin panicked: load");
        assert_eq!(text(plugin.on_enable(&ctx)), "the plugin panicked: enable");
        assert_eq!(
            text(plugin.on_disable(&ctx)),
            "the plugin panicked: disable"
        );
        let made = build::<Broken>(|| panic!("constructor"));
        assert_eq!(text(made.map(|_| ())), "the plugin panicked: constructor");
    }
}
