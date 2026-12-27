mod admin;
mod advancements;
mod ansi;
mod area;
mod atlas;
mod authlib;
mod bells;
mod block_batches;
mod block_effects;
mod blocks;
mod borders;
mod bosses;
mod bottles;
mod box_lids;
mod camels;
mod chat;
mod chunk_area;
mod class_archive;
mod class_cache;
mod cmd_host;
mod combat;
mod command_blocks;
mod command_facts;
mod commands;
mod compass;
mod conduit;
pub mod config;
mod configuring;
mod console;
mod containers;
mod conversions;
mod cooking;
mod creaking;
mod curses;
mod death_events;
mod deeds;
mod departures;
mod dimension;
mod dispense_entity;
mod dragons;
mod elytra;
mod end_fight;
mod ender_eye;
mod entities;
mod environment;
mod explosion;
mod feeding;
mod fetch_profile;
mod fireballs;
mod fish_bucket;
mod fishing;
mod fresh;
mod game;
mod gameevents;
mod geyser;
mod gm_blocks;
mod grief;
mod herds;
mod hives;
mod host;
mod host_blocks;
mod host_entity_state;
mod host_level;
mod host_loot;
mod host_loot_env;
mod host_mobs;
mod host_ops;
mod host_species;
mod host_templates;
mod host_tiles;
mod host_world;
mod host_world_queries;
mod interact;
mod item_meta;
mod item_slots;
mod jvm_need;
mod kept;
mod kills;
mod known;
mod last_effects;
mod left;
mod legacy_blocks;
mod lent;
mod libraries;
mod life_events;
mod light;
mod locating;
mod log_queue;
mod logins;
mod logs;
mod loot_world;
mod management;
mod maps;
mod memory;
mod menu_asks;
mod menu_events;
mod missing_settings;
mod mob_gear;
mod mob_items;
mod mob_world;
mod mobs;
mod mount_menu;
mod mounts;
mod move_check;
mod names;
mod native_entity;
mod native_plugins;
mod native_world;
mod nautilus;
mod near;
mod new_build;
mod notices;
mod open_files;
mod orbs;
mod pace;
mod packets;
mod paper_info;
mod patrols;
mod pearls;
mod pets;
mod pipelines;
mod piston_push;
mod play_times;
mod player_equip;
mod player_events;
mod player_pose;
mod plugin_boards;
mod plugin_brewing;
mod plugin_client;
mod plugin_commands;
mod plugin_datapacks;
mod plugin_ears;
mod plugin_entity;
mod plugin_entity_api;
mod plugin_entity_ext;
mod plugin_events;
mod plugin_gen;
mod plugin_goals;
mod plugin_hanging;
mod plugin_hooks;
mod plugin_items;
mod plugin_menus;
mod plugin_metrics;
mod plugin_packets;
mod plugin_player;
mod plugin_profile;
mod plugin_registries;
mod plugin_server;
mod plugin_snapshots;
mod plugin_spawn;
mod plugin_stats;
mod plugin_things;
mod plugin_tiles;
mod plugins;
mod poi;
mod portal_hooks;
mod post_process;
mod profile_events;
mod profiler;
mod profiles;
pub mod properties;
mod raids;
mod relations;
mod reload;
mod remote;
mod restart;
mod scan;
mod scores;
mod sections;
mod server_settings;
mod settle;
mod settled;
mod shared_slots;
mod shown_rides;
mod sight;
mod skies;
mod snapshots;
mod spawn_hooks;
mod spawners;
mod spawning;
mod spectate;
mod stats;
mod stews;
mod storage;
mod structure_events;
mod sulfur;
mod survival;
mod tab_text;
mod tablist;
mod texts;
mod textsave;
mod tick_detail;
mod tile_defaults;
mod traders;
mod ui;
mod unloading;
mod updates;
mod vanilla;
mod vehicles;
mod view;
mod villager_life;
mod villagers;
mod waypoints;
mod wear;
mod weather;
mod wind;
mod world_access;
mod world_events;
mod world_identity;
mod world_rules;
mod world_tick;
mod worldgen;
mod worlds;

pub use config::{Args, Config};
pub use logs::{crashed, flush as flush_logs};
pub use restart::restart_if_asked;
pub use updates::look_for_updates;

use magnetite_net::{Net, NetConfig, StatusSource};
use magnetite_text::Component;
use parking_lot::Mutex;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// Live numbers shared with tests and the console.
#[derive(Debug, Clone)]
pub struct Stats {
    /// Smoothed milliseconds per tick.
    pub mspt: f32,
    /// Online players.
    pub players: usize,
    pub active_tiles: usize,
    /// Ticks run.
    pub ticks: u64,
    /// Smoothed milliseconds per tick spent in plugin code on the Server thread.
    pub server_thread_ms: f32,
    /// Plugin log lines at error level.
    pub plugin_errors: usize,
    /// Whether plugins are running.
    pub plugins: bool,
    /// Count of ticks per whole millisecond of tick time.
    pub tick_histogram: Vec<u64>,
    /// Smoothed milliseconds per phase.
    pub phases: [f32; 8],
    /// Slowest milliseconds per phase since start.
    pub phase_peaks: [f32; 8],
    /// Total milliseconds per phase since start.
    pub phase_totals: [f64; 8],
    /// Turns of the tick loop.
    pub loops: u64,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            mspt: 0.0,
            players: 0,
            active_tiles: 0,
            ticks: 0,
            server_thread_ms: 0.0,
            plugin_errors: 0,
            plugins: false,
            tick_histogram: vec![0; 256],
            phases: [0.0; 8],
            phase_peaks: [0.0; 8],
            phase_totals: [0.0; 8],
            loops: 0,
        }
    }
}

/// Handle to a running server.
pub struct Handle {
    /// Bound address.
    pub addr: SocketAddr,
    /// Set to stop the server.
    pub stop: Arc<AtomicBool>,
    /// Live stats.
    pub stats: Arc<Mutex<Stats>>,
    /// Console lines waiting for the main window.
    pub console: Arc<crossbeam::queue::SegQueue<String>>,
    completions: console::CompletionQueue,
    thread: Option<std::thread::JoinHandle<()>>,
    runtime: tokio::runtime::Runtime,
}

/// Seconds plugin listeners on network workers get to end when the server stops.
const WORKER_GRACE: Duration = Duration::from_secs(2);

/// Stack of the tick thread. Entities that ride each other load in calls inside calls.
pub(crate) const TICK_STACK: usize = 16 << 20;

impl Handle {
    /// Stops the server and waits for the tick thread.
    pub fn shutdown(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.wait();
    }

    /// Runs a command as the console in the next main window.
    pub fn command(&self, line: &str) {
        self.console.push(line.to_owned());
    }

    /// Waits until the server stops.
    pub fn wait(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        class_archive::stop();
        self.runtime.shutdown_timeout(WORKER_GRACE);
    }
}

struct Online(Arc<AtomicUsize>);

impl StatusSource for Online {
    fn online(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// A server with its port reserved and the tick loop not started yet.
pub(crate) struct Prepared {
    pub game: game::Game,
    pub runtime: tokio::runtime::Runtime,
    pub addr: SocketAddr,
    pub listener: tokio::net::TcpListener,
    pub stop: Arc<AtomicBool>,
    pub stats: Arc<Mutex<Stats>>,
    pub console: Arc<crossbeam::queue::SegQueue<String>>,
}

/// System properties the Java bridge reads.
pub(crate) fn java_properties(config: &Config) -> Vec<(String, String)> {
    vec![
        ("magnetite.plugins".into(), config.plugins_dir.clone()),
        (
            "magnetite.adapters".into(),
            config.adapters_path().display().to_string(),
        ),
        (
            "magnetite.max-players".into(),
            config.max_players.to_string(),
        ),
        (
            "magnetite.server-dir".into(),
            config.server_dir.display().to_string(),
        ),
        ("magnetite.level-name".into(), config.level_name.clone()),
        // The proxy mode.
        (
            "magnetite.proxy".into(),
            format!("{:?}", config.proxy.mode).to_lowercase(),
        ),
        (
            "magnetite.connection-throttle".into(),
            config.connections.throttle().to_string(),
        ),
        // What is not written for players.
        ("magnetite.not-saved".into(), config.saving.off().join(",")),
        (
            "magnetite.disabled-advancements".into(),
            config.advancements.disabled.join(","),
        ),
    ]
}

/// Sets up logging once.
pub fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_target(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .try_init();
}

/// Sets up vanilla logging to the console and logs/latest.log.
pub fn init_server_logging(dir: &std::path::Path) {
    logs::init(dir);
    logs::install_crash_handler();
}

/// Starts the max-tick-time watchdog of a running server.
pub fn start_watchdog(handle: &Handle, max_tick_ms: i64, dir: &std::path::Path) {
    logs::start_watchdog(max_tick_ms, dir, handle.stats.clone(), handle.stop.clone());
}

/// Prints the vanilla ready line that panels watch for.
pub fn log_ready(addr: SocketAddr, since: std::time::Instant) {
    tracing::info!("Magnetite listening on {addr}");
    tracing::info!(
        "Done ({:.3}s)! For help, type \"help\"",
        since.elapsed().as_secs_f64()
    );
}

/// Reads console lines on a background thread and queues them as commands.
pub fn console(handle: &Handle) {
    console::start(handle.console.clone(), handle.completions.clone());
}

/// Tells whether eula.txt accepts the Minecraft EULA.
pub fn eula_agreed(dir: &std::path::Path) -> bool {
    match vanilla::eula_accepted(&dir.join("eula.txt")) {
        Ok(true) => return true,
        Ok(false) => {}
        Err(e) => tracing::warn!("Failed to load eula.txt ({e})"),
    }
    tracing::info!(
        "You need to agree to the EULA in order to run the server. Go to eula.txt for more info."
    );
    false
}

/// Starts networking and the tick thread.
pub fn start(mut config: Config) -> anyhow::Result<Handle> {
    storage::check_world(&config)?;
    containers::init();
    config.jvm_idle = config.plugins && !jvm_need::jvm_needed(&config);
    if config.jvm_idle {
        jvm_need::make_folders(&config);
        tracing::info!("No plugins found, so Java stays off");
    }
    // Plugins get Mojang authlib and when needed Mojang's server jar downloaded.
    if config.plugins && !config.jvm_idle {
        authlib::fetch(std::path::Path::new(&config.libraries_dir));
        vanilla::prepare(&config);
    }
    let Prepared {
        mut game,
        runtime,
        addr,
        listener,
        stop,
        stats,
        console,
    } = prepare(config)?;
    let stop2 = stop.clone();
    // Returns once plugins are loaded.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let dir = game.config.server_dir.clone();
    let completions = game.admin.completions.clone();
    let net = game.net.clone();
    let thread = std::thread::Builder::new()
        .name("magnetite-tick".into())
        .stack_size(TICK_STACK)
        .spawn(move || {
            magnetite_lattice::raise_tick_thread();
            let run = std::panic::AssertUnwindSafe(|| game.run(&stop2, ready_tx));
            if let Err(p) = std::panic::catch_unwind(run) {
                logs::tick_thread_crashed(&dir, p.as_ref());
                stop2.store(true, Ordering::Relaxed);
                game.end_after_crash();
            }
        })?;
    ready_rx
        .recv()
        .map_err(|_| anyhow::anyhow!("tick thread stopped during startup"))?;
    // Earlier logins would pass the plugins by.
    runtime.spawn(net.listen(listener));
    memory::give_back();
    Ok(Handle {
        addr,
        stop,
        stats,
        console,
        completions,
        thread: Some(thread),
        runtime,
    })
}

/// Name of the network threads.
pub(crate) const NET_THREAD: &str = "magnetite-net";

/// Reserves the port and builds the game without starting the tick loop.
pub(crate) fn prepare(config: Config) -> anyhow::Result<Prepared> {
    let off = config.saving.off();
    if !off.is_empty() {
        tracing::info!("Not saved for players: {}", off.join(", "));
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads((std::thread::available_parallelism().map_or(4, |n| n.get()) / 4).max(2))
        .thread_name(NET_THREAD)
        .enable_all()
        .build()?;
    let online = Arc::new(AtomicUsize::new(0));
    let threshold =
        (config.compression_threshold >= 0).then_some(config.compression_threshold as usize);
    let net = Net::new(
        NetConfig {
            bind: config.bind.parse()?,
            online_mode: config.online_mode,
            compression_threshold: threshold,
            motd: Component::from_legacy(&config.motd),
            max_players: config.max_players,
            code_of_conduct: (!config.code_of_conduct.is_empty())
                .then(|| config.code_of_conduct.clone()),
            motd_raw: config.motd.clone(),
            proxy: config.proxy.resolve(&config.server_dir)?,
            rate_limit: config.rate_limit,
            prevent_proxy: config.prevent_proxy_connections,
            enable_status: config.enable_status,
            hide_online_players: config.hide_online_players,
            enforce_secure_profile: config.enforce_secure_profile && config.online_mode,
            accept_transfers: config.accept_transfers,
            chat_spam_seconds: config.chat_spam_threshold_seconds,
            command_spam_seconds: config.command_spam_threshold_seconds,
            limits: config.connections.limits(open_files::raise()),
            icon: magnetite_net::load_icon(&config.server_dir.join("server-icon.png")),
            status_contact: config.status_contact_details.clone(),
            legacy_status: config.enable_legacy_status,
            allowed_connection_ids: magnetite_net::parse_connection_ids(
                &config.allowed_connection_ids,
            ),
        },
        Arc::new(Online(online.clone())),
    )?;
    if !config.chat_service_keys.is_empty() {
        net.trust_service_keys_der(&config.chat_service_keys)?;
    }
    admin::apply_net(&net, &config)?;
    let listener = runtime.block_on(tokio::net::TcpListener::bind(net.config.bind))?;
    let addr = listener.local_addr()?;

    let stop = Arc::new(AtomicBool::new(false));
    let stats = Arc::new(Mutex::new(Stats::default()));
    let console = Arc::new(crossbeam::queue::SegQueue::new());
    let mut game = game::Game::new(config, net, online, stats.clone(), console.clone());
    profiles::install(&game, runtime.handle());
    admin::start_remote(&mut game, &runtime)?;
    Ok(Prepared {
        game,
        runtime,
        addr,
        listener,
        stop,
        stats,
        console,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_pins_match_the_game_data() {
        use magnetite_data::version;
        assert_eq!(magnetite_api::MINECRAFT_VERSION, version::VERSION_NAME);
        assert_eq!(magnetite_api::PROTOCOL_VERSION, version::PROTOCOL_VERSION);
        assert_eq!(magnetite_api::DATA_VERSION, version::DATA_VERSION);
        assert_eq!(
            crate::vanilla::VERSION,
            version::VERSION_NAME,
            "the server jar pin in vanilla.rs"
        );
    }
}
