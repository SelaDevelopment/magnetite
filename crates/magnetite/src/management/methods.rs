// The vanilla incoming methods with their schemas, run on the game thread.

use super::dto::{self, PlayerRef, R};
use super::rpc::RpcError;
use crate::game::Game;
use magnetite_command::lists::{Ban, Lists, Profile, now};
use magnetite_command::{Difficulty, GameMode};
use magnetite_net::Link;
use magnetite_protocol::packets::play::SystemChat;
use magnetite_text::Component;
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

/// One schema of the OpenRPC document.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Schema {
    Bool,
    Int,
    Number,
    Str,
    BoolOrInt,
    Ref(&'static str),
    Array(&'static Schema),
    Enum(&'static [&'static str]),
    Object(&'static [(&'static str, Schema)]),
}

impl Schema {
    /// The schema as JSON, a single type is written bare like the vanilla compact list.
    pub fn json(&self) -> Value {
        match self {
            Schema::Bool => json!({"type": "boolean"}),
            Schema::Int => json!({"type": "integer"}),
            Schema::Number => json!({"type": "number"}),
            Schema::Str => json!({"type": "string"}),
            Schema::BoolOrInt => json!({"type": ["boolean", "integer"]}),
            Schema::Ref(name) => json!({"$ref": format!("#/components/schemas/{name}")}),
            Schema::Array(item) => json!({"type": "array", "items": item.json()}),
            Schema::Enum(values) => json!({"type": "string", "enum": values}),
            Schema::Object(fields) => {
                let props: serde_json::Map<String, Value> = fields
                    .iter()
                    .map(|(n, s)| ((*n).to_owned(), s.json()))
                    .collect();
                json!({"type": "object", "properties": props})
            }
        }
    }
}

use Schema::{Bool, BoolOrInt, Int, Number, Ref, Str};

const PLAYERS: Schema = Schema::Array(&Ref("player"));
const BANS: Schema = Schema::Array(&Ref("user_ban"));
const IP_BANS: Schema = Schema::Array(&Ref("ip_ban"));
const OPERATORS: Schema = Schema::Array(&Ref("operator"));

/// The named schemas in vanilla registry order.
pub(crate) const COMPONENTS: &[(&str, Schema)] = &[
    (
        "difficulty",
        Schema::Enum(&["peaceful", "easy", "normal", "hard"]),
    ),
    (
        "game_type",
        Schema::Enum(&["survival", "creative", "adventure", "spectator"]),
    ),
    ("player", Schema::Object(&[("id", Str), ("name", Str)])),
    (
        "version",
        Schema::Object(&[("name", Str), ("protocol", Int)]),
    ),
    (
        "server_state",
        Schema::Object(&[
            ("started", Bool),
            ("players", PLAYERS),
            ("version", Ref("version")),
        ]),
    ),
    (
        "typed_game_rule",
        Schema::Object(&[
            ("key", Str),
            ("value", BoolOrInt),
            ("type", Schema::Enum(&["integer", "boolean"])),
        ]),
    ),
    (
        "untyped_game_rule",
        Schema::Object(&[("key", Str), ("value", BoolOrInt)]),
    ),
    (
        "message",
        Schema::Object(&[
            ("literal", Str),
            ("translatable", Str),
            ("translatableParams", Schema::Array(&Str)),
        ]),
    ),
    (
        "system_message",
        Schema::Object(&[
            ("message", Ref("message")),
            ("overlay", Bool),
            ("receivingPlayers", PLAYERS),
        ]),
    ),
    (
        "kick_player",
        Schema::Object(&[("message", Ref("message")), ("player", Ref("player"))]),
    ),
    (
        "operator",
        Schema::Object(&[
            ("player", Ref("player")),
            ("bypassesPlayerLimit", Bool),
            ("permissionLevel", Int),
        ]),
    ),
    (
        "incoming_ip_ban",
        Schema::Object(&[
            ("player", Ref("player")),
            ("ip", Str),
            ("reason", Str),
            ("source", Str),
            ("expires", Str),
        ]),
    ),
    (
        "ip_ban",
        Schema::Object(&[
            ("ip", Str),
            ("reason", Str),
            ("source", Str),
            ("expires", Str),
        ]),
    ),
    (
        "user_ban",
        Schema::Object(&[
            ("player", Ref("player")),
            ("reason", Str),
            ("source", Str),
            ("expires", Str),
        ]),
    ),
];

/// One outgoing notification, its name below notification, description and parameter.
pub(crate) type Notification = (&'static str, &'static str, Option<(&'static str, Schema)>);

/// Outgoing notifications by name below notification, with description and parameter.
pub(crate) const NOTIFICATIONS: &[Notification] = &[
    ("server/started", "Server started", None),
    ("server/stopping", "Server shutting down", None),
    ("server/saving", "Server save started", None),
    ("server/saved", "Server save completed", None),
    (
        "server/activity",
        "Server activity occurred. Rate limited to 1 notification per 30 seconds",
        None,
    ),
    ("world/upgrade_started", "World upgrade started", None),
    (
        "world/upgrade_progress",
        "World upgrade progress. Rate limited to 1 notification per second",
        Some(("progress", Number)),
    ),
    ("world/upgrade_finished", "World upgrade finished", None),
    (
        "world/upgrade_failed",
        "World upgrade failed",
        Some(("reason", Str)),
    ),
    (
        "players/joined",
        "Player joined",
        Some(("player", Ref("player"))),
    ),
    (
        "players/left",
        "Player left",
        Some(("player", Ref("player"))),
    ),
    (
        "operators/added",
        "Player was oped",
        Some(("player", Ref("operator"))),
    ),
    (
        "operators/removed",
        "Player was deoped",
        Some(("player", Ref("operator"))),
    ),
    (
        "allowlist/added",
        "Player was added to allowlist",
        Some(("player", Ref("player"))),
    ),
    (
        "allowlist/removed",
        "Player was removed from allowlist",
        Some(("player", Ref("player"))),
    ),
    (
        "ip_bans/added",
        "Ip was added to ip ban list",
        Some(("player", Ref("ip_ban"))),
    ),
    (
        "ip_bans/removed",
        "Ip was removed from ip ban list",
        Some(("player", Str)),
    ),
    (
        "bans/added",
        "Player was added to ban list",
        Some(("player", Ref("user_ban"))),
    ),
    (
        "bans/removed",
        "Player was removed from ban list",
        Some(("player", Ref("player"))),
    ),
    (
        "gamerules/updated",
        "Gamerule was changed",
        Some(("gamerule", Ref("typed_game_rule"))),
    ),
    (
        "server/status",
        "Server status heartbeat, including before the server has spun up",
        Some(("status", Ref("server_state"))),
    ),
];

type Out = Result<Value, RpcError>;

/// How a method runs.
#[derive(Clone, Copy)]
pub(crate) enum Run {
    Get(fn(&mut Game, u32) -> Out),
    Set(fn(&mut Game, &Value, u32) -> Out),
}

/// An incoming method of the vanilla registry.
pub(crate) struct Method {
    /// Path below the minecraft namespace.
    pub name: &'static str,
    pub description: &'static str,
    pub param: Option<(&'static str, Schema)>,
    pub result: (&'static str, Schema),
    pub run: Run,
}

const fn get(
    name: &'static str,
    description: &'static str,
    result: (&'static str, Schema),
    f: fn(&mut Game, u32) -> Out,
) -> Method {
    Method {
        name,
        description,
        param: None,
        result,
        run: Run::Get(f),
    }
}

const fn set(
    name: &'static str,
    description: &'static str,
    param: (&'static str, Schema),
    result: (&'static str, Schema),
    f: fn(&mut Game, &Value, u32) -> Out,
) -> Method {
    Method {
        name,
        description,
        param: Some(param),
        result,
        run: Run::Set(f),
    }
}

/// Every discoverable incoming method in vanilla registry order.
pub(crate) const METHODS: &[Method] = &[
    get(
        "allowlist",
        "Get the allowlist",
        ("allowlist", PLAYERS),
        allowlist,
    ),
    set(
        "allowlist/set",
        "Set the allowlist",
        ("players", PLAYERS),
        ("allowlist", PLAYERS),
        allowlist_set,
    ),
    set(
        "allowlist/add",
        "Add players to allowlist",
        ("add", PLAYERS),
        ("allowlist", PLAYERS),
        allowlist_add,
    ),
    set(
        "allowlist/remove",
        "Remove players from allowlist",
        ("remove", PLAYERS),
        ("allowlist", PLAYERS),
        allowlist_remove,
    ),
    get(
        "allowlist/clear",
        "Clear all players in allowlist",
        ("allowlist", PLAYERS),
        allowlist_clear,
    ),
    get("bans", "Get the ban list", ("banlist", BANS), bans),
    set(
        "bans/set",
        "Set the banlist",
        ("bans", BANS),
        ("banlist", BANS),
        bans_set,
    ),
    set(
        "bans/add",
        "Add players to ban list",
        ("add", BANS),
        ("banlist", BANS),
        bans_add,
    ),
    set(
        "bans/remove",
        "Remove players from ban list",
        ("remove", PLAYERS),
        ("banlist", BANS),
        bans_remove,
    ),
    get(
        "bans/clear",
        "Clear all players in ban list",
        ("banlist", BANS),
        bans_clear,
    ),
    get(
        "ip_bans",
        "Get the ip ban list",
        ("banlist", IP_BANS),
        ip_bans,
    ),
    set(
        "ip_bans/set",
        "Set the ip banlist",
        ("banlist", IP_BANS),
        ("banlist", IP_BANS),
        ip_bans_set,
    ),
    set(
        "ip_bans/add",
        "Add ip to ban list",
        ("add", Schema::Array(&Ref("incoming_ip_ban"))),
        ("banlist", IP_BANS),
        ip_bans_add,
    ),
    set(
        "ip_bans/remove",
        "Remove ip from ban list",
        ("ip", Schema::Array(&Str)),
        ("banlist", IP_BANS),
        ip_bans_remove,
    ),
    get(
        "ip_bans/clear",
        "Clear all ips in ban list",
        ("banlist", IP_BANS),
        ip_bans_clear,
    ),
    get(
        "players",
        "Get all connected players",
        ("players", PLAYERS),
        players,
    ),
    set(
        "players/kick",
        "Kick players",
        ("kick", Schema::Array(&Ref("kick_player"))),
        ("kicked", PLAYERS),
        players_kick,
    ),
    get(
        "operators",
        "Get all oped players",
        ("operators", OPERATORS),
        operators,
    ),
    set(
        "operators/set",
        "Set all oped players",
        ("operators", OPERATORS),
        ("operators", OPERATORS),
        operators_set,
    ),
    set(
        "operators/add",
        "Op players",
        ("add", OPERATORS),
        ("operators", OPERATORS),
        operators_add,
    ),
    set(
        "operators/remove",
        "Deop players",
        ("remove", PLAYERS),
        ("operators", OPERATORS),
        operators_remove,
    ),
    get(
        "operators/clear",
        "Deop all players",
        ("operators", OPERATORS),
        operators_clear,
    ),
    get(
        "server/status",
        "Get server status",
        ("status", Ref("server_state")),
        server_status,
    ),
    set(
        "server/save",
        "Save server state",
        ("flush", Bool),
        ("saving", Bool),
        server_save,
    ),
    get(
        "server/stop",
        "Stop server",
        ("stopping", Bool),
        server_stop,
    ),
    set(
        "server/system_message",
        "Send a system message",
        ("message", Ref("system_message")),
        ("sent", Bool),
        system_message,
    ),
    get(
        "serversettings/autosave",
        "Get whether automatic world saving is enabled on the server",
        ("enabled", Bool),
        autosave,
    ),
    set(
        "serversettings/autosave/set",
        "Enable or disable automatic world saving on the server",
        ("enable", Bool),
        ("enabled", Bool),
        set_autosave,
    ),
    get(
        "serversettings/difficulty",
        "Get the current difficulty level of the server",
        ("difficulty", Ref("difficulty")),
        difficulty,
    ),
    set(
        "serversettings/difficulty/set",
        "Set the difficulty level of the server",
        ("difficulty", Ref("difficulty")),
        ("difficulty", Ref("difficulty")),
        set_difficulty,
    ),
    get(
        "serversettings/enforce_allowlist",
        "Get whether allowlist enforcement is enabled (kicks players immediately when removed from allowlist)",
        ("enforced", Bool),
        enforce_allowlist,
    ),
    set(
        "serversettings/enforce_allowlist/set",
        "Enable or disable allowlist enforcement (when enabled, players are kicked immediately upon removal from allowlist)",
        ("enforce", Bool),
        ("enforced", Bool),
        set_enforce_allowlist,
    ),
    get(
        "serversettings/use_allowlist",
        "Get whether the allowlist is enabled on the server",
        ("used", Bool),
        use_allowlist,
    ),
    set(
        "serversettings/use_allowlist/set",
        "Enable or disable the allowlist on the server (controls whether only allowlisted players can join)",
        ("use", Bool),
        ("used", Bool),
        set_use_allowlist,
    ),
    get(
        "serversettings/max_players",
        "Get the maximum number of players allowed to connect to the server",
        ("max", Int),
        max_players,
    ),
    set(
        "serversettings/max_players/set",
        "Set the maximum number of players allowed to connect to the server",
        ("max", Int),
        ("max", Int),
        set_max_players,
    ),
    get(
        "serversettings/pause_when_empty_seconds",
        "Get the number of seconds before the game is automatically paused when no players are online",
        ("seconds", Int),
        pause_when_empty,
    ),
    set(
        "serversettings/pause_when_empty_seconds/set",
        "Set the number of seconds before the game is automatically paused when no players are online",
        ("seconds", Int),
        ("seconds", Int),
        set_pause_when_empty,
    ),
    get(
        "serversettings/player_idle_timeout",
        "Get the number of seconds before idle players are automatically kicked from the server",
        ("seconds", Int),
        idle_timeout,
    ),
    set(
        "serversettings/player_idle_timeout/set",
        "Set the number of seconds before idle players are automatically kicked from the server",
        ("seconds", Int),
        ("seconds", Int),
        set_idle_timeout,
    ),
    get(
        "serversettings/allow_flight",
        "Get whether flight is allowed for players in Survival mode",
        ("allowed", Bool),
        allow_flight,
    ),
    set(
        "serversettings/allow_flight/set",
        "Allow or disallow flight for players in Survival mode",
        ("allow", Bool),
        ("allowed", Bool),
        set_allow_flight,
    ),
    get(
        "serversettings/motd",
        "Get the server's message of the day displayed to players",
        ("message", Str),
        motd,
    ),
    set(
        "serversettings/motd/set",
        "Set the server's message of the day displayed to players",
        ("message", Str),
        ("message", Str),
        set_motd,
    ),
    get(
        "serversettings/spawn_protection_radius",
        "Get the spawn protection radius in blocks (only operators can edit within this area)",
        ("radius", Int),
        spawn_protection,
    ),
    set(
        "serversettings/spawn_protection_radius/set",
        "Set the spawn protection radius in blocks (only operators can edit within this area)",
        ("radius", Int),
        ("radius", Int),
        set_spawn_protection,
    ),
    get(
        "serversettings/force_game_mode",
        "Get whether players are forced to use the server's default game mode",
        ("forced", Bool),
        force_game_mode,
    ),
    set(
        "serversettings/force_game_mode/set",
        "Enable or disable forcing players to use the server's default game mode",
        ("force", Bool),
        ("forced", Bool),
        set_force_game_mode,
    ),
    get(
        "serversettings/game_mode",
        "Get the server's default game mode",
        ("mode", Ref("game_type")),
        game_mode,
    ),
    set(
        "serversettings/game_mode/set",
        "Set the server's default game mode",
        ("mode", Ref("game_type")),
        ("mode", Ref("game_type")),
        set_game_mode,
    ),
    get(
        "serversettings/view_distance",
        "Get the server's view distance in chunks",
        ("distance", Int),
        view_distance,
    ),
    set(
        "serversettings/view_distance/set",
        "Set the server's view distance in chunks",
        ("distance", Int),
        ("distance", Int),
        set_view_distance,
    ),
    get(
        "serversettings/simulation_distance",
        "Get the server's simulation distance in chunks",
        ("distance", Int),
        simulation_distance,
    ),
    set(
        "serversettings/simulation_distance/set",
        "Set the server's simulation distance in chunks",
        ("distance", Int),
        ("distance", Int),
        set_simulation_distance,
    ),
    get(
        "serversettings/accept_transfers",
        "Get whether the server accepts player transfers from other servers",
        ("accepted", Bool),
        accept_transfers,
    ),
    set(
        "serversettings/accept_transfers/set",
        "Enable or disable accepting player transfers from other servers",
        ("accept", Bool),
        ("accepted", Bool),
        set_accept_transfers,
    ),
    get(
        "serversettings/status_heartbeat_interval",
        "Get the interval in seconds between server status heartbeats",
        ("seconds", Int),
        heartbeat_interval,
    ),
    set(
        "serversettings/status_heartbeat_interval/set",
        "Set the interval in seconds between server status heartbeats",
        ("seconds", Int),
        ("seconds", Int),
        set_heartbeat_interval,
    ),
    get(
        "serversettings/operator_user_permission_level",
        "Get default operator permission level",
        ("level", Int),
        op_level,
    ),
    set(
        "serversettings/operator_user_permission_level/set",
        "Set default operator permission level",
        ("level", Int),
        ("level", Int),
        set_op_level,
    ),
    get(
        "serversettings/hide_online_players",
        "Get whether the server hides online player information from status queries",
        ("hidden", Bool),
        hide_online_players,
    ),
    set(
        "serversettings/hide_online_players/set",
        "Enable or disable hiding online player information from status queries",
        ("hide", Bool),
        ("hidden", Bool),
        set_hide_online_players,
    ),
    get(
        "serversettings/status_replies",
        "Get whether the server responds to connection status requests",
        ("enabled", Bool),
        status_replies,
    ),
    set(
        "serversettings/status_replies/set",
        "Enable or disable the server responding to connection status requests",
        ("enable", Bool),
        ("enabled", Bool),
        set_status_replies,
    ),
    get(
        "serversettings/entity_broadcast_range",
        "Get the entity broadcast range as a percentage",
        ("percentage_points", Int),
        entity_range,
    ),
    set(
        "serversettings/entity_broadcast_range/set",
        "Set the entity broadcast range as a percentage",
        ("percentage_points", Int),
        ("percentage_points", Int),
        set_entity_range,
    ),
    get(
        "gamerules",
        "Get the available game rule keys and their current values",
        ("gamerules", Schema::Array(&Ref("typed_game_rule"))),
        gamerules,
    ),
    set(
        "gamerules/update",
        "Update game rule value",
        ("gamerule", Ref("untyped_game_rule")),
        ("gamerule", Ref("typed_game_rule")),
        gamerules_update,
    ),
];

/// The players a call names, which vanilla resolves with getUser before changing anything.
pub(crate) fn player_refs(
    m: &Method,
    param: Option<&Value>,
) -> Vec<(Option<Uuid>, Option<String>)> {
    let Some(p) = param else {
        return Vec::new();
    };
    let refs: Vec<PlayerRef> = match m.name {
        "allowlist/set" | "allowlist/add" | "allowlist/remove" | "bans/remove"
        | "operators/remove" => dto::list_of(p, dto::player_of).unwrap_or_default(),
        "bans/set" | "bans/add" => dto::list_of(p, dto::user_ban_of)
            .map(|v| v.into_iter().map(|b| b.player).collect())
            .unwrap_or_default(),
        "operators/set" | "operators/add" => dto::list_of(p, dto::operator_of)
            .map(|v| v.into_iter().map(|o| o.player).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    refs.into_iter().map(|r| (r.id, r.name)).collect()
}

/// Runs a method with its parameter, if it has one.
pub(crate) fn run(game: &mut Game, m: &Method, param: Option<&Value>, caller: u32) -> Out {
    match (m.run, param) {
        (Run::Get(f), _) => f(game, caller),
        (Run::Set(f), Some(p)) => f(game, p, caller),
        (Run::Set(_), None) => Err(RpcError::internal()),
    }
}

// Writes one line of the vanilla JsonRpcLogger.
fn log(caller: u32, msg: std::fmt::Arguments<'_>) {
    tracing::info!("RPC Connection #{caller}: {msg}");
}

fn decode<T>(r: R<T>) -> Result<T, RpcError> {
    r.map_err(RpcError::params)
}

// The record text of a vanilla NameAndId, used in the logs.
fn name_and_id(p: &Profile) -> String {
    format!("NameAndId[id={}, name={}]", p.uuid, p.name)
}

/// The online players in join order.
fn online(game: &Game) -> Vec<(i32, Arc<Link>)> {
    let mut v: Vec<(i32, Arc<Link>)> = game
        .views
        .iter()
        .map(|(id, view)| (*id, view.link.clone()))
        .collect();
    v.sort_unstable_by_key(|(id, _)| *id);
    v
}

fn by_uuid(game: &Game, uuid: Uuid) -> Option<(i32, Arc<Link>)> {
    game.views
        .iter()
        .find(|(_, v)| v.link.uuid() == uuid)
        .map(|(id, v)| (*id, v.link.clone()))
}

fn by_name(game: &Game, name: &str) -> Option<(i32, Arc<Link>)> {
    online(game)
        .into_iter()
        .find(|(_, l)| l.profile.name.eq_ignore_ascii_case(name))
}

// An online player by id, or by name when there is no id, like vanilla getPlayer.
fn find_online(game: &Game, p: &PlayerRef) -> Option<(i32, Arc<Link>)> {
    match (&p.id, &p.name) {
        (Some(id), _) => by_uuid(game, *id),
        (None, Some(name)) => by_name(game, name),
        (None, None) => None,
    }
}

/// Resolves a player like vanilla getUser, an id or a name, from the cache or the services.
fn resolve(game: &Game, p: &PlayerRef) -> Option<Profile> {
    match (p.id, &p.name) {
        (Some(id), _) => game.user_by_id(id),
        (None, Some(name)) => game.user_by_name(name),
        (None, None) => None,
    }
}

fn resolve_all(game: &Game, refs: &[PlayerRef]) -> Vec<Profile> {
    refs.iter().filter_map(|r| resolve(game, r)).collect()
}

fn players_json(list: impl Iterator<Item = Value>) -> Value {
    Value::Array(list.collect())
}

/// The server version as the status ping reports it.
pub(crate) fn version_json() -> Value {
    json!({
        "name": format!("Magnetite {}", magnetite_protocol::VERSION_NAME),
        "protocol": magnetite_protocol::PROTOCOL_VERSION,
    })
}

/// The server state, players are left out when there are none like the vanilla default.
pub(crate) fn status_json(started: bool, players: Vec<Value>) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("started".into(), json!(started));
    if !players.is_empty() {
        m.insert("players".into(), Value::Array(players));
    }
    m.insert("version".into(), version_json());
    Value::Object(m)
}

/// The state of a running server.
pub(crate) fn status(game: &Game) -> Value {
    let players = online(game)
        .iter()
        .map(|(_, l)| dto::player_json(l.uuid(), &l.profile.name))
        .collect();
    status_json(true, players)
}

// Sends a system message unless the player hides chat, like vanilla acceptsSystemMessages.
fn tell(link: &Link, message: &Component, overlay: bool) {
    let hidden = link
        .chat_visibility
        .load(std::sync::atomic::Ordering::Relaxed)
        == 2;
    if overlay || !hidden {
        link.send(&SystemChat {
            message: message.clone(),
            overlay,
        });
    }
}

// Sends the operator level and command tree again to an online player.
fn refresh_permissions(game: &Game, uuid: Uuid) {
    if let Some((id, link)) = by_uuid(game, uuid) {
        game.send_permissions(id, &link);
    }
}

fn allowlist(game: &mut Game, _: u32) -> Out {
    let l = game.lists.lock();
    Ok(players_json(
        l.whitelist
            .iter()
            .map(|p| dto::player_json(p.uuid, &p.name)),
    ))
}

// Adds or replaces an allowlist entry, like vanilla UserWhiteList add.
fn allow(lists: &mut Lists, p: Profile, caller: u32) {
    log(
        caller,
        format_args!("Add player '{}' to allowlist", name_and_id(&p)),
    );
    if lists.whitelist.contains(&p) {
        return;
    }
    lists.whitelist_remove(p.uuid);
    lists.whitelist_add(p);
}

fn disallow(lists: &mut Lists, p: &Profile, caller: u32) {
    log(
        caller,
        format_args!("Remove player '{}' from allowlist", name_and_id(p)),
    );
    lists.whitelist_remove(p.uuid);
}

fn kick_unlisted(game: &mut Game, caller: u32) {
    log(caller, format_args!("Kick unlisted players"));
    game.kick_unlisted();
}

fn allowlist_set(game: &mut Game, p: &Value, caller: u32) -> Out {
    let refs = decode(dto::list_of(p, dto::player_of))?;
    let mut wanted = resolve_all(game, &refs);
    wanted.dedup();
    {
        let mut l = game.lists.lock();
        let current = l.whitelist.clone();
        for c in current.iter().filter(|c| !wanted.contains(c)) {
            disallow(&mut l, c, caller);
        }
        for w in wanted.into_iter().filter(|w| !current.contains(w)) {
            allow(&mut l, w, caller);
        }
    }
    kick_unlisted(game, caller);
    allowlist(game, caller)
}

fn allowlist_add(game: &mut Game, p: &Value, caller: u32) -> Out {
    let refs = decode(dto::list_of(p, dto::player_of))?;
    let wanted = resolve_all(game, &refs);
    {
        let mut l = game.lists.lock();
        for w in wanted {
            allow(&mut l, w, caller);
        }
    }
    allowlist(game, caller)
}

fn allowlist_remove(game: &mut Game, p: &Value, caller: u32) -> Out {
    let refs = decode(dto::list_of(p, dto::player_of))?;
    let gone = resolve_all(game, &refs);
    {
        let mut l = game.lists.lock();
        for g in &gone {
            disallow(&mut l, g, caller);
        }
    }
    kick_unlisted(game, caller);
    allowlist(game, caller)
}

fn allowlist_clear(game: &mut Game, caller: u32) -> Out {
    log(caller, format_args!("Clear allowlist"));
    {
        let mut l = game.lists.lock();
        let all: Vec<Uuid> = l.whitelist.iter().map(|p| p.uuid).collect();
        for u in all {
            l.whitelist_remove(u);
        }
    }
    allowlist(game, caller)
}

fn bans(game: &mut Game, _: u32) -> Out {
    let l = game.lists.lock();
    Ok(players_json(l.bans.iter().filter_map(dto::user_ban_json)))
}

// A user ban to store, reason and source filled in like vanilla toUserBan.
fn user_ban(p: Profile, b: &dto::UserBanIn) -> Ban {
    Ban {
        profile: Some(p),
        ip: None,
        created: now(),
        source: b.source.clone().unwrap_or_else(|| dto::BAN_SOURCE.into()),
        reason: b.reason.clone().unwrap_or_else(|| dto::BAN_REASON.into()),
        expires: b.expires,
    }
}

// Whether two bans are the same in what vanilla compares, everything but the creation time.
fn same_ban(a: &Ban, b: &Ban) -> bool {
    a.profile == b.profile
        && a.ip == b.ip
        && a.reason == b.reason
        && a.source == b.source
        && a.expires == b.expires
}

// Adds or replaces a ban, like vanilla BanList add.
fn add_ban(lists: &mut Lists, b: Ban, caller: u32) {
    let existing = match (&b.profile, &b.ip) {
        (Some(p), _) => {
            log(
                caller,
                format_args!("Add player '{}' to banlist. Reason: '{}'", p.name, b.reason),
            );
            lists.banned(p.uuid).cloned()
        }
        (None, Some(ip)) => {
            log(caller, format_args!("Add ip '{ip}' to ban list"));
            lists.ip_banned(ip).cloned()
        }
        (None, None) => return,
    };
    if let Some(old) = existing {
        if same_ban(&old, &b) {
            return;
        }
        match (&old.profile, &old.ip) {
            (Some(p), _) => lists.unban(p.uuid),
            (None, Some(ip)) => lists.pardon_ip(ip),
            (None, None) => false,
        };
    }
    lists.ban(b);
}

fn kick_banned(game: &Game, uuid: Uuid) {
    if let Some((_, link)) = by_uuid(game, uuid) {
        link.disconnect(Component::translate(
            "multiplayer.disconnect.banned",
            vec![],
        ));
    }
}

fn bans_add(game: &mut Game, p: &Value, caller: u32) -> Out {
    let wanted = decode(dto::list_of(p, dto::user_ban_of))?;
    let lists = game.lists.clone();
    for w in &wanted {
        let Some(profile) = resolve(game, &w.player) else {
            continue;
        };
        let uuid = profile.uuid;
        add_ban(&mut lists.lock(), user_ban(profile, w), caller);
        kick_banned(game, uuid);
    }
    bans(game, caller)
}

fn bans_set(game: &mut Game, p: &Value, caller: u32) -> Out {
    let wanted = decode(dto::list_of(p, dto::user_ban_of))?;
    let lists = game.lists.clone();
    let mut finals: Vec<Ban> = Vec::new();
    for w in &wanted {
        if let Some(profile) = resolve(game, &w.player) {
            let b = user_ban(profile, w);
            if !finals.iter().any(|f| same_ban(f, &b)) {
                finals.push(b);
            }
        }
    }
    let mut added = Vec::new();
    {
        let mut l = lists.lock();
        let current = l.bans.clone();
        for c in current
            .iter()
            .filter(|c| !finals.iter().any(|f| same_ban(f, c)))
        {
            if let Some(p) = &c.profile {
                log(
                    caller,
                    format_args!("Remove player '{}' from banlist", name_and_id(p)),
                );
                l.unban(p.uuid);
            }
        }
        for f in finals {
            if current.iter().any(|c| same_ban(c, &f)) {
                continue;
            }
            if let Some(p) = &f.profile {
                added.push(p.uuid);
            }
            add_ban(&mut l, f, caller);
        }
    }
    for uuid in added {
        kick_banned(game, uuid);
    }
    bans(game, caller)
}

fn bans_remove(game: &mut Game, p: &Value, caller: u32) -> Out {
    let refs = decode(dto::list_of(p, dto::player_of))?;
    let gone = resolve_all(game, &refs);
    {
        let mut l = game.lists.lock();
        for g in &gone {
            log(
                caller,
                format_args!("Remove player '{}' from banlist", name_and_id(g)),
            );
            l.unban(g.uuid);
        }
    }
    bans(game, caller)
}

fn bans_clear(game: &mut Game, caller: u32) -> Out {
    {
        let mut l = game.lists.lock();
        let all: Vec<Uuid> = l
            .bans
            .iter()
            .filter_map(|b| b.profile.as_ref().map(|p| p.uuid))
            .collect();
        for u in all {
            l.unban(u);
        }
    }
    bans(game, caller)
}

fn ip_bans(game: &mut Game, _: u32) -> Out {
    let l = game.lists.lock();
    Ok(players_json(l.ip_bans.iter().filter_map(dto::ip_ban_json)))
}

fn ip_ban(
    ip: String,
    reason: &Option<String>,
    source: &Option<String>,
    expires: Option<i64>,
) -> Ban {
    Ban {
        profile: None,
        ip: Some(ip),
        created: now(),
        source: source.clone().unwrap_or_else(|| dto::BAN_SOURCE.into()),
        reason: reason.clone().unwrap_or_else(|| dto::BAN_REASON.into()),
        expires,
    }
}

fn valid_ip(ip: &str) -> bool {
    ip.parse::<std::net::IpAddr>().is_ok()
}

fn address(link: &Link) -> String {
    link.addr.ip().to_string()
}

fn kick_address(game: &Game, ips: &[String]) {
    for (_, link) in online(game) {
        if ips.contains(&address(&link)) {
            link.disconnect(Component::translate(
                "multiplayer.disconnect.ip_banned",
                vec![],
            ));
        }
    }
}

fn ip_bans_add(game: &mut Game, p: &Value, caller: u32) -> Out {
    let wanted = decode(dto::list_of(p, dto::incoming_ip_ban_of))?;
    let mut banned = Vec::new();
    for w in &wanted {
        let ip = match &w.ip {
            Some(ip) if valid_ip(ip) => Some(ip.clone()),
            _ => w
                .player
                .as_ref()
                .and_then(|p| find_online(game, p))
                .map(|(_, l)| address(&l)),
        };
        if let Some(ip) = ip {
            add_ban(
                &mut game.lists.lock(),
                ip_ban(ip.clone(), &w.reason, &w.source, w.expires),
                caller,
            );
            banned.push(ip);
        }
    }
    kick_address(game, &banned);
    ip_bans(game, caller)
}

fn ip_bans_set(game: &mut Game, p: &Value, caller: u32) -> Out {
    let wanted = decode(dto::list_of(p, dto::ip_ban_of))?;
    let mut finals: Vec<Ban> = Vec::new();
    for w in wanted.into_iter().filter(|w| valid_ip(&w.ip)) {
        let b = ip_ban(w.ip, &w.reason, &w.source, w.expires);
        if !finals.iter().any(|f| same_ban(f, &b)) {
            finals.push(b);
        }
    }
    let mut added = Vec::new();
    {
        let mut l = game.lists.lock();
        let current = l.ip_bans.clone();
        for c in current
            .iter()
            .filter(|c| !finals.iter().any(|f| same_ban(f, c)))
        {
            if let Some(ip) = &c.ip {
                log(caller, format_args!("Remove ip '{ip}' from ban list"));
                l.pardon_ip(ip);
            }
        }
        for f in finals {
            if current.iter().any(|c| same_ban(c, &f)) {
                continue;
            }
            added.extend(f.ip.clone());
            add_ban(&mut l, f, caller);
        }
    }
    kick_address(game, &added);
    ip_bans(game, caller)
}

fn ip_bans_remove(game: &mut Game, p: &Value, caller: u32) -> Out {
    let ips = decode(dto::list_of(p, dto::str_of))?;
    {
        let mut l = game.lists.lock();
        for ip in &ips {
            log(caller, format_args!("Remove ip '{ip}' from ban list"));
            l.pardon_ip(ip);
        }
    }
    ip_bans(game, caller)
}

fn ip_bans_clear(game: &mut Game, caller: u32) -> Out {
    log(caller, format_args!("Clear ip ban list"));
    {
        let mut l = game.lists.lock();
        let all: Vec<String> = l.ip_bans.iter().filter_map(|b| b.ip.clone()).collect();
        for ip in all {
            l.pardon_ip(&ip);
        }
    }
    ip_bans(game, caller)
}

fn players(game: &mut Game, _: u32) -> Out {
    Ok(players_json(
        online(game)
            .iter()
            .map(|(_, l)| dto::player_json(l.uuid(), &l.profile.name)),
    ))
}

fn players_kick(game: &mut Game, p: &Value, caller: u32) -> Out {
    let kicks = decode(dto::list_of(p, dto::kick_of))?;
    let mut kicked = Vec::new();
    for k in &kicks {
        let Some((_, link)) = find_online(game, &k.player) else {
            continue;
        };
        log(
            caller,
            format_args!("Remove player '{}'", link.profile.name),
        );
        let reason = k
            .message
            .as_ref()
            .and_then(dto::MessageIn::component)
            .unwrap_or_else(|| Component::translate("multiplayer.disconnect.kicked", vec![]));
        link.disconnect(reason);
        kicked.push(dto::player_ref_json(&k.player));
    }
    Ok(Value::Array(kicked))
}

fn operators(game: &mut Game, _: u32) -> Out {
    let l = game.lists.lock();
    Ok(players_json(l.ops.iter().map(|(p, level)| {
        dto::operator_json(p, *level, l.bypasses_limit(p.uuid))
    })))
}

// Ops a player with a level or the default one, like PlayerList op. The bypass stays unless given.
fn op(game: &Game, p: Profile, level: Option<u8>, bypass: Option<bool>, caller: u32) {
    log(caller, format_args!("Op '{}'", name_and_id(&p)));
    let uuid = p.uuid;
    {
        let mut l = game.lists.lock();
        let level = level.unwrap_or(l.op_level);
        let bypass = bypass.unwrap_or_else(|| l.bypasses_limit(uuid));
        if l.ops
            .iter()
            .any(|(o, _)| o.uuid == uuid && o.name != p.name)
        {
            l.deop(uuid);
        }
        l.set_level(p, level);
        l.set_bypass(uuid, bypass);
    }
    refresh_permissions(game, uuid);
}

fn deop(game: &Game, p: &Profile, caller: u32) {
    log(caller, format_args!("Deop '{}'", name_and_id(p)));
    if game.lists.lock().deop(p.uuid) {
        refresh_permissions(game, p.uuid);
    }
}

fn operators_set(game: &mut Game, p: &Value, caller: u32) -> Out {
    let wanted = decode(dto::list_of(p, dto::operator_of))?;
    // Vanilla compares the optional level and limit bypass, so an entry without them is made again.
    let mut finals: Vec<(Profile, Option<u8>, Option<bool>)> = Vec::new();
    for w in &wanted {
        if let Some(profile) = resolve(game, &w.player) {
            let op = (profile, w.level, w.bypass);
            if !finals.contains(&op) {
                finals.push(op);
            }
        }
    }
    let current: Vec<(Profile, Option<u8>, Option<bool>)> = {
        let l = game.lists.lock();
        l.ops
            .iter()
            .map(|(p, level)| (p.clone(), Some(*level), Some(l.bypasses_limit(p.uuid))))
            .collect()
    };
    for c in current.iter().filter(|c| !finals.contains(c)) {
        deop(game, &c.0, caller);
    }
    for f in finals.into_iter().filter(|f| !current.contains(f)) {
        op(game, f.0, f.1, f.2, caller);
    }
    operators(game, caller)
}

fn operators_add(game: &mut Game, p: &Value, caller: u32) -> Out {
    let wanted = decode(dto::list_of(p, dto::operator_of))?;
    for w in &wanted {
        let profile = resolve(game, &w.player);
        if let Some(profile) = profile {
            op(game, profile, w.level, w.bypass, caller);
        }
    }
    operators(game, caller)
}

fn operators_remove(game: &mut Game, p: &Value, caller: u32) -> Out {
    let refs = decode(dto::list_of(p, dto::player_of))?;
    for g in resolve_all(game, &refs) {
        deop(game, &g, caller);
    }
    operators(game, caller)
}

fn operators_clear(game: &mut Game, caller: u32) -> Out {
    log(caller, format_args!("Clear operator list"));
    {
        let mut l = game.lists.lock();
        let all: Vec<Uuid> = l.ops.iter().map(|(p, _)| p.uuid).collect();
        for u in all {
            l.deop(u);
        }
    }
    operators(game, caller)
}

fn server_status(game: &mut Game, _: u32) -> Out {
    Ok(status(game))
}

fn server_save(game: &mut Game, p: &Value, caller: u32) -> Out {
    let flush = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!("Save everything. SuppressLogs: true, flush: {flush}, force: true"),
    );
    Ok(json!(game.save_everything(flush)))
}

fn server_stop(game: &mut Game, caller: u32) -> Out {
    log(caller, format_args!("Halt server. WaitForShutdown: false"));
    game.stopping = true;
    Ok(json!(true))
}

fn system_message(game: &mut Game, p: &Value, caller: u32) -> Out {
    let m = decode(dto::system_message_of(p))?;
    let Some(message) = m.message.component() else {
        return Ok(json!(false));
    };
    match &m.receivers {
        Some(receivers) if receivers.is_empty() => return Ok(json!(false)),
        Some(receivers) => {
            for r in receivers {
                if let Some((_, link)) = find_online(game, r) {
                    tell(&link, &message, m.overlay);
                }
            }
        }
        None => {
            log(
                caller,
                format_args!(
                    "Broadcast system message (overlay: {}): '{}'",
                    m.overlay,
                    magnetite_command::lang::render(&message)
                ),
            );
            for (_, link) in online(game) {
                tell(&link, &message, m.overlay);
            }
        }
    }
    Ok(json!(true))
}

fn flag(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

fn autosave(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.world.autosave))
}

fn set_autosave(game: &mut Game, p: &Value, caller: u32) -> Out {
    let enable = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!("Update autosave from {} to {enable}", game.world.autosave),
    );
    game.world.autosave = enable;
    autosave(game, caller)
}

fn difficulty(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.world.difficulty.name()))
}

fn set_difficulty(game: &mut Game, p: &Value, caller: u32) -> Out {
    let d: Difficulty = decode(dto::difficulty_of(p))?;
    log(
        caller,
        format_args!(
            "Update difficulty from '{}' to '{}'",
            game.world.difficulty.name(),
            d.name()
        ),
    );
    game.config.difficulty = d.name().into();
    game.persist("difficulty", d.name());
    game.set_difficulty(d, true);
    difficulty(game, caller)
}

fn enforce_allowlist(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.enforce_whitelist))
}

fn set_enforce_allowlist(game: &mut Game, p: &Value, caller: u32) -> Out {
    let enforce = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!(
            "Update enforce allowlist from {} to {enforce}",
            game.config.enforce_whitelist
        ),
    );
    game.config.enforce_whitelist = enforce;
    game.persist("enforce-whitelist", flag(enforce));
    game.kick_unlisted();
    enforce_allowlist(game, caller)
}

fn use_allowlist(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.lists.lock().whitelist_on))
}

fn set_use_allowlist(game: &mut Game, p: &Value, caller: u32) -> Out {
    let on = decode(dto::bool_of(p))?;
    let was = game.lists.lock().whitelist_on;
    log(
        caller,
        format_args!("Update using allowlist from {was} to {on}"),
    );
    game.lists.lock().whitelist_on = on;
    game.config.white_list = on;
    game.persist("white-list", flag(on));
    game.kick_unlisted();
    use_allowlist(game, caller)
}

fn max_players(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.max_players))
}

fn set_max_players(game: &mut Game, p: &Value, caller: u32) -> Out {
    let max = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update max players from {} to {max}",
            game.config.max_players
        ),
    );
    game.config.max_players = max.max(0) as usize;
    game.persist("max-players", &max.to_string());
    game.sync_live();
    max_players(game, caller)
}

fn pause_when_empty(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.pause_when_empty_seconds))
}

fn set_pause_when_empty(game: &mut Game, p: &Value, caller: u32) -> Out {
    let s = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update pause when empty from {} seconds to {s} seconds",
            game.config.pause_when_empty_seconds
        ),
    );
    game.config.pause_when_empty_seconds = s;
    game.persist("pause-when-empty-seconds", &s.to_string());
    pause_when_empty(game, caller)
}

fn idle_timeout(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.world.idle_timeout))
}

fn set_idle_timeout(game: &mut Game, p: &Value, caller: u32) -> Out {
    let t = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update player idle timeout from {} minutes to {t} minutes",
            game.world.idle_timeout
        ),
    );
    game.world.idle_timeout = t;
    game.config.player_idle_timeout = t;
    game.persist("player-idle-timeout", &t.to_string());
    idle_timeout(game, caller)
}

fn allow_flight(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.allow_flight))
}

fn set_allow_flight(game: &mut Game, p: &Value, caller: u32) -> Out {
    let allow = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!(
            "Update allow flight from {} to {allow}",
            game.config.allow_flight
        ),
    );
    game.config.allow_flight = allow;
    game.persist("allow-flight", flag(allow));
    allow_flight(game, caller)
}

fn motd(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.motd))
}

fn set_motd(game: &mut Game, p: &Value, caller: u32) -> Out {
    let m = decode(dto::str_of(p))?;
    log(
        caller,
        format_args!("Update MOTD from '{}' to '{m}'", game.config.motd),
    );
    game.persist("motd", &m);
    game.config.motd = m;
    game.sync_live();
    motd(game, caller)
}

fn spawn_protection(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.spawn_protection))
}

fn set_spawn_protection(game: &mut Game, p: &Value, caller: u32) -> Out {
    let r = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update spawn protection radius from {} to {r}",
            game.config.spawn_protection
        ),
    );
    game.config.spawn_protection = r;
    game.persist("spawn-protection", &r.to_string());
    spawn_protection(game, caller)
}

fn force_game_mode(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.force_gamemode))
}

fn set_force_game_mode(game: &mut Game, p: &Value, caller: u32) -> Out {
    let force = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!(
            "Update force game mode from {} to {force}",
            game.config.force_gamemode
        ),
    );
    game.config.force_gamemode = force;
    game.persist("force-gamemode", flag(force));
    let forced = game.forced_game_mode();
    game.enforce_game_mode(forced);
    force_game_mode(game, caller)
}

fn game_mode(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.world.default_game_mode.name()))
}

fn set_game_mode(game: &mut Game, p: &Value, caller: u32) -> Out {
    let mode: GameMode = decode(dto::game_mode_of(p))?;
    log(
        caller,
        format_args!(
            "Update game mode from '{}' to '{}'",
            game.world.default_game_mode.name(),
            mode.name()
        ),
    );
    game.persist("gamemode", mode.name());
    game.config.game_mode = mode.name().into();
    game.world.default_game_mode = mode;
    let forced = game.forced_game_mode();
    game.enforce_game_mode(forced);
    game_mode(game, caller)
}

fn view_distance(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.view_distance))
}

fn set_view_distance(game: &mut Game, p: &Value, caller: u32) -> Out {
    let d = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update view distance from {} to {d}",
            game.config.view_distance
        ),
    );
    game.persist("view-distance", &d.to_string());
    game.set_view_distance(d);
    view_distance(game, caller)
}

fn simulation_distance(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.simulation_distance))
}

fn set_simulation_distance(game: &mut Game, p: &Value, caller: u32) -> Out {
    let d = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update simulation distance from {} to {d}",
            game.config.simulation_distance
        ),
    );
    game.persist("simulation-distance", &d.to_string());
    game.set_simulation_distance(d);
    simulation_distance(game, caller)
}

fn accept_transfers(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.accept_transfers))
}

fn set_accept_transfers(game: &mut Game, p: &Value, caller: u32) -> Out {
    let accept = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!(
            "Update accepts transfers from {} to {accept}",
            game.config.accept_transfers
        ),
    );
    game.config.accept_transfers = accept;
    game.persist("accepts-transfers", flag(accept));
    game.sync_live();
    accept_transfers(game, caller)
}

fn heartbeat_interval(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.status_heartbeat_interval))
}

fn set_heartbeat_interval(game: &mut Game, p: &Value, caller: u32) -> Out {
    let secs = decode(dto::int_of(p))?;
    let applied = game
        .admin
        .management
        .as_ref()
        .is_some_and(|m| m.schedule_heartbeat(secs));
    if applied {
        log(
            caller,
            format_args!(
                "Updated status heartbeat interval from {} to {secs}",
                game.config.status_heartbeat_interval
            ),
        );
        game.config.status_heartbeat_interval = secs;
        game.persist("status-heartbeat-interval", &secs.to_string());
    } else {
        log(
            caller,
            format_args!(
                "The heartbeat interval was not updated to the new value of {secs} seconds as the json rpc server is null or a pre-existing heartbeat failed to get canceled"
            ),
        );
    }
    heartbeat_interval(game, caller)
}

fn op_level(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.op_permission_level))
}

fn set_op_level(game: &mut Game, p: &Value, caller: u32) -> Out {
    let level = decode(dto::permission_level_of(p))?;
    log(
        caller,
        format_args!(
            "Update operator user permission level from {} to {level}",
            game.config.op_permission_level
        ),
    );
    game.config.op_permission_level = level;
    game.persist("op-permission-level", &level.to_string());
    game.sync_live();
    op_level(game, caller)
}

fn hide_online_players(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.hide_online_players))
}

fn set_hide_online_players(game: &mut Game, p: &Value, caller: u32) -> Out {
    let hide = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!(
            "Update hides online players from {} to {hide}",
            game.config.hide_online_players
        ),
    );
    game.config.hide_online_players = hide;
    game.persist("hide-online-players", flag(hide));
    game.sync_live();
    hide_online_players(game, caller)
}

fn status_replies(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.enable_status))
}

fn set_status_replies(game: &mut Game, p: &Value, caller: u32) -> Out {
    let enable = decode(dto::bool_of(p))?;
    log(
        caller,
        format_args!(
            "Update replies to status from {} to {enable}",
            game.config.enable_status
        ),
    );
    game.config.enable_status = enable;
    game.persist("enable-status", flag(enable));
    game.sync_live();
    status_replies(game, caller)
}

fn entity_range(game: &mut Game, _: u32) -> Out {
    Ok(json!(game.config.entity_broadcast_range_percentage))
}

fn set_entity_range(game: &mut Game, p: &Value, caller: u32) -> Out {
    let pct = decode(dto::int_of(p))?;
    log(
        caller,
        format_args!(
            "Update entity broadcast range percentage from {}% to {pct}%",
            game.config.entity_broadcast_range_percentage
        ),
    );
    // The property keeps the raw value and reads back clamped, like vanilla.
    game.persist("entity-broadcast-range-percentage", &pct.to_string());
    game.config.entity_broadcast_range_percentage = pct.clamp(10, 1000);
    entity_range(game, caller)
}

fn gamerules(game: &mut Game, _: u32) -> Out {
    Ok(dto::rules_json(&game.world.cmd.rules))
}

fn gamerules_update(game: &mut Game, p: &Value, caller: u32) -> Out {
    let (i, v) = decode(dto::rule_update_of(p))?;
    let id = magnetite_command::rules::RULES[i].id;
    let old = game.world.cmd.rules.get(i);
    game.world.cmd.rules.set(i, v);
    crate::survival::rules::set_rule(id, &v.text());
    log(
        caller,
        format_args!(
            "Game rule '{id}' updated from '{}' to '{}'",
            old.text(),
            v.text()
        ),
    );
    Ok(dto::rule_json(i, v))
}
