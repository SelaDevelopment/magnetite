use crate::commands::TpsTracker;
use crate::entities::{self, TileOut};
use crate::host::{GameHost, HostPlayer, flag};
use crate::move_check::Step;
use crate::packets::Act;
use crate::play_times::PlayTimes;
use crate::plugin_gen::Helper;
use crate::tick_detail::{Clock, Part};
use crate::view::{EntityTracker, Flight, Frame, Outgoing, Snapshot, View, Watch};
use crate::{Config, Stats};
use crossbeam::queue::SegQueue;
use magnetite_api::event::{PlayerJoinEvent, PlayerQuitEvent};
use magnetite_chunkgen::ChunkGen;
use magnetite_command::datapack::PackChoice;
use magnetite_command::rules::id as rule;
use magnetite_command::{Dispatcher, GameMode, Lists, ModeChange, WorldState};
use magnetite_data::entities as entity_types;
use magnetite_data::entity_data::{avatar, living_entity};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::Gone;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_hooks;
use magnetite_entity::fresh::Fresh;
use magnetite_entity::plugin_hooks::{self, ids};
use magnetite_entity::{
    Body, Effect, Entity, Inventory, Store, Vec3, entity_rng, new_item, new_mob, player_type,
    spawned,
};
use magnetite_jvm::{Bridge, EventKind, JvmConfig, Lending};
use magnetite_lattice::{ChunkMap, Lattice, TickTimings, TileLease, TilePos, pool};
use magnetite_net::{Burst, Join, Link, Net};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    self, CustomPayloadPlay, GameEvent, Login, PlayerInfoEntry, PlayerInfoRemove, PlayerPosition,
    PlayerRotation, SetChunkCacheCenter, SetChunkCacheRadius, SetEntityData, SetHeldSlot,
    SetSimulationDistance, SpawnInfo, SystemChat, relative,
};
use magnetite_protocol::types::{BlockPos, DataValue, GlobalPos, ItemStack, MetaValue, PosMoveRot};
use magnetite_text::{Component, NamedColor};
use magnetite_world::{ChunkCell, ChunkPos, FlatGenerator};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// Finished chunks promoted per batch.
const PROMOTE_BATCH: usize = 8;
const PROMOTE_UNTIL_MS: f32 = 40.0;
const PROMOTE_MIN_MS: f32 = 4.0;
// Time a tick spends on joins and on quits before the rest wait for the next tick.
const JOIN_BUDGET: Duration = Duration::from_millis(8);
const QUIT_BUDGET: Duration = Duration::from_millis(8);
// Packets of one player that one tick takes. The rest wait for the next tick.
const MOST_TAKEN: usize = 1000;

/// Player specific state.
pub(crate) struct PlayerSim {
    pub link: Arc<Link>,
    pub awaiting_teleport: Option<i32>,
    /// Tick a rider that does not drive last heard where its vehicle is.
    pub corrected: u64,
    /// How far its vehicle got in one tick.
    pub drive: crate::vehicles::Drive,
    /// Ticks left until a client that never says so counts as showing its world.
    pub loading: u8,
    pub next_teleport: i32,
    /// Server side inventory.
    pub inventory: Inventory,
    /// Creative mode.
    pub creative: bool,
    /// Current game mode.
    pub game_mode: GameMode,
    /// Sprinting.
    pub sprinting: bool,
    /// State shared with plugins.
    pub host: Arc<HostPlayer>,
    /// Health, hunger, experience and effects.
    pub survival: crate::survival::PlayerState,
    /// Open menu and crafting state.
    pub menus: crate::containers::PlayerMenus,
    /// Digging and item use progress.
    pub actions: crate::interact::PlayerActions,
    /// Credits and portal memory.
    pub travel: crate::dimension::PlayerTravel,
    /// Shared map data of the world.
    pub maps: crate::maps::Maps,
    /// Statistics counters.
    pub stats: crate::stats::PlayerStats,
    /// Entity a spectator looks through.
    pub camera: Option<i32>,
    /// Advancement progress and queued triggers.
    pub adv: crate::advancements::PlayerAdv,
    /// Floating ticks for the flying kick.
    pub flying: crate::admin::FlyCheck,
    /// Where plugins last saw the player.
    pub told: crate::move_check::Told,
    /// Tick from which the ground under the player may be sent again.
    pub ground_due: u64,
    /// Plugin facing state vanilla keeps elsewhere or Paper adds.
    pub plugin: crate::plugin_player::PluginPlayer,
    /// Held and worn stacks as other players last saw them.
    pub equip: crate::player_equip::PlayerEquip,
}

/// Any entity in the game.
pub(crate) type GameEntity = Entity<PlayerSim>;

/// Moves a player and tells its client.
pub(crate) fn teleport(e: &mut GameEntity, to: [f64; 3]) {
    teleport_keeping(e, to, [e.yaw, e.pitch], 0);
}

/// A place to go as a client reads it. Values named by the relative flags count from the current ones.
pub(crate) fn relative_place(
    e: &GameEntity,
    to: [f64; 3],
    rot: [f32; 2],
    relative: i32,
) -> PosMoveRot {
    let named = |bit: i32| relative & bit != 0;
    let part = |bit, to: f64, now: f64| if named(bit) { to - now } else { to };
    let turn = |bit, to: f32, now: f32| if named(bit) { to - now } else { to };
    PosMoveRot {
        x: part(relative::X, to[0], e.pos.x),
        y: part(relative::Y, to[1], e.pos.y),
        z: part(relative::Z, to[2], e.pos.z),
        yaw: turn(relative::YAW, rot[0], e.yaw),
        pitch: turn(relative::PITCH, rot[1], e.pitch),
        ..Default::default()
    }
}

/// The speed an entity keeps of a teleport with the relative flags.
pub(crate) fn kept_speed(e: &GameEntity, rot: [f32; 2], relative: i32) -> Vec3 {
    let mut v = e.vel;
    if relative & relative::ROTATE_DELTA != 0 {
        let turn = |now: f32, to: f32| (f64::from(now - to).to_radians() as f32).sin_cos();
        // First up or down and then around.
        let (sin, cos) = turn(e.pitch, rot[1]);
        let (sin, cos) = (f64::from(sin), f64::from(cos));
        v = Vec3::new(v.x, v.y * cos + v.z * sin, v.z * cos - v.y * sin);
        let (sin, cos) = turn(e.yaw, rot[0]);
        let (sin, cos) = (f64::from(sin), f64::from(cos));
        v = Vec3::new(v.x * cos + v.z * sin, v.y, v.z * cos - v.x * sin);
    }
    let part = |bit: i32, v: f64| if relative & bit != 0 { v } else { 0.0 };
    Vec3::new(
        part(relative::DELTA_X, v.x),
        part(relative::DELTA_Y, v.y),
        part(relative::DELTA_Z, v.z),
    )
}

/// Moves a player while the client keeps what the relative flags name.
pub(crate) fn teleport_keeping(e: &mut GameEntity, to: [f64; 3], rot: [f32; 2], relative: i32) {
    let pos = relative_place(e, to, rot, relative);
    e.pos = Vec3::from_array(to);
    e.start_way();
    [e.yaw, e.pitch] = rot;
    let Some(p) = e.player_mut() else {
        return;
    };
    p.survival.put_at(Vec3::from_array(to));
    p.next_teleport += 1;
    p.awaiting_teleport = Some(p.next_teleport);
    p.link.send(&PlayerPosition {
        teleport_id: p.next_teleport,
        pos,
        relative,
    });
}

/// Shared read only context for parallel phases.
pub(crate) struct Shared<'a> {
    pub entities: &'a Store<GameEntity>,
    pub tick: u64,
    pub chat_in: &'a SegQueue<(i32, String)>,
    pub commands: &'a SegQueue<(i32, String)>,
    pub suggestions: &'a SegQueue<(i32, i32, String)>,
    pub bridge: Option<&'a Bridge>,
    pub lending: &'a Lending,
    /// Work tiles hand to the commit phase.
    pub out: &'a Mutex<Vec<TileOut>>,
    /// Time, weather and light facts for block code.
    pub world: crate::blocks::WorldInfo,
    /// Natural spawning caps.
    pub spawn: &'a crate::spawning::SpawnState,
    /// Map data of the server.
    pub maps: &'a crate::maps::Maps,
    /// Operator lists.
    pub lists: &'a Mutex<Lists>,
    /// Chunks within simulation distance of a player.
    pub sim: &'a HashSet<ChunkPos>,
    /// Points of interest of the ticking world.
    pub pois: &'a crate::poi::PoiIndex,
    /// Shulker boxes of the ticking world that are not closed.
    pub lids: &'a crate::box_lids::Lids,
    /// Teams of the scoreboard.
    pub scoreboard: &'a magnetite_command::score::Scoreboard,
    /// State plugins share with the game.
    pub host: &'a GameHost,
    /// The bodies of ender dragons.
    pub dragons: &'a crate::dragons::Dragons,
}

pub(crate) struct Game {
    pub(crate) config: Config,
    pub(crate) net: Arc<Net>,
    pub(crate) chunks: ChunkMap,
    pub(crate) generator: FlatGenerator,
    /// Vanilla terrain.
    pub(crate) chunkgen: Option<ChunkGen>,
    /// Locator bar connections between players.
    pub(crate) waypoints: crate::waypoints::Waypoints,
    pub(crate) entities: Store<GameEntity>,
    pub(crate) views: HashMap<i32, View>,
    // Profile ids of the views.
    pub(crate) view_uuids: HashSet<uuid::Uuid>,
    pub(crate) lattice: Lattice,
    pub(crate) online: Arc<AtomicUsize>,
    // Players were here at the last look.
    had_players: bool,
    pub(crate) stats: Arc<Mutex<Stats>>,
    pub(crate) chat: SegQueue<Component>,
    pub(crate) chat_in: SegQueue<(i32, String)>,
    pub(crate) commands: SegQueue<(i32, String)>,
    pub(crate) host: Arc<GameHost>,
    /// Native Rust plugins.
    pub(crate) native: Arc<crate::native_plugins::NativeHost>,
    pub(crate) bridge: Option<Bridge>,
    pub(crate) lending: Lending,
    pub(crate) tab_adds: Vec<i32>,
    // Views by area for chunk packets.
    pub(crate) view_grid: parking_lot::Mutex<Option<crate::area::ViewGrid>>,
    // Movement that waited for packet plugins.
    held_moves: crate::view::Held,
    // How often movement goes out while packet plugins slow the tick down.
    pub(crate) stretch: crate::pace::Stretch,
    pub(crate) tab_removes: Vec<(i32, uuid::Uuid)>,
    /// Block changes of plugins that still need light and packets.
    pub(crate) gathered: crate::settle::Gathered,
    // Encoded tab list entries of the online players.
    pub(crate) tab: crate::tablist::TabCache,
    pub(crate) load_requests: Mutex<HashSet<ChunkPos>>,
    /// Worlds with chunks plugins wait for since the last tick.
    pub(crate) plugin_loads: Vec<u8>,
    pub(crate) tile_out: Mutex<Vec<TileOut>>,
    /// Entity packets and sounds waiting for the publish phase.
    pub(crate) outbox: Vec<Outgoing>,
    /// Synched data sent to new trackers.
    pub(crate) pairing: HashMap<i32, Arc<Vec<DataValue>>, magnetite_entity::IdBuild>,
    /// Broadcast state per entity.
    pub(crate) trackers: HashMap<i32, EntityTracker, magnetite_entity::IdBuild>,
    /// Which entities each chunk held.
    pub(crate) members: HashMap<u8, crate::view::Members>,
    pub(crate) tick: u64,
    /// Ticks an empty server spent paused.
    pub(crate) paused_ticks: u64,
    pub(crate) spawn: [f64; 3],
    pub(crate) timings: TickTimings,
    /// Phase times of the tick in progress for the metrics.
    pub(crate) laps: Mutex<crate::plugin_metrics::Laps>,
    pub(crate) mspt: f32,
    pub(crate) server_ms: f32,
    pub(crate) dispatcher: Arc<Dispatcher>,
    pub(crate) lists: Arc<Mutex<Lists>>,
    pub(crate) world: WorldState,
    pub(crate) mob_spawn: crate::spawning::SpawnState,
    pub(crate) tps: TpsTracker,
    pub(crate) busy_last: usize,
    pub(crate) console: Arc<SegQueue<String>>,
    pub(crate) suggestions: SegQueue<(i32, i32, String)>,
    pub(crate) stopping: bool,
    /// World folder, saved data and background IO.
    pub(crate) store: crate::storage::WorldStore,
    /// Saved map data.
    pub(crate) maps: crate::maps::Maps,
    /// Running raids.
    pub(crate) raids: crate::raids::Raids,
    /// Bells that rang a moment ago.
    pub(crate) bells: Vec<crate::bells::Rung>,
    /// Boss bars of dragons and withers.
    pub(crate) boss_bars: crate::bosses::BossBars,
    pub(crate) dragons: crate::dragons::Dragons,
    /// What scoreboard objectives follow of the players.
    pub(crate) following: crate::scores::Following,
    /// Lit sulfur cubes with the ticks left on their fuse.
    pub(crate) sulfur_fuses: Vec<(i32, i32)>,
    /// Vehicles with riders and the passenger list clients last saw.
    pub(crate) ridden: HashMap<i32, crate::vehicles::Ridden>,
    /// Weather and spawn the world events saw last.
    pub(crate) world_events: crate::world_events::WorldEvents,
    /// Chunks inside simulation distance and the player chunks they came from.
    pub(crate) sim_set: HashSet<ChunkPos>,
    // Simulated areas per world.
    sim_areas: HashMap<u8, crate::area::SimArea>,
    // World whose simulated chunks sim_set holds.
    sim_dim: u8,
    /// Every world of the server.
    pub(crate) worlds: crate::worlds::Worlds,
    /// Loaded dimensions besides the active one.
    pub(crate) dims: crate::dimension::Dims,
    /// Stronghold searches of thrown eyes of ender.
    pub(crate) eyes: crate::ender_eye::EyeSearch,
    /// Game events waiting for their listeners.
    pub(crate) game_events: crate::gameevents::Pending,
    /// RCON, management server and pause state.
    pub(crate) admin: crate::admin::Admin,
}

impl Game {
    pub fn new(
        mut config: Config,
        net: Arc<Net>,
        online: Arc<AtomicUsize>,
        stats: Arc<Mutex<Stats>>,
        console: Arc<SegQueue<String>>,
    ) -> Self {
        crate::plugin_things::install();
        crate::grief::install();
        crate::loot_world::install();
        let workers = if config.workers == 0 {
            std::thread::available_parallelism().map_or(4, |n| n.get())
        } else {
            config.workers
        };
        let flat = FlatGenerator::default();
        let mut spawn = [0.5, flat.surface_y() as f64, 0.5];
        let mut world = crate::commands::initial_world(&config, spawn);
        world.idle_timeout = config.player_idle_timeout;
        let ping_command = config.commands.ping;
        // Paper sends the minecraft prefixed aliases of every vanilla command.
        let namespaced = config.plugins;
        let jvm = config.plugins && !config.jvm_idle;
        let mut store = crate::storage::WorldStore::open(&config);
        if store.saved_hardcore() {
            config.hardcore = true;
        }
        if store.existed {
            store.apply(&mut world);
        }
        // Worker threads read the rules from here.
        crate::survival::rules::apply(&world.cmd.rules, world.difficulty as u8);
        if store.existed {
            spawn = [
                world.spawn[0] as f64 + 0.5,
                world.spawn[1] as f64,
                world.spawn[2] as f64 + 0.5,
            ];
        }
        // The max-world-size key caps every border.
        world.cmd.border.absolute_max = config.max_world_size;
        magnetite_command::function::set_function_permission_level(
            config.function_permission_level,
        );
        magnetite_anvil::set_sync_writes(config.sync_chunk_writes);
        store.time.store(world.game_time, Ordering::Relaxed);
        let mut worlds = crate::worlds::Worlds::default();
        let wanted = |env| match env {
            crate::worlds::Env::Nether => config.worlds.nether,
            crate::worlds::Env::End => config.worlds.end,
            _ => true,
        };
        let plan = |key: &str| store.plan(key);
        for d in crate::worlds::vanilla(&config, world.seed, config.hardcore, plan) {
            if wanted(d.env) {
                worlds.insert(d);
            }
        }
        if !store.existed {
            let available: Vec<String> =
                magnetite_command::datapack::load_packs(&store.root.join("datapacks"))
                    .into_iter()
                    .map(|p| p.id)
                    .collect();
            if let Some(list) = crate::admin::initial_packs(
                &available,
                &config.initial_enabled_packs,
                &config.initial_disabled_packs,
            ) {
                world.cmd.pack_choice = Some(PackChoice {
                    on: list,
                    off: Some(config.initial_disabled_packs.clone()),
                });
                world.cmd.dirty = true;
            }
        }
        for d in crate::worlds::load_packs(
            &store.root,
            world.cmd.pack_choice.as_ref(),
            &config.level_name,
            world.seed,
            config.generate_structures,
        ) {
            tracing::info!("data pack dimension {} is ready", d.key);
            worlds.insert(d);
        }
        store.set_generators(&worlds);
        worlds.follow(world.respawn.as_ref());
        let others = worlds.defs.values().filter(|d| d.id != 0);
        for d in others.filter(|_| store.existed) {
            crate::world_rules::load(&store.files, &store.root, &d.key, true, &mut world);
            crate::skies::load(&store.files, &store.root, &d.key, true, &mut world);
        }
        let main = crate::worldgen::main_world(&config, &worlds, &store);
        if !store.existed {
            world.spawn = main.spawn(&mut ());
            spawn = crate::worlds::middle(world.spawn);
        }
        if !store.existed {
            store.save_level(&world);
        }
        let lists = Arc::new(Mutex::new(Lists::load(
            &config.server_dir,
            config.white_list,
            config.op_permission_level,
        )));
        let entities = Store::default();
        let host = Arc::new(GameHost::new(lists.clone(), entities.id_source()));
        let _ = host.saves.set(store.saved_players());
        let _ = host.world_files.set(store.world_files());
        let _ = host.net.set(net.clone());
        let maps = Arc::new(Mutex::new({
            let mut m = crate::maps::MapStore::new(store.root.clone());
            m.atlas
                .extend(main.atlas.map(|a| (crate::dimension::OVERWORLD, a)));
            if let Some(w) = main.water {
                m.set_water(w);
            }
            m
        }));
        let _ = host.maps.set(maps.clone());
        crate::chat::install_hooks(&net, lists.clone(), host.plugin_tree.clone());
        let native = crate::native_plugins::NativeHost::new(host.clone(), &config);
        net.set_packet_tap(native.packet_tap());
        host.max_players
            .store(config.max_players, Ordering::Relaxed);
        host.enforce_whitelist
            .store(config.enforce_whitelist, Ordering::Relaxed);
        net.set_gate(Arc::new(crate::logins::Gate {
            lists: lists.clone(),
            online: online.clone(),
            host: host.clone(),
            world_dir: store.root.clone(),
            prefetch: store.prefetch.clone(),
        }));
        Self {
            had_players: true,
            config,
            net,
            chunks: ChunkMap::default(),
            generator: main.generator,
            chunkgen: main.chunkgen,
            waypoints: Default::default(),
            entities,
            views: HashMap::new(),
            view_uuids: HashSet::new(),
            lattice: Lattice::new(workers),
            online,
            stats,
            chat: SegQueue::new(),
            chat_in: SegQueue::new(),
            commands: SegQueue::new(),
            host,
            native,
            bridge: None,
            lending: Lending::default(),
            tab_adds: Vec::new(),
            view_grid: parking_lot::Mutex::new(None),
            held_moves: Default::default(),
            stretch: Default::default(),
            tab_removes: Vec::new(),
            gathered: Default::default(),
            tab: Default::default(),
            load_requests: Mutex::new(HashSet::new()),
            plugin_loads: Vec::new(),
            tile_out: Mutex::new(Vec::new()),
            outbox: Vec::new(),
            pairing: HashMap::default(),
            trackers: HashMap::default(),
            members: HashMap::new(),
            tick: 0,
            paused_ticks: 0,
            spawn,
            timings: TickTimings::default(),
            laps: Default::default(),
            mspt: 0.0,
            server_ms: 0.0,
            dispatcher: Arc::new(Dispatcher::with_options(ping_command, namespaced, jvm)),
            lists,
            world,
            mob_spawn: Default::default(),
            tps: TpsTracker::new(),
            busy_last: 0,
            console,
            suggestions: SegQueue::new(),
            stopping: false,
            maps,
            raids: crate::raids::Raids::load(&store.root),
            bells: Vec::new(),
            boss_bars: Default::default(),
            dragons: Default::default(),
            following: Default::default(),
            sulfur_fuses: Vec::new(),
            ridden: HashMap::new(),
            world_events: Default::default(),
            sim_set: HashSet::new(),
            sim_areas: HashMap::new(),
            sim_dim: 0,
            store,
            worlds,
            dims: crate::dimension::Dims::new(),
            eyes: Default::default(),
            game_events: Default::default(),
            admin: Default::default(),
        }
    }

    /// Forgets the simulated area of a world that unloaded.
    pub(crate) fn forget_sim_area(&mut self, dim: u8) {
        if self.sim_dim != dim {
            self.sim_areas.remove(&dim);
        }
    }

    // The tick thread becomes the Server thread when plugins are enabled.
    pub(crate) fn start_bridge(&mut self) {
        if !self.config.plugins || self.config.jvm_idle || self.bridge.is_some() {
            return;
        }
        let libraries = std::path::PathBuf::from(&self.config.libraries_dir);
        // A release binary carries the bridge and unpacks it on first start.
        match crate::libraries::install(&libraries) {
            Ok(true) => tracing::info!("installed bridge libraries into {}", libraries.display()),
            Ok(false) => {}
            Err(e) => tracing::warn!(
                "could not install bridge libraries into {}: {e}",
                libraries.display()
            ),
        }
        if !libraries.is_dir() {
            tracing::warn!(
                "plugins disabled, no bridge libraries at {}",
                libraries.display()
            );
            return;
        }
        // Mojang authlib.
        let authlib = crate::authlib::locate(&libraries);
        if authlib.is_some() {
            tracing::info!(
                "Mojang authlib {} is on the plugin class path",
                crate::authlib::VERSION
            );
        }
        // Without authlib a marker of its profile type keeps player classes reflectable.
        let mut extra_jars: Vec<_> = authlib
            .or_else(|| crate::authlib::absent_marker(&libraries))
            .into_iter()
            .collect();
        // Mojang's server jar goes last.
        let tail_jars = crate::vanilla::jars()
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        // Without it a marker of the server types keeps the Bukkit classes reflectable.
        if tail_jars.is_empty() {
            extra_jars.extend(crate::vanilla::absent_marker(&libraries));
        }
        let mut properties = crate::java_properties(&self.config);
        if !tail_jars.is_empty() {
            properties.push(("magnetite.vanilla".into(), "true".into()));
        }
        let vanilla = !tail_jars.is_empty();
        let mut config = JvmConfig {
            java_home: (!self.config.java_home.is_empty())
                .then(|| self.config.java_home.clone().into()),
            libraries,
            extra_jars,
            tail_jars,
            properties,
            args: self.config.jvm_args.clone(),
        };
        config.add_defaults();
        if vanilla {
            crate::class_cache::use_patched(&mut config);
        }
        let recording = self
            .config
            .class_archive
            .then(|| crate::class_archive::prepare(&mut config))
            .flatten();
        for dir in [
            std::path::PathBuf::from(&self.config.plugins_dir),
            self.config.adapters_path(),
        ] {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                tracing::warn!("could not create {}: {e}", dir.display());
            }
        }
        // Plugins may read the world and create worlds while they enable.
        self.publish_for_plugins();
        self.publish_worlds();
        crate::world_access::bind(self);
        let _ = self
            .host
            .command_roots
            .set(self.dispatcher.roots().to_vec());
        let host = self.host.clone();
        let started = crate::world_access::plugin_code(self, || Bridge::start(&config, host));
        crate::class_archive::started(&config.libraries);
        self.send_gathered();
        crate::world_access::unbind();
        match started {
            Ok(b) => {
                if let Some(recording) = recording {
                    crate::class_archive::make_later(recording, self.online.clone());
                }
                let _ = self.host.bridge.set(b);
                crate::plugin_events::init(b);
                crate::fresh::init(self.host.clone());
                crate::structure_events::init(b);
                if let Some(p) = self.host.profiles.get() {
                    p.events.install(Box::new(move |id, payload| {
                        b.listening(id).then(|| b.event(id, payload)).flatten()
                    }));
                }
                crate::pipelines::install(&self.net, b);
                crate::plugin_ears::install(&self.net, b, self.host.ears.clone());
                self.net
                    .set_ping_hook(Arc::new(crate::world_events::PingHook(b)));
                self.net.set_connection_hook(Arc::new(crate::logins::Hook {
                    bridge: b,
                    host: self.host.clone(),
                }));
                self.bridge = Some(b);
            }
            Err(e) => tracing::error!("plugins disabled, bridge failed to start: {e:#}"),
        }
    }

    pub fn run(&mut self, stop: &AtomicBool, ready: std::sync::mpsc::Sender<()>) {
        // Plugin block reads work on this thread outside the tile stages.
        crate::world_access::open(&self.chunks);
        crate::plugin_events::mark_main();
        self.start_native();
        self.start_bridge();
        let _ = ready.send(());
        // The start leaves much unused memory behind.
        self.give_memory_back();
        let mut next = Instant::now();
        let mut last_log = Instant::now();
        let mut last_end = Instant::now();
        // Phase sums.
        let mut window = ([0f64; 8], 0u64, 0f32, [0f32; 8], 0f64);
        crate::tick_detail::enable(tracing::enabled!(tracing::Level::DEBUG));
        while !stop.load(Ordering::Relaxed) {
            let sprinting = self.world.cmd.tick.begin_tick();
            let start = Instant::now();
            crate::tick_detail::tick_begin();
            if self.paused_for_empty(sprinting) {
                self.paused_tick();
            } else {
                crate::world_access::begin_tick(self);
                self.tick_once();
                crate::world_access::end_tick();
            }
            self.host.desk.rest();
            self.world.cmd.tick.end_tick();
            let ms = start.elapsed().as_secs_f32() * 1000.0;
            crate::tick_detail::tick_end(ms);
            self.native.note_tick_time(start.elapsed());
            self.tps.record(start, ms as f64);
            self.host.meter.tick(start, ms);
            self.profile_tick((f64::from(ms) * 1.0e6) as u64);
            if self.stopping {
                stop.store(true, Ordering::Relaxed);
            }
            self.mspt = self.mspt * 0.95 + ms * 0.05;
            {
                let mut s = self.stats.lock();
                s.loops += 1;
                s.mspt = self.mspt;
                s.players = self.views.len();
                s.active_tiles = self.timings.active_tiles;
                s.ticks = self.tick;
                s.server_thread_ms = self.server_ms;
                s.plugin_errors = self.host.errors.load(Ordering::Relaxed);
                s.plugins = self.bridge.is_some();
                for (i, ms) in self.timings.phases.iter().enumerate() {
                    s.phases[i] = s.phases[i] * 0.95 + ms * 0.05;
                    s.phase_peaks[i] = s.phase_peaks[i].max(*ms);
                    s.phase_totals[i] += f64::from(*ms);
                }
                s.tick_histogram[(ms as usize).min(255)] += 1;
            }
            for (sum, ms) in window.0.iter_mut().zip(self.timings.phases) {
                *sum += f64::from(ms);
            }
            window.1 += 1;
            window.4 += f64::from(ms);
            if ms > window.2 {
                window.2 = ms;
                window.3 = self.timings.phases;
            }
            if last_log.elapsed() > Duration::from_secs(30) {
                last_log = Instant::now();
                self.give_memory_back();
                let n = window.1.max(1) as f64;
                let p = window.0.map(|t| t / n);
                // Tick stats for profiling.
                tracing::debug!(
                    "mspt {:.2} | avg {:.2} | max {:.1} | players {} | entities {} | tiles {} | chunks {} | P0 {:.2} P1 {:.2} P2 {:.2} P3 {:.2} P4 {:.2} P5 {:.2} P6 {:.2} P7 {:.2}",
                    self.mspt,
                    window.4 / n,
                    window.2,
                    self.views.len(),
                    self.entities.len(),
                    self.timings.active_tiles,
                    self.chunks.len(),
                    p[0],
                    p[1],
                    p[2],
                    p[3],
                    p[4],
                    p[5],
                    p[6],
                    p[7]
                );
                if let Some(line) = crate::tick_detail::report(window.1) {
                    let w = window.3.map(|ms| format!("{ms:.1}")).join(" ");
                    tracing::debug!("{line} | slowest tick phases {w}");
                }
                window = ([0f64; 8], 0, 0.0, [0f32; 8], 0.0);
            }
            next += Duration::from_nanos(self.world.cmd.tick.nanos_per_tick());
            let now = Instant::now();
            let worked = now - start;
            if sprinting {
                next = now;
            } else if next > now {
                self.idle(next);
            } else if now - next > Duration::from_secs(2) {
                // Too far behind; skip ahead instead of catching up.
                next = now;
            }
            let ended = Instant::now();
            let full = ended - last_end;
            last_end = ended;
            self.debug_tick_sample(crate::admin::tick_sample(full, worked, ended - now));
        }
        for step in Self::LAST_STEPS {
            step(self);
        }
    }

    // What a server does before it ends.
    const LAST_STEPS: [fn(&mut Self); 5] = [
        |g| g.management_stopping(),
        Self::stop_plugins,
        Self::save_on_stop,
        |g| g.save_profiles(),
        Self::send_everyone_off,
    ];

    /// Stops the plugins and saves what a failed tick left. A step that fails too is left out.
    pub(crate) fn end_after_crash(&mut self) {
        // Nothing changed before the first tick.
        if self.stats.lock().loops == 0 {
            return;
        }
        crate::world_access::end_tick();
        crate::world_access::set_stage(None);
        crate::world_access::open(&self.chunks);
        for step in Self::LAST_STEPS {
            let run = std::panic::AssertUnwindSafe(|| step(self));
            if std::panic::catch_unwind(run).is_err() {
                tracing::error!("Could not end the server in order after the crash");
            }
        }
    }

    fn send_everyone_off(&mut self) {
        for v in self.views.values() {
            v.link.disconnect(Component::translate(
                "multiplayer.disconnect.server_shutdown",
                vec![],
            ));
        }
    }

    // Disables the plugins and lands what they change while they stop.
    fn stop_plugins(&mut self) {
        crate::world_access::bind(self);
        self.native.shutdown();
        if let Some(b) = self.bridge {
            crate::world_access::plugin_code(self, || b.shutdown());
        }
        self.native_ops();
        self.land_changes();
        self.land_batches(Duration::MAX);
        crate::world_access::unbind();
    }

    // Sleeps until the next tick and does what waits for this thread in between.
    fn idle(&mut self, until: Instant) {
        const STEP: Duration = Duration::from_millis(2);
        // Work often leads to more of it at once.
        const QUICK: Duration = Duration::from_micros(500);
        const BUSY: u32 = 20;
        let mut quick = 0;
        while until.saturating_duration_since(Instant::now()) > STEP {
            let lit = self.light_while_idle(until);
            if !lit {
                if !crate::plugin_packets::watched() && !crate::plugin_gen::populates() {
                    break;
                }
                quick = u32::saturating_sub(quick, 1);
                std::thread::sleep(if quick > 0 { QUICK } else { STEP });
            }
            crate::plugin_gen::help(self, until.saturating_duration_since(Instant::now()));
            let came = self.load_while_idle(until);
            if crate::plugin_packets::take_waiting() || came {
                quick = BUSY;
                crate::world_access::bind(self);
                if let Some(b) = self.bridge {
                    crate::plugin_hooks::flush();
                    crate::world_access::plugin_code(self, || b.run_tasks(-1));
                    self.send_gathered();
                }
                crate::world_access::unbind();
            }
        }
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    }

    // While paused only connections, console and remote commands run.
    pub(crate) fn paused_tick(&mut self) {
        self.host.bury();
        let _native = self
            .native
            .enter(magnetite_api::tick::ExecutionContext::ServerThread);
        while let Some(join) = self.net.joins.pop() {
            self.join(join);
        }
        crate::world_access::bind(self);
        self.run_errands();
        self.apply_server_ops();
        while let Some(line) = self.console.pop() {
            self.console_line(&line);
        }
        self.console_completions();
        self.rcon_tick();
        self.profile_lookups();
        self.management_tick();
        // Plugin tasks keep running while paused.
        self.paused_ticks += 1;
        self.host
            .tick
            .store(self.plugin_tick() as i64, Ordering::Relaxed);
        self.native.begin_tick(self.plugin_tick(), &self.config);
        self.native_stage(crate::native_plugins::Stage::Global);
        self.host.desk.begin(3);
        self.tile_tasks();
        self.host.desk.begin(6);
        self.land_batches(crate::block_batches::BUDGET);
        self.plugin_tasks();
        self.native_ops();
        self.finish_batches();
        self.native_stage(crate::native_plugins::Stage::MainWindow);
        self.stopping |= self.native.stop_requested();
        self.sync_plugins(false);
        self.publish_snapshots();
        crate::world_access::unbind();
    }

    // Returns memory after worlds were made and after the last player left.
    fn give_memory_back(&mut self) {
        for made in self.dims.waiting_generators().chain(&self.chunkgen) {
            made.after_work(crate::memory::give_back);
        }
        magnetite_inventory::recipe::forget_files();
        let players = !self.views.is_empty();
        if self.had_players && !players {
            crate::memory::give_back();
        }
        self.had_players = players;
    }

    /// The tick plugins see.
    pub(crate) fn plugin_tick(&self) -> u64 {
        self.tick + self.paused_ticks
    }

    /// Runs the plugin scheduler for one tick.
    fn plugin_tasks(&mut self) {
        if let Some(b) = self.bridge {
            crate::plugin_hooks::flush();
            crate::plugin_gen::help_in_window(self);
            let tick = self.plugin_tick() as i64;
            crate::world_access::plugin_code(self, || b.run_tasks(tick));
        }
    }

    fn tick_once(&mut self) {
        self.host.bury();
        self.tick += 1;
        self.host
            .tick
            .store(self.plugin_tick() as i64, Ordering::Relaxed);
        self.native.begin_tick(self.plugin_tick(), &self.config);
        let _native = self
            .native
            .enter(magnetite_api::tick::ExecutionContext::ServerThread);
        self.begin_laps();
        let mut t = [0f32; 8];
        let mut phase = |i: usize, start: Instant| t[i] = start.elapsed().as_secs_f32() * 1000.0;

        let s = Instant::now();
        self.host.desk.begin(0);
        let tiles = self.ingest();
        phase(0, s);
        self.lap(0);

        let s = Instant::now();
        self.host.desk.begin(1);
        self.global();
        self.native_stage(crate::native_plugins::Stage::Global);
        phase(1, s);
        self.lap(1);

        let s = Instant::now();
        self.host.desk.begin(2);
        let world = self.world_info();
        {
            let shared = Shared {
                entities: &self.entities,
                tick: self.tick,
                chat_in: &self.chat_in,
                commands: &self.commands,
                suggestions: &self.suggestions,
                bridge: self.bridge.as_ref(),
                lending: &self.lending,
                out: &self.tile_out,
                world,
                spawn: &self.mob_spawn,
                maps: &self.maps,
                lists: &self.lists,
                sim: &self.sim_set,
                pois: &self.dims.cur.pois,
                lids: &self.dims.cur.lids,
                scoreboard: &self.world.cmd.scoreboard,
                host: &self.host,
                dragons: &self.dragons,
            };
            let native = self.native.clone();
            let stage = |lease: &mut TileLease<'_>| {
                let _n =
                    native.stage_guard(lease.tile(), magnetite_api::tick::Phase::Players, lease);
                players_stage(lease, &shared)
            };
            let serve = self.bridge.is_some().then_some(&self.lending);
            run_tiles(&self.lattice, serve, &mut self.chunks, &tiles, stage);
        }
        let mut c = Clock::start();
        self.flush_player_events();
        c.lap(Part::PlayerEvents);
        phase(2, s);
        self.lap(2);

        let s = Instant::now();
        self.host.desk.begin(3);
        self.tile_tasks();
        {
            let shared = Shared {
                entities: &self.entities,
                tick: self.tick,
                chat_in: &self.chat_in,
                commands: &self.commands,
                suggestions: &self.suggestions,
                bridge: self.bridge.as_ref(),
                lending: &self.lending,
                out: &self.tile_out,
                world,
                spawn: &self.mob_spawn,
                maps: &self.maps,
                lists: &self.lists,
                sim: &self.sim_set,
                pois: &self.dims.cur.pois,
                lids: &self.dims.cur.lids,
                scoreboard: &self.world.cmd.scoreboard,
                host: &self.host,
                dragons: &self.dragons,
            };
            if self.world.cmd.tick.runs {
                let native = self.native.clone();
                let stage = |lease: &mut TileLease<'_>| {
                    let _n =
                        native.stage_guard(lease.tile(), magnetite_api::tick::Phase::World, lease);
                    native.lease_tasks(crate::native_plugins::Stage::World, lease, &shared);
                    let _e = crate::plugin_events::enter(&shared, lease);
                    crate::world_tick::world_stage(lease, &shared)
                };
                let serve = self.bridge.is_some().then_some(&self.lending);
                run_tiles(&self.lattice, serve, &mut self.chunks, &tiles, stage);
            }
        }
        phase(3, s);
        self.lap(3);

        let s = Instant::now();
        self.host.desk.begin(4);
        let mut c = Clock::start();
        self.begin_spawning();
        c.lap(Part::Spawning);
        self.plan_paths_again();
        {
            let shared = Shared {
                entities: &self.entities,
                tick: self.tick,
                chat_in: &self.chat_in,
                commands: &self.commands,
                suggestions: &self.suggestions,
                bridge: self.bridge.as_ref(),
                lending: &self.lending,
                out: &self.tile_out,
                world,
                spawn: &self.mob_spawn,
                maps: &self.maps,
                lists: &self.lists,
                sim: &self.sim_set,
                pois: &self.dims.cur.pois,
                lids: &self.dims.cur.lids,
                scoreboard: &self.world.cmd.scoreboard,
                host: &self.host,
                dragons: &self.dragons,
            };
            let native = self.native.clone();
            let stage = |lease: &mut TileLease<'_>| {
                let _n =
                    native.stage_guard(lease.tile(), magnetite_api::tick::Phase::Entities, lease);
                native.lease_tasks(crate::native_plugins::Stage::Entities, lease, &shared);
                let _e = crate::plugin_events::enter(&shared, lease);
                entities::entities_stage(lease, &shared)
            };
            let serve = self.bridge.is_some().then_some(&self.lending);
            run_tiles(&self.lattice, serve, &mut self.chunks, &tiles, stage);
        }
        phase(4, s);
        self.lap(4);
        self.lap_tiles();

        let s = Instant::now();
        self.host.desk.begin(5);
        let mut c = Clock::start();
        self.lattice.commit(&mut self.chunks);
        c.lap(Part::Commit);
        self.apply_teleports();
        c.lap(Part::Teleports);
        self.apply_tile_work();
        c.lap(Part::TileWork);
        crate::vehicles::tick(self);
        c.lap(Part::Vehicles);
        self.entity_block_hooks();
        c.lap(Part::BlockHooks);
        self.block_effects();
        c.lap(Part::BlockEffects);
        self.dragons_tick();
        c.lap(Part::Bosses);
        self.portal_tick();
        c.lap(Part::Portals);
        self.save_tick();
        c.lap(Part::Save);
        self.tick_dims();
        c.lap(Part::Dims);
        crate::survival::global_tick(self);
        c.lap(Part::Survival);
        crate::maps::tick(self);
        c.lap(Part::Maps);
        let runs = self.world.cmd.tick.runs;
        if runs {
            crate::raids::tick(self);
            self.bells_tick();
            self.lids_tick();
        }
        c.lap(Part::Raids);
        if runs {
            crate::traders::tick(self);
        }
        c.lap(Part::Traders);
        self.compass_tick();
        c.lap(Part::Compass);
        crate::ender_eye::tick(self);
        c.lap(Part::EnderEye);
        crate::stats::vehicle_tick(self);
        c.lap(Part::VehicleStats);
        crate::bosses::tick(self);
        c.lap(Part::Bosses);
        if runs {
            crate::spawners::tick(self);
        }
        c.lap(Part::Spawners);
        if runs {
            crate::hives::tick(self);
        }
        c.lap(Part::Hives);
        self.sync_plugins(true);
        c.lap(Part::Plugins);
        phase(5, s);
        self.lap(5);

        let s = Instant::now();
        self.host.desk.begin(6);
        self.main_window();
        phase(6, s);
        self.lap(6);

        let s = Instant::now();
        self.host.desk.begin(7);
        self.publish();
        self.publish_snapshots();
        let mut c = Clock::start();
        self.native_mirror();
        c.lap(Part::Mirror);
        phase(7, s);
        self.lap(7);
        self.end_laps();

        let lent = self.lending.take_busy_ns() as f32 / 1.0e6;
        if self.bridge.is_some() {
            self.server_ms = self.server_ms * 0.95 + (t[1] + t[6] + lent) * 0.05;
        }
        self.timings.phases = t;
        self.timings.active_tiles = tiles.iter().map(Vec::len).sum();
        self.note_ticked(tiles);
        self.busy_last = self.lattice.take_busy();
    }

    pub(crate) fn ensure_chunk(&mut self, pos: ChunkPos) {
        if !self.chunks.contains_key(&pos)
            && let Some(cg) = self.chunkgen.clone()
        {
            // The worker that would make the chunk waits for the call that runs now.
            if crate::plugin_gen::helps() {
                return;
            }
            self.sync_old_chunks();
            self.sync_edge_chunks(&[pos]);
            // Rare path for teleports and spawns into unknown land.
            let chunk = cg.generate_now(pos, &mut Helper::new(self, &cg));
            let fresh = chunk.generated;
            let entities = cg.take_entities(pos);
            self.chunks.insert(pos, Box::new(ChunkCell::new(chunk)));
            self.light_added(&[pos]);
            self.spawn_saved_entities(vec![(pos, entities)]);
            if fresh {
                self.spawn_original_mobs(pos);
            }
            self.chunk_loaded_event(pos, fresh);
            self.post_process_ready(&[pos]);
        }
        if !self.chunks.contains_key(&pos) {
            let time = self.world.game_time;
            let generator = &self.generator;
            let fresh = self.populate_fresh(pos);
            let dim = self.dims.active;
            let world = (dim, self.world_seed(dim));
            let fallback = crate::storage::flat_noise(generator, dim);
            let make = || generator.generate(pos);
            let (mut chunk, entities) = crate::storage::load_or_generate(
                &self.store.chunks,
                world,
                pos,
                time,
                (make, &fallback),
            );
            chunk.unsaved |= fresh;
            self.chunks.insert(pos, Box::new(ChunkCell::new(chunk)));
            self.light_added(&[pos]);
            self.spawn_saved_entities(vec![(pos, entities)]);
            self.chunk_loaded_event(pos, fresh);
            self.post_process_ready(&[pos]);
        }
    }

    // Tells plugins about a chunk that just loaded.
    fn chunk_loaded_event(&mut self, pos: ChunkPos, fresh: bool) {
        let dim = self.dims.active;
        crate::plugin_events::chunk_loaded(dim, pos.x, pos.z, fresh);
        self.chunk_entities_event(pos, true);
        if fresh {
            crate::plugin_events::chunk_populated(dim, pos.x, pos.z);
        }
    }

    // Tells plugins which entities loaded with a chunk or leave with it.
    pub(crate) fn chunk_entities_event(&mut self, pos: ChunkPos, loaded: bool) {
        if !crate::plugin_events::listening(magnetite_jvm::events::CHUNK_ENTITIES) {
            return;
        }
        let Some(cell) = self.chunks.get_mut(&pos) else {
            return;
        };
        let mut ids = cell.inner_mut().entities.clone();
        ids.retain(|&id| self.entities.get(id).is_some_and(|e| !e.is_player()));
        crate::plugin_events::chunk_entities(self.dims.active, pos.x, pos.z, loaded, &ids);
    }

    // True when old block populators wait for a never saved flat chunk.
    fn populate_fresh(&self, pos: ChunkPos) -> bool {
        crate::plugin_events::listening(magnetite_jvm::events::CHUNK_POPULATE)
            && !self.store.chunks.exists(pos)
    }

    // Player positions and head yaws.
    fn player_focus(&self) -> Vec<(f64, f64, f32)> {
        self.world_views()
            .map(|(id, _)| id)
            .filter_map(|&id| self.entities.published(id))
            .map(|p| {
                let s = p.read();
                (s.x, s.z, s.head_yaw)
            })
            .collect()
    }

    /// Chunk positions of online players.
    fn player_chunks(&self) -> Vec<ChunkPos> {
        let mut out: Vec<ChunkPos> = self
            .world_views()
            .map(|(id, _)| id)
            .filter_map(|&id| self.entities.published(id))
            .map(|p| {
                let s = p.read();
                ChunkPos::new(s.chunk_x, s.chunk_z)
            })
            .collect();
        // Players crowd into few chunks.
        out.sort_unstable();
        out.dedup();
        out
    }

    // P0 handles joins, quits, chunk loading and the active tile set.
    fn ingest(&mut self) -> [Vec<TilePos>; 4] {
        self.net.idle_timeout_secs.store(
            self.world.idle_timeout.saturating_mul(60),
            Ordering::Relaxed,
        );
        let mut c = Clock::start();
        // A crowd that logs in or out at once is spread over a few ticks.
        let started = Instant::now();
        let mut n = 0;
        while let Some(join) = self.net.joins.pop() {
            self.join(join);
            n += 1;
            if n >= 4 && started.elapsed() > JOIN_BUDGET {
                break;
            }
        }
        c.lap(Part::Joins);
        let closed: Vec<i32> = self
            .views
            .iter()
            .filter(|(_, v)| v.link.is_closed())
            .map(|(&id, _)| id)
            .collect();
        let started = Instant::now();
        for (n, id) in closed.into_iter().enumerate() {
            if n >= 16 && started.elapsed() > QUIT_BUDGET {
                break;
            }
            self.quit(id);
        }
        c.lap(Part::Quits);
        self.enter(crate::dimension::OVERWORLD);
        self.run_errands();
        self.ingest_world()
    }

    // The chunk loading and tile set of the active world.
    pub(crate) fn ingest_world(&mut self) -> [Vec<TilePos>; 4] {
        let mut c = Clock::start();
        let spare = (PROMOTE_UNTIL_MS - self.mspt).max(PROMOTE_MIN_MS);
        self.plugin_loads.retain(|&dim| dim != self.dims.active);
        self.take_chunks(Duration::from_secs_f32(spare / 1000.0));
        c.lap(Part::ChunkLoad);
        if self.tick.is_multiple_of(40) {
            self.unload_chunks();
        }
        c.lap(Part::Unload);

        // Only chunks within simulation distance of a player or a forced chunk tick.
        let players = self.player_sim_centers();
        let dim = self.dims.active;
        if self.sim_dim != dim {
            // Park the set of the last world and take this one's.
            let last = self.sim_areas.entry(self.sim_dim).or_default();
            std::mem::swap(&mut last.parked, &mut self.sim_set);
            let next = self.sim_areas.entry(dim).or_default();
            std::mem::swap(&mut next.parked, &mut self.sim_set);
            self.sim_dim = dim;
        }
        let tick = self.tick;
        self.dims.cur.pearl_tickets.retain(|_, until| *until > tick);
        let area = self.sim_areas.entry(dim).or_default();
        let forced = self
            .dims
            .cur
            .forced
            .iter()
            .map(|f| ChunkPos::new(f[0], f[1]));
        let pearls = self.dims.cur.pearl_tickets.keys().copied();
        let plugin = self.dims.cur.plugin_tickets.keys().copied();
        // Only chunks that entered or left the area are touched.
        area.update(
            players
                .iter()
                .copied()
                .chain(forced.map(|f| (f, 0)))
                .chain(pearls.map(|p| (p, 0)))
                .chain(plugin.map(|p| (p, 0))),
            &mut self.sim_set,
        );
        let mut tiles: HashSet<TilePos> = area.tiles().collect();
        // A forced chunk or a ticket loads its chunk and two rings around it.
        let forced = self.dims.cur.forced.iter();
        let forced = forced.map(|f| ChunkPos::new(f[0], f[1]));
        let tickets = self.dims.cur.pearl_tickets.keys();
        let tickets = tickets.chain(self.dims.cur.plugin_tickets.keys());
        for c in tickets.copied().chain(forced) {
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let p = ChunkPos::new(c.x + dx, c.z + dz);
                    if !self.chunks.contains_key(&p) {
                        self.load_requests.lock().insert(p);
                    }
                }
            }
        }
        tiles.retain(|t| {
            t.chunks()
                .any(|c| self.chunks.contains_key(&c) && self.sim_set.contains(&c))
        });
        self.lattice.retain_tiles(|t| tiles.contains(t));
        let tiles = self.lattice.colorize(tiles);
        c.lap(Part::SimArea);
        tiles
    }

    // Passes the wanted chunks on and adds finished ones for a while. Returns how many came.
    pub(crate) fn take_chunks(&mut self, budget: Duration) -> usize {
        let mut came = 0;
        let requests: Vec<ChunkPos> = self
            .load_requests
            .lock()
            .drain()
            .filter(|p| !self.chunks.contains_key(p))
            .collect();
        if let Some(cg) = self.chunkgen.clone() {
            cg.set_focus(&self.player_focus());
            if !requests.is_empty() || cg.is_busy() {
                self.sync_old_chunks();
            }
            self.sync_edge_chunks(&requests);
            cg.request_all(requests);
            // Finished chunks arrive in bursts.
            let started = Instant::now();
            loop {
                let batch = cg.poll_up_to(PROMOTE_BATCH);
                let full = batch.len() == PROMOTE_BATCH;
                let mut added = Vec::new();
                let mut saved = Vec::new();
                let mut fresh = Vec::new();
                for c in batch {
                    let pos = c.pos;
                    if let std::collections::hash_map::Entry::Vacant(e) = self.chunks.entry(pos) {
                        fresh.push(c.generated);
                        e.insert(Box::new(ChunkCell::new(c)));
                        added.push(pos);
                        saved.push((pos, cg.take_entities(pos)));
                    }
                }
                came += added.len();
                self.light_added(&added);
                self.spawn_saved_entities(saved);
                for (&p, new) in added.iter().zip(fresh) {
                    // A chunk the generator just made gets its first animals.
                    if new {
                        self.spawn_original_mobs(p);
                    }
                    self.chunk_loaded_event(p, new);
                }
                self.post_process_ready(&added);
                if !full || started.elapsed() > budget {
                    break;
                }
            }
            self.land_ores();
        } else if !requests.is_empty() {
            let generator = &self.generator;
            let chunks = &self.store.chunks;
            let time = self.world.game_time;
            let dim = self.dims.active;
            let world = (dim, self.world_seed(dim));
            let populate = crate::plugin_events::listening(magnetite_jvm::events::CHUNK_POPULATE);
            let fallback = crate::storage::flat_noise(generator, dim);
            let load = |p: ChunkPos| {
                let fresh = populate && !chunks.exists(p);
                let make = || generator.generate(p);
                let (mut chunk, entities) =
                    crate::storage::load_or_generate(chunks, world, p, time, (make, &fallback));
                chunk.unsaved |= fresh;
                Some((p, Box::new(ChunkCell::new(chunk)), entities, fresh))
            };
            let made = self
                .lattice
                .pool()
                .install(|| pool::filter_map_vec(requests, 1, load));
            let added: Vec<(ChunkPos, bool)> = made.iter().map(|m| (m.0, m.3)).collect();
            let mut saved = Vec::new();
            for (p, cell, entities, _) in made {
                self.chunks.insert(p, cell);
                saved.push((p, entities));
            }
            let positions: Vec<ChunkPos> = added.iter().map(|a| a.0).collect();
            self.light_added(&positions);
            self.spawn_saved_entities(saved);
            for (p, fresh) in added {
                self.chunk_loaded_event(p, fresh);
            }
            self.post_process_ready(&positions);
            came = positions.len();
        }
        came
    }

    /// Chunks of a world inside simulation distance of a player or a ticket.
    pub(crate) fn simulated_in(&self, dim: u8) -> Option<&HashSet<ChunkPos>> {
        if dim == self.sim_dim {
            return Some(&self.sim_set);
        }
        self.sim_areas.get(&dim).map(|a| &a.parked)
    }

    fn unload_chunks(&mut self) {
        let view = crate::host_world_queries::view_of(self.dims.active, self.config.view_distance);
        let vd = crate::view::chunk_reach(view) + 1;
        let centers = self.player_chunks();
        // Bucketed centers keep this linear in chunks and players.
        let near = crate::area::Near::new(centers.iter().copied(), vd);
        let cur = &self.dims.cur;
        let forced = cur.forced.iter().map(|f| ChunkPos::new(f[0], f[1]));
        let held = forced.chain(cur.plugin_tickets.keys().copied());
        let held = crate::host_level::ticket_area(held.chain(cur.pearl_tickets.keys().copied()));
        let far: Vec<ChunkPos> = self
            .chunks
            .iter_mut()
            .filter_map(|(pos, _)| {
                let far = !near.near(*pos) && !held.contains(pos);
                far.then_some(*pos)
            })
            .collect();
        for pos in self.dims.cur.left.due(far, near, self.tick) {
            self.drop_chunk(pos, true);
        }
        // Each pass looks at some of the chunks.
        let turn = (self.tick / 40 % 8) as i32;
        for (pos, chunk) in self.chunks.iter_mut() {
            if (pos.x ^ pos.z) & 7 == turn {
                chunk.inner_mut().rest_packet();
            }
        }
        if let Some(cg) = &self.chunkgen {
            let near = crate::area::Near::new(centers, vd + 2);
            let left = &self.dims.cur.left;
            cg.prune(|p| near.near(p) || left.asks_for(p));
        }
    }

    /// Adds a new entity to the world at its position and returns its id.
    pub(crate) fn add_entity(&mut self, mut e: GameEntity) -> i32 {
        if e.id <= 0 {
            e.id = self.entities.reserve_for(e.kind.name);
        }
        let id = e.id;
        e.dim = self.dims.active;
        // Plugins may stop or change a fresh entity.
        e = match crate::spawn_hooks::admit(e, self.dims.active) {
            Some(e) => e,
            None => return id,
        };
        let here = e.pos.to_array();
        e.birth.origin.get_or_insert(here);
        e.birth.origin_dim.get_or_insert(self.dims.active);
        crate::combat::tint_arrow(&mut e);
        self.mob_spawn.added(id, e.kind);
        if e.mob().is_some_and(|m| !m.x.equip.done) {
            let special = crate::loot_world::special_at(self.dims.active, e.pos);
            e.finalize_equipment(crate::survival::rules::difficulty(), special);
        }
        e.spawn_tick = self.tick;
        e.chunk = e.chunk_of_pos();
        let chunk = e.chunk;
        self.ensure_chunk(chunk);
        crate::villagers::finalize_type(self, &mut e);
        self.view_blocks(|v| e.place_boat(v));
        if e.kind.name == "minecraft:ender_pearl" {
            self.store.pearls.insert(id);
        }
        self.boss_bars.added(id, e.kind.name);
        self.dragons.added(&e, &self.host);
        let state = e.pub_state();
        self.track_listener(id, e.kind.name);
        self.entities.insert_with_id(id, e, state);
        if let Some(c) = self.chunks.get_mut(&chunk) {
            c.inner_mut().entities.push(id);
        }
        crate::dispense_entity::resume_fuse(self, id);
        self.fill_display(id, None);
        // Plugins hear about a player once its view exists.
        if self.entities.get(id).is_some_and(|e| !e.is_player()) {
            self.tell_added(id);
        }
        id
    }

    /// Tells plugins that an entity is in the active world now.
    pub(crate) fn tell_added(&mut self, id: i32) {
        if let Some(e) = self.entities.get(id) {
            self.host.sight.load(e);
        }
        if plugin_hooks::listening(plugin_hooks::ids::ADD_TO_WORLD)
            && let Some(e) = self.entities.get(id)
        {
            entity_hooks::added(e);
        }
    }

    /// Tells plugins that an entity is about to leave the active world.
    pub(crate) fn tell_removed(&mut self, id: i32) {
        self.untrack_removed(id);
        if plugin_hooks::listening(plugin_hooks::ids::REMOVE_FROM_WORLD)
            && let Some(e) = self.entities.get_mut(id)
        {
            entity_hooks::removed(e);
        }
    }

    /// Removes a non player entity from the world.
    pub(crate) fn remove_entity(&mut self, id: i32, why: Gone) {
        let Some(e) = self.entities.get_mut(id).filter(|e| !e.is_player()) else {
            return;
        };
        let dim = e.dim;
        if dim != self.dims.active && !self.host.visits(id) {
            self.with_dim(dim, |g| g.remove_entity(id, why));
            return;
        }
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let destroyed = why.destroys();
        if destroyed && why != Gone::Quiet {
            let killed = crate::last_effects::kills(e, why);
            self.last_effects(id, killed);
        }
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        self.host.departures.lock().note(e, why);
        entity_hooks::gone(e, why);
        e.removed = true;
        crate::vehicles::part(self, id, why);
        if destroyed {
            let mut fx = Vec::new();
            if let Some(e) = self.entities.get_mut(id) {
                e.spill_chest(&mut fx);
            }
            self.apply_effects(fx);
        }
        if self.host.visits(id) {
            // No world had it.
            if let Some(e) = self.entities.remove(id) {
                if destroyed {
                    self.world.cmd.entity_removed(&e.uuid, &e.uuid.to_string());
                }
                self.host.left.lock().keep(e);
            }
            return;
        }
        self.tell_removed(id);
        self.host.sight.forget(id);
        if let Some(e) = self.entities.remove(id) {
            self.mob_spawn.removed(id, e.kind);
            if destroyed {
                self.world.cmd.entity_removed(&e.uuid, &e.uuid.to_string());
            }
            if let Some(c) = self.chunks.get_mut(&e.chunk) {
                c.inner_mut().entities.retain(|&x| x != id);
            }
            self.host.left.lock().keep(e);
        }
        self.pairing.remove(&id);
        self.trackers.remove(&id);
    }

    /// Moves an entity into the chunk list of its position in its world.
    pub(crate) fn rehome(&mut self, id: i32) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let (from, to, dim) = (e.chunk, e.chunk_of_pos(), e.dim);
        if from == to {
            return;
        }
        if dim != self.dims.active {
            self.with_dim(dim, |g| g.rehome(id));
            return;
        }
        e.chunk = to;
        self.ensure_chunk(to);
        if let Some(c) = self.chunks.get_mut(&from) {
            c.inner_mut().entities.retain(|&x| x != id);
        }
        if let Some(c) = self.chunks.get_mut(&to) {
            c.inner_mut().entities.push(id);
        }
        if let (Some(e), Some(p)) = (
            self.entities.get(id).map(|e| e.pub_state()),
            self.entities.published(id),
        ) {
            p.publish(&e);
        }
    }

    /// Applies spawns, removals and packets that entity logic produced.
    pub(crate) fn apply_effects(&mut self, effects: Vec<Effect>) {
        for fx in effects {
            match fx {
                // A player may not harm another without pvp or a teammate without friendly fire.
                Effect::HurtPlayer { id, src, .. }
                    if !crate::combat::player_hit_allowed(
                        &self.world.cmd.scoreboard,
                        &self.entities,
                        id,
                        &src,
                    ) => {}
                Effect::HurtPlayer { id, src, amount } => {
                    let tick = self.tick;
                    let teams = &self.world.cmd.scoreboard;
                    let more = crate::mobs::level_random(&self.world.cmd, |r| {
                        let who = (&mut self.entities, teams);
                        crate::survival::hurt_queued(who, id, src, amount, tick, r)
                    });
                    self.apply_effects(more);
                }
                Effect::Broadcast(bytes) => {
                    for v in self.views.values() {
                        v.link.send_raw(bytes.clone());
                    }
                }
                Effect::Killed(k) => self.credit_kill(*k),
                Effect::Respawn(id) => crate::survival::respawn_player(self, id),
                Effect::Spawn(e) => {
                    let id = self.add_entity(spawned(*e));
                    crate::combat::shot(self, id);
                }
                Effect::Toss { player, item } => self.toss(player, *item),
                Effect::Remove(id, why) => self.remove_entity(id, why),
                Effect::Hurt {
                    target,
                    src,
                    amount,
                } => self.hurt_entity(target, src, amount),
                Effect::Explode(ex) => self.explode(ex),
                Effect::Game(op) => self.game_op(op),
                Effect::HiveEnter { pos, nectar, data } => self.hive_enter(pos, nectar, *data),
                Effect::Breed { a, b } => self.breed(a, b),
                Effect::Push { target, vel } => self.push_entity(target, vel),
                Effect::BlockHit {
                    hit,
                    dir,
                    speed,
                    kind,
                    owner,
                    projectile,
                } => self.projectile_block_hit(hit, (dir, speed), kind, owner, projectile),
                Effect::Teleport { target, pos } => self.teleport_entity(target, pos),
                Effect::ArrowHit {
                    arrow,
                    owner,
                    victim,
                } => self.arrow_hit(arrow, owner, victim),
                Effect::Trigger {
                    player,
                    trigger,
                    args,
                } => self.adv_trigger(player, trigger, args),
                Effect::Ignite { target, seconds } => crate::combat::ignite(self, target, seconds),
                Effect::Singe { target } => crate::combat::singe(self, target),
                Effect::Vehicle(op) => crate::vehicles::apply(self, op),
                Effect::MobEffect(e) => {
                    crate::vehicles::potions::apply_effect(self, e);
                }
                Effect::Splash(h) => crate::vehicles::potions::splash(self, *h),
                Effect::Tracking { id, packet } => self.outbox.push(Outgoing::Tracking(id, packet)),
                Effect::Sound { pos, packet } => self.outbox.push(Outgoing::Sound(pos, packet)),
                Effect::SoundExcept {
                    pos,
                    packet,
                    player,
                } => self.outbox.push(Outgoing::SoundExcept(pos, packet, player)),
                Effect::GameEvent(e) => self.queue_game_event(*e),
                Effect::Enchanted(f) => crate::combat::apply_fired(self, *f),
                Effect::ItemHit(h) => crate::combat::item_hit(self, *h),
                Effect::HitLanded(h) => self.hit_landed(&h),
                Effect::Strike(s) => crate::combat::strike(self, *s),
                Effect::AlertOthers { from, target, mobs } => {
                    self.alert_others(from, target, mobs);
                }
            }
        }
    }

    // Applies work the parallel stages deferred.
    pub(crate) fn apply_tile_work(&mut self) {
        let mut work = std::mem::take(&mut *self.tile_out.lock());
        work.sort_by_key(|w| w.order);
        let mut c = Clock::start();
        for w in work {
            for id in w.rehome {
                self.rehome(id);
            }
            c.lap(Part::Rehome);
            self.apply_block_out(w.blocks);
            c.lap(Part::BlockOut);
            self.apply_effects(w.effects);
            c.lap(Part::Effects);
        }
        self.flush_game_events(self.world.game_time);
        c.lap(Part::GameEvents);
    }

    fn join(&mut self, join: Join) {
        let Join { link, info, place } = join;
        if self.view_uuids.contains(&link.uuid()) {
            self.host.refused.lock().remove(&link.connection);
            self.forget_early(link.connection);
            link.disconnect(Component::translate(
                "multiplayer.disconnect.duplicate_login",
                vec![],
            ));
            self.closed(&link.profile, link.addr);
            return;
        }
        let vd = self
            .config
            .view_distance
            .min(info.view_distance.max(2) as i32);
        // Saved data is read before the spawn packets.
        let Ok(saved) = self.store.read_player(link.uuid()) else {
            self.host.refused.lock().remove(&link.connection);
            self.forget_early(link.connection);
            link.disconnect(crate::logins::unread());
            self.closed(&link.profile, link.addr);
            return;
        };
        let early = self.host.early.lock().remove(&link.connection);
        let id = early
            .as_ref()
            .map_or_else(|| self.entities.reserve_id(), |e| e.id);
        link.entity_id.store(id, Ordering::Relaxed);
        // Listeners of the login event may have changed it.
        if early.as_ref().is_none_or(|e| !e.own_data) {
            self.host.load_pdc(link.uuid(), saved.as_ref());
        }
        // A forced game mode wins over the saved one.
        let usual_mode = saved
            .as_ref()
            .and_then(crate::storage::saved_game_mode)
            .unwrap_or(self.world.default_game_mode);
        let mut mode = self.forced_game_mode().unwrap_or(usual_mode);
        let usual = self.saved_place(saved.as_ref());
        let mut place = place.unwrap_or(usual);
        let start = place.pos;
        let hp = Arc::new(HostPlayer::new(
            link.clone(),
            mode,
            info.view_distance as i32,
            &info.language,
            self.host.inbox.clone(),
        ));
        *hp.options.lock() = Some(info.clone());
        *hp.times.lock() = PlayTimes::join(saved.as_ref());
        // Plugins find the player before the client knows its world.
        link.hold();
        if let Some(e) = &early {
            hp.adopt(&e.player);
        }
        self.host.players.write().insert(id, hp.clone());
        self.host
            .positions
            .write()
            .insert(id, [start[0], start[1], start[2], 0.0, 0.0]);
        if early.is_none() && !self.plugin_login(id, &link) {
            self.host.players.write().remove(&id);
            self.host.positions.write().remove(&id);
            self.closed(&link.profile, link.addr);
            return;
        }
        if mode != usual_mode
            && crate::life_events::game_mode(id, mode, "DEFAULT_GAMEMODE") != ModeChange::Done
        {
            mode = usual_mode;
            hp.change_mode(mode);
        }
        place = self.join_place(id, place);
        let moved = saved.is_none() || place != usual;
        let start = place.pos;
        let dim = u8::try_from(place.world)
            .ok()
            .filter(|&d| self.enter(d))
            .unwrap_or(crate::dimension::OVERWORLD);
        self.enter(dim);
        let chunk = ChunkPos::of_block(start[0], start[2]);
        self.ensure_chunk(chunk);
        let sim = PlayerSim {
            survival: Default::default(),
            menus: Default::default(),
            actions: Default::default(),
            travel: Default::default(),
            stats: crate::stats::load(&self.store.root, link.uuid()),
            camera: None,
            adv: Default::default(),
            flying: Default::default(),
            told: Default::default(),
            ground_due: 0,
            plugin: Default::default(),
            equip: Default::default(),
            maps: self.maps.clone(),
            link: link.clone(),
            awaiting_teleport: None,
            corrected: 0,
            drive: Default::default(),
            loading: crate::player_events::LOADING_TICKS,
            next_teleport: 0,
            // A login listener may have chosen the slot of a player without a save.
            inventory: Inventory {
                selected: hp.held.load(Ordering::Relaxed) as usize,
                ..Default::default()
            },
            creative: mode == GameMode::Creative,
            game_mode: mode,
            sprinting: false,
            host: hp.clone(),
        };
        let mut e = Entity::new(
            player_type(),
            id,
            Vec3::from_array(start),
            entity_rng(),
            Body::Player(sim),
        );
        e.uuid = link.uuid();
        e.dim = dim;
        e.on_ground = true;
        e.meta.init(
            avatar::DATA_PLAYER_MODE_CUSTOMISATION.index,
            MetaValue::Byte(info.skin_parts as i8),
        );
        e.meta.init(
            avatar::DATA_PLAYER_MAIN_HAND.index,
            MetaValue::HumanoidArm(info.main_hand.rem_euclid(2)),
        );
        e.meta
            .init(living_entity::DATA_HEALTH_ID.index, MetaValue::Float(20.0));
        if let Some(t) = &saved {
            crate::storage::apply_player(&mut e, t);
            let cmd = &mut self.world.cmd;
            cmd.set_tags(e.uuid, crate::storage::read_tags(t));
            cmd.set_icon(e.uuid, crate::storage::read_icon(t));
        }
        if moved {
            crate::storage::put_player(&mut e, place);
        }
        // The joining client knows none of its own data.
        crate::survival::resend_self_meta(&mut e);
        self.follow_player(&mut e);
        self.add_entity(e);
        // A vehicle stays behind when a plugin moved its rider.
        if let Some(t) = &saved {
            self.restore_player_links(id, t, !moved);
        }

        let dim_type = crate::dimension::network_type(dim);
        let rules = &self.world.cmd.rules;
        link.begin(&Login {
            entity_id: id,
            hardcore: self.config.hardcore,
            dimensions: self.world_keys(),
            max_players: self.config.max_players as i32,
            view_distance: vd.min(crate::host_world_queries::send_of(
                dim,
                self.config.view_distance,
            )),
            simulation_distance: crate::host_world_queries::sim_of(
                dim,
                self.config.simulation_distance,
            ),
            reduced_debug_info: rules.bool(rule::REDUCED_DEBUG_INFO),
            show_death_screen: !rules.bool(rule::IMMEDIATE_RESPAWN),
            limited_crafting: rules.bool(rule::LIMITED_CRAFTING),
            spawn: SpawnInfo {
                dimension_type: dim_type,
                dimension: self.dim_name().into(),
                game_mode: mode.id() as i32,
                previous_game_mode: saved
                    .as_ref()
                    .map_or(-1, crate::storage::saved_previous_mode),
                is_flat: self.is_flat(),
                // The recovery compass points at the saved death spot.
                last_death: self
                    .entities
                    .get(id)
                    .and_then(|e| e.player())
                    .and_then(|p| p.survival.last_death)
                    .map(|(p, d)| GlobalPos {
                        dimension: crate::dimension::name(d).into(),
                        pos: BlockPos {
                            x: p[0],
                            y: p[1],
                            z: p[2],
                        },
                    }),
                portal_cooldown: 0,
                sea_level: self.sea_level(),
            },
            online_mode: self.config.online_mode,
            enforces_secure_chat: self.net.enforce_secure_chat(),
        });
        if let Some(data) = self.net.live.channels() {
            link.send(&CustomPayloadPlay {
                channel: "minecraft:register".into(),
                data,
            });
        }
        link.send(&hp.abilities());
        // The client starts on the first slot and would keep it.
        link.send(&SetHeldSlot {
            slot: hp.held.load(Ordering::Relaxed),
        });
        link.send(&self.spawn_packet());
        if let Some(e) = self.entities.get_mut(id) {
            let at = [e.pos.x, e.pos.y, e.pos.z];
            teleport(e, at);
        }
        link.send(&GameEvent {
            event: GameEvent::LEVEL_CHUNKS_LOAD_START,
            param: 0.0,
        });
        link.send(&SetChunkCacheCenter {
            x: chunk.x,
            z: chunk.z,
        });
        link.send(&SetChunkCacheRadius {
            radius: vd.min(crate::host_world_queries::send_of(
                dim,
                self.config.view_distance,
            )),
        });
        link.send(&SetSimulationDistance {
            distance: crate::host_world_queries::sim_of(dim, self.config.simulation_distance),
        });
        self.send_level_info(id, &link);
        for bytes in self.world.cmd.scoreboard.join_packets() {
            link.send_raw(Arc::new(bytes));
        }
        self.send_pack_tags(&link);
        self.send_permissions(id, &link);
        let former = self.remember_profile(link.uuid(), &link.profile.name);
        if let Some(e) = self.entities.get(id) {
            tracing::info!(
                "{}[{}] logged in with entity id {id} at ({}, {}, {})",
                link.profile.name,
                self.net.live.loggable(link.addr),
                e.pos.x,
                e.pos.y,
                e.pos.z
            );
        }
        let java_owns_message = self.bridge.as_ref().is_some_and(|b| b.has(EventKind::Join));
        // A player whose cached name differs joins as renamed.
        let mut message = Some(crate::notices::usual(match &former {
            Some(old) => format!(
                "{} (formerly known as {old}) joined the game",
                link.profile.name
            ),
            None => format!("{} joined the game", link.profile.name),
        }));
        if java_owns_message && let Some(old) = former {
            self.keep_former_name(link.uuid(), old);
        }
        self.management_player(&link.profile, true);
        let mut view = View::new(id, link, vd);
        view.set_server_view(crate::host_world_queries::send_of(
            dim,
            self.config.view_distance,
        ));
        view.dim = dim;
        self.view_uuids.insert(view.link.uuid());
        self.views.insert(id, view);
        self.tab_adds.push(id);
        self.online.store(self.views.len(), Ordering::Relaxed);
        self.tell_added(id);
        let changed = self.native.join_pre(id, &mut message);
        if java_owns_message {
            let back = self.native.watches::<PlayerJoinEvent>();
            let call = |b: magnetite_jvm::Bridge| b.player_join(id);
            message = self.notice_through_java(id, message, changed, back, call);
        }
        self.native.join_post(id, message.as_ref());
        if let Some(message) = message.filter(|_| !java_owns_message) {
            self.chat.push(message);
        }
    }

    /// Takes a player out of the game and keeps the world that is active.
    pub(crate) fn quit_now(&mut self, id: i32) {
        let dim = crate::world_access::active();
        self.quit(id);
        self.enter(dim);
    }

    pub(crate) fn quit(&mut self, id: i32) {
        if let Some(e) = self.entities.get_mut(id) {
            crate::stats::custom(e, "minecraft:leave_game", 1);
        }
        let (reason, name) = self.views.get(&id).map_or((0, ""), |v| {
            (v.link.quit_reason(), v.link.profile.name.as_str())
        });
        let mut message = Some(crate::notices::usual(format!("{name} left the game")));
        let changed = self.native.quit_pre(id, reason, &mut message);
        // Nobody leaves the game asleep.
        if let Some(dim) = self.views.get(&id).map(|v| v.dim) {
            self.enter(dim);
            crate::survival::wake_up(self, id);
        }
        if let Some(e) = self.entities.get(id) {
            crate::containers::quit_event(id, e);
        }
        let java_owns_message = self.bridge.as_ref().is_some_and(|b| b.has(EventKind::Quit));
        if java_owns_message {
            let back = self.native.watches::<PlayerQuitEvent>();
            let call = |b: magnetite_jvm::Bridge| b.player_quit(id);
            message = self.notice_through_java(id, message, changed, back, call);
        }
        self.native.quit_post(id, reason, message.as_ref());
        self.host.players.write().remove(&id);
        self.host.positions.write().remove(&id);
        self.host.player_dims.write().remove(&id);
        self.host.overlay.lock().remove(&id);
        self.host.forget_player_ops(id);
        self.lose_everything(id);
        self.host.sight.forget(id);
        let Some(view) = self.views.remove(&id) else {
            return;
        };
        self.view_uuids.remove(&view.link.uuid());
        self.enter(view.dim);
        let released = self
            .entities
            .get_mut(id)
            .map(crate::containers::release_viewers)
            .unwrap_or_default();
        if !released.viewers.is_empty() {
            self.with_level(|l| crate::containers::viewers_closed(l, &released.viewers));
        }
        if let Some(pos) = self.entities.get(id).map(|e| e.pos) {
            for stack in released.drops {
                let eid = self.entities.reserve_id();
                let it = magnetite_entity::new_item(
                    eid,
                    magnetite_entity::Vec3::new(pos.x, pos.y + 1.3, pos.z),
                    stack,
                    None,
                    40,
                    magnetite_entity::entity_rng(),
                );
                self.add_entity(magnetite_entity::spawned(it));
            }
        }
        self.save_player(id);
        // The persistent data went into the save.
        self.host.pdc.lock().remove(&view.link.uuid());
        self.drop_player_links(id);
        self.tell_removed(id);
        if let Some(e) = self.entities.remove(id) {
            if let Some(c) = self.chunks.get_mut(&e.chunk) {
                c.inner_mut().entities.retain(|&x| x != id);
            }
            self.host.left.lock().part(e);
        }
        self.pairing.remove(&id);
        self.trackers.remove(&id);
        tracing::info!("{} left", view.link.profile.name);
        self.management_player(&view.link.profile, false);
        if let Some(message) = message.filter(|_| !java_owns_message) {
            self.chat.push(message);
        }
        self.tab_removes.push((id, view.link.uuid()));
        self.online.store(self.views.len(), Ordering::Relaxed);
        if !view.link.is_leaving() {
            self.closed(&view.link.profile, view.link.addr);
        }
        view.link.let_go();
    }

    pub(crate) fn info_entry(&self, id: i32, link: &Link) -> PlayerInfoEntry {
        // Safe because the global phase runs alone.
        let entity = unsafe { self.entities.get_shared(id) };
        let player = entity.and_then(|e| e.player());
        let mode = player.map_or(GameMode::Survival, |p| p.game_mode);
        let display_name = player.and_then(|p| p.host.list_name.lock().clone());
        PlayerInfoEntry {
            uuid: link.uuid(),
            name: link.profile.name.clone(),
            properties: crate::plugin_profile::properties(&self.host, id, link),
            game_mode: mode.id() as i32,
            listed: true,
            latency: 0,
            display_name,
            show_hat: entity.is_none_or(crate::admin::shows_hat),
            ..Default::default()
        }
    }

    // P1 runs the clock and weather and sends tab list and chat broadcasts.
    fn global(&mut self) {
        self.tick_world();
        let mut c = Clock::start();
        if !self.tab_removes.is_empty() {
            let gone = std::mem::take(&mut self.tab_removes);
            self.tab_leave(&gone);
        }
        // Entries whose game mode or list name changed are encoded again.
        let dirty = std::mem::take(&mut *self.host.tab_dirty.lock());
        for id in dirty {
            if let Some(v) = self.views.get(&id)
                && self.tab.has(&v.link.uuid())
            {
                let e = crate::tablist::encode_entry(self.info_entry(id, &v.link));
                self.tab.set(v.link.uuid(), e);
            }
        }
        if !self.tab_adds.is_empty() {
            let adds = std::mem::take(&mut self.tab_adds);
            self.tab_join(&adds);
        }
        // Everyone gets the ping of everyone every 601 ticks.
        if self.tick > 0 && self.tick.is_multiple_of(601) && !self.views.is_empty() {
            self.tell_latency();
        }
        c.lap(Part::Tab);
        self.chat_sessions();
        while let Some((id, msg)) = self.chat_in.pop() {
            let mut signed = self.take_signed_chat(id, &msg);
            let mut msg = msg;
            let mut cancelled = false;
            if self.native.is_active() {
                let before = msg.clone();
                cancelled = self.native.chat_pre(id, &mut msg);
                // A rewritten line no longer matches its signature.
                if msg != before {
                    signed = None;
                }
            }
            // Java plugin chat events run after the native listeners.
            let ticket = match &self.bridge {
                _ if cancelled => 1,
                Some(b) if b.has(EventKind::Chat) => b.player_chat(id, &msg),
                _ => 0,
            };
            let handled = ticket != 0;
            if ticket > 1 {
                self.hold_plugin_chat(ticket, id, &msg, signed.take());
            }
            if !handled {
                self.broadcast_player_chat(id, &msg, signed);
            }
            if self.native.is_active() {
                self.native.chat_post(id, &msg, handled);
            }
        }
        // The lines of a tick are encoded once and go to each player as one batch.
        let mut lines = Vec::new();
        while let Some(msg) = self.chat.pop() {
            tracing::info!("[chat] {}", msg.plain_text());
            let line = SystemChat {
                message: msg,
                overlay: false,
            };
            lines.push(Arc::new(line.to_bytes()));
        }
        if !lines.is_empty() {
            let batch: Arc<[Arc<Vec<u8>>]> = lines.into();
            for v in self.views.values() {
                v.link.send_batch(&batch);
            }
        }
        c.lap(Part::Chat);
    }

    // P6 is the main window where commands run with the world paused.
    fn main_window(&mut self) {
        self.plugin_worlds();
        crate::world_access::bind(self);
        self.native
            .server_tick(self.plugin_tick(), magnetite_api::event::TickStage::Start);
        self.route_payloads();
        while let Some((id, cmd)) = self.commands.pop() {
            let mut cmd = cmd;
            if let Some(u) = cmd.strip_prefix("\u{1}spectate_tp ") {
                self.spectate_teleport(id, u);
                continue;
            }
            if let Some(target) = cmd.strip_prefix("\u{1}spectate ") {
                self.ask_camera(id, target);
                continue;
            }
            if let Some(line) = cmd.strip_prefix('\u{1}')
                && (line == "gamerules" || line.starts_with("setrule "))
            {
                self.client_rules(id, line);
                continue;
            }
            if let Some(line) = cmd.strip_prefix('\u{1}')
                && self.admin_line(id, line)
            {
                continue;
            }
            let native = self.native.is_active();
            if native && self.native.command_pre(id, &mut cmd) {
                self.native.command_post(id, &cmd, true);
                continue;
            }
            self.begin_signed(id, &cmd);
            let said = self.bridge.map_or(magnetite_jvm::Ran::No, |b| {
                let told = self.java_line(&cmd);
                crate::world_access::plugin_code(self, || b.player_command(id, &told))
            });
            if native {
                let cancelled = said == magnetite_jvm::Ran::Cancelled;
                self.native.command_post(id, &cmd, cancelled);
            }
            if said != magnetite_jvm::Ran::No {
                continue;
            }
            if cmd == "jvmbench" && self.is_owner(id) {
                self.jvm_bench(id);
            } else if self.views.contains_key(&id) {
                let dim = self.dim_of(id);
                self.enter(dim);
                self.world.cmd.forceloaded = self.dims.cur.forced.clone();
                self.run_command(Some(id), &cmd);
                self.enter(crate::dimension::OVERWORLD);
            }
        }
        while let Some(line) = self.console.pop() {
            if line.trim() == "magnetite:end_dragon_killed" {
                // Developer hook that runs what the dragon does when it dies.
                self.end_dragon_killed();
                continue;
            }
            self.console_line(&line);
        }
        while let Some((id, txn, text)) = self.suggestions.pop() {
            let dim = self.dim_of(id);
            self.with_dim(dim, |g| g.suggest(id, txn, &text));
        }
        self.console_completions();
        self.rcon_tick();
        self.profile_lookups();
        self.management_tick();
        self.plugin_tasks();
        self.native_ops();
        self.finish_batches();
        self.native_stage(crate::native_plugins::Stage::MainWindow);
        self.native_commands_changed();
        self.native
            .server_tick(self.plugin_tick(), magnetite_api::event::TickStage::End);
        self.stopping |= self.native.stop_requested();
        self.sync_plugins(false);
        if crate::player_events::motions(self) {
            self.sync_plugins(false);
        }
        crate::world_access::unbind();
    }

    fn is_owner(&self, id: i32) -> bool {
        self.views
            .get(&id)
            .is_some_and(|v| self.lists.lock().level(v.link.uuid()) >= 4)
    }

    // Hidden developer command that times the plugin upcall.
    fn jvm_bench(&self, id: i32) {
        let reply = match &self.bridge {
            Some(b) => {
                let n = 100_000;
                let start = Instant::now();
                for _ in 0..n {
                    b.bench_upcall();
                }
                format!("jvmbench {} ns per upcall", start.elapsed().as_nanos() / n)
            }
            None => "Plugins are disabled".into(),
        };
        if let Some(v) = self.views.get(&id) {
            v.link.send(&SystemChat {
                message: Component::text(reply).color(NamedColor::Gray),
                overlay: false,
            });
        }
    }

    /// A plain entity of a type with the same looks every time.
    #[cfg(test)]
    pub(crate) fn summon(&mut self, kind: &str, pos: [f64; 3]) -> Option<i32> {
        self.spawn_plain(kind, pos, SpawnReason::Command)
    }

    /// Spawns an entity of a type at a position with the world paused.
    pub(crate) fn spawn_kind(
        &mut self,
        kind: &str,
        pos: [f64; 3],
        reason: SpawnReason,
    ) -> Option<i32> {
        let e = self.fresh_kind(kind, pos, reason)?;
        crate::mob_world::add_finished(self, e)
    }

    /// Spawns an entity without rolling the looks of a mob.
    pub(crate) fn spawn_plain(
        &mut self,
        kind: &str,
        pos: [f64; 3],
        reason: SpawnReason,
    ) -> Option<i32> {
        let e = self.fresh_kind(kind, pos, reason)?;
        let id = self.add_entity(spawned(e));
        self.entities.get(id).map(|_| id)
    }

    // A new entity of a type that is not in the world yet.
    fn fresh_kind(&mut self, kind: &str, pos: [f64; 3], reason: SpawnReason) -> Option<Fresh> {
        let info = entity_types::by_name(kind)?;
        let p = Vec3::from_array(pos);
        let in_bounds = pos.iter().all(|v| v.is_finite())
            && p.x.abs() < 3.0e7
            && p.z.abs() < 3.0e7
            && p.y.abs() < 2.0e7;
        if !info.summonable || !in_bounds {
            return None;
        }
        let id = self.entities.reserve_for(info.name);
        let mut e = if info.name == "minecraft:item" {
            // A summoned item without data is empty and vanishes on its first tick.
            new_item(id, p, ItemStack::empty(), Some(Vec3::ZERO), 0, entity_rng())
        } else {
            new_mob(id, info, p, entity_rng()).or_else(|| {
                magnetite_entity::nbt::entity_from_nbt(info.name, p, &Default::default(), id)
            })?
        };
        e.birth.reason = reason;
        if reason == SpawnReason::Command {
            e.summon_awake();
            (e.yaw, e.head_yaw, e.body_yaw) = (0.0, 0.0, 0.0);
        }
        Some(e)
    }

    /// A mob plugins let a block pattern turn into. The caller adds it.
    pub(crate) fn constructed(
        &mut self,
        kind: &str,
        pos: [f64; 3],
        reason: SpawnReason,
        blocks: &[[i32; 3]],
        shape: impl FnOnce(&mut Fresh),
    ) -> Option<Fresh> {
        let info = entity_types::by_name(kind)?;
        let id = self.entities.reserve_for(info.name);
        let mut e = new_mob(id, info, Vec3::from_array(pos), entity_rng())?;
        e.birth.reason = reason;
        shape(&mut e);
        let dim = self.dims.active;
        let e = magnetite_entity::work_hooks::construct(dim, e, blocks)?;
        crate::spawn_hooks::ask(e, dim)
    }

    /// Kills a non player entity like the kill command.
    pub(crate) fn kill(&mut self, id: i32) -> bool {
        let tick = self.tick;
        let mut fx = Vec::new();
        let Some(e) = self.entities.get_mut(id) else {
            return false;
        };
        if e.is_player() || !e.is_alive() {
            return false;
        }
        e.kill(tick, &mut fx);
        let state = e.pub_state();
        if let Some(p) = self.entities.published(id) {
            p.publish(&state);
        }
        self.apply_effects(fx);
        true
    }

    /// Ends the life of a mob whose health a plugin took away.
    pub(crate) fn die(&mut self, id: i32) {
        self.die_by(
            id,
            &magnetite_entity::DamageSource::plain("minecraft:generic"),
        );
    }

    /// Ends the life of a player or mob with the source a plugin names.
    pub(crate) fn die_by(&mut self, id: i32, src: &magnetite_entity::DamageSource) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if e.is_player() {
            crate::survival::command::end_life(self, id, src);
            return;
        }
        if e.mob().is_none() && e.stand_health().is_none() {
            self.kill(id);
            return;
        }
        if !e.is_alive() {
            return;
        }
        let mut fx = Vec::new();
        e.die_at_once(src, &mut fx);
        let state = e.pub_state();
        if let Some(p) = self.entities.published(id) {
            p.publish(&state);
        }
        self.apply_effects(fx);
    }

    /// Feet position, yaw and pitch of a player or any other entity.
    pub(crate) fn entity_location(&self, id: i32) -> Option<[f64; 5]> {
        let s = self.entities.published(id)?.read();
        Some([s.x, s.y, s.z, s.yaw as f64, s.pitch as f64])
    }

    // Applies teleports requested by plugins. Runs in P5 with the world paused.
    pub(crate) fn apply_teleports(&mut self) {
        let pending = std::mem::take(&mut *self.host.pending.lock());
        if pending.is_empty() {
            return;
        }
        let before = self.dims.active;
        for (id, pos, keep) in pending {
            let dim = self.dim_of(id);
            self.enter(dim);
            let to = Vec3::new(pos[0], pos[1], pos[2]);
            let turned = self
                .entities
                .get(id)
                .filter(|e| e.vehicle.is_some())
                .map(|e| e.pos == to);
            if turned == Some(false) {
                crate::vehicles::unseat(self, id);
            }
            let target = ChunkPos::of_block(pos[0], pos[2]);
            self.ensure_chunk(target);
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            let from = e.chunk;
            e.chunk = target;
            let [yaw, pitch] = [pos[3] as f32, pos[4] as f32];
            e.head_yaw = yaw;
            if turned == Some(true) {
                // A rider keeps its seat when it only turns.
                (e.yaw, e.pitch) = (yaw, pitch);
                if let Some(p) = e.player_mut() {
                    p.link.send(&PlayerRotation {
                        yaw,
                        relative_yaw: false,
                        pitch,
                        relative_pitch: false,
                    });
                }
            } else {
                teleport_keeping(e, to.to_array(), [yaw, pitch], keep);
            }
            let state = e.pub_state();
            if let Some(p) = self.entities.published(id) {
                p.publish(&state);
            }
            if from != target {
                if let Some(c) = self.chunks.get_mut(&from) {
                    c.inner_mut().entities.retain(|&e| e != id);
                }
                if let Some(c) = self.chunks.get_mut(&target) {
                    c.inner_mut().entities.push(id);
                }
            }
            self.host.overlay.lock().remove(&id);
            crate::vehicles::place_riders(self, id);
        }
        self.enter(before);
    }

    // Snapshots of every entity for tracking.
    fn snapshots(&mut self) -> Vec<Snapshot> {
        let tick = self.tick;
        // Clients that wait for whole positions.
        let missed = self.views.values().filter_map(|v| v.missed).min();
        let ids = self.entities.ids();
        // Every live entity gets its broadcast state first.
        for &id in &ids {
            if !self.trackers.contains_key(&id)
                && self.entities.contains(id)
                && let Some(p) = self.entities.published(id)
            {
                self.trackers.insert(id, EntityTracker::new(&p.read()));
            }
        }
        let entities = &self.entities;
        let pairing = &self.pairing;
        let mut work: Vec<(i32, &mut EntityTracker)> = self
            .trackers
            .iter_mut()
            .filter(|(id, _)| entities.contains(**id))
            .map(|(&id, t)| (id, t))
            .collect();
        work.sort_unstable_by_key(|w| w.0);
        let made: Vec<(Snapshot, Option<Arc<Vec<DataValue>>>)> =
            self.lattice.pool().install(|| {
                pool::filter_map_vec(work, 32, |(id, tracker)| {
                    let state = entities.published(id)?.read();
                    // Safe because P7 runs no stage and every id has one task.
                    let e = unsafe { entities.get_unchecked(id) }?;
                    let dirty = e.meta.take_dirty();
                    let mut equip = if e.is_player() {
                        crate::player_equip::packet(e)
                    } else {
                        e.equipment_packet()
                    };
                    let (attributes, changed) = match e.player_mut() {
                        Some(p) => p
                            .survival
                            .attrs
                            .watched(id, magnetite_entity::player_default),
                        None => e.attribute_packets(),
                    };
                    let stand = e.stand_slots(false);
                    if !stand.is_empty() {
                        let packet = magnetite_protocol::packets::play::SetEquipment {
                            entity_id: id,
                            slots: stand,
                        };
                        equip = (Some(Arc::new(packet.to_bytes())), false);
                    }
                    let (meta, fresh) = match pairing.get(&id) {
                        Some(m) if dirty.is_empty() => (m.clone(), None),
                        _ => {
                            let m = Arc::new(e.meta.values().to_vec());
                            (m.clone(), Some(m))
                        }
                    };
                    let dirty = (!dirty.is_empty())
                        .then(|| Arc::new(SetEntityData { id, values: dirty }.to_bytes()));
                    let mut snap = Snapshot {
                        id,
                        dim: e.dim,
                        uuid: e.uuid,
                        kind: e.kind,
                        state,
                        ticks: e.tracked_ticks(tick),
                        meta,
                        dirty,
                        needs_sync: std::mem::take(&mut e.needs_sync),
                        sync_velocity: std::mem::take(&mut e.sync_velocity),
                        horizontal_collision: e.horizontal_collision,
                        vertical_collision: e.vertical_collision,
                        is_item: e.item().is_some(),
                        flight: Flight::of(e),
                        data: e.spawn_data,
                        passengers: e.passengers.clone(),
                        leash: e.leash,
                        vehicle: e.vehicle,
                        pairing: tracker.pairing(),
                        moves: Burst::new(),
                        updates: Burst::new(),
                        moved_at: 0,
                        whole: Burst::new(),
                        attributes,
                        equip: equip.0,
                    };
                    let mut moves = Burst::new();
                    tracker.catch_up(&snap, &mut moves);
                    snap.pairing = tracker.pairing();
                    tracker.send_changes(&snap, &mut moves);
                    if !moves.is_empty() {
                        tracker.moved_at = tick;
                    }
                    snap.moved_at = tracker.moved_at;
                    if missed.is_some_and(|at| tracker.moved_at >= at) {
                        let mut whole = Burst::new();
                        tracker.whole(&snap, &mut whole);
                        snap.whole = whole;
                    }
                    let mut updates = Burst::new();
                    if let Some(b) = &snap.dirty {
                        updates.push_shared(b);
                    }
                    if let Some(b) = &changed {
                        updates.push_shared(b);
                    }
                    if equip.1
                        && let Some(b) = &snap.equip
                    {
                        updates.push_shared(b);
                    }
                    snap.moves = moves;
                    snap.updates = updates;
                    Some((snap, fresh))
                })
            });
        let mut out = Vec::with_capacity(made.len());
        for (snap, fresh) in made {
            if let Some(m) = fresh {
                if let Some(p) = self
                    .views
                    .get(&snap.id)
                    .and_then(|_| self.host.player(snap.id))
                {
                    *p.meta.lock() = m.clone();
                }
                self.pairing.insert(snap.id, m);
            }
            out.push(snap);
        }
        out
    }

    // Warns when packet plugins hold back much of the movement.
    fn count_held(&mut self) {
        let hooked = || self.views.values().filter(|v| v.is_hooked());
        let all = hooked().count() as u64;
        let held = hooked().filter(|v| v.waits).count() as u64;
        if self.stretch.look(self.tick, self.mspt, all > 0) {
            tracing::info!(
                "The tick is late with plugins reading the packets of {all} players. They get movement less often until it catches up"
            );
        }
        if let Some(share) = self.held_moves.count(self.tick, all, held) {
            tracing::warn!(
                "Plugins that read packets are too slow for {all} players. Movement waited for {share}% of the last minute"
            );
        }
    }

    // P7 streams chunks, tracks entities and sends keep alives.
    pub(crate) fn publish(&mut self) {
        let mut c = Clock::start();
        let unlisted = self.settle_sight();
        let snapshot = self.snapshots();
        c.lap(Part::Snapshots);
        {
            let mut positions = self.host.positions.write();
            let mut dims = self.host.player_dims.write();
            for s in snapshot.iter().filter(|s| self.views.contains_key(&s.id)) {
                let st = s.state;
                positions.insert(s.id, [st.x, st.y, st.z, st.yaw as f64, st.pitch as f64]);
                dims.insert(s.id, self.views[&s.id].dim);
            }
        }
        c.lap(Part::Positions);
        let watch = Watch {
            chunks: plugin_hooks::listening(plugin_hooks::ids::PLAYER_CHUNK),
            track: plugin_hooks::listening(plugin_hooks::ids::PLAYER_TRACK),
            untrack: plugin_hooks::listening(plugin_hooks::ids::PLAYER_UNTRACK),
        };
        let host = self.host.clone();
        for dim in self.loaded_dims() {
            self.enter(dim);
            let outbox = std::mem::take(&mut self.outbox);
            let rules = host.sight.rules();
            let cands = crate::view::Candidates::new(
                &snapshot,
                dim,
                self.config.entity_broadcast_range_percentage,
                self.members.entry(dim).or_default(),
            );
            let index = crate::view::OutIndex::new(&outbox);
            let frame = Frame {
                tick: self.tick,
                every: self.stretch.every(),
                chunks: &self.chunks,
                entities: &self.entities,
                snapshot: &snapshot,
                cands: &cands,
                outbox: &outbox,
                index: &index,
                requests: &self.load_requests,
                range_percent: self.config.entity_broadcast_range_percentage,
                rules: rules.as_deref(),
                rules_version: host.sight.version(),
                watch,
            };
            self.lattice.pool().install(|| {
                let mut due: Vec<&mut View> =
                    self.views.values_mut().filter(|v| v.dim == dim).collect();
                pool::each_mut(&mut due, 4, |v| v.update(&frame));
            });
            drop(rules);
            self.tell_seen();
        }
        for (link, uuid) in unlisted {
            link.send(&PlayerInfoRemove { uuids: vec![uuid] });
        }
        self.count_held();
        // View centers moved.
        *self.view_grid.get_mut() = None;
        self.enter(crate::dimension::OVERWORLD);
        c.lap(Part::Views);
    }
}

/// Player packets read in the players stage.
struct Input {
    target: Option<[f64; 3]>,
    /// Moves and block uses in order.
    steps: Vec<Step>,
    /// What the player does after moving in order.
    acts: Vec<Act>,
    /// What the packets cause at once.
    effects: Vec<Effect>,
}

/// Runs one tile stage. With plugins the calling thread runs their events until it ends.
pub(crate) fn run_tiles(
    lattice: &Lattice,
    serve: Option<&Lending>,
    chunks: &mut ChunkMap,
    tiles: &[Vec<TilePos>; 4],
    stage: impl Fn(&mut TileLease<'_>) + Sync,
) {
    let Some(lending) = serve else {
        lattice.run_stage(chunks, tiles, stage);
        return;
    };
    crate::world_access::close();
    crate::world_access::set_stage(Some(lending));
    lattice.run_stage_serving(
        chunks,
        tiles,
        |lease| {
            let _t = lending.tile();
            stage(lease)
        },
        |done| lending.serve_until(done),
        || lending.notify(),
    );
    crate::world_access::set_stage(None);
    crate::world_access::open(chunks);
}

// The player, goal, last told place and old look of a move for Java listeners.
type Heard = (i32, [f64; 3], [f64; 5], [f32; 2]);

// P2 work for one tile applies each player's packets.
pub(crate) fn players_stage(lease: &mut TileLease<'_>, shared: &Shared<'_>) {
    let events = shared.bridge.filter(|b| b.has(EventKind::Move));
    let _events_guard = crate::plugin_events::enter(shared, lease);
    let _tile = crate::loot_world::enter(shared, lease);
    let mut out = TileOut::new(2, lease.tile());
    let mut ids = Vec::new();
    let native = crate::native_plugins::current().filter(|n| n.hears_moves());
    let mut moves: Vec<Heard> = Vec::new();
    let mut acts: Vec<(i32, Vec<Act>)> = Vec::new();
    let mut c = Clock::start();
    for cpos in lease.own_chunks() {
        let in_chunk = match lease.chunk(cpos) {
            Ok(Some(c)) => c.entities.clone(),
            _ => continue,
        };
        for id in in_chunk {
            // Safe because the entity is listed in a chunk this lease owns.
            let Some(p) = (unsafe { shared.entities.get_unchecked(id) }) else {
                continue;
            };
            if !p.is_player() || p.last_tick == shared.tick || p.dim != shared.world.dim {
                continue;
            }
            p.last_tick = shared.tick;
            let look = [p.yaw, p.pitch];
            let mut input = handle_packets(shared, id, p);
            if events.is_some() {
                crate::move_check::remember(p, look);
            }
            ids.push(id);
            acts.push((id, std::mem::take(&mut input.acts)));
            out.effects.append(&mut input.effects);
            // A move that cannot be right goes no further.
            if input.target.is_some_and(|to| {
                !sane(to) || !crate::move_check::allows(lease, shared, p, &input.steps)
            }) {
                let at = p.pos.to_array();
                teleport(p, at);
                continue;
            }
            if let Some(to) = input.target
                && let Some(back) = crate::life_events::jump(p, to)
            {
                // The player stays on the ground where a plugin wants it.
                if back != p.pos.to_array() {
                    move_player(lease, id, p, back);
                }
                p.on_ground = true;
                let at = p.pos.to_array();
                teleport(p, at);
                continue;
            }
            // Rust plugins hear of a move or turn first.
            let from = (p.pos.to_array(), look);
            let to = (input.target.unwrap_or(from.0), [p.yaw, p.pitch]);
            if let Some(n) = native.as_ref().filter(|_| from != to) {
                let moved = n.move_pre(id, from, to);
                if moved != crate::native_plugins::Moved::On {
                    [p.yaw, p.pitch] = look;
                    teleport(p, from.0);
                    if moved == crate::native_plugins::Moved::Back {
                        n.move_post(id, from, to, true);
                    }
                    continue;
                }
            }
            // Turning alone counts as a move too.
            if events.is_some()
                && let Some(told) = crate::move_check::news(p, to.0)
            {
                moves.push((id, to.0, told, look));
                continue;
            }
            if input.target.is_some() {
                move_player(lease, id, p, to.0);
                crate::move_check::arrived(p);
            }
            if let Some(n) = &native {
                n.move_post(id, from, to, false);
            }
        }
    }
    if let Some(bridge) = events
        && !moves.is_empty()
    {
        let move_ids: Vec<i32> = moves.iter().map(|m| m.0).collect();
        let data: Vec<[f64; 10]> = moves
            .iter()
            .map(|&(id, to, from, _)| {
                // Safe for the same reason as above.
                let p = unsafe { shared.entities.get_unchecked(id) }.expect("listed entity");
                let [a, b, c, d, e] = from;
                let (yaw, pitch) = (f64::from(p.yaw), f64::from(p.pitch));
                // Listeners find the player where the move began.
                [p.yaw, p.pitch] = [d as f32, e as f32];
                [a, b, c, d, e, to[0], to[1], to[2], yaw, pitch]
            })
            .collect();
        // The Server thread borrows this lease while the worker waits.
        let view = lease.view();
        let cancelled = shared
            .lending
            .lend(|| {
                crate::world_access::with_lease(view, || bridge.player_moves(&move_ids, &data))
            })
            .unwrap_or_default();
        for (i, &(id, to, from, look)) in moves.iter().enumerate() {
            let Some(p) = (unsafe { shared.entities.get_unchecked(id) }) else {
                continue;
            };
            if cancelled.get(i).copied().unwrap_or(false) {
                // A plugin may have moved the player itself.
                if p.player().is_some_and(|s| s.awaiting_teleport.is_none()) {
                    [p.yaw, p.pitch] = [from[3] as f32, from[4] as f32];
                    move_player(lease, id, p, [from[0], from[1], from[2]]);
                }
                let back = p.pos.to_array();
                teleport(p, back);
                crate::move_check::arrived(p);
                if let Some(n) = &native {
                    let aim = [data[i][8] as f32, data[i][9] as f32];
                    n.move_post(id, (back, look), (to, aim), true);
                }
            } else {
                if [p.yaw, p.pitch] == [from[3] as f32, from[4] as f32] {
                    [p.yaw, p.pitch] = [data[i][8] as f32, data[i][9] as f32];
                }
                let from = p.pos.to_array();
                move_player(lease, id, p, to);
                if let Some(n) = &native {
                    n.move_post(id, (from, look), (to, [p.yaw, p.pitch]), false);
                }
                crate::move_check::told_all(p);
            }
        }
    }
    c.lap(Part::PlayerMove);
    // Everything else runs after movement and uses the newest position.
    for (id, list) in acts {
        let Some(p) = (unsafe { shared.entities.get_unchecked(id) }) else {
            continue;
        };
        let mut ctx = crate::packets::PlayerCtx {
            lease,
            shared,
            id,
            player: p,
            out: &mut out,
        };
        let mut c = Clock::start();
        for act in list {
            crate::packets::act(&mut ctx, act);
        }
        c.lap(Part::PlayerRoute);
        crate::interact::player_tick(&mut ctx);
        c.lap(Part::PlayerInteract);
        crate::admin::fly_tick(&mut ctx);
        crate::survival::player_tick(&mut ctx);
        c.lap(Part::PlayerSurvival);
        crate::plugin_player::player_tick(&mut ctx);
        crate::mobs::apply_trades(&mut ctx);
        crate::containers::tick_player(&mut ctx);
        crate::advancements::watch(ctx.player);
        c.lap(Part::PlayerOther);
    }
    let mut c = Clock::start();
    for id in ids {
        if let (Some(p), Some(pubs)) = (
            unsafe { shared.entities.get_unchecked(id) },
            shared.entities.published(id),
        ) {
            pubs.publish(&p.pub_state());
        }
    }
    if !out.is_empty() {
        shared.out.lock().push(out);
    }
    c.lap(Part::PlayerOther);
}

// Applies queued packets and returns the newest requested position and arm swings.
fn handle_packets(shared: &Shared<'_>, id: i32, e: &mut GameEntity) -> Input {
    let mut input = Input {
        target: None,
        steps: Vec::new(),
        acts: Vec::new(),
        effects: Vec::new(),
    };
    let Some(link) = e.player().map(|p| p.link.clone()) else {
        return input;
    };
    // A client only shows the answer to its newest question.
    let mut question = None;
    for _ in 0..MOST_TAKEN {
        let Some(packet) = link.inbound.pop() else {
            break;
        };
        let awaiting = e.player().and_then(|p| p.awaiting_teleport);
        match packet {
            play::Inbound::AcceptTeleportation(t) if awaiting == Some(t.id) => {
                if !real([t.x, t.y, t.z], Some([t.yaw, t.pitch])) {
                    crate::player_events::kick_invalid(
                        e,
                        "invalid_player_movement",
                        "INVALID_PLAYER_MOVEMENT",
                    );
                    continue;
                }
                if let Some(p) = e.player_mut() {
                    p.awaiting_teleport = None;
                }
            }
            play::Inbound::Move(m) => {
                if !real(m.pos.unwrap_or_default(), m.rot) {
                    crate::player_events::kick_invalid(
                        e,
                        "invalid_player_movement",
                        "INVALID_PLAYER_MOVEMENT",
                    );
                    continue;
                }
                if awaiting.is_some() || !crate::player_events::ready(e) {
                    continue;
                }
                if let Some([yaw, pitch]) = m.rot {
                    e.yaw = yaw;
                    e.pitch = pitch.clamp(-90.0, 90.0);
                    e.head_yaw = yaw;
                }
                e.on_ground = m.on_ground;
                e.horizontal_collision = m.horizontal_collision;
                if m.on_ground {
                    crate::player_pose::set_gliding(e, false);
                }
                if let Some(p) = e.player() {
                    p.host.set_flag(flag::ON_GROUND, m.on_ground);
                }
                let asleep = e.player().is_some_and(|p| p.survival.sleeping.is_some());
                if let Some(to) = m.pos
                    && e.vehicle.is_none()
                    && !asleep
                {
                    input.target = Some(to);
                    input.steps.push(Step::To(to));
                }
            }
            play::Inbound::PlayerLoaded => crate::player_events::client_loaded(e, false),
            play::Inbound::Attack(_)
            | play::Inbound::Interact(_)
            | play::Inbound::Punch
            | play::Inbound::SetCarriedItem(_)
                if crate::player_events::still(e) => {}
            play::Inbound::Attack(a) if crate::player_events::ready(e) => {
                input.acts.push(Act::Attack(a.entity_id))
            }
            play::Inbound::Punch => input.acts.push(Act::Packet(sb::PUNCH, Vec::new())),
            play::Inbound::Interact(i) if crate::player_events::ready(e) => {
                let off = !matches!(i.hand, magnetite_protocol::packets::play::EntityHand::Main);
                let at = [i.location.x, i.location.y, i.location.z];
                input
                    .acts
                    .push(Act::Interact(i.entity_id, u8::from(off), at));
            }
            // The server marks its own lines with control characters.
            play::Inbound::CommandSuggestion(c) if c.command.contains(char::is_control) => {}
            play::Inbound::CommandSuggestion(c) => {
                question = Some((id, c.id, c.command));
            }
            play::Inbound::ChangeGameMode(c) => {
                let mode = GameMode::from_id(c.mode as u8).unwrap_or(GameMode::Survival);
                shared
                    .commands
                    .push((id, format!("\u{1}gamemode {}", mode.name())));
            }
            play::Inbound::PlayerCommand { action, data } if crate::player_events::ready(e) => {
                // Riding jumps and the mount inventory go to the vehicle in the players stage.
                if matches!(action, 3..=5) {
                    let mut body = Vec::new();
                    magnetite_protocol::write_varint(&mut body, action);
                    magnetite_protocol::write_varint(&mut body, data);
                    input.acts.push(Act::Packet(sb::PLAYER_COMMAND, body));
                }
                // Vanilla action ids one and two start and stop sprinting.
                if matches!(action, 1 | 2)
                    && !crate::plugin_events::toggle(
                        magnetite_jvm::events::TOGGLE_SPRINT,
                        id,
                        action == 1,
                    )
                {
                    crate::survival::set_sprinting(e, action == 1);
                }
                if action == 6 {
                    // Start fall flying when a glider allows it.
                    crate::elytra::try_start(e);
                }
                if action == 0 {
                    crate::survival::wake(e, &mut input.effects);
                }
            }
            play::Inbound::PlayerInput(keys) => {
                // Plugins read the keys as the current input.
                let pid = e.id;
                if let Some(p) = e.player_mut()
                    && p.plugin.input != keys
                {
                    crate::life_events::input(pid, keys);
                    p.plugin.input = keys;
                }
                // Forward while riding may stand a sitting camel up.
                if keys & 1 != 0 && e.vehicle.is_some() {
                    input.acts.push(Act::Packet(sb::PLAYER_INPUT, vec![keys]));
                }
                // The shift key bit means sneaking.
                if let Some(p) = e.player().filter(|_| crate::player_events::ready(e)) {
                    let on = keys & 0x20 != 0;
                    let was = p.host.flags.load(Ordering::Relaxed) & flag::SNEAKING != 0;
                    if on == was
                        || !crate::plugin_events::toggle(
                            magnetite_jvm::events::TOGGLE_SNEAK,
                            id,
                            on,
                        )
                    {
                        p.host.set_flag(flag::SNEAKING, on);
                    }
                }
            }
            play::Inbound::ClientInformation(info) if info.view_distance < 0 => {
                crate::player_events::kick_illegal(e, "Invalid client settings");
            }
            play::Inbound::ClientInformation(info) => {
                // Paper fires the options, main hand and locale events before the options apply.
                crate::player_events::client_info(e, &info);
                if let Some(p) = e.player() {
                    p.host.state.lock()[crate::host::field::VIEW_DISTANCE] =
                        info.view_distance as i64;
                    *p.host.options.lock() = Some(info.clone());
                }
                // Skin parts.
                let mut body = Vec::new();
                magnetite_protocol::Encode::encode(&info, &mut body);
                input.acts.push(Act::Packet(sb::CLIENT_INFORMATION, body));
                if let Some(p) = e.player() {
                    *p.host.locale.lock() = info.language;
                }
            }
            play::Inbound::PlayerAbilities(a) => {
                if let Some(p) = e.player()
                    && p.host.flags.load(Ordering::Relaxed) & flag::ALLOW_FLIGHT != 0
                {
                    // A cancelled toggle tells the client its abilities again.
                    let was = p.host.flags.load(Ordering::Relaxed) & flag::FLYING != 0;
                    if was != a.flying && crate::player_events::toggle_flight(id, a.flying) {
                        p.link.send(&p.host.abilities());
                    } else {
                        p.host.set_flag(flag::FLYING, a.flying);
                    }
                }
            }
            play::Inbound::SetCarriedItem(c) if !(0..9).contains(&c.slot) => {
                crate::player_events::kick_illegal(e, "Invalid hotbar selection (Hacking?)");
            }
            play::Inbound::SetCarriedItem(c) => input.acts.push(Act::Slot(c.slot as usize)),
            play::Inbound::CustomPayload(c) => {
                if shared.bridge.is_some()
                    && let Some(p) = e.player()
                {
                    p.host.inbox.push((id, c.channel, c.data));
                }
            }
            play::Inbound::Chat(_) | play::Inbound::ChatCommand(_)
                if crate::survival::body_gone(e) =>
            {
                if let Some(p) = e.player() {
                    let no = Component::translate("chat.disabled.options", vec![]);
                    p.link.send(&SystemChat {
                        message: no.color(NamedColor::Red),
                        overlay: false,
                    });
                }
            }
            play::Inbound::Chat(c) => {
                let msg = c.message.trim();
                if !msg.is_empty() {
                    shared.chat_in.push((id, msg.to_owned()));
                }
            }
            play::Inbound::ChatCommand(cmd) => shared.commands.push((id, cmd)),
            play::Inbound::ClientTickEnd => {
                plugin_hooks::fire(ids::CLIENT_TICK_END, |p| {
                    p.int(id);
                });
            }
            play::Inbound::Other(pid, body) if !crate::packets::dropped(e, pid) => {
                input
                    .steps
                    .extend(crate::move_check::block_step(pid, &body));
                input.acts.push(Act::Packet(pid, body));
            }
            _ => {}
        }
    }
    if let Some(question) = question {
        shared.suggestions.push(question);
    }
    crate::player_events::loading_tick(e);
    input
}

// True when a place and a turn are numbers.
fn real(to: [f64; 3], turn: Option<[f32; 2]>) -> bool {
    !to.iter().any(|v| v.is_nan()) && turn.is_none_or(|t| t.iter().all(|v| v.is_finite()))
}

fn sane(to: [f64; 3]) -> bool {
    to.iter().all(|v| v.is_finite())
        && to[0].abs() < 3.0e7
        && to[1].abs() < 2.0e7
        && to[2].abs() < 3.0e7
}

fn move_player(lease: &mut TileLease<'_>, id: i32, e: &mut GameEntity, to: [f64; 3]) {
    let dist2 = Vec3::from_array(to).distance_sqr(e.pos);
    if !sane(to) || dist2 > 100.0 * 100.0 {
        let back = e.pos.to_array();
        teleport(e, back);
        return;
    }
    let target = ChunkPos::of_block(to[0], to[2]);
    if target != e.chunk {
        match lease.chunk_pair_mut(e.chunk, target) {
            Ok(Some((from, into))) => {
                from.entities.retain(|&x| x != id);
                into.entities.push(id);
                e.chunk = target;
            }
            // Target chunk not loaded yet or outside this lease.
            _ => {
                let back = e.pos.to_array();
                teleport(e, back);
                return;
            }
        }
    }
    e.pos = Vec3::from_array(to);
}

#[cfg(test)]
mod tests {
    use super::Game;

    // The game is shared by the read only scans of the commit phase only if it is Sync.
    #[test]
    fn game_is_sync() {
        fn sync<T: Sync>() {}
        sync::<Game>();
    }
}

#[cfg(test)]
#[path = "test_server.rs"]
pub(crate) mod test_server;

#[cfg(test)]
#[path = "generated_chunk_tests.rs"]
mod generated_chunk_tests;

#[cfg(test)]
#[path = "surroundings_tests.rs"]
mod surroundings_tests;

#[cfg(test)]
#[path = "teleport_tests.rs"]
mod teleport_tests;

#[cfg(test)]
#[path = "illegal_tests.rs"]
mod illegal_tests;
