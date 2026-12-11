use crate::channels::channel_emit;
use crate::downcalls::*;
use std::sync::atomic::AtomicU8;
use std::sync::{Arc, OnceLock};

/// Table ABI version.
pub const ABI_VERSION: u32 = 5;

/// Number of event flag bytes, one for every u8 event id.
pub const EVENT_KINDS: usize = 256;

/// Longs in a player state record.
pub const PLAYER_STATE_LEN: usize = 16;

/// Longs in a world info record.
pub const WORLD_INFO_LEN: usize = 16;

/// Event kinds with a flag byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EventKind {
    /// Player joined.
    Join = 0,
    /// Player left.
    Quit = 1,
    /// Player moved.
    Move = 2,
    /// Player chatted.
    Chat = 3,
    /// Player ran a command.
    Command = 4,
    /// Player passed the vanilla login checks.
    PreLogin = 5,
    /// Player is about to spawn.
    Login = 6,
    /// Some plugin completes commands.
    TabComplete = 7,
    /// Some plugin listens on a channel.
    PluginMessage = 8,
}

/// Game state the Java side may query from any thread.
pub trait Host: Send + Sync {
    /// Writes a plugin log line.
    fn log(&self, level: i32, message: &str);
    fn current_tick(&self) -> i64;
    /// Entity ids of online players.
    fn online_players(&self) -> Vec<i32>;
    fn player_name(&self, id: i32) -> Option<String>;
    /// Player UUID as two halves.
    fn player_uuid(&self, id: i32) -> Option<[i64; 2]>;
    /// Position and rotation including pending teleports.
    fn player_location(&self, id: i32) -> Option<[f64; 5]>;
    /// Sends JSON text to a player.
    fn send_message(&self, id: i32, json: &str) -> bool;
    /// Kicks a player with JSON text.
    fn kick(&self, id: i32, json: &str) -> bool;
    /// Queues a teleport for the next commit phase.
    fn teleport(&self, id: i32, pos: [f64; 5]) -> bool;
    /// Sends JSON text to everyone.
    fn broadcast(&self, json: &str);
    /// Tile of a player.
    fn player_tile(&self, id: i32) -> Option<[i32; 2]>;
    /// Operator level of a player.
    fn op_level(&self, id: i32) -> Option<u8>;
    /// Grants or revokes operator status.
    fn set_op_level(&self, id: i32, level: u8) -> bool;
    /// The fixed player state record.
    fn player_state(&self, id: i32) -> Option<[i64; PLAYER_STATE_LEN]>;
    /// Writes one state field. Returns 0, minus one when gone, minus two when not writable.
    fn set_player_state(&self, id: i32, field: i32, value: i64) -> i32;
    /// Remote address bytes followed by the port.
    fn player_address(&self, id: i32) -> Option<Vec<u8>>;
    /// Locale, brand or virtual host.
    fn client_info(&self, id: i32, kind: i32) -> Option<String>;
    /// Shows titles, action bars, tab list text and boss bars.
    fn send_ui(&self, id: i32, kind: i32, data: &[u8]) -> bool;
    /// Sends a custom payload.
    fn plugin_message(&self, id: i32, channel: &str, data: &[u8]) -> bool;
    /// Applies scoreboard operation records.
    fn scoreboard_ops(&self, id: i32, ops: &[u8]) -> bool;
    /// Every slot of a container as length prefixed item codec bytes.
    fn inventory_read(&self, id: i32, container: i32) -> Option<Vec<u8>>;
    /// Sets one slot. Returns 0, minus one when gone, minus two for a bad slot.
    fn inventory_write(&self, id: i32, container: i32, slot: i32, item: &[u8]) -> i32;
    /// Block states for xyz triples. Returns 0, minus one for an unknown world, minus two when not now.
    fn block_states(&self, world: i32, positions: &[i32], out: &mut [i32]) -> i32;
    /// Queues block writes given as xyz and state.
    fn set_blocks(&self, world: i32, records: &[i32], flags: i32) -> i32;
    /// The world info record.
    fn world_info(&self, world: i32) -> Option<[i64; WORLD_INFO_LEN]>;
    /// Writes one world info field.
    fn set_world_info(&self, world: i32, field: i32, value: i64) -> i32;
    /// Loaded chunk keys.
    fn loaded_chunks(&self, world: i32) -> Option<Vec<i64>>;
    /// One registry in network id order.
    fn registry_snapshot(&self, registry: &str) -> Option<Vec<u8>>;
    /// Every tag of a registry.
    fn tag_snapshot(&self, registry: &str) -> Option<Vec<u8>>;
    /// Reserves an entity id.
    fn next_entity_id(&self) -> i32;
    /// Last tick durations in nanoseconds, newest first.
    fn tick_times(&self) -> Vec<i64>;
    /// Starts an orderly stop.
    fn request_shutdown(&self, json: &str);
    /// Snapshot of one account list.
    fn account_list(&self, list: i32) -> Option<Vec<u8>>;
    /// Adds or removes one account list record.
    fn account_list_edit(&self, list: i32, op: i32, record: &[u8]) -> i32;
    /// Opens a plugin menu with op 0 or closes the open menu with op 1. Deferred to the next tick.
    fn player_menu(&self, id: i32, op: i32, data: &[u8]) -> i32;
    /// The multiplexed ABI 4 call. Returns the result bytes, or a negative error code.
    fn call(&self, op: i32, world: i32, input: &[u8]) -> Result<Vec<u8>, i32>;
}

static HOST: OnceLock<Arc<dyn Host>> = OnceLock::new();

pub(crate) fn set_host(h: Arc<dyn Host>) {
    let _ = HOST.set(h);
}

pub(crate) fn host() -> &'static dyn Host {
    HOST.get().expect("host set before the JVM starts").as_ref()
}

type Buf = *mut u8;
type Text = *const u8;

/// Native table shared with Java. Layout must match the ABI document.
#[repr(C)]
pub(crate) struct NativeTable {
    pub abi_version: u32,
    pub table_size: u32,
    pub log: extern "C" fn(i32, Text, i32),
    pub current_tick: extern "C" fn() -> i64,
    pub online_players: extern "C" fn(*mut i32, i32) -> i32,
    pub player_name: extern "C" fn(i32, Buf, i32) -> i32,
    pub player_uuid: extern "C" fn(i32, *mut i64) -> i32,
    pub player_location: extern "C" fn(i32, *mut f64) -> i32,
    pub player_send_message: extern "C" fn(i32, Text, i32) -> i32,
    pub player_kick: extern "C" fn(i32, Text, i32) -> i32,
    pub player_teleport: extern "C" fn(i32, *const f64) -> i32,
    pub broadcast: extern "C" fn(Text, i32),
    pub player_tile: extern "C" fn(i32, *mut i32) -> i32,
    pub up_run_tasks: Option<extern "C" fn(i64)>,
    pub up_player_join: Option<extern "C" fn(i32)>,
    pub up_player_quit: Option<extern "C" fn(i32)>,
    pub up_player_moves: Option<extern "C" fn(i32, *const i32, *const f64, *mut u8)>,
    pub up_player_chat: Option<extern "C" fn(i32, Text, i32) -> i32>,
    pub up_player_command: Option<extern "C" fn(i32, Text, i32) -> i32>,
    pub up_shutdown: Option<extern "C" fn()>,
    pub event_flags: *const AtomicU8,
    pub event_kinds: u64,
    pub up_noop: Option<extern "C" fn()>,
    pub up_commands: Option<extern "C" fn(i32, Buf, i32) -> i32>,
    pub up_tab_complete: Option<extern "C" fn(i32, Text, i32, Buf, i32) -> i32>,
    pub up_console_command: Option<extern "C" fn(Text, i32) -> i32>,
    pub player_op_level: extern "C" fn(i32) -> i32,
    pub player_set_op_level: extern "C" fn(i32, i32) -> i32,
    pub up_player_pre_login:
        Option<extern "C" fn(*const i64, Text, i32, Text, i32, Buf, i32) -> i32>,
    pub up_player_login: Option<extern "C" fn(i32, Buf, i32) -> i32>,
    pub player_state: extern "C" fn(i32, *mut i64) -> i32,
    pub player_set_state: extern "C" fn(i32, i32, i64) -> i32,
    pub player_address: extern "C" fn(i32, Buf, i32) -> i32,
    pub player_client_info: extern "C" fn(i32, i32, Buf, i32) -> i32,
    pub player_send_ui: extern "C" fn(i32, i32, Text, i32) -> i32,
    pub player_plugin_message: extern "C" fn(i32, Text, i32, Text, i32) -> i32,
    pub up_plugin_message: Option<extern "C" fn(i32, Text, i32, Text, i32)>,
    pub player_scoreboard_ops: extern "C" fn(i32, Text, i32) -> i32,
    pub player_inventory_read: extern "C" fn(i32, i32, Buf, i32) -> i32,
    pub player_inventory_write: extern "C" fn(i32, i32, i32, Text, i32) -> i32,
    pub world_block_states: extern "C" fn(i32, *const i32, i32, *mut i32) -> i32,
    pub world_set_blocks: extern "C" fn(i32, *const i32, i32, i32) -> i32,
    pub world_info: extern "C" fn(i32, *mut i64) -> i32,
    pub world_set_info: extern "C" fn(i32, i32, i64) -> i32,
    pub world_loaded_chunks: extern "C" fn(i32, *mut i64, i32) -> i32,
    pub registry_snapshot: extern "C" fn(Text, i32, Buf, i32) -> i32,
    pub tag_snapshot: extern "C" fn(Text, i32, Buf, i32) -> i32,
    pub next_entity_id: extern "C" fn() -> i32,
    pub tick_times: extern "C" fn(*mut i64, i32) -> i32,
    pub request_shutdown: extern "C" fn(Text, i32),
    pub account_lists: extern "C" fn(i32, Buf, i32) -> i32,
    pub account_list_edit: extern "C" fn(i32, i32, Text, i32) -> i32,
    pub up_event: Option<extern "C" fn(i32, Text, i32, Buf, i32) -> i32>,
    pub player_menu: extern "C" fn(i32, i32, Text, i32) -> i32,
    pub host_call: extern "C" fn(i32, i32, Text, i32, Buf, i32) -> i32,
    pub up_channel_open: Option<extern "C" fn(i64, Text, i32, Text, i32) -> i32>,
    pub up_channel_frames: Option<extern "C" fn(i64, i32, Text, i32)>,
    pub up_channel_event: Option<extern "C" fn(i64, i32, i64)>,
    pub channel_emit: extern "C" fn(i64, i32, i64, Text, i32) -> i32,
}

const _: () = assert!(std::mem::size_of::<NativeTable>() == 464);

// Safe because the table is written once by Java during init and only read afterwards.
unsafe impl Sync for NativeTable {}

impl NativeTable {
    pub fn missing_upcalls(&self) -> Vec<&'static str> {
        let checks = [
            ("run_tasks", self.up_run_tasks.is_none()),
            ("player_join", self.up_player_join.is_none()),
            ("player_quit", self.up_player_quit.is_none()),
            ("player_moves", self.up_player_moves.is_none()),
            ("player_chat", self.up_player_chat.is_none()),
            ("player_command", self.up_player_command.is_none()),
            ("shutdown", self.up_shutdown.is_none()),
            ("noop", self.up_noop.is_none()),
            ("commands", self.up_commands.is_none()),
            ("tab_complete", self.up_tab_complete.is_none()),
            ("console_command", self.up_console_command.is_none()),
            ("player_pre_login", self.up_player_pre_login.is_none()),
            ("player_login", self.up_player_login.is_none()),
            ("plugin_message", self.up_plugin_message.is_none()),
            ("event", self.up_event.is_none()),
            ("channel_open", self.up_channel_open.is_none()),
            ("channel_frames", self.up_channel_frames.is_none()),
            ("channel_event", self.up_channel_event.is_none()),
        ];
        checks
            .into_iter()
            .filter(|(_, missing)| *missing)
            .map(|(name, _)| name)
            .collect()
    }
}

/// Allocates the table and flag bytes for the whole process lifetime.
pub(crate) fn new_table() -> (&'static NativeTable, &'static [AtomicU8; EVENT_KINDS]) {
    let flags: &'static [AtomicU8; EVENT_KINDS] =
        Box::leak(Box::new(std::array::from_fn(|_| AtomicU8::new(0))));
    let table = Box::leak(Box::new(NativeTable {
        abi_version: ABI_VERSION,
        table_size: std::mem::size_of::<NativeTable>() as u32,
        log,
        current_tick,
        online_players,
        player_name,
        player_uuid,
        player_location,
        player_send_message,
        player_kick,
        player_teleport,
        broadcast,
        player_tile,
        up_run_tasks: None,
        up_player_join: None,
        up_player_quit: None,
        up_player_moves: None,
        up_player_chat: None,
        up_player_command: None,
        up_shutdown: None,
        event_flags: flags.as_ptr(),
        event_kinds: EVENT_KINDS as u64,
        up_noop: None,
        up_commands: None,
        up_tab_complete: None,
        up_console_command: None,
        player_op_level,
        player_set_op_level,
        up_player_pre_login: None,
        up_player_login: None,
        player_state,
        player_set_state,
        player_address,
        player_client_info,
        player_send_ui,
        player_plugin_message,
        up_plugin_message: None,
        player_scoreboard_ops,
        player_inventory_read,
        player_inventory_write,
        world_block_states,
        world_set_blocks,
        world_info,
        world_set_info,
        world_loaded_chunks,
        registry_snapshot,
        tag_snapshot,
        next_entity_id,
        tick_times,
        request_shutdown,
        account_lists,
        account_list_edit,
        up_event: None,
        player_menu,
        host_call,
        up_channel_open: None,
        up_channel_frames: None,
        up_channel_event: None,
        channel_emit,
    }));
    (table, flags)
}
