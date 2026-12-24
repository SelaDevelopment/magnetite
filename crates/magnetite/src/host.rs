use crate::play_times::PlayTimes;
use crate::settle::CURSOR;
use crate::ui;
use crate::world_access::{self, Read};
use crossbeam::queue::SegQueue;
use magnetite_command::lists::{Ban, Profile, now};
use magnetite_command::{GameMode, Lists};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_jvm::{Bridge, PLAYER_STATE_LEN, WORLD_INFO_LEN};
use magnetite_net::Link;
use magnetite_protocol::packets::play::{
    CustomPayloadPlay, PlayerAbilities, PlayerInfoEntry, PlayerInfoUpdate, SystemChat, info_action,
};
use magnetite_protocol::types::{DataValue, ItemStack};
use magnetite_protocol::{Decode, Encode, Packet};
use magnetite_text::Component;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering,
};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// Player state record fields.
pub(crate) mod field {
    pub const GAME_MODE: usize = 0;
    pub const PREVIOUS_GAME_MODE: usize = 1;
    pub const HEALTH: usize = 2;
    pub const MAX_HEALTH: usize = 3;
    pub const FOOD: usize = 4;
    pub const SATURATION: usize = 5;
    pub const EXHAUSTION: usize = 6;
    pub const LEVEL: usize = 7;
    pub const EXP: usize = 8;
    pub const TOTAL_EXP: usize = 9;
    pub const FLAGS: usize = 10;
    pub const WALK_SPEED: usize = 11;
    pub const FLY_SPEED: usize = 12;
    pub const HELD_SLOT: usize = 13;
    pub const VIEW_DISTANCE: usize = 15;
    pub const REFRESH_COMMANDS: i32 = 16;
}

/// Player state flag bits.
pub(crate) mod flag {
    pub const ALLOW_FLIGHT: i64 = 1;
    pub const FLYING: i64 = 2;
    pub const SNEAKING: i64 = 4;
    pub const SPRINTING: i64 = 8;
    pub const ON_GROUND: i64 = 16;
}

/// Plugin message queued for the main window.
pub(crate) type Payload = (i32, String, Vec<u8>);

/// Encoded command trees by operator level and plugin labels.
type TreeCache = HashMap<(u8, Vec<String>, Vec<u8>), Arc<Vec<u8>>>;

/// Rights a player has by permission.
pub(crate) mod right {
    /// Plugins told the rights of this player.
    pub const TOLD: u32 = 1;
    /// Uses entity selectors.
    pub const SELECTORS: u32 = 1 << 1;
    /// Uses command blocks in creative.
    pub const COMMAND_BLOCKS: u32 = 1 << 2;
    /// Uses the debug stick in creative.
    pub const DEBUG_STICK: u32 = 1 << 3;
    /// Uses the debug stick in every game mode.
    pub const DEBUG_STICK_ALWAYS: u32 = 1 << 4;
    /// Places blocks with guarded data in creative.
    pub const PLACE_DATA: u32 = 1 << 5;
    /// Copies the data of blocks in creative.
    pub const COPY_DATA: u32 = 1 << 6;
    /// Hears what commands of others do.
    pub const FEEDBACK: u32 = 1 << 7;
    /// Changes game rules.
    pub const GAME_RULES: u32 = 1 << 8;
    /// Changes the own game mode.
    pub const GAME_MODE: u32 = 1 << 9;
}

/// True when plugins gave a right. The fallback holds until they told any.
pub(crate) fn given(rights: u32, right: u32, otherwise: bool) -> bool {
    if rights & right::TOLD == 0 {
        otherwise
    } else {
        rights & right != 0
    }
}

/// Online player as seen by plugins.
pub(crate) struct HostPlayer {
    pub link: Arc<Link>,
    /// State record, flags and held slot live in their atomics.
    pub state: Mutex<[i64; PLAYER_STATE_LEN]>,
    /// Fields plugins wrote that the player has not taken yet.
    pub written: AtomicU64,
    /// State flag bits.
    pub flags: AtomicI64,
    /// Selected hotbar slot.
    pub held: AtomicI32,
    /// Client locale.
    pub locale: Mutex<String>,
    /// Every client option the client sent last.
    pub options: Mutex<Option<magnetite_protocol::packets::config::ClientInformation>>,
    /// Mirror of the inventory for plugin reads.
    pub inventory: Mutex<Vec<ItemStack>>,
    /// Ender chest.
    pub ender: Mutex<Vec<ItemStack>>,
    /// Body and saddle slots.
    pub worn_extra: Mutex<[ItemStack; 2]>,
    /// Stack on the cursor as plugins set it.
    pub cursor: Mutex<ItemStack>,
    /// Tab list header and footer.
    pub tab: Mutex<crate::tab_text::Tab>,
    /// Custom tab list name.
    pub list_name: Mutex<Option<Component>>,
    /// Plugin command labels in the last command tree.
    pub labels: Mutex<Vec<String>>,
    /// Rights by permission as plugins told them last.
    pub rights: AtomicU32,
    /// Plugin messages for the main window.
    pub inbox: Arc<SegQueue<Payload>>,
    /// The open menu as typed plugin views read it.
    pub menu: Mutex<crate::plugin_menus::MenuMirror>,
    /// The result and the crafting grid of the inventory.
    pub grid: Mutex<Vec<ItemStack>>,
    /// Synched entity data as of the last tick that changed it.
    pub meta: Mutex<Arc<Vec<DataValue>>>,
    /// When the player first and last played.
    pub times: Mutex<PlayTimes>,
}

// A client option as text by its info kind.
pub(crate) fn client_option(
    o: &magnetite_protocol::packets::config::ClientInformation,
    kind: i32,
) -> Option<String> {
    Some(match kind {
        3 => o.view_distance.to_string(),
        4 => o.chat_visibility.to_string(),
        5 => i32::from(o.chat_colors).to_string(),
        6 => o.skin_parts.to_string(),
        7 => o.main_hand.to_string(),
        8 => i32::from(o.text_filtering).to_string(),
        9 => i32::from(o.allows_listing).to_string(),
        10 => o.particle_status.to_string(),
        _ => return None,
    })
}

/// Flag bits a game mode starts with.
pub(crate) fn mode_flags(mode: GameMode) -> i64 {
    match mode {
        GameMode::Creative => flag::ALLOW_FLIGHT,
        GameMode::Spectator => flag::ALLOW_FLIGHT | flag::FLYING,
        _ => 0,
    }
}

impl HostPlayer {
    pub fn new(
        link: Arc<Link>,
        mode: GameMode,
        view_distance: i32,
        locale: &str,
        inbox: Arc<SegQueue<Payload>>,
    ) -> Self {
        let f = |v: f64| v.to_bits() as i64;
        let mut state = [0i64; PLAYER_STATE_LEN];
        state[field::GAME_MODE] = mode.id() as i64;
        state[field::PREVIOUS_GAME_MODE] = -1;
        state[field::HEALTH] = f(20.0);
        state[field::MAX_HEALTH] = f(20.0);
        state[field::FOOD] = 20;
        state[field::SATURATION] = f(5.0);
        state[field::WALK_SPEED] = f(0.1);
        state[field::FLY_SPEED] = f(0.05);
        state[field::VIEW_DISTANCE] = view_distance as i64;
        Self {
            link,
            state: Mutex::new(state),
            flags: AtomicI64::new(mode_flags(mode) | flag::ON_GROUND),
            held: AtomicI32::new(0),
            locale: Mutex::new(locale.to_owned()),
            options: Mutex::new(None),
            inventory: Mutex::new(vec![ItemStack::empty(); 41]),
            ender: Mutex::new(vec![ItemStack::empty(); 27]),
            worn_extra: Mutex::default(),
            cursor: Mutex::new(ItemStack::empty()),
            tab: Mutex::default(),
            list_name: Mutex::new(None),
            labels: Mutex::new(Vec::new()),
            rights: AtomicU32::new(0),
            inbox,
            menu: Mutex::new(Default::default()),
            grid: Mutex::new(vec![ItemStack::empty(); 5]),
            meta: Mutex::new(Default::default()),
            times: Mutex::new(PlayTimes::join(None)),
            written: AtomicU64::new(0),
        }
    }

    /// Takes over what a login listener set on an earlier record of the player.
    pub fn adopt(&self, before: &Self) {
        (*self.tab.lock()).clone_from(&before.tab.lock());
        (*self.list_name.lock()).clone_from(&before.list_name.lock());
        let relaxed = Ordering::Relaxed;
        self.flags.store(before.flags.load(relaxed), relaxed);
        self.held.store(before.held.load(relaxed), relaxed);
        self.written.store(before.written.load(relaxed), relaxed);
        let mut state = self.state.lock();
        let view = state[field::VIEW_DISTANCE];
        *state = *before.state.lock();
        state[field::VIEW_DISTANCE] = view;
    }

    /// The full state record.
    pub fn record(&self) -> [i64; PLAYER_STATE_LEN] {
        let mut s = *self.state.lock();
        s[field::FLAGS] = self.flags.load(Ordering::Relaxed);
        s[field::HELD_SLOT] = self.held.load(Ordering::Relaxed) as i64;
        s
    }

    /// True when plugins gave a right. The fallback holds until they told any.
    pub fn may(&self, right: u32, otherwise: bool) -> bool {
        given(self.rights.load(Ordering::Relaxed), right, otherwise)
    }

    /// Sets or clears flag bits.
    pub fn set_flag(&self, bits: i64, on: bool) {
        if on {
            self.flags.fetch_or(bits, Ordering::Relaxed);
        } else {
            self.flags.fetch_and(!bits, Ordering::Relaxed);
        }
    }

    // Stores a field and marks it as written by a plugin.
    fn write(&self, f: usize, value: i64) {
        self.state.lock()[f] = value;
        self.written.fetch_or(1 << f, Ordering::Relaxed);
    }

    /// Records a game mode change.
    pub fn change_mode(&self, mode: GameMode) -> bool {
        let mut s = self.state.lock();
        let id = mode.id() as i64;
        if s[field::GAME_MODE] == id {
            return false;
        }
        s[field::PREVIOUS_GAME_MODE] = s[field::GAME_MODE];
        s[field::GAME_MODE] = id;
        drop(s);
        let keep = self.flags.load(Ordering::Relaxed) & !(flag::ALLOW_FLIGHT | flag::FLYING);
        self.flags.store(keep | mode_flags(mode), Ordering::Relaxed);
        true
    }

    /// Abilities packet from the record.
    pub fn abilities(&self) -> PlayerAbilities {
        let s = self.record();
        let mode = GameMode::from_id(s[field::GAME_MODE] as u8).unwrap_or(GameMode::Survival);
        let flags = s[field::FLAGS];
        let mut bits = 0u8;
        if matches!(mode, GameMode::Creative | GameMode::Spectator) {
            bits |= 1;
        }
        if flags & flag::FLYING != 0 {
            bits |= 2;
        }
        if flags & flag::ALLOW_FLIGHT != 0 {
            bits |= 4;
        }
        if mode == GameMode::Creative {
            bits |= 8;
        }
        PlayerAbilities {
            flags: bits,
            fly_speed: f64::from_bits(s[field::FLY_SPEED] as u64) as f32,
            walk_speed: f64::from_bits(s[field::WALK_SPEED] as u64) as f32,
        }
    }
}

/// A block a plugin changed.
#[derive(Clone, Debug)]
pub(crate) struct BlockWrite {
    pub dim: u8,
    pub pos: [i32; 3],
    pub state: u32,
    /// The update flags. Without them nothing but the state changes.
    pub flags: Option<u32>,
    /// How it breaks when it is not just set.
    pub breaking: Option<Box<magnetite_block::Breaking>>,
}

// True when other blocks hear of a write.
fn reaches_others(flags: u32) -> bool {
    use magnetite_block::flags::{KNOWN_SHAPE, NEIGHBORS};
    flags & (KNOWN_SHAPE | NEIGHBORS) != KNOWN_SHAPE
}

// The update flags of a block write from Java.
fn write_flags(flags: i32) -> Option<u32> {
    match flags {
        f if f & 1 != 0 => Some(magnetite_block::flags::ALL),
        f if f & 2 != 0 => Some(f as u32 >> 8),
        _ => None,
    }
}

/// Game state shared with the Java bridge. Every method is safe from any thread.
pub(crate) struct GameHost {
    pub tick: AtomicI64,
    pub players: RwLock<HashMap<i32, Arc<HostPlayer>>>,
    /// Last published position and rotation per player.
    pub positions: RwLock<HashMap<i32, [f64; 5]>>,
    /// Plugin inventories somebody looked at.
    pub shared_menus: crate::shared_slots::SharedMenus,
    /// The saves of players.
    pub saves: OnceLock<crate::storage::SavedPlayers>,
    /// The files of the worlds.
    pub world_files: OnceLock<crate::world_identity::WorldFiles>,
    /// The maps of the server.
    pub maps: OnceLock<crate::maps::Maps>,
    /// The last scoreboard changes plugins asked for with their number.
    pub board_news: Mutex<(i32, Vec<u8>)>,
    /// Teleports waiting for the commit phase.
    pub pending: Mutex<Vec<(i32, [f64; 5], i32)>>,
    /// Pending destinations.
    pub overlay: Mutex<HashMap<i32, [f64; 5]>>,
    /// Plugin log lines at error level.
    pub errors: AtomicUsize,
    /// Operators, whitelist and bans.
    pub lists: Arc<Mutex<Lists>>,
    /// The entity id counter.
    pub entity_ids: Arc<AtomicI32>,
    /// Ids of the ender dragons.
    pub(crate) dragon_ids: Mutex<Vec<i32>>,
    /// The running bridge.
    pub bridge: OnceLock<Bridge>,
    /// Most players the server takes.
    pub max_players: AtomicUsize,
    /// Whether players off the whitelist are kicked.
    pub enforce_whitelist: AtomicBool,
    /// Server name and plugins the query port tells.
    pub software: Arc<Mutex<String>>,
    /// Work network threads wait for.
    pub errands: SegQueue<crate::logins::Errand>,
    /// Connections plugins met before their players joined.
    pub met: Mutex<std::collections::HashSet<i32>>,
    /// Connections of refused players whose login event has yet to come.
    pub refused: Mutex<HashMap<i32, crate::logins::Refusal>>,
    /// Connections whose login event let them in.
    pub early: Mutex<HashMap<i32, crate::logins::Early>>,
    /// Join and quit messages on their way through Java by player.
    pub notices: Mutex<HashMap<i32, crate::notices::Notice>>,
    /// The network layer.
    pub net: OnceLock<Arc<magnetite_net::Net>>,
    /// The name to UUID cache and the profile service.
    pub profiles: OnceLock<Arc<crate::profiles::Profiles>>,
    /// Plugin messages from every player.
    pub inbox: Arc<SegQueue<Payload>>,
    /// World info record.
    pub world: Mutex<[i64; WORLD_INFO_LEN]>,
    /// World info writes for the commit phase.
    pub world_writes: Mutex<Vec<(u8, usize, i64)>>,
    /// Dimensions whose world is loaded right now.
    pub worlds_loaded: crate::worlds::DimSet,
    /// Every world of the server.
    pub world_list: RwLock<Arc<Vec<crate::worlds::HostWorld>>>,
    /// Spawn changes plugins made to worlds with their own spawn.
    pub spawn_writes: Mutex<Vec<(u8, [i32; 3], f32)>>,
    /// Blocks plugins changed in every world in order.
    pub block_writes: Mutex<Vec<BlockWrite>>,
    /// Pending block states by dimension id.
    pub block_overlay: crate::worlds::PerDim<Mutex<HashMap<[i32; 3], u32>>>,
    /// Loaded chunk keys.
    pub loaded: RwLock<HashMap<u8, Arc<Vec<i64>>>>,
    /// Last tick durations in nanoseconds.
    pub tick_times: Mutex<Vec<i64>>,
    /// State fields written by plugins.
    pub state_writes: Mutex<Vec<(i32, usize)>>,
    /// Player inventory slots written by plugins.
    pub inventory_writes: Mutex<Vec<(i32, usize, ItemStack)>>,
    /// Players whose command tree must be sent again.
    pub refresh: Mutex<Vec<i32>>,
    /// Shutdown message once a plugin asks to stop.
    pub shutdown: Mutex<Option<String>>,
    /// Encoded command trees by level and plugin labels.
    pub trees: Mutex<TreeCache>,
    /// Plugin menu opens and closes.
    pub menu_ops: Mutex<Vec<(i32, i32, Vec<u8>)>>,
    /// Mirrors and queued writes of the ABI 4 host call.
    pub ops: Mutex<crate::host_ops::Ops>,
    /// Dimension index of each online player.
    pub player_dims: RwLock<HashMap<i32, u8>>,
    /// Chat lines the Java chat pipeline holds.
    pub chat_held: Mutex<HashMap<i32, crate::plugins::HeldChat>>,
    /// Chat results from Java.
    pub chat_out: Mutex<Vec<crate::plugins::ChatOut>>,
    /// Vanilla command lines plugins dispatched.
    pub plugin_commands: Mutex<Vec<(Option<i32>, String)>>,
    /// Entity mirrors and queued entity writes of the entity host call.
    pub entity_ops: Mutex<crate::plugin_entity::EntityOps>,
    /// Player entity state, client state and actions plugins queued.
    pub player_ops: Mutex<crate::plugin_player::PlayerOps>,
    /// Field writes and actions of the common entity API waiting for the main window.
    pub entity_api: Mutex<crate::plugin_entity_api::ApiOps>,
    /// Tick manager writes, resource resends and advancements plugins loaded.
    pub server_ops: Mutex<crate::plugin_server::ServerOps>,
    /// Persistent data of online players as network NBT.
    pub pdc: Mutex<HashMap<Uuid, Vec<u8>>>,
    /// Recipes as players last got them.
    pub recipes_before: Mutex<Option<&'static magnetite_inventory::Recipes>>,
    /// Set after the first data pack load.
    pub packs_loaded: std::sync::atomic::AtomicBool,
    /// Plugin Brigadier nodes Java sent for the next command tree of a player.
    pub command_grafts: Mutex<HashMap<i32, Arc<crate::plugin_commands::Graft>>>,
    /// Command lists Java finished after a worker told plugins about them.
    pub command_lists: Mutex<Vec<(i32, Vec<String>)>>,
    /// Vanilla tree with every plugin command.
    pub plugin_tree: Arc<RwLock<Option<Arc<magnetite_command::Tree>>>>,
    /// Signed command arguments plugins hold and the sends they queued.
    pub signed: Mutex<crate::plugin_commands::SignedStore>,
    /// Players whose tab list entry changed since the last global phase.
    pub tab_dirty: Mutex<Vec<i32>>,
    /// What plugins hid from players.
    pub sight: crate::sight::Sight,
    /// Entities that left the world a short time ago.
    pub departures: Mutex<crate::departures::Departures>,
    /// Entities plugins hold and those of them that left the world.
    pub left: Mutex<crate::left::Left>,
    /// Top level vanilla commands with how each is allowed.
    pub command_roots: OnceLock<Vec<magnetite_command::RootCommand>>,
    /// Commands of native plugins.
    pub native_commands: OnceLock<Arc<magnetite_native::CommandTable>>,
    /// What the Java side last said it holds.
    pub java_memory: Mutex<Option<magnetite_command::JavaMemory>>,
    /// Packets plugins send to several players within this tick.
    pub kept_frames: Mutex<crate::plugin_packets::KeptFrames>,
    /// The tab list texts plugins sent last.
    pub tab_texts: Mutex<crate::tab_text::TabTexts>,
    /// The packets Java listeners want.
    pub ears: Arc<crate::plugin_ears::Wanted>,
    /// Times the metrics service reads.
    pub meter: crate::plugin_metrics::Meter,
    /// Block batches that wait or are done.
    pub batches: crate::block_batches::Batches,
    /// Copies the snapshot service reads.
    pub snapshots: crate::plugin_snapshots::Snapshots,
    /// What the tile and threading services read.
    pub desk: crate::plugin_tiles::Desk,
}

impl GameHost {
    pub fn new(lists: Arc<Mutex<Lists>>, entity_ids: Arc<AtomicI32>) -> Self {
        Self {
            tick: AtomicI64::new(0),
            players: RwLock::default(),
            positions: RwLock::default(),
            shared_menus: Default::default(),
            saves: OnceLock::new(),
            world_files: OnceLock::new(),
            maps: OnceLock::new(),
            board_news: Default::default(),
            pending: Mutex::default(),
            overlay: Mutex::default(),
            errors: AtomicUsize::new(0),
            lists,
            entity_ids,
            dragon_ids: Mutex::default(),
            bridge: OnceLock::new(),
            max_players: AtomicUsize::new(0),
            enforce_whitelist: AtomicBool::new(false),
            software: Arc::default(),
            errands: SegQueue::new(),
            met: Mutex::default(),
            refused: Mutex::default(),
            notices: Mutex::default(),
            early: Mutex::default(),
            net: OnceLock::new(),
            profiles: OnceLock::new(),
            inbox: Arc::new(SegQueue::new()),
            world: Mutex::new([0; WORLD_INFO_LEN]),
            world_writes: Mutex::default(),
            worlds_loaded: crate::worlds::DimSet::overworld(),
            world_list: RwLock::default(),
            spawn_writes: Mutex::default(),
            block_writes: Mutex::default(),
            block_overlay: Default::default(),
            loaded: RwLock::default(),
            tick_times: Mutex::default(),
            state_writes: Mutex::default(),
            inventory_writes: Mutex::default(),
            refresh: Mutex::default(),
            shutdown: Mutex::default(),
            trees: Mutex::default(),
            menu_ops: Mutex::default(),
            ops: Mutex::default(),
            player_dims: RwLock::default(),
            chat_held: Mutex::default(),
            chat_out: Mutex::default(),
            plugin_commands: Mutex::default(),
            entity_ops: Mutex::default(),
            player_ops: Mutex::default(),
            entity_api: Mutex::default(),
            server_ops: Mutex::default(),
            pdc: Mutex::default(),
            recipes_before: Mutex::default(),
            packs_loaded: std::sync::atomic::AtomicBool::new(false),
            command_grafts: Mutex::default(),
            command_lists: Mutex::default(),
            plugin_tree: Arc::default(),
            signed: Mutex::default(),
            tab_dirty: Mutex::default(),
            sight: Default::default(),
            departures: Default::default(),
            left: Default::default(),
            command_roots: OnceLock::new(),
            native_commands: OnceLock::new(),
            java_memory: Mutex::default(),
            kept_frames: Mutex::default(),
            tab_texts: Mutex::default(),
            ears: Arc::default(),
            meter: Default::default(),
            batches: Default::default(),
            snapshots: Default::default(),
            desk: Default::default(),
        }
    }

    pub fn player(&self, id: i32) -> Option<Arc<HostPlayer>> {
        self.players.read().get(&id).cloned()
    }

    fn link(&self, id: i32) -> Option<Arc<Link>> {
        self.players.read().get(&id).map(|p| p.link.clone())
    }

    fn profile(&self, id: i32) -> Option<Profile> {
        let link = self.link(id)?;
        Some(Profile {
            uuid: link.uuid(),
            name: link.profile.name.clone(),
        })
    }

    // Sends a tab list name change to every player.
    fn list_name(&self, id: i32, name: Option<Component>) {
        let Some(p) = self.player(id) else {
            return;
        };
        *p.list_name.lock() = name.clone();
        self.tab_dirty.lock().push(id);
        let bytes = Arc::new(
            PlayerInfoUpdate {
                actions: info_action::UPDATE_DISPLAY_NAME,
                entries: vec![PlayerInfoEntry {
                    uuid: p.link.uuid(),
                    display_name: name,
                    ..Default::default()
                }],
            }
            .to_bytes(),
        );
        for (viewer, other) in self.players.read().iter() {
            if self.sight.sees(*viewer, id) {
                other.link.send_raw(bytes.clone());
            }
        }
    }
}

fn account_record(w: &mut WireWriter, fields: [&str; 7]) {
    for f in fields {
        w.str(f);
    }
}

impl magnetite_jvm::Host for GameHost {
    fn log(&self, level: i32, message: &str) {
        match level {
            0 => tracing::trace!(target: "plugin", "{message}"),
            1 => tracing::debug!(target: "plugin", "{message}"),
            2 => tracing::info!(target: "plugin", "{message}"),
            3 => tracing::warn!(target: "plugin", "{message}"),
            _ => {
                self.errors.fetch_add(1, Ordering::Relaxed);
                tracing::error!(target: "plugin", "{message}")
            }
        }
    }

    fn current_tick(&self) -> i64 {
        self.tick.load(Ordering::Relaxed)
    }

    fn online_players(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.players.read().keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    fn player_name(&self, id: i32) -> Option<String> {
        self.link(id).map(|l| l.profile.name.clone())
    }

    fn player_uuid(&self, id: i32) -> Option<[i64; 2]> {
        let (hi, lo) = self.link(id)?.uuid().as_u64_pair();
        Some([hi as i64, lo as i64])
    }

    fn player_location(&self, id: i32) -> Option<[f64; 5]> {
        if let Some(p) = self.overlay.lock().get(&id) {
            return Some(*p);
        }
        let live = world_access::calmly(id, |e| {
            let [x, y, z] = e.pos.to_array();
            [x, y, z, f64::from(e.yaw), f64::from(e.pitch)]
        });
        live.or_else(|| self.positions.read().get(&id).copied())
    }

    fn send_message(&self, id: i32, json: &str) -> bool {
        let Some(link) = self.link(id) else {
            return false;
        };
        link.send(&SystemChat {
            message: Component::from_json_str(json),
            overlay: false,
        });
        true
    }

    fn kick(&self, id: i32, json: &str) -> bool {
        let Some(link) = self.link(id) else {
            return false;
        };
        link.disconnect(Component::from_json_str(json));
        true
    }

    fn teleport(&self, id: i32, pos: [f64; 5]) -> bool {
        if !self.players.read().contains_key(&id) || pos.iter().any(|v| !v.is_finite()) {
            return false;
        }
        self.pending.lock().push((id, pos, 0));
        self.overlay.lock().insert(id, pos);
        self.settle();
        true
    }

    fn broadcast(&self, json: &str) {
        let bytes = Arc::new(
            SystemChat {
                message: Component::from_json_str(json),
                overlay: false,
            }
            .to_bytes(),
        );
        for p in self.players.read().values() {
            p.link.send_raw(bytes.clone());
        }
    }

    fn op_level(&self, id: i32) -> Option<u8> {
        let uuid = self.link(id)?.uuid();
        Some(self.lists.lock().level(uuid))
    }

    fn set_op_level(&self, id: i32, level: u8) -> bool {
        let Some(profile) = self.profile(id) else {
            return false;
        };
        if self.lists.lock().set_level(profile, level) {
            self.refresh.lock().push(id);
        }
        true
    }

    fn player_state(&self, id: i32) -> Option<[i64; PLAYER_STATE_LEN]> {
        let p = self.player(id)?;
        let mut rec = p.record();
        if world_access::in_main_window() {
            let waits = p.written.load(Ordering::Relaxed);
            world_access::entity(id, |_, e| {
                crate::survival::live_record(e, waits, &mut rec);
            });
        }
        Some(rec)
    }

    fn set_player_state(&self, id: i32, f: i32, value: i64) -> i32 {
        let Some(p) = self.player(id) else {
            return -1;
        };
        if f == field::REFRESH_COMMANDS {
            self.refresh.lock().push(id);
            return 0;
        }
        let Ok(f) = usize::try_from(f) else {
            return -2;
        };
        let finite = |v: i64| f64::from_bits(v as u64).is_finite();
        match f {
            field::GAME_MODE => {
                let Some(mode) = u8::try_from(value).ok().and_then(GameMode::from_id) else {
                    return -2;
                };
                p.change_mode(mode);
            }
            field::FLAGS => {
                let bits = flag::ALLOW_FLIGHT | flag::FLYING;
                p.set_flag(bits, false);
                p.set_flag(value & bits, true);
            }
            field::HELD_SLOT => {
                if !(0..9).contains(&value) {
                    return -2;
                }
                p.held.store(value as i32, Ordering::Relaxed);
            }
            field::HEALTH
            | field::SATURATION
            | field::EXHAUSTION
            | field::EXP
            | field::WALK_SPEED
            | field::FLY_SPEED => {
                if !finite(value) {
                    return -2;
                }
                p.write(f, value);
            }
            field::FOOD | field::LEVEL | field::TOTAL_EXP => {
                p.write(f, value.clamp(0, i32::MAX as i64));
            }
            _ => return -2,
        }
        self.state_writes.lock().push((id, f));
        self.settle();
        0
    }

    fn player_address(&self, id: i32) -> Option<Vec<u8>> {
        let addr = self.link(id)?.addr;
        let mut out = match addr.ip() {
            IpAddr::V4(v) => v.octets().to_vec(),
            IpAddr::V6(v) => v.octets().to_vec(),
        };
        out.extend_from_slice(&addr.port().to_be_bytes());
        Some(out)
    }

    fn client_info(&self, id: i32, kind: i32) -> Option<String> {
        let p = self.player(id)?;
        match kind {
            0 => Some(p.locale.lock().clone()),
            1 => Some(p.link.brand.lock().clone()),
            2 => Some(p.link.virtual_host.clone()),
            12 => Some(
                p.link
                    .channels
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\0"),
            ),
            11 => Some(self.refused.lock().get(&p.link.connection)?.told()),
            _ => client_option(p.options.lock().as_ref()?, kind),
        }
    }

    fn send_ui(&self, id: i32, kind: i32, data: &[u8]) -> bool {
        // Links without a player are the server links every joining player gets.
        if id < 0 && kind == ui::kind::LINKS {
            if let (Some(links), Some(net)) = (ui::links(data), self.net.get()) {
                net.live.set_links(links);
            }
            return true;
        }
        let Some(p) = self.player(id) else {
            return false;
        };
        match kind {
            ui::kind::HEADER | ui::kind::FOOTER => {
                let text = self.tab_texts.lock().get(data);
                let mut tab = p.tab.lock();
                if kind == ui::kind::HEADER {
                    tab.header = text;
                } else {
                    tab.footer = text;
                }
                p.link.send_raw(Arc::new(tab.packet()));
            }
            ui::kind::TAB_LIST => {
                let mut r = WireReader::new(data);
                let (Some(header), Some(footer)) = (r.bytes(), r.bytes()) else {
                    return false;
                };
                let mut tab = p.tab.lock();
                *tab = {
                    let mut texts = self.tab_texts.lock();
                    crate::tab_text::Tab {
                        header: texts.get(header),
                        footer: texts.get(footer),
                    }
                };
                p.link.send_raw(Arc::new(tab.packet()));
            }
            ui::kind::LIST_NAME => {
                let name = (!data.is_empty()).then(|| ui::text(data));
                self.list_name(id, name);
            }
            _ => {
                if let Some(bytes) = ui::self_packet(kind, data) {
                    p.link.send_raw(Arc::new(bytes));
                }
            }
        }
        true
    }

    fn plugin_message(&self, id: i32, channel: &str, data: &[u8]) -> bool {
        let Some(link) = self.link(id) else {
            return false;
        };
        if !channel.is_empty() && data.len() <= 1 << 20 {
            link.send(&CustomPayloadPlay {
                channel: channel.to_owned(),
                data: data.to_vec(),
            });
        }
        true
    }

    fn scoreboard_ops(&self, id: i32, ops: &[u8]) -> bool {
        let Some(link) = self.link(id) else {
            return false;
        };
        if self.board_waits(id, ops) {
            return true;
        }
        for bytes in ui::scoreboard_packets(ops) {
            link.send_raw(Arc::new(bytes));
        }
        true
    }

    fn inventory_read(&self, id: i32, container: i32) -> Option<Vec<u8>> {
        let p = self.player(id)?;
        let slots = match container {
            0 => self.live_slots(id).unwrap_or_else(|| {
                let mut all = p.inventory.lock().clone();
                all.extend(p.worn_extra.lock().iter().cloned());
                all
            }),
            1 => p.ender.lock().clone(),
            2 => p.menu.lock().own(),
            3 => vec![
                self.live_cursor(id)
                    .unwrap_or_else(|| p.cursor.lock().clone()),
            ],
            4 => p.grid.lock().clone(),
            _ => return None,
        };
        let mut w = WireWriter::new();
        w.int(slots.len() as i32);
        for s in &slots {
            if s.is_empty() {
                w.int(0);
            } else {
                let mut bytes = Vec::new();
                s.encode(&mut bytes);
                w.bytes(&bytes);
            }
        }
        Some(w.finish())
    }

    fn inventory_write(&self, id: i32, container: i32, slot: i32, item: &[u8]) -> i32 {
        let Some(p) = self.player(id) else {
            return -1;
        };
        let stack = if item.is_empty() {
            ItemStack::empty()
        } else {
            let mut r = item;
            match ItemStack::decode(&mut r) {
                Ok(s) if r.is_empty() => s,
                _ => return -2,
            }
        };
        let Ok(slot) = usize::try_from(slot) else {
            return -2;
        };
        match container {
            0 if slot < 41 => {
                p.inventory.lock()[slot] = stack.clone();
                self.inventory_writes.lock().push((id, slot, stack));
            }
            1 if slot < 27 => p.ender.lock()[slot] = stack,
            0 if slot < CURSOR => {
                p.worn_extra.lock()[slot - 41] = stack.clone();
                self.inventory_writes.lock().push((id, slot, stack));
            }
            3 if slot == 0 => {
                p.cursor.lock().clone_from(&stack);
                self.inventory_writes.lock().push((id, CURSOR, stack));
            }
            4 if slot < 5 => {
                p.grid.lock()[slot] = stack;
                let mut w = WireWriter::new();
                w.int(slot as i32).bytes(item);
                let op = crate::plugin_menus::op::GRID;
                self.menu_ops.lock().push((id, op, w.finish()));
            }
            _ => return -2,
        }
        self.settle();
        0
    }

    fn block_states(&self, world: i32, positions: &[i32], out: &mut [i32]) -> i32 {
        let Some(dim) = self.world_dim(world) else {
            return -1;
        };
        let pos: Vec<[i32; 3]> = positions
            .chunks_exact(3)
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let mut missing = Vec::new();
        let mut read = |missing: &mut Vec<magnetite_world::ChunkPos>| {
            // Pending writes of each world sit in its overlay.
            let overlay = self.block_overlay[dim].lock();
            world_access::read_blocks_dim(dim, &pos, |i, r| {
                out[i] = match (overlay.get(&pos[i]), r) {
                    (Some(&s), _) => s as i32,
                    (None, Read::State(s)) => s as i32,
                    (None, Read::Unloaded) => {
                        let c = magnetite_world::ChunkPos::new(pos[i][0] >> 4, pos[i][2] >> 4);
                        if !missing.contains(&c) {
                            missing.push(c);
                        }
                        -1
                    }
                };
            })
        };
        let ok = read(&mut missing);
        // The main window loads chunks a plugin reads.
        if ok && !missing.is_empty() && world_access::in_main_window() {
            return -2;
        }
        if ok { 0 } else { -2 }
    }

    fn set_blocks(&self, world: i32, records: &[i32], flags: i32) -> i32 {
        let Some(dim) = self.world_dim(world) else {
            return -1;
        };
        let update = write_flags(flags);
        let mut writes = self.block_writes.lock();
        let mut overlay = self.block_overlay[dim].lock();
        for r in records.chunks_exact(4) {
            let (pos, state) = ([r[0], r[1], r[2]], r[3] as u32);
            if r[3] < 0 || magnetite_data::blocks::block_of_state(state).is_none() {
                continue;
            }
            writes.push(BlockWrite {
                dim,
                pos,
                state,
                flags: update,
                breaking: None,
            });
            overlay.insert(pos, state);
        }
        drop((writes, overlay));
        // Writes that tell no other block stay together until something else looks.
        if update.is_some_and(reaches_others) {
            self.settle();
        }
        0
    }

    fn world_info(&self, world: i32) -> Option<[i64; WORLD_INFO_LEN]> {
        // The world record belongs to the overworld.
        let dim = self.world_dim(world)?;
        let own = |h: &Self| {
            h.world_list
                .read()
                .iter()
                .any(|w| w.id == dim && w.spawn.is_some())
        };
        if dim != 0 && !own(self) && !crate::plugin_gen::generates(dim) {
            // The main window finds the spawn of a world the first time a plugin reads it.
            world_access::game_mut(|g| g.ensure_spawn(dim));
        }
        let mut r = *self.world.lock();
        if dim != 0 {
            let ops = self.ops.lock();
            if let Some(d) = ops.difficulties.get(&dim) {
                r[DIFFICULTY] = *d;
            }
            let sky = ops.skies.get(&dim).copied().unwrap_or_default();
            for (at, v) in SKY.into_iter().zip(sky) {
                r[at] = v;
            }
        }
        if let Some(w) = self.world_list.read().iter().find(|w| w.id == dim) {
            r[8] = w.seed;
            if let Some((p, yaw)) = w.spawn {
                r[5] = i64::from(p[0]);
                r[6] = i64::from(p[1]);
                r[7] = i64::from(p[2]);
                r[13] = i64::from(yaw.to_bits());
            }
        }
        Some(r)
    }

    fn set_world_info(&self, world: i32, f: i32, value: i64) -> i32 {
        let Ok(f) = usize::try_from(f) else {
            return -2;
        };
        let sky = SKY.iter().position(|s| *s == f);
        if world != 0 && sky.is_none() {
            return self.set_own_spawn(world, f as i32, value);
        }
        let valid = match f {
            0 | 1 | 3 | 5..=7 => true,
            2 => (0..4).contains(&value),
            4 => (0..4).contains(&value),
            12 => value == 0 || value == 1,
            _ => false,
        };
        if !valid {
            return -2;
        }
        let Some(dim) = self.world_dim(world) else {
            return -1;
        };
        // The daylight bit stays until the sky is looked at again.
        let shown = |old: i64| match f {
            2 => value | old & crate::skies::BRIGHT,
            _ => value,
        };
        match sky {
            Some(at) if dim != 0 => {
                let mut ops = self.ops.lock();
                let sky = ops.skies.entry(dim).or_default();
                sky[at] = shown(sky[at]);
            }
            _ => {
                let mut record = self.world.lock();
                record[f] = shown(record[f]);
            }
        }
        self.world_writes.lock().push((dim, f, value));
        self.settle();
        0
    }

    fn loaded_chunks(&self, world: i32) -> Option<Vec<i64>> {
        let dim = self.world_dim(world)?;
        if crate::world_access::in_main_window() {
            return crate::world_access::game(|g| g.loaded_keys(dim)).flatten();
        }
        self.loaded
            .read()
            .get(&dim)
            .map(|keys| keys.as_ref().clone())
    }

    fn registry_snapshot(&self, registry: &str) -> Option<Vec<u8>> {
        crate::snapshots::registry(registry)
    }

    fn tag_snapshot(&self, registry: &str) -> Option<Vec<u8>> {
        crate::snapshots::tags(registry)
    }

    fn next_entity_id(&self) -> i32 {
        self.entity_ids.fetch_add(1, Ordering::Relaxed)
    }

    fn tick_times(&self) -> Vec<i64> {
        self.tick_times.lock().clone()
    }

    fn request_shutdown(&self, json: &str) {
        *self.shutdown.lock() = Some(json.to_owned());
    }

    fn account_list(&self, list: i32) -> Option<Vec<u8>> {
        let lists = self.lists.lock();
        let mut w = WireWriter::new();
        match list {
            0 => {
                for (p, level) in &lists.ops {
                    let (uuid, level) = (p.uuid.to_string(), level.to_string());
                    account_record(&mut w, [&uuid, &p.name, &level, "", "", "", ""]);
                }
            }
            1 => {
                for p in &lists.whitelist {
                    let uuid = p.uuid.to_string();
                    account_record(&mut w, [&uuid, &p.name, "", "", "", "", ""]);
                }
            }
            2 | 3 => {
                let bans = if list == 2 {
                    &lists.bans
                } else {
                    &lists.ip_bans
                };
                for b in bans {
                    let (key, name) = match (&b.profile, &b.ip) {
                        (Some(p), _) => (p.uuid.to_string(), p.name.clone()),
                        (None, Some(ip)) => (ip.clone(), String::new()),
                        _ => continue,
                    };
                    let expires = b.expires.map_or_else(
                        || "forever".to_owned(),
                        magnetite_command::lists::format_date,
                    );
                    account_record(
                        &mut w,
                        [&key, &name, "", &b.source, &b.reason, &b.created, &expires],
                    );
                }
            }
            _ => return None,
        }
        Some(w.finish())
    }

    fn call(&self, op: i32, world: i32, input: &[u8]) -> Result<Vec<u8>, i32> {
        if op != crate::host_ops::op::ITEM {
            self.settle_blocks();
        }
        let out = self.host_call(op, world, input);
        self.settle();
        out
    }

    fn player_menu(&self, id: i32, op: i32, data: &[u8]) -> i32 {
        let Some(player) = self.player(id) else {
            return -1;
        };
        if crate::plugin_menus::write_live(&player, op, data) {
            return 0;
        }
        self.menu_ops.lock().push((id, op, data.to_vec()));
        self.settle();
        0
    }

    fn account_list_edit(&self, list: i32, op: i32, record: &[u8]) -> i32 {
        let mut r = WireReader::new(record);
        let mut fields = [""; 7];
        for f in &mut fields {
            match r.str() {
                Some(s) => *f = s,
                None => break,
            }
        }
        let [key, name, level, source, reason, created, expires] = fields;
        let add = op == 0;
        let profile = || {
            Uuid::parse_str(key).ok().map(|uuid| Profile {
                uuid,
                name: name.to_owned(),
            })
        };
        let mut lists = self.lists.lock();
        let changed = match (list, add) {
            (0, _) => {
                let Some(p) = profile() else {
                    return -1;
                };
                let uuid = p.uuid;
                let level = if add {
                    level.parse().unwrap_or(lists.op_level)
                } else {
                    0
                };
                let changed = lists.set_level(p, level);
                if changed {
                    let ids: Vec<i32> = self
                        .players
                        .read()
                        .iter()
                        .filter(|(_, hp)| hp.link.uuid() == uuid)
                        .map(|(&id, _)| id)
                        .collect();
                    self.refresh.lock().extend(ids);
                }
                changed
            }
            (1, true) => match profile() {
                Some(p) => lists.whitelist_add(p),
                None => return -1,
            },
            (1, false) => match profile() {
                Some(p) => lists.whitelist_remove(p.uuid),
                None => return -1,
            },
            (2 | 3, true) => {
                let ban = Ban {
                    profile: if list == 2 { profile() } else { None },
                    ip: (list == 3).then(|| key.to_owned()),
                    created: if created.is_empty() {
                        now()
                    } else {
                        created.to_owned()
                    },
                    source: if source.is_empty() {
                        "Server".to_owned()
                    } else {
                        source.to_owned()
                    },
                    reason: if reason.is_empty() {
                        "Banned by an operator.".to_owned()
                    } else {
                        reason.to_owned()
                    },
                    expires: magnetite_command::lists::parse_date(expires),
                };
                if list == 2 && ban.profile.is_none() {
                    return -1;
                }
                lists.ban(ban)
            }
            (2, false) => match profile() {
                Some(p) => lists.unban(p.uuid),
                None => return -1,
            },
            (3, false) => lists.pardon_ip(key),
            _ => return -1,
        };
        if changed { 0 } else { 1 }
    }
}

impl GameHost {
    /// Dimension id of a world id plugins pass.
    pub(crate) fn world_dim(&self, world: i32) -> Option<u8> {
        let d = u8::try_from(world).ok()?;
        (d == 0 || self.world_list.read().iter().any(|w| w.id == d)).then_some(d)
    }

    // Spawn writes of a world other than the overworld.
    fn set_own_spawn(&self, world: i32, f: i32, value: i64) -> i32 {
        let Some(dim) = self.world_dim(world) else {
            return -1;
        };
        let mut list = self.world_list.write();
        let mut next = list.as_ref().clone();
        let Some(w) = next.iter_mut().find(|w| w.id == dim) else {
            return -1;
        };
        let (mut p, mut yaw) = w.spawn.unwrap_or(([0, 64, 0], 0.0));
        match f {
            4 if (0..4).contains(&value) => {
                let mut ops = self.ops.lock();
                ops.difficulties.insert(dim, value);
                let write = crate::host_ops::Pending::Difficulty(dim, value);
                ops.pending.push(write);
                return 0;
            }
            5..=7 => p[f as usize - 5] = value as i32,
            13 => yaw = f32::from_bits(value as u32),
            _ => return -1,
        }
        w.spawn = Some((p, yaw));
        *list = Arc::new(next);
        self.spawn_writes.lock().push((dim, p, yaw));
        0
    }
}

// Place of the difficulty in the world record.
const DIFFICULTY: usize = 4;

// Places of the glance at the sky in the world record.
const SKY: [usize; 4] = [1, 2, 3, 12];

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_jvm::Host;
    use magnetite_lattice::ChunkMap;
    use magnetite_world::{ChunkCell, ChunkPos, FlatGenerator};

    fn host(name: &str) -> GameHost {
        let dir =
            std::env::temp_dir().join(format!("magnetite-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lists = Arc::new(Mutex::new(Lists::load(&dir, false, 4)));
        GameHost::new(lists, Arc::new(AtomicI32::new(1)))
    }

    fn record(fields: [&str; 7]) -> Vec<u8> {
        let mut w = WireWriter::new();
        account_record(&mut w, fields);
        w.finish()
    }

    #[test]
    fn account_lists_round_trip() {
        let h = host("lists");
        let uuid = Uuid::new_v4().to_string();
        let op = record([&uuid, "Steve", "3", "", "", "", ""]);
        assert_eq!(h.account_list_edit(0, 0, &op), 0);
        assert_eq!(h.account_list_edit(0, 0, &op), 1, "unchanged");
        assert_eq!(h.lists.lock().ops[0].1, 3);
        let bytes = h.account_list(0).unwrap();
        let mut r = WireReader::new(&bytes);
        assert_eq!(r.str(), Some(uuid.as_str()));
        assert_eq!(r.str(), Some("Steve"));
        assert_eq!(r.str(), Some("3"));
        let ban = record(["10.0.0.9", "", "", "Console", "spam", "", ""]);
        assert_eq!(h.account_list_edit(3, 0, &ban), 0);
        assert_eq!(h.lists.lock().ip_banned("10.0.0.9").unwrap().reason, "spam");
        assert_eq!(h.account_list_edit(3, 1, &ban), 0);
        assert_eq!(
            h.account_list_edit(2, 0, &record(["bad", "", "", "", "", "", ""])),
            -1
        );
        assert!(h.account_list(9).is_none());
    }

    #[test]
    fn world_writes_validate_and_queue() {
        let h = host("world");
        assert_eq!(h.set_world_info(0, 1, 13000), 0);
        assert_eq!(h.world_info(0).unwrap()[1], 13000);
        assert_eq!(h.set_world_info(0, 8, 5), -2, "seed is read only");
        assert_eq!(h.set_world_info(0, 4, 9), -2, "no such difficulty");
        assert_eq!(h.set_world_info(1, 1, 0), -1, "unknown world");
        assert_eq!(h.world_writes.lock().as_slice(), &[(0, 1, 13000)]);
    }

    #[test]
    fn block_reads_see_pending_writes_only_with_a_view() {
        let h = host("blocks");
        let generator = FlatGenerator::default();
        let mut map = ChunkMap::default();
        let pos = ChunkPos::new(0, 0);
        map.insert(pos, Box::new(ChunkCell::new(generator.generate(pos))));
        let y = generator.surface_y();
        let stone = magnetite_data::blocks::default_state("stone").unwrap() as i32;
        assert_eq!(h.set_blocks(0, &[2, y, 2, stone], 0), 0);
        let mut out = [0; 2];
        world_access::close();
        assert_eq!(h.block_states(0, &[2, y, 2, 3, y - 1, 3], &mut out), -2);
        world_access::open(&map);
        assert_eq!(h.block_states(0, &[2, y, 2, 3, y - 1, 3], &mut out), 0);
        world_access::close();
        assert_eq!(out[0], stone, "the pending write");
        assert_ne!(out[1], 0, "the ground");
        assert_eq!(h.block_states(5, &[0, 0, 0], &mut out), -1);
    }
}

#[cfg(test)]
#[path = "rights_tests.rs"]
mod rights_tests;
