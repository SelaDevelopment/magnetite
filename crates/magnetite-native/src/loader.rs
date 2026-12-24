use crate::bus::EventDispatcher;
use crate::commands::CommandTable;
use crate::sched::Scheduler;
use libloading::Library;
use magnetite_api::plugin::{
    AbiMismatch, AbiStamp, HostMemory, LoadOrder, LogLevel, LogSink, Logger, Plugin, PluginContext,
    PluginDescriptor, PluginId, symbols,
};
use magnetite_api::server::Server;
use magnetite_api::tile::TileGeometry;
use parking_lot::Mutex;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

/// Why a plugin was not loaded.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The library could not be opened or lacks the plugin symbols.
    #[error("{0}")]
    Library(String),
    /// The plugin was built for another server build.
    #[error("{0}")]
    Abi(AbiMismatch),
    /// A required plugin is missing.
    #[error("{0}")]
    Dependency(String),
    /// The plugin failed in on_load or on_enable.
    #[error("{0}")]
    Plugin(String),
}

/// Outcome for one library file.
#[derive(Debug)]
pub struct LoadReport {
    /// The file.
    pub path: PathBuf,
    /// The plugin name and version.
    pub result: Result<(String, String), LoadError>,
}

/// An enabled plugin.
pub struct Loaded {
    /// Plugin id.
    pub id: PluginId,
    pub name: String,
    pub version: String,
    plugin: Option<Box<dyn Plugin>>,
    ctx: PluginContext,
}

struct Candidate {
    path: PathBuf,
    lib: Library,
    descriptor: PluginDescriptor,
    create: fn() -> Box<dyn Plugin>,
}

struct TracingSink;

impl LogSink for TracingSink {
    fn log(&self, plugin: &str, level: LogLevel, message: &str) {
        match level {
            LogLevel::Debug => tracing::debug!(target: "plugin", "[{plugin}] {message}"),
            LogLevel::Info => tracing::info!(target: "plugin", "[{plugin}] {message}"),
            LogLevel::Warn => tracing::warn!(target: "plugin", "[{plugin}] {message}"),
            LogLevel::Error => tracing::error!(target: "plugin", "[{plugin}] {message}"),
        }
    }
}

/// Everything native plugins need besides the server facade.
pub struct Runtime {
    /// Event dispatch.
    pub bus: Arc<EventDispatcher>,
    /// Task queues.
    pub sched: Arc<Scheduler>,
    /// Commands.
    pub cmds: Arc<CommandTable>,
    /// The server tick.
    pub tick: Arc<AtomicU64>,
    /// Time plugins spend per tick.
    pub timing: Arc<crate::timing::Timing>,
    plugins: Mutex<Vec<Loaded>>,
    next_id: AtomicU32,
    // Forgets what a plugin registered with the server itself.
    forget: OnceLock<Box<dyn Fn(PluginId) + Send + Sync>>,
}

fn extension() -> &'static str {
    if cfg!(windows) {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

impl Runtime {
    /// Creates the runtime. The server facade is attached once it exists.
    pub fn new(geometry: TileGeometry) -> Arc<Self> {
        let tick = Arc::new(AtomicU64::new(0));
        let timing = Arc::new(crate::timing::Timing::default());
        Arc::new(Self {
            bus: EventDispatcher::new(timing.clone()),
            sched: Scheduler::new(tick.clone(), geometry, timing.clone()),
            cmds: CommandTable::new(),
            tick,
            timing,
            plugins: Mutex::new(Vec::new()),
            next_id: AtomicU32::new(1),
            forget: OnceLock::new(),
        })
    }

    /// Sets what else to do when a plugin goes away.
    pub fn on_remove(&self, forget: Box<dyn Fn(PluginId) + Send + Sync>) {
        let _ = self.forget.set(forget);
    }

    /// Hands the server facade to the parts that call plugins.
    pub fn attach(&self, server: &Arc<dyn Server>) {
        let weak: Weak<dyn Server> = Arc::downgrade(server);
        self.bus.set_server(weak.clone());
        self.sched.set_server(weak.clone());
        self.cmds.set_server(weak);
    }

    /// Names of the enabled plugins.
    pub fn plugin_names(&self) -> Vec<String> {
        self.plugins.lock().iter().map(|p| p.name.clone()).collect()
    }

    fn open(path: &Path) -> Result<Candidate, LoadError> {
        let lib_err = |what: &str, e: libloading::Error| LoadError::Library(format!("{what}: {e}"));
        // Loading a library runs its initializers.
        let lib = unsafe { Library::new(path) }.map_err(|e| lib_err("cannot open", e))?;
        // The symbols are statics and functions written by the magnetite_plugin macro.
        unsafe {
            let stamp: libloading::Symbol<*const AbiStamp> = lib
                .get(format!("{}\0", symbols::ABI_STAMP).as_bytes())
                .map_err(|e| lib_err("not a Magnetite plugin", e))?;
            let stamp = std::ptr::read(*stamp);
            AbiStamp::CURRENT
                .check_plugin(&stamp)
                .map_err(LoadError::Abi)?;
            // The stamp holds API version, rustc version and hash.
            let descriptor: libloading::Symbol<*const PluginDescriptor> = lib
                .get(format!("{}\0", symbols::DESCRIPTOR).as_bytes())
                .map_err(|e| lib_err("missing descriptor", e))?;
            let descriptor = std::ptr::read(*descriptor);
            // The plugin takes over the memory functions before it makes any value.
            let memory: libloading::Symbol<fn(HostMemory)> = lib
                .get(format!("{}\0", symbols::MEMORY).as_bytes())
                .map_err(|e| lib_err("missing memory hook", e))?;
            (*memory)(HostMemory::CURRENT);
            let create: libloading::Symbol<fn() -> Box<dyn Plugin>> = lib
                .get(format!("{}\0", symbols::CREATE).as_bytes())
                .map_err(|e| lib_err("missing constructor", e))?;
            let create = *create;
            Ok(Candidate {
                path: path.to_owned(),
                lib,
                descriptor,
                create,
            })
        }
    }

    /// Loads and enables every plugin library in a folder.
    pub fn load_dir(
        &self,
        server: &Arc<dyn Server>,
        dir: &Path,
        data_root: &Path,
    ) -> Vec<LoadReport> {
        let mut reports = Vec::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return reports;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(extension()))
            .collect();
        files.sort();
        let mut pending = Vec::new();
        for path in files {
            match Self::open(&path) {
                Ok(c) => pending.push(c),
                Err(e) => {
                    tracing::error!("Refusing to load {}: {e}", path.display());

                    reports.push(LoadReport {
                        path,
                        result: Err(e),
                    });
                }
            }
        }
        // Dependencies first.
        while !pending.is_empty() {
            let loaded: Vec<String> = self.plugin_names();
            let names: Vec<&str> = pending.iter().map(|c| c.descriptor.name).collect();
            let ready = |c: &Candidate| {
                c.descriptor
                    .depend
                    .iter()
                    .all(|d| loaded.iter().any(|l| l == d))
                    && c.descriptor
                        .soft_depend
                        .iter()
                        .all(|d| !names.contains(d) || loaded.iter().any(|l| l == d))
                    && !pending
                        .iter()
                        .any(|o| o.descriptor.load_before.contains(&c.descriptor.name))
            };
            let pick = pending
                .iter()
                .position(|c| c.descriptor.load == LoadOrder::Startup && ready(c))
                .or_else(|| pending.iter().position(ready));
            let Some(i) = pick else {
                for c in pending.drain(..) {
                    let missing: Vec<&str> = c
                        .descriptor
                        .depend
                        .iter()
                        .copied()
                        .filter(|d| !self.plugin_names().iter().any(|l| l == d))
                        .collect();
                    let msg = if missing.is_empty() {
                        "circular load order".to_owned()
                    } else {
                        format!("missing required plugin {}", missing.join(", "))
                    };
                    tracing::error!("Refusing to load {}: {msg}", c.path.display());
                    reports.push(LoadReport {
                        path: c.path,
                        result: Err(LoadError::Dependency(msg)),
                    });
                }
                break;
            };
            let c = pending.remove(i);
            let path = c.path.clone();
            let result = self.enable(server, c, data_root);
            if let Err(e) = &result {
                tracing::error!("Could not enable {}: {e}", path.display());
            }
            reports.push(LoadReport { path, result });
        }
        reports
    }

    fn enable(
        &self,
        server: &Arc<dyn Server>,
        c: Candidate,
        data_root: &Path,
    ) -> Result<(String, String), LoadError> {
        let id = PluginId::from_raw(self.next_id.fetch_add(1, Ordering::Relaxed));
        let d = c.descriptor;
        self.bus.name_plugin(id, d.name);
        self.cmds.name_plugin(id, d.name);
        let data_dir = data_root.join(d.name);
        if let Err(e) = std::fs::create_dir_all(&data_dir) {
            tracing::warn!("Could not create the data folder of {}: {e}", d.name);
        }
        let ctx = PluginContext::new(
            id,
            d,
            server.clone(),
            data_dir,
            Logger::new(d.name, Arc::new(TracingSink)),
        );
        let mut plugin = (c.create)();
        let started = catch_unwind(AssertUnwindSafe(|| {
            plugin.on_load(&ctx)?;
            plugin.on_enable(&ctx)
        }));
        // The library stays loaded for the life of the process.
        std::mem::forget(c.lib);
        let failure = match started {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e.to_string()),
            Err(_) => Some("the plugin panicked".to_owned()),
        };
        if let Some(msg) = failure {
            self.remove(id);
            return Err(LoadError::Plugin(msg));
        }
        tracing::info!("Enabled native plugin {} {}", d.name, d.version);
        self.plugins.lock().push(Loaded {
            id,
            name: d.name.to_owned(),
            version: d.version.to_owned(),
            plugin: Some(plugin),
            ctx,
        });
        Ok((d.name.to_owned(), d.version.to_owned()))
    }

    /// Removes everything a plugin registered.
    pub fn remove(&self, id: PluginId) {
        self.bus.remove_plugin(id);
        self.cmds.unregister_plugin(id);
        self.sched.retire_plugin(id);
        self.timing.remove(id);
        if let Some(forget) = self.forget.get() {
            forget(id);
        }
    }

    /// Disables every plugin, newest first, and removes what they registered.
    pub fn disable_all(&self) {
        let mut all = std::mem::take(&mut *self.plugins.lock());
        while let Some(mut p) = all.pop() {
            if let Some(mut plugin) = p.plugin.take() {
                let r = catch_unwind(AssertUnwindSafe(|| plugin.on_disable(&p.ctx)));
                if !matches!(r, Ok(Ok(()))) {
                    tracing::warn!("{} did not disable cleanly", p.name);
                }
                self.remove(p.id);
                // The plugin value came from the library.
                std::mem::forget(plugin);
            }
        }
        self.sched.shutdown();
    }

    /// Listener and task counts of a plugin.
    pub fn counts(&self, plugin: PluginId) -> (u32, u32) {
        (self.bus.count(plugin), self.sched.count(plugin))
    }
}
