use crate::properties::Properties;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Runtime settings. Vanilla keys come from server.properties.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Listen address.
    pub bind: String,
    /// Authenticate players with Mojang.
    pub online_mode: bool,
    /// Server list message with legacy color codes.
    pub motd: String,
    /// Max players shown in the server list.
    pub max_players: usize,
    /// View distance in chunks.
    pub view_distance: i32,
    /// Simulation distance in chunks.
    pub simulation_distance: i32,
    /// Compression threshold in bytes.
    pub compression_threshold: i32,
    /// Tick worker threads.
    pub workers: usize,
    /// Rules shown before joining.
    pub code_of_conduct: String,
    /// Load Bukkit and Paper plugins.
    pub plugins: bool,
    /// Leaves the JVM off because nothing on the server needs it.
    #[serde(skip)]
    pub(crate) jvm_idle: bool,
    /// Load native Rust plugins.
    pub native_plugins: bool,
    /// Java home.
    pub java_home: String,
    /// Folder with the bridge jars.
    pub libraries_dir: String,
    /// Folder with plugin jars.
    pub plugins_dir: String,
    /// Folder with community adapter jars. A relative path sits by plugins.
    pub adapters_dir: String,
    /// Extra JVM options when Magnetite starts its own JVM.
    pub jvm_args: Vec<String>,
    /// Keep the Java classes ready for faster starts.
    pub class_archive: bool,
    /// Look for newer builds on GitHub and tell about them.
    pub update_check: bool,
    /// Game mode for new players.
    #[serde(skip)]
    pub game_mode: String,
    /// World difficulty.
    #[serde(skip)]
    pub difficulty: String,
    /// Hardcore mode, hard difficulty and spectator after death.
    #[serde(skip)]
    pub hardcore: bool,
    /// Only whitelisted players may join.
    #[serde(skip)]
    pub white_list: bool,
    /// Level the op command grants.
    #[serde(skip)]
    pub op_permission_level: u8,
    /// World seed text.
    #[serde(skip)]
    pub level_seed: String,
    /// Folder with server.properties and the list files.
    #[serde(skip)]
    pub server_dir: std::path::PathBuf,
    /// World type, minecraft:normal or minecraft:flat.
    #[serde(skip)]
    pub level_type: String,
    /// World folder name inside the server folder.
    #[serde(skip)]
    pub level_name: String,
    /// Structures generate in new chunks.
    #[serde(skip)]
    pub generate_structures: bool,
    /// Superflat layers as JSON for the flat level type.
    #[serde(skip)]
    pub generator_settings: String,
    /// Spawn protection radius.
    #[serde(skip)]
    pub spawn_protection: i32,
    /// Region file compression.
    #[serde(skip)]
    pub region_compression: String,
    /// World generation threads.
    pub worldgen_threads: usize,
    /// Proxy forwarding and PROXY protocol.
    pub proxy: ProxySettings,
    /// Limits of connections whose player has not joined.
    pub connections: ConnectionSettings,
    /// Built-in Magnetite commands.
    pub commands: CommandSettings,
    /// Refills of loot containers.
    pub loot: LootSettings,
    /// What the server writes for each player.
    pub saving: SavingSettings,
    /// Vanilla worlds that can stay away.
    pub worlds: WorldSettings,
    /// Packets per second before a player is kicked.
    #[serde(skip)]
    pub rate_limit: u32,
    /// Send the player address to the session server.
    #[serde(skip)]
    pub prevent_proxy_connections: bool,
    /// Answer server list pings.
    #[serde(skip)]
    pub enable_status: bool,
    /// Leave the player sample out of the server list.
    #[serde(skip)]
    pub hide_online_players: bool,
    /// How to reach the server owner.
    #[serde(skip)]
    pub status_contact_details: String,
    /// Answer the server list pings of clients older than 1.7.
    #[serde(skip)]
    pub enable_legacy_status: bool,
    /// Comma separated connection ids a client must put in its address.
    #[serde(skip)]
    pub allowed_connection_ids: String,
    /// Require signed chat.
    #[serde(skip)]
    pub enforce_secure_profile: bool,
    /// Minutes of inactivity before a kick.
    #[serde(skip)]
    pub player_idle_timeout: i32,
    /// Accept players sent by a transfer packet.
    #[serde(skip)]
    pub accept_transfers: bool,
    /// Seconds of chat that kick spammers.
    #[serde(skip)]
    pub chat_spam_threshold_seconds: u32,
    /// Seconds of commands that kick spammers.
    #[serde(skip)]
    pub command_spam_threshold_seconds: u32,
    /// DER keys trusted to sign player chat keys. Online mode fetches Mojang's.
    #[serde(skip)]
    pub chat_service_keys: Vec<Vec<u8>>,
    /// Survival players may fly without the kick. On here for tests.
    #[serde(skip)]
    pub allow_flight: bool,
    /// Players off the whitelist are kicked when it turns on or reloads.
    #[serde(skip)]
    pub enforce_whitelist: bool,
    /// Players always join in the default game mode.
    #[serde(skip)]
    pub force_gamemode: bool,
    /// Permission level data pack functions run with.
    #[serde(skip)]
    pub function_permission_level: u8,
    /// Entity tracking range in percent.
    #[serde(skip)]
    pub entity_broadcast_range_percentage: i32,
    /// Largest world border radius in blocks.
    #[serde(skip)]
    pub max_world_size: i32,
    /// Seconds without players before the world pauses.
    #[serde(skip)]
    pub pause_when_empty_seconds: i32,
    /// Milliseconds a tick may run before the watchdog stops the server.
    #[serde(skip)]
    pub max_tick_time: i64,
    /// Neighbor updates one chain may run before the rest are dropped.
    #[serde(skip)]
    pub max_chained_neighbor_updates: i32,
    /// Write player addresses to the log.
    #[serde(skip)]
    pub log_ips: bool,
    /// Tell operators about console commands.
    #[serde(skip)]
    pub broadcast_console_to_ops: bool,
    /// Tell operators about RCON commands.
    #[serde(skip)]
    pub broadcast_rcon_to_ops: bool,
    /// Show the codes of conduct of the codeofconduct folder before joining.
    #[serde(skip)]
    pub enable_code_of_conduct: bool,
    /// Bug report link of the pause menu.
    #[serde(skip)]
    pub bug_report_link: String,
    /// Data packs a new world enables.
    #[serde(skip)]
    pub initial_enabled_packs: Vec<String>,
    /// Data packs a new world leaves off.
    #[serde(skip)]
    pub initial_disabled_packs: Vec<String>,
    /// Seconds between management server status heartbeats.
    #[serde(skip)]
    pub status_heartbeat_interval: i32,
    /// Flush region files to disk on every chunk write.
    #[serde(skip)]
    pub sync_chunk_writes: bool,
    /// Text filter service settings as JSON.
    #[serde(skip)]
    pub text_filtering_config: String,
    /// Text filter service version.
    #[serde(skip)]
    pub text_filtering_version: i32,
    /// The resource pack offered to every player.
    #[serde(skip)]
    pub resource_pack: Option<magnetite_net::ServerPack>,
    /// Legacy announce-player-achievements.
    #[serde(skip)]
    pub announce_player_achievements: Option<bool>,
    /// RCON, query and management server keys.
    #[serde(skip)]
    pub remote: RemoteSettings,
}

/// RCON, query and management server keys of server.properties.
#[derive(Debug, Clone)]
pub struct RemoteSettings {
    /// The server-ip key.
    pub server_ip: String,
    /// Start the RCON listener.
    pub enable_rcon: bool,
    pub rcon_port: i32,
    /// RCON password.
    pub rcon_password: String,
    /// Start the GameSpy 4 query listener.
    pub enable_query: bool,
    pub query_port: i32,
    /// Start the JSON-RPC management server.
    pub management_enabled: bool,
    /// Management server host.
    pub management_host: String,
    /// Management server port.
    pub management_port: i32,
    /// Bearer secret of 40 letters and digits.
    pub management_secret: String,
    /// Serve the management server over TLS.
    pub management_tls: bool,
    /// PKCS12 keystore for TLS.
    pub management_keystore: String,
    /// Keystore password.
    pub management_keystore_password: String,
    /// Comma separated origins that may send the secret as a websocket protocol.
    pub management_allowed_origins: String,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        Self {
            server_ip: String::new(),
            enable_rcon: false,
            rcon_port: 25575,
            rcon_password: String::new(),
            enable_query: false,
            query_port: 25565,
            management_enabled: false,
            management_host: "localhost".into(),
            management_port: 0,
            management_secret: String::new(),
            management_tls: true,
            management_keystore: String::new(),
            management_keystore_password: String::new(),
            management_allowed_origins: String::new(),
        }
    }
}

/// The commands table of magnetite.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CommandSettings {
    /// Offer the ping command to every player.
    pub ping: bool,
}

impl Default for CommandSettings {
    fn default() -> Self {
        Self { ping: true }
    }
}

/// The worlds table of magnetite.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WorldSettings {
    /// The server has the Nether.
    pub nether: bool,
    /// The server has the End.
    pub end: bool,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            nether: true,
            end: true,
        }
    }
}

/// The saving table of magnetite.toml.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default)]
pub struct SavingSettings {
    /// Writes the inventory and the position and everything else in the player file.
    pub player_data: bool,
    /// Writes the advancement progress.
    pub advancements: bool,
    /// Writes the statistics.
    pub stats: bool,
}

impl Default for SavingSettings {
    fn default() -> Self {
        Self {
            player_data: true,
            advancements: true,
            stats: true,
        }
    }
}

impl SavingSettings {
    /// Names what is not written.
    pub fn off(&self) -> Vec<&'static str> {
        [
            (self.player_data, "player data"),
            (self.advancements, "advancements"),
            (self.stats, "stats"),
        ]
        .into_iter()
        .filter_map(|(on, name)| (!on).then_some(name))
        .collect()
    }
}

/// The loot table of magnetite.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LootSettings {
    /// Containers with a loot table fill again after a while.
    pub auto_replenish: bool,
    /// Shortest wait for a refill.
    pub refresh_min: String,
    /// Longest wait for a refill.
    pub refresh_max: String,
    /// Most fills of one container. Minus one has no limit.
    pub max_refills: i64,
    /// Every fill rolls new loot.
    pub reset_seed_on_fill: bool,
    /// A player loots a container only once.
    pub restrict_player_reloot: bool,
    /// Wait until the same player may loot again. Can be disabled.
    pub restrict_player_reloot_time: String,
}

impl Default for LootSettings {
    fn default() -> Self {
        Self {
            auto_replenish: false,
            refresh_min: "12h".into(),
            refresh_max: "2d".into(),
            max_refills: -1,
            reset_seed_on_fill: true,
            restrict_player_reloot: true,
            restrict_player_reloot_time: "disabled".into(),
        }
    }
}

// Seconds of a time such as 12h or 2d.
fn seconds(text: &str) -> Option<i64> {
    let text = text.trim();
    let unit = match text.chars().last()? {
        's' => 1,
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        _ => return None,
    };
    let count: i64 = text[..text.len() - 1].parse().ok()?;
    (count >= 0).then(|| count.checked_mul(unit)).flatten()
}

impl LootSettings {
    /// Builds the refill rules.
    pub fn rules(&self) -> anyhow::Result<magnetite_entity::loot_refill::Rules> {
        let read = |key: &str, text: &str| {
            seconds(text)
                .ok_or_else(|| anyhow::anyhow!("loot.{key}: {text} is not a time such as 12h"))
        };
        let shortest = read("refresh_min", &self.refresh_min)?;
        let again = match self.restrict_player_reloot_time.as_str() {
            "disabled" => None,
            text => Some(read("restrict_player_reloot_time", text)? * 1000),
        };
        Ok(magnetite_entity::loot_refill::Rules {
            refill: self.auto_replenish,
            shortest,
            longest: read("refresh_max", &self.refresh_max)?.max(shortest),
            most: (self.max_refills >= 0).then_some(self.max_refills),
            new_seed: self.reset_seed_on_fill,
            once: self.restrict_player_reloot,
            again_after: again,
        })
    }
}

/// The connections table of magnetite.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ConnectionSettings {
    /// Most connections that wait for their player to join. Zero has no limit.
    pub max_waiting: usize,
    /// The same for one address.
    pub max_waiting_per_address: usize,
    /// Milliseconds between two logins of one address. Zero or less turns the wait off.
    pub throttle_ms: Option<i64>,
}

impl Default for ConnectionSettings {
    fn default() -> Self {
        Self {
            max_waiting: 1024,
            max_waiting_per_address: 32,
            throttle_ms: None,
        }
    }
}

impl ConnectionSettings {
    // Milliseconds between two logins when no file sets them.
    const THROTTLE_MS: i64 = 4000;

    /// Milliseconds between two logins of one address.
    pub fn throttle(&self) -> i64 {
        self.throttle_ms.unwrap_or(Self::THROTTLE_MS)
    }

    /// Builds the limits of the network for a process that may open that many files.
    pub fn limits(&self, open_files: Option<usize>) -> magnetite_net::Limits {
        magnetite_net::Limits {
            waiting: crate::open_files::room_to_wait(self.max_waiting, open_files),
            waiting_per_address: self.max_waiting_per_address,
            login_pause: Duration::from_millis(u64::try_from(self.throttle()).unwrap_or(0)),
        }
    }
}

// A whole number below a section of a YAML file.
fn yaml_number(text: &str, section: &str, key: &str) -> Option<i64> {
    yaml_text(text, section, key)?.parse().ok()
}

// A single line value below a section of a YAML file.
pub(crate) fn yaml_text(text: &str, section: &str, key: &str) -> Option<String> {
    let entry = |line: &str| {
        let line = line.split(" #").next().unwrap_or_default();
        let (name, value) = line.split_once(':')?;
        let plain = |s: &str| s.trim().trim_matches(['"', '\'']).to_owned();
        Some((plain(name), plain(value)))
    };
    let mut depth = None;
    let mut inside = false;
    for line in text.lines() {
        let words = line.trim_start();
        if words.is_empty() || words.starts_with('#') {
            continue;
        }
        let indent = line.len() - words.len();
        if indent == 0 {
            inside = entry(words).is_some_and(|(name, _)| name == section);
            depth = None;
        } else if inside
            && *depth.get_or_insert(indent) == indent
            && let Some((name, value)) = entry(words)
            && name == key
        {
            return Some(value);
        }
    }
    None
}

/// The proxy table of magnetite.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ProxySettings {
    /// none, velocity or bungeecord.
    pub mode: magnetite_net::ProxyMode,
    /// Velocity forwarding secret.
    pub secret: String,
    /// File holding the secret.
    pub secret_file: String,
    /// BungeeGuard tokens.
    pub bungeeguard_tokens: Vec<String>,
    /// Expect a PROXY protocol header on every connection.
    pub haproxy: bool,
    /// Addresses or CIDR ranges that may connect and send PROXY headers.
    pub haproxy_trusted: Vec<String>,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            mode: magnetite_net::ProxyMode::None,
            secret: String::new(),
            secret_file: String::new(),
            bungeeguard_tokens: Vec::new(),
            haproxy: false,
            haproxy_trusted: vec!["127.0.0.1/8".into(), "::1".into()],
        }
    }
}

impl ProxySettings {
    /// Builds the network settings.
    pub fn resolve(&self, dir: &Path) -> anyhow::Result<magnetite_net::ProxyConfig> {
        let mut secret = self.secret.clone();
        if secret.is_empty() && !self.secret_file.is_empty() {
            let text = std::fs::read_to_string(dir.join(&self.secret_file))
                .map_err(|e| anyhow::anyhow!("cannot read proxy secret_file: {e}"))?;
            secret = text.trim().to_owned();
        }
        if self.mode == magnetite_net::ProxyMode::Velocity && secret.is_empty() {
            anyhow::bail!("proxy mode velocity needs proxy.secret or proxy.secret_file");
        }
        let haproxy_trusted = self
            .haproxy_trusted
            .iter()
            .map(|t| t.parse())
            .collect::<anyhow::Result<Vec<magnetite_net::Cidr>>>()
            .map_err(|e| anyhow::anyhow!("proxy.haproxy_trusted: {e:#}"))?;
        Ok(magnetite_net::ProxyConfig {
            mode: self.mode,
            secret: secret.into_bytes(),
            bungeeguard_tokens: self.bungeeguard_tokens.clone(),
            haproxy: self.haproxy,
            haproxy_trusted,
        })
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:25565".into(),
            online_mode: true,
            motd: "A Minecraft Server".into(),
            max_players: 20,
            view_distance: 12,
            simulation_distance: 4,
            compression_threshold: 256,
            workers: 0,
            code_of_conduct: String::new(),
            plugins: true,
            jvm_idle: false,
            native_plugins: true,
            java_home: String::new(),
            libraries_dir: "libraries".into(),
            plugins_dir: "plugins".into(),
            adapters_dir: "adapters".into(),
            jvm_args: vec!["-Xmx2G".into(), "-XX:+UseG1GC".into()],
            class_archive: true,
            update_check: true,
            game_mode: "survival".into(),
            difficulty: "easy".into(),
            hardcore: false,
            white_list: false,
            op_permission_level: 4,
            level_seed: String::new(),
            server_dir: std::path::PathBuf::from("."),
            level_type: "minecraft:normal".into(),
            level_name: "world".into(),
            generate_structures: true,
            generator_settings: String::new(),
            spawn_protection: 16,
            region_compression: "deflate".into(),
            worldgen_threads: 0,
            proxy: ProxySettings::default(),
            connections: ConnectionSettings::default(),
            commands: CommandSettings::default(),
            loot: LootSettings::default(),
            saving: SavingSettings::default(),
            worlds: WorldSettings::default(),
            rate_limit: 0,
            prevent_proxy_connections: false,
            enable_status: true,
            hide_online_players: false,
            status_contact_details: String::new(),
            enable_legacy_status: true,
            allowed_connection_ids: String::new(),
            enforce_secure_profile: true,
            player_idle_timeout: 0,
            accept_transfers: false,
            chat_spam_threshold_seconds: 10,
            command_spam_threshold_seconds: 10,
            chat_service_keys: Vec::new(),
            allow_flight: true,
            enforce_whitelist: false,
            force_gamemode: false,
            function_permission_level: 2,
            entity_broadcast_range_percentage: 100,
            max_world_size: 29_999_984,
            // Tests and embedders keep ticking.
            pause_when_empty_seconds: 0,
            max_tick_time: 60_000,
            max_chained_neighbor_updates: 1_000_000,
            log_ips: true,
            broadcast_console_to_ops: true,
            broadcast_rcon_to_ops: true,
            enable_code_of_conduct: false,
            bug_report_link: String::new(),
            initial_enabled_packs: vec!["vanilla".into()],
            initial_disabled_packs: Vec::new(),
            status_heartbeat_interval: 0,
            // Tests and embedders write fast.
            sync_chunk_writes: false,
            text_filtering_config: String::new(),
            text_filtering_version: 0,
            resource_pack: None,
            announce_player_achievements: None,
            remote: RemoteSettings::default(),
        }
    }
}

const TEMPLATE: &str = r#"# Magnetite settings.

# Tick worker threads, 0 picks one per core
workers = 0
# World generation threads, 0 uses half the cores
worldgen_threads = 0
# enable-code-of-conduct in server.properties reads one text per language from codeofconduct
code_of_conduct = ""

# Bukkit and Paper plugins. Java starts only when there is a plugin or an adapter
plugins = true
plugins_dir = "plugins"
# Community adapter jars that extend another plugin, loaded with the plugins.
# A relative path sits next to the plugins folder
adapters_dir = "adapters"
# Native Rust plugins, the dll or so files in the plugins folder
native_plugins = true
# Used only when the native binary starts its own JVM
java_home = ""
libraries_dir = "libraries"
jvm_args = ["-Xmx2G", "-XX:+UseG1GC"]
# Keeps the Java classes ready so later starts are faster. It takes about 200 MB of disk
class_archive = true

# Looks for newer builds on GitHub after the start and every 6 hours.
# The console and /version tell when the server is behind
update_check = true

# Built-in Magnetite commands
[commands]
# /ping shows a player's latency
ping = true

# The server runs without the Nether or the End when they are off
[worlds]
nether = true
end = true

# Off keeps the server from writing these files of players.
# Files that are already there are still read
[saving]
player_data = true
advancements = true
stats = true

# Limits of connections whose player has not joined yet, 0 turns one off.
# They never count for connections from a proxy set up in this file
[connections]
max_waiting = 1024
# Raise this for a load test or for many players who join from one address
max_waiting_per_address = 32
# Milliseconds one address waits between two logins. Unless it is set here
# connection-throttle of bukkit.yml counts, and 4000 without that file
# throttle_ms = 4000

# Chests and other containers with a loot table can fill again after a while.
# Times are a number with s, m, h or d
[loot]
auto_replenish = false
refresh_min = "12h"
refresh_max = "2d"
# Most fills of one container where -1 means no limit
max_refills = -1
reset_seed_on_fill = true
# A player loots a container only once unless a time is set
restrict_player_reloot = true
restrict_player_reloot_time = "disabled"

# Running behind a proxy. With a proxy mode on, Mojang login is skipped.
# Keep online-mode true when the proxy checks accounts, so signed chat keeps working.
[proxy]
# none, velocity or bungeecord
mode = "none"
# Velocity forwarding secret, or a file holding it
secret = ""
secret_file = ""
# BungeeGuard tokens, empty accepts any BungeeCord
bungeeguard_tokens = []
# Expect a HAProxy PROXY protocol v1 or v2 header on every connection
haproxy = false
# Only these addresses or CIDR ranges may connect while haproxy is on
haproxy_trusted = ["127.0.0.1/8", "::1"]
"#;

/// Command line options.
#[derive(Debug, Clone)]
pub struct Args {
    /// Path of magnetite.toml. server.properties sits next to it.
    pub config: PathBuf,
    /// Port override.
    pub port: Option<String>,
    /// Address override.
    pub bind: Option<String>,
}

impl Args {
    /// Parses an optional config path plus port and bind overrides. Unknown flags are ignored.
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Self {
        let mut out = Args {
            config: "magnetite.toml".into(),
            port: None,
            bind: None,
        };
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--port" => out.port = it.next(),
                "--bind" => out.bind = it.next(),
                "--config" => out.config = it.next().map(PathBuf::from).unwrap_or(out.config),
                // Flags from panels and launchers such as nogui.
                s if s.starts_with('-') || s == "nogui" => {}
                s => out.config = PathBuf::from(s),
            }
        }
        out
    }
}

impl Args {
    /// Folder of server.properties, logs and crash reports.
    pub fn server_dir(&self) -> PathBuf {
        self.config
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| ".".into(), Path::to_path_buf)
    }
}

impl Config {
    /// Loads magnetite.toml and adds the settings it misses.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
            std::fs::write(path, TEMPLATE)?;
        }
        let text = std::fs::read_to_string(path)?;
        let config = toml::from_str(&text)?;
        crate::missing_settings::add(path, &text, TEMPLATE);
        Ok(config)
    }

    /// Loads both config files and applies command line overrides.
    pub fn load_all(args: &Args) -> anyhow::Result<Self> {
        let mut config = Self::load(&args.config)?;
        let props_path = args.config.with_file_name("server.properties");
        config.apply_properties(&Properties::load_or_create(&props_path)?);
        config.server_dir = props_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| ".".into(), |p| p.to_path_buf());
        if config.connections.throttle_ms.is_none() {
            let bukkit = std::fs::read_to_string(config.server_dir.join("bukkit.yml"));
            config.connections.throttle_ms = bukkit
                .ok()
                .and_then(|text| yaml_number(&text, "settings", "connection-throttle"));
        }
        if args.bind.is_some() || args.port.is_some() {
            config.bind = override_bind(&config.bind, args.bind.as_deref(), args.port.as_deref());
        }
        Ok(config)
    }

    /// The adapters folder.
    pub fn adapters_path(&self) -> PathBuf {
        let dir = Path::new(&self.adapters_dir);
        if dir.is_absolute() {
            return dir.to_path_buf();
        }
        Path::new(&self.plugins_dir)
            .parent()
            .map_or_else(|| dir.to_path_buf(), |p| p.join(dir))
    }

    /// Copies vanilla keys from server.properties.
    pub fn apply_properties(&mut self, p: &Properties) {
        let num = |k: &str| p.get(k).and_then(|v| v.trim().parse::<i64>().ok());
        // Boolean.valueOf.
        let flag = |k: &str, default: bool| {
            p.get(k)
                .map_or(default, |v| v.trim().eq_ignore_ascii_case("true"))
        };
        let text = |k: &str| p.get(k).map(str::trim).unwrap_or("").to_owned();
        let raw = |k: &str, default: &str| p.get(k).unwrap_or(default).to_owned();
        let ip = p
            .get("server-ip")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("0.0.0.0");
        let port = num("server-port").unwrap_or(25565);
        self.bind = format!("{ip}:{port}");
        if let Some(m) = p.get("motd") {
            self.motd = m.to_owned();
        }
        if let Some(v) = num("max-players") {
            self.max_players = v.max(0) as usize;
        }
        self.online_mode = flag("online-mode", self.online_mode);
        if let Some(v) = num("view-distance") {
            self.view_distance = v.clamp(2, 32) as i32;
        }
        if let Some(v) = num("simulation-distance") {
            self.simulation_distance = v.clamp(2, 32) as i32;
        }
        if let Some(v) = num("network-compression-threshold") {
            self.compression_threshold = v as i32;
        }
        if let Some(v) = p.get("gamemode") {
            self.game_mode = game_mode_name(v.trim()).to_owned();
        }
        if let Some(v) = p.get("difficulty") {
            self.difficulty = difficulty_name(v.trim()).to_owned();
        }
        self.hardcore = flag("hardcore", self.hardcore);
        if self.hardcore {
            self.difficulty = "hard".into();
        }
        self.white_list = flag("white-list", true);
        if let Some(v) = num("spawn-protection") {
            self.spawn_protection = v.max(0) as i32;
        }
        if let Some(v) = num("op-permission-level") {
            self.op_permission_level = v.clamp(0, 4) as u8;
        }
        if let Some(v) = num("function-permission-level") {
            self.function_permission_level = v.clamp(0, 4) as u8;
        }
        if let Some(v) = p.get("level-seed") {
            self.level_seed = v.trim().to_owned();
        }
        if let Some(v) = num("rate-limit") {
            self.rate_limit = v.max(0) as u32;
        }
        self.prevent_proxy_connections = flag("prevent-proxy-connections", false);
        self.enable_status = flag("enable-status", true);
        self.hide_online_players = flag("hide-online-players", false);
        self.enable_legacy_status = flag("enable-legacy-status", true);
        if let Some(v) = p.get("status-contact-details") {
            self.status_contact_details = v.to_owned();
        }
        if let Some(v) = p.get("allowed-connection-ids") {
            self.allowed_connection_ids = v.to_owned();
        }
        self.enforce_secure_profile = flag("enforce-secure-profile", true);
        // The old Magnetite key still works when the vanilla one is missing.
        self.accept_transfers = flag("accepts-transfers", flag("accept-transfers", false));
        self.allow_flight = flag("allow-flight", false);
        self.enforce_whitelist = flag("enforce-whitelist", false);
        self.force_gamemode = flag("force-gamemode", false);
        self.log_ips = flag("log-ips", true);
        self.broadcast_console_to_ops = flag("broadcast-console-to-ops", true);
        self.broadcast_rcon_to_ops = flag("broadcast-rcon-to-ops", true);
        self.enable_code_of_conduct = flag("enable-code-of-conduct", false);
        self.sync_chunk_writes = flag("sync-chunk-writes", true);
        self.bug_report_link = text("bug-report-link");
        if let Some(v) = num("entity-broadcast-range-percentage") {
            self.entity_broadcast_range_percentage = v.clamp(10, 1000) as i32;
        }
        if let Some(v) = num("max-world-size") {
            self.max_world_size = v.clamp(1, 29_999_984) as i32;
        }
        self.pause_when_empty_seconds = num("pause-when-empty-seconds").map_or(60, |v| v as i32);
        if let Some(v) = num("max-tick-time") {
            self.max_tick_time = v;
        }
        if let Some(v) = num("max-chained-neighbor-updates") {
            self.max_chained_neighbor_updates = v as i32;
        }
        if let Some(v) = num("status-heartbeat-interval") {
            self.status_heartbeat_interval = v as i32;
        }
        self.text_filtering_config = text("text-filtering-config");
        if let Some(v) = num("text-filtering-version") {
            self.text_filtering_version = v as i32;
        }
        let packs = |k: &str, default: &str| -> Vec<String> {
            p.get(k)
                .unwrap_or(default)
                .split(',')
                .map(|s| s.trim().to_owned())
                .collect()
        };
        self.initial_enabled_packs = packs("initial-enabled-packs", "vanilla");
        self.initial_disabled_packs = packs("initial-disabled-packs", "");
        self.resource_pack = server_pack(
            &text("resource-pack-id"),
            &text("resource-pack"),
            &text("resource-pack-sha1"),
            flag("require-resource-pack", false),
            p.get("resource-pack-prompt").unwrap_or(""),
        );
        self.announce_player_achievements = p
            .get("announce-player-achievements")
            .map(|v| v.trim().eq_ignore_ascii_case("true"));
        let r = &mut self.remote;
        r.server_ip = text("server-ip");
        r.enable_rcon = flag("enable-rcon", false);
        r.rcon_port = num("rcon.port").map_or(25575, |v| v as i32);
        r.rcon_password = raw("rcon.password", "");
        r.enable_query = flag("enable-query", false);
        r.query_port = num("query.port").map_or(25565, |v| v as i32);
        r.management_enabled = flag("management-server-enabled", false);
        r.management_host = raw("management-server-host", "localhost");
        r.management_port = num("management-server-port").map_or(0, |v| v as i32);
        r.management_secret = raw("management-server-secret", "");
        r.management_tls = flag("management-server-tls-enabled", true);
        r.management_keystore = raw("management-server-tls-keystore", "");
        r.management_keystore_password = raw("management-server-tls-keystore-password", "");
        r.management_allowed_origins = raw("management-server-allowed-origins", "");
        if let Some(v) = num("chat-spam-threshold-seconds") {
            self.chat_spam_threshold_seconds = v.clamp(0, 86400) as u32;
        }
        if let Some(v) = num("command-spam-threshold-seconds") {
            self.command_spam_threshold_seconds = v.clamp(0, 86400) as u32;
        }
        if let Some(v) = num("player-idle-timeout") {
            self.player_idle_timeout = v.clamp(0, i32::MAX as i64) as i32;
        }
        if let Some(v) = p.get("level-name").map(str::trim).filter(|v| !v.is_empty()) {
            self.level_name = v.to_owned();
        }
        if let Some(v) = p.get("region-file-compression") {
            self.region_compression = v.trim().to_owned();
        }
        if let Some(v) = p.get("level-type") {
            self.level_type = v.trim().to_lowercase();
        }
        self.generate_structures = flag("generate-structures", true);
        if let Some(v) = p.get("generator-settings") {
            // Vanilla writes an empty object for the default layers.
            let v = v.trim();
            self.generator_settings = if v == "{}" {
                String::new()
            } else {
                v.to_owned()
            };
        }
    }
}

/// Game mode name of a server.properties value.
fn game_mode_name(v: &str) -> &str {
    const NAMES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
    match v.parse::<i32>() {
        // Unknown ids fall back to survival.
        Ok(id) => usize::try_from(id)
            .ok()
            .and_then(|i| NAMES.get(i))
            .copied()
            .unwrap_or("survival"),
        Err(_) => v,
    }
}

/// Difficulty name of a server.properties value.
fn difficulty_name(v: &str) -> &str {
    const NAMES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
    match v.parse::<i32>() {
        // Ids wrap around.
        Ok(id) => NAMES[id.rem_euclid(4) as usize],
        Err(_) => v,
    }
}

/// The server resource pack.
pub(crate) fn server_pack(
    id: &str,
    url: &str,
    sha1: &str,
    required: bool,
    prompt: &str,
) -> Option<magnetite_net::ServerPack> {
    if url.is_empty() {
        return None;
    }
    if sha1.is_empty() {
        tracing::warn!(
            "You specified a resource pack without providing a sha1 hash. Pack will be updated on the client only if you change the name of the pack."
        );
    } else if sha1.len() != 40 || !sha1.chars().all(|c| c.is_ascii_hexdigit()) {
        tracing::warn!("Invalid sha1 for resource-pack-sha1");
    }
    let prompt = if prompt.is_empty() {
        None
    } else {
        match serde_json::from_str::<serde_json::Value>(prompt) {
            Ok(v) => Some(magnetite_text::Component::from_json(&v)),
            Err(_) => {
                tracing::warn!("Failed to parse resource pack prompt '{prompt}'");
                None
            }
        }
    };
    let id = if id.is_empty() {
        let id = magnetite_net::name_uuid(url.as_bytes());
        tracing::warn!("resource-pack-id missing, using default of {id}");
        id
    } else {
        match uuid::Uuid::parse_str(id) {
            Ok(id) => id,
            Err(_) => {
                tracing::warn!("Failed to parse '{id}' into UUID");
                return None;
            }
        }
    };
    Some(magnetite_net::ServerPack {
        id,
        url: url.to_owned(),
        hash: sha1.to_owned(),
        required,
        prompt,
    })
}

/// The listen address after command line overrides. An address with no port keeps the config.
fn override_bind(current: &str, bind: Option<&str>, port: Option<&str>) -> String {
    use std::net::{IpAddr, SocketAddr};
    // Host and port as text.
    let (mut host, mut p) = match current.parse::<SocketAddr>() {
        Ok(a) => (a.ip().to_string(), a.port().to_string()),
        Err(_) => current.rsplit_once(':').map_or_else(
            || (current.to_owned(), "25565".to_owned()),
            |(h, p)| (h.to_owned(), p.to_owned()),
        ),
    };
    if let Some(b) = bind {
        match b.parse::<SocketAddr>() {
            Ok(a) => (host, p) = (a.ip().to_string(), a.port().to_string()),
            Err(_) => host = b.trim_start_matches('[').trim_end_matches(']').to_owned(),
        }
    }
    if let Some(np) = port {
        p = np.to_owned();
    }
    match (host.parse::<IpAddr>(), p.parse::<u16>()) {
        (Ok(ip), Ok(port)) => SocketAddr::new(ip, port).to_string(),
        _ => format!("{host}:{p}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses() {
        let c: Config = toml::from_str(TEMPLATE).unwrap();
        assert!(c.plugins);
        assert!(c.commands.ping);
        assert_eq!(c.adapters_dir, "adapters");
        assert_eq!(c.adapters_path(), PathBuf::from("adapters"));
        let moved: Config = toml::from_str("plugins_dir = \"srv/plugins\"\n").unwrap();
        assert_eq!(moved.adapters_path(), Path::new("srv").join("adapters"));
        let off: Config = toml::from_str(
            "[commands]
ping = false
",
        )
        .unwrap();
        assert!(!off.commands.ping);
    }

    #[test]
    fn the_worlds_table_turns_vanilla_worlds_off() {
        let of = |text: &str| {
            let w = toml::from_str::<Config>(text).unwrap().worlds;
            (w.nether, w.end)
        };
        assert_eq!(of(""), (true, true));
        assert_eq!(of(TEMPLATE), (true, true));
        assert_eq!(of("[worlds]\nnether = false\n"), (false, true));
        assert_eq!(of("[worlds]\nend = false\n"), (true, false));
    }

    #[test]
    fn the_connections_table_sets_the_limits() {
        let of = |text: &str| {
            let c = toml::from_str::<Config>(text).unwrap().connections;
            let l = c.limits(None);
            let pause = l.login_pause.as_millis();
            (l.waiting, l.waiting_per_address, pause)
        };
        assert_eq!(of(""), (1024, 32, 4000));
        assert_eq!(of(TEMPLATE), (1024, 32, 4000));
        assert_eq!(
            of(
                "[connections]\nmax_waiting = 0\nmax_waiting_per_address = 1000\nthrottle_ms = -1\n"
            ),
            (0, 1000, 0)
        );
    }

    #[test]
    fn bukkit_yml_sets_the_login_throttle() {
        let of = |text: &str| yaml_number(text, "settings", "connection-throttle");
        let usual = "# Notes\nsettings:\n  allow-end: true\n  connection-throttle: 2500\n";
        assert_eq!(of(usual), Some(2500));
        assert_eq!(
            of("settings:\r\n    'connection-throttle' : -1 # off\r\n"),
            Some(-1)
        );
        assert_eq!(
            of("other:\n  connection-throttle: 5\nsettings:\n  a: 1\n"),
            None
        );
        assert_eq!(of("settings:\n  a:\n    connection-throttle: 5\n"), None);
        assert_eq!(of("settings:\n  connection-throttle: soon\n"), None);

        let dir = std::env::temp_dir().join(format!("magnetite-throttle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let args = Args {
            config: dir.join("magnetite.toml"),
            port: None,
            bind: None,
        };
        let throttle = || Config::load_all(&args).unwrap().connections.throttle();
        assert_eq!(throttle(), 4000);
        std::fs::write(dir.join("bukkit.yml"), usual).unwrap();
        assert_eq!(throttle(), 2500);
        std::fs::write(&args.config, "[connections]\nthrottle_ms = 100\n").unwrap();
        assert_eq!(throttle(), 100);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_written_file_holds_the_usual_values() {
        let read = |text: &str| format!("{:?}", toml::from_str::<Config>(text).unwrap());
        assert_eq!(read(TEMPLATE), read(""));
    }

    #[test]
    fn saving_table_turns_off_player_files() {
        let off = |text: &str| toml::from_str::<Config>(text).unwrap().saving.off();
        assert!(off("").is_empty() && off(TEMPLATE).is_empty());
        assert_eq!(off("[saving]\nadvancements = false\n"), ["advancements"]);
        let all = "[saving]\nplayer_data = false\nadvancements = false\nstats = false\n";
        assert_eq!(off(all), ["player data", "advancements", "stats"]);
    }

    #[test]
    fn loot_table_sets_the_refill_rules() {
        let of = |text: &str| toml::from_str::<Config>(text).unwrap().loot.rules();
        let usual = of("").unwrap();
        assert_eq!(usual, magnetite_entity::loot_refill::Rules::default());
        let written: Config = toml::from_str(TEMPLATE).unwrap();
        assert_eq!(written.loot.rules().unwrap(), usual);
        let mine = of("[loot]
auto_replenish = true
refresh_min = \"90s\"
refresh_max = \"1m\"
max_refills = 3
restrict_player_reloot_time = \"2h\"
")
        .unwrap();
        assert!(mine.refill);
        assert_eq!((mine.shortest, mine.longest, mine.most), (90, 90, Some(3)));
        assert_eq!(mine.again_after, Some(7_200_000));
        assert!(of("[loot]\nrefresh_min = \"soon\"\n").is_err());
        assert!(of("[loot]\nrefresh_min = \"-1h\"\n").is_err());
    }

    #[test]
    fn bind_and_port_overrides_combine() {
        let o = override_bind;
        assert_eq!(
            o("0.0.0.0:25565", Some("127.0.0.1"), Some("25599")),
            "127.0.0.1:25599"
        );
        assert_eq!(
            o("0.0.0.0:25570", Some("127.0.0.1"), None),
            "127.0.0.1:25570"
        );
        assert_eq!(
            o("0.0.0.0:25570", Some("10.0.0.2:30000"), None),
            "10.0.0.2:30000"
        );
        assert_eq!(o("127.0.0.1:25570", None, Some("25599")), "127.0.0.1:25599");
        assert_eq!(o("0.0.0.0:25565", Some("::1"), None), "[::1]:25565");
        assert_eq!(
            o("0.0.0.0:25565", Some("[::1]"), Some("25599")),
            "[::1]:25599"
        );
    }

    #[test]
    fn properties_override() {
        let mut c = Config::default();
        c.apply_properties(&Properties::parse(
            "server-port=25570\nserver-ip=\nmotd=Hi\nmax-players=50\nonline-mode=false\n",
        ));
        assert_eq!(c.bind, "0.0.0.0:25570");
        assert_eq!(
            (c.motd.as_str(), c.max_players, c.online_mode),
            ("Hi", 50, false)
        );
    }

    #[test]
    fn proxy_table_and_keys() {
        let c: Config = toml::from_str(TEMPLATE).unwrap();
        assert_eq!(c.proxy.mode, magnetite_net::ProxyMode::None);
        let c: Config = toml::from_str(
            "[proxy]
mode = \"velocity\"
secret = \"s\"
",
        )
        .unwrap();
        let p = c.proxy.resolve(Path::new(".")).unwrap();
        assert_eq!(p.secret, b"s");
        assert!(p.trusts("127.0.0.1".parse().unwrap()));
        assert!(!p.trusts("192.0.2.1".parse().unwrap()));
        let c: Config = toml::from_str(
            "[proxy]
haproxy = true
haproxy_trusted = [\"10.0.0.0/8\"]
",
        )
        .unwrap();
        let p = c.proxy.resolve(Path::new(".")).unwrap();
        assert!(p.trusts("10.1.2.3".parse().unwrap()));
        assert!(!p.trusts("127.0.0.1".parse().unwrap()));
        let bad: Config = toml::from_str(
            "[proxy]
haproxy_trusted = [\"10.0.0.0/40\"]
",
        )
        .unwrap();
        assert!(bad.proxy.resolve(Path::new(".")).is_err());
        let none: Config = toml::from_str(
            "[proxy]
mode = \"velocity\"
",
        )
        .unwrap();
        assert!(none.proxy.resolve(Path::new(".")).is_err());
        let mut c = Config::default();
        c.apply_properties(&Properties::parse(
            "rate-limit=50
enable-status=false
player-idle-timeout=5
enforce-secure-profile=false
",
        ));
        assert_eq!(
            (c.rate_limit, c.enable_status, c.player_idle_timeout),
            (50, false, 5)
        );
        assert!(!c.enforce_secure_profile);
    }

    #[test]
    fn vanilla_keys_and_defaults() {
        let mut c = Config::default();
        let text = [
            "gamemode=1",
            "difficulty=6",
            "white-list=TRUE",
            "allow-flight=yes",
            "accept-transfers=true",
            "enforce-whitelist=true",
            "force-gamemode=true",
            "entity-broadcast-range-percentage=5000",
            "max-world-size=0",
            "pause-when-empty-seconds=30",
            "max-tick-time=-1",
            "function-permission-level=9",
            "op-permission-level=0",
            "log-ips=false",
            "broadcast-rcon-to-ops=false",
            "initial-disabled-packs=file/a, file/b",
            "level-type=MINECRAFT:FLAT",
            "generator-settings={}",
            "enable-rcon=true",
            "rcon.port=25580",
            "rcon.password=pw",
            "management-server-tls-enabled=false",
            "server-ip=10.0.0.2",
        ]
        .join("\n");
        c.apply_properties(&Properties::parse(&text));
        assert_eq!(c.game_mode, "creative");
        assert_eq!(c.difficulty, "normal");
        assert!(c.white_list && !c.allow_flight && c.accept_transfers);
        assert!(c.enforce_whitelist && c.force_gamemode && !c.log_ips && !c.broadcast_rcon_to_ops);
        assert_eq!(c.entity_broadcast_range_percentage, 1000);
        assert_eq!(c.max_world_size, 1);
        assert_eq!(c.pause_when_empty_seconds, 30);
        assert_eq!(c.max_tick_time, -1);
        assert_eq!((c.function_permission_level, c.op_permission_level), (4, 0));
        assert_eq!(c.initial_disabled_packs, vec!["file/a", "file/b"]);
        assert_eq!(c.level_type, "minecraft:flat");
        assert_eq!(c.generator_settings, "");
        assert!(c.remote.enable_rcon && !c.remote.management_tls);
        assert_eq!(
            (c.remote.rcon_port, c.remote.rcon_password.as_str()),
            (25580, "pw")
        );
        assert_eq!(c.remote.server_ip, "10.0.0.2");
        // The vanilla key wins over the old one.
        let mut c = Config::default();
        c.apply_properties(&Properties::parse(
            "accept-transfers=true\naccepts-transfers=false\n",
        ));
        assert!(!c.accept_transfers);
        let mut c = Config::default();
        c.apply_properties(&Properties::parse(""));
        assert!(c.white_list && !c.allow_flight && c.sync_chunk_writes);
        assert_eq!(c.pause_when_empty_seconds, 60);
        assert_eq!(c.initial_enabled_packs, vec!["vanilla"]);
    }

    #[test]
    fn resource_pack_like_vanilla() {
        let url = "https://example.com/pack.zip";
        let p = server_pack("", url, "", true, r#"{"text":"Please"}"#).unwrap();
        assert_eq!(p.id, magnetite_net::name_uuid(url.as_bytes()));
        assert_eq!(p.id.get_version_num(), 3);
        assert!(p.required);
        assert_eq!(p.prompt.unwrap().plain_text(), "Please");
        assert!(server_pack("", "", "", true, "").is_none());
        assert!(server_pack("not-a-uuid", url, "", false, "").is_none());
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let p = server_pack(id, url, &"a".repeat(40), false, "{bad").unwrap();
        assert_eq!(p.id.to_string(), id);
        assert!(p.prompt.is_none());
    }

    #[test]
    fn panel_style_args() {
        let a = Args::parse(["--port", "25601", "nogui", "-Xmx1G"].map(String::from));
        assert_eq!(a.port.as_deref(), Some("25601"));
        assert_eq!(a.config, PathBuf::from("magnetite.toml"));
    }
}
