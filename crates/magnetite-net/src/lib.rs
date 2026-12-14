mod address;
mod auth;
mod burst;
pub mod chat;
pub mod configure;
mod conn;
pub mod fetch;
mod late;
mod legacy;
pub mod ping;
mod pipe;
/// Account lookups by name at the Mojang profile service.
pub mod profiles;
mod proxy;
mod session;
mod shared;
pub mod websocket;

pub use address::parse_ids as parse_connection_ids;
pub use auth::{KeyExchange, SessionKeys, name_uuid, offline_uuid};
pub use burst::Burst;
pub use conn::{Reader, Writer, split};
pub use late::HookError;
pub use pipe::{PipeEvent, Pipelines, emit as emit_frames, routed_batches};
pub use proxy::{Cidr, ForwardedKey, ProxyConfig, ProxyHeader, ProxyMode, hmac_sha256};
pub use session::{raw_chat_type_id, registry_generation, registry_payloads};

use crossbeam::queue::SegQueue;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::ServerLinkEntry;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::ChatFilterMask;
use magnetite_protocol::packets::play::{self, DisconnectPlay};
use magnetite_protocol::types::GameProfile;
use magnetite_text::Component;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU8, AtomicU32, Ordering};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Network settings.
#[derive(Debug, Clone)]
pub struct NetConfig {
    /// Listen address.
    pub bind: SocketAddr,
    /// Authenticate players with Mojang.
    pub online_mode: bool,
    /// Compression threshold, none disables compression.
    pub compression_threshold: Option<usize>,
    /// Server list message.
    pub motd: Component,
    /// Max players shown in the server list.
    pub max_players: usize,
    /// Optional rules shown before joining.
    pub code_of_conduct: Option<String>,
    /// Server list message as typed, with legacy color codes.
    pub motd_raw: String,
    /// Proxy forwarding and PROXY protocol settings.
    pub proxy: ProxyConfig,
    /// Packets per second that get a player kicked, zero disables it.
    pub rate_limit: u32,
    /// Send the player address to the session server.
    pub prevent_proxy: bool,
    /// Answer server list pings.
    pub enable_status: bool,
    /// Leave the player sample out of the server list.
    pub hide_online_players: bool,
    /// Report that chat must be signed.
    pub enforce_secure_profile: bool,
    /// Accept players sent by a transfer packet.
    pub accept_transfers: bool,
    /// Server icon as a data URI.
    pub icon: Option<String>,
    /// How to reach the server owner, shown in the server list, empty for none.
    pub status_contact: String,
    /// Answer the server list pings of clients older than 1.7.
    pub legacy_status: bool,
    /// Connection ids a client must put in its address, empty lets every client in.
    pub allowed_connection_ids: Vec<String>,
    /// Seconds of chat that kick a player who sends ten messages in them, zero disables it.
    pub chat_spam_seconds: u32,
    /// The same for commands.
    pub command_spam_seconds: u32,
}

/// Reads a 64 by 64 png as a server list icon data URI.
pub fn load_icon(path: &std::path::Path) -> Option<String> {
    use base64::Engine;
    let bytes = std::fs::read(path).ok()?;
    let ok = bytes.len() > 24
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && bytes[12..16] == *b"IHDR"
        && u32::from_be_bytes(bytes[16..20].try_into().ok()?) == 64
        && u32::from_be_bytes(bytes[20..24].try_into().ok()?) == 64;
    if !ok {
        tracing::error!("Couldn't load server icon, it must be a 64 by 64 png");
        return None;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:image/png;base64,{b64}"))
}

/// A resource pack offered to every player, from the resource-pack keys of server.properties.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerPack {
    /// Pack id.
    pub id: Uuid,
    /// Download url.
    pub url: String,
    /// Sha1 in hex, may be empty.
    pub hash: String,
    /// Players who decline it are kicked.
    pub required: bool,
    /// Text shown in the prompt.
    pub prompt: Option<Component>,
}

/// Settings the game may change while the server runs.
pub struct Live {
    motd: parking_lot::RwLock<(Component, String)>,
    /// Max players shown in the server list.
    pub max_players: std::sync::atomic::AtomicUsize,
    /// Answer server list pings.
    pub enable_status: AtomicBool,
    /// Leave the player sample out of the server list.
    pub hide_online_players: AtomicBool,
    /// Accept players sent by a transfer packet.
    pub accept_transfers: AtomicBool,
    /// Write player addresses to the log.
    pub log_ips: AtomicBool,
    links: parking_lot::RwLock<Vec<ServerLinkEntry>>,
    pack: parking_lot::RwLock<Option<ServerPack>>,
    conduct: parking_lot::RwLock<std::collections::HashMap<String, String>>,
}

impl Live {
    fn new(config: &NetConfig) -> Self {
        let mut conduct = std::collections::HashMap::new();
        if let Some(text) = &config.code_of_conduct {
            conduct.insert("en_us".to_owned(), text.clone());
        }
        Self {
            motd: parking_lot::RwLock::new((config.motd.clone(), config.motd_raw.clone())),
            max_players: std::sync::atomic::AtomicUsize::new(config.max_players),
            enable_status: AtomicBool::new(config.enable_status),
            hide_online_players: AtomicBool::new(config.hide_online_players),
            accept_transfers: AtomicBool::new(config.accept_transfers),
            log_ips: AtomicBool::new(true),
            links: Default::default(),
            pack: Default::default(),
            conduct: parking_lot::RwLock::new(conduct),
        }
    }

    /// Server list message, parsed and as typed with legacy codes.
    pub fn motd(&self) -> (Component, String) {
        self.motd.read().clone()
    }

    /// Sets the server list message from text with legacy codes.
    pub fn set_motd(&self, raw: &str) {
        *self.motd.write() = (Component::from_legacy(raw), raw.to_owned());
    }

    pub fn max_players(&self) -> usize {
        self.max_players.load(Ordering::Relaxed)
    }

    /// Links shown in the pause menu, sent during configuration.
    pub fn links(&self) -> Vec<ServerLinkEntry> {
        self.links.read().clone()
    }

    /// Replaces the server links.
    pub fn set_links(&self, links: Vec<ServerLinkEntry>) {
        *self.links.write() = links;
    }

    /// The resource pack of server.properties.
    pub fn pack(&self) -> Option<ServerPack> {
        self.pack.read().clone()
    }

    /// Sets the resource pack.
    pub fn set_pack(&self, pack: Option<ServerPack>) {
        *self.pack.write() = pack;
    }

    /// Whether players who decline the server pack are kicked.
    pub fn pack_required(&self) -> bool {
        self.pack.read().as_ref().is_some_and(|p| p.required)
    }

    /// Replaces the codes of conduct by lowercase language.
    pub fn set_codes_of_conduct(&self, texts: std::collections::HashMap<String, String>) {
        *self.conduct.write() = texts;
    }

    /// The code of conduct for a language, then en_us, then any.
    pub fn code_of_conduct(&self, language: &str) -> Option<String> {
        let map = self.conduct.read();
        map.get(&language.to_lowercase())
            .or_else(|| map.get("en_us"))
            .or_else(|| {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                keys.first().and_then(|k| map.get(*k))
            })
            .cloned()
    }

    /// An address for the log, or IP hidden when log-ips is off.
    pub fn loggable(&self, addr: SocketAddr) -> String {
        if self.log_ips.load(Ordering::Relaxed) {
            format!("/{addr}")
        } else {
            "IP hidden".to_owned()
        }
    }
}

/// Live server info for the server list.
pub trait StatusSource: Send + Sync {
    /// Online player count.
    fn online(&self) -> usize;
}

/// What the game lends the network layer for chat checks.
pub trait ChatHooks: Send + Sync {
    /// Name and text of the arguments of a command line that vanilla signs.
    fn signable_arguments(&self, _command: &str) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Operators are not kicked for spam.
    fn is_op(&self, _id: &Uuid) -> bool {
        false
    }

    /// Server side text filter, passes everything by default. It runs on the tick thread.
    fn filter_text(&self, _player: &GameProfile, _text: &str) -> ChatFilterMask {
        ChatFilterMask::PassThrough
    }
}

/// What a packet tap decided about a packet.
pub enum TapVerdict {
    /// Let the packet through.
    Pass,
    /// Drop the packet.
    Cancel,
    /// Use these bytes, packet id first, instead.
    Replace(Vec<u8>),
}

/// Sees play packets of every connection, for plugin packet listeners.
pub trait PacketTap: Send + Sync {
    /// True when anything may want packets of this direction, a cheap check.
    fn active(&self, outbound: bool) -> bool;

    /// True when a listener wants this packet id.
    fn wants(&self, outbound: bool, id: i32) -> bool;

    /// A packet from the client, runs on the connection task.
    fn inbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict;

    /// A packet to the client, runs on the thread that sends it.
    fn outbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict;
}

/// Decides whether a player may join, after authentication. Runs on a blocking worker.
pub trait LoginGate: Send + Sync {
    /// The disconnect reason when the player may not join.
    fn check(&self, profile: &GameProfile, addr: SocketAddr) -> Option<Component>;
}

/// Message from the game to a connection writer.
pub enum Out {
    /// Packet id and body.
    Packet(Arc<Vec<u8>>),
    /// Packets sent in this order, each id and body.
    Batch(Arc<[Arc<Vec<u8>>]>),
    /// Packets one tick gathered for this connection, in order.
    Burst(Burst),
    /// Send and close.
    Close(Arc<Vec<u8>>),
}

/// Shared handle between a connection and the game.
pub struct Link {
    /// Player profile.
    pub profile: GameProfile,
    /// Packets from the client waiting for the game.
    pub inbound: SegQueue<play::Inbound>,
    out: mpsc::UnboundedSender<Out>,
    closed: AtomicBool,
    /// Last keep alive id the client answered.
    pub keepalive_ack: AtomicI64,
    /// Smoothed round trip time in milliseconds, from keep alive answers.
    pub latency: AtomicI32,
    /// Chunks per tick the client asked for.
    pub chunk_rate: AtomicU32,
    /// Remote address.
    pub addr: SocketAddr,
    /// Proxy address of a PROXY protocol header, none without one.
    pub haproxy_address: Option<SocketAddr>,
    /// Host and port the client typed.
    pub virtual_host: String,
    /// Client brand from the minecraft brand channel.
    pub brand: parking_lot::Mutex<String>,
    /// Signed chat state of this connection.
    pub chat: parking_lot::Mutex<chat::ChatState>,
    /// Whether the player allows being listed in the server list sample.
    pub allows_listing: AtomicBool,
    /// Chat visibility from the client settings, 2 hides chat.
    pub chat_visibility: AtomicI32,
    /// Whether the client asked for text filtering.
    pub text_filtering: AtomicBool,
    /// View distance from the client settings.
    pub client_view: AtomicI32,
    /// Set once the game sent this player the chat sessions of the others.
    pub chat_synced: AtomicBool,
    /// Why the connection ended, see the QUIT constants.
    pub quit_reason: AtomicU8,
    /// Entity id of the player, set by the game, or minus one.
    pub entity_id: AtomicI32,
    /// The player came with a transfer packet from another server.
    pub transferred: bool,
    /// Cookie keys the server asked for that the client has not answered yet.
    pub cookie_wait: parking_lot::Mutex<Vec<String>>,
    /// Answers to those requests, the key and the payload when the client had one.
    pub cookies: parking_lot::Mutex<Vec<(String, Option<Vec<u8>>)>>,
    /// Set by the game while the credits show, which pauses the idle kick.
    pub won_game: AtomicBool,
    tap: Option<Arc<dyn PacketTap>>,
    late: late::LateState,
}

impl Link {
    /// A link without a connection, for in process tests. Its packets go to the receiver.
    pub fn detached(
        profile: GameProfile,
        addr: SocketAddr,
    ) -> (Arc<Link>, mpsc::UnboundedReceiver<Out>) {
        Self::detached_piped(profile, addr, 0)
    }

    /// A detached link that reports a plugin pipeline id, for tests of hooked connections.
    pub fn detached_piped(
        profile: GameProfile,
        addr: SocketAddr,
        pipe: u64,
    ) -> (Arc<Link>, mpsc::UnboundedReceiver<Out>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let chat = chat::ChatState::new(profile.id);
        let link = Arc::new(Link {
            profile,
            inbound: Default::default(),
            out: tx,
            closed: AtomicBool::new(false),
            keepalive_ack: AtomicI64::new(0),
            latency: AtomicI32::new(0),
            chunk_rate: AtomicU32::new(9.0f32.to_bits()),
            addr,
            haproxy_address: None,
            virtual_host: String::new(),
            brand: parking_lot::Mutex::new("vanilla".into()),
            chat: parking_lot::Mutex::new(chat),
            allows_listing: AtomicBool::new(true),
            chat_visibility: AtomicI32::new(0),
            text_filtering: AtomicBool::new(false),
            client_view: AtomicI32::new(32),
            chat_synced: AtomicBool::new(false),
            quit_reason: AtomicU8::new(0),
            entity_id: AtomicI32::new(-1),
            transferred: false,
            cookie_wait: Default::default(),
            cookies: Default::default(),
            won_game: AtomicBool::new(false),
            tap: None,
            late: late::LateState::new(pipe, false),
        });
        (link, rx)
    }

    /// A detached link a plugin can hook after joining, so its packets then pass the pipeline.
    pub fn detached_hookable(
        profile: GameProfile,
        addr: SocketAddr,
    ) -> (Arc<Link>, mpsc::UnboundedReceiver<Out>) {
        let (link, rx) = Self::detached(profile, addr);
        let (inner_tx, inner_rx) = mpsc::unbounded_channel();
        let (outer_tx, outer_rx) = mpsc::unbounded_channel();
        let link = Arc::new(Link {
            out: inner_tx,
            late: late::LateState::new(0, true),
            ..Arc::into_inner(link).expect("a fresh link")
        });
        drop(rx);
        late::pump(Arc::downgrade(&link), inner_rx, outer_tx);
        (link, outer_rx)
    }

    /// Asks the client for a cookie. Its answer lands in cookies instead of being a kick.
    pub fn request_cookie(&self, key: &str) {
        self.cookie_wait.lock().push(key.to_owned());
        self.send(&magnetite_protocol::packets::play::CookieRequestPlay {
            key: key.to_owned(),
        });
    }

    /// Sends a typed packet.
    pub fn send<P: Packet>(&self, p: &P) {
        self.send_raw(Arc::new(p.to_bytes()));
    }

    /// Plugin pipeline id of a hooked connection, zero when no plugin hooked it.
    pub fn pipe_id(&self) -> u64 {
        self.late.pipe()
    }

    /// The pipeline id of the passive channel of this connection, the hooked id once hooked.
    pub fn reserve_pipe(&self) -> u64 {
        self.late.reserve()
    }

    /// The id reserved for the passive channel of this connection, zero while none was asked for.
    pub fn passive_pipe(&self) -> u64 {
        self.late.reserved()
    }

    /// Starts routing the frames of this connection through a plugin pipeline and returns its id.
    pub fn hook(&self, pipes: &Arc<dyn Pipelines>) -> Result<u64, HookError> {
        self.late.hook(pipes, self.is_closed())
    }

    /// The compression threshold and whether the connection is encrypted.
    pub fn codec(&self) -> (Option<usize>, bool) {
        self.late.codec()
    }

    /// View distance the client asked for.
    pub fn view_distance(&self) -> i32 {
        self.client_view.load(Ordering::Relaxed)
    }

    /// Entity id of the player, or minus one before the game set it.
    pub fn entity_id(&self) -> i32 {
        self.entity_id.load(Ordering::Relaxed)
    }

    /// Sends pre-encoded packet bytes.
    pub fn send_raw(&self, bytes: Arc<Vec<u8>>) {
        let bytes = match &self.tap {
            Some(tap) if tap.active(true) => {
                let mut r = bytes.as_slice();
                match magnetite_protocol::read_varint(&mut r) {
                    Ok(id) if tap.wants(true, id) => match tap.outbound(self, id, r) {
                        TapVerdict::Pass => bytes,
                        TapVerdict::Cancel => return,
                        TapVerdict::Replace(b) => Arc::new(b),
                    },
                    _ => bytes,
                }
            }
            _ => bytes,
        };
        self.send_raw_now(bytes);
    }

    /// Sends shared packets in order as one message, one by one while a plugin taps them.
    pub fn send_batch(&self, batch: &Arc<[Arc<Vec<u8>>]>) {
        if self.tap.as_ref().is_some_and(|t| t.active(true)) {
            for p in batch.iter() {
                self.send_raw(p.clone());
            }
        } else if self.out.send(Out::Batch(batch.clone())).is_err() {
            self.closed.store(true, Ordering::Relaxed);
        }
    }

    /// Sends gathered packets in order as one message, one by one while a plugin taps them.
    pub fn send_burst(&self, burst: Burst) {
        if burst.is_empty() {
            return;
        }
        if self.tap.as_ref().is_some_and(|t| t.active(true)) {
            for p in burst.to_packets() {
                self.send_raw(p);
            }
        } else if self.out.send(Out::Burst(burst)).is_err() {
            self.closed.store(true, Ordering::Relaxed);
        }
    }

    fn send_raw_now(&self, bytes: Arc<Vec<u8>>) {
        if self.out.send(Out::Packet(bytes)).is_err() {
            self.closed.store(true, Ordering::Relaxed);
        }
    }

    /// Quit reason of a client that left on its own.
    pub const QUIT_DISCONNECTED: u8 = 0;
    /// Quit reason of a player the server kicked.
    pub const QUIT_KICKED: u8 = 1;
    /// Quit reason of a keep alive timeout.
    pub const QUIT_TIMED_OUT: u8 = 2;
    /// Quit reason of a protocol error.
    pub const QUIT_ERROR: u8 = 3;

    /// Why the connection ended.
    pub fn quit_reason(&self) -> u8 {
        self.quit_reason.load(Ordering::Relaxed)
    }

    /// Kicks the player.
    pub fn disconnect(&self, reason: Component) {
        let timed_out = reason.plain_text() == "Timed out";
        let kind = if timed_out {
            Self::QUIT_TIMED_OUT
        } else {
            Self::QUIT_KICKED
        };
        let _ = self
            .quit_reason
            .compare_exchange(0, kind, Ordering::Relaxed, Ordering::Relaxed);
        let bytes = Arc::new(DisconnectPlay { reason }.to_bytes());
        let _ = self.out.send(Out::Close(bytes));
        self.closed.store(true, Ordering::Relaxed);
    }

    /// True once the connection is gone.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    /// Chunks per tick the client asked for.
    pub fn chunk_rate(&self) -> f32 {
        f32::from_bits(self.chunk_rate.load(Ordering::Relaxed))
    }

    /// Player UUID.
    pub fn uuid(&self) -> Uuid {
        self.profile.id
    }
}

/// A player who finished configuration.
pub struct Join {
    /// Connection handle.
    pub link: Arc<Link>,
    /// Client settings.
    pub info: ClientInformation,
}

/// Shared state for all connections.
pub struct Net {
    /// Settings.
    pub config: NetConfig,
    /// Players ready to enter the game.
    pub joins: SegQueue<Join>,
    /// Seconds without activity before a player is kicked, zero disables it.
    pub idle_timeout_secs: AtomicI32,
    /// Players that accepted a chat session and have to be announced to everyone.
    pub chat_events: SegQueue<Arc<Link>>,
    /// Online players for the server list sample, kept by the game.
    pub listing: parking_lot::Mutex<Vec<Arc<Link>>>,
    /// Settings the game may change while running.
    pub live: Live,
    status: Arc<dyn StatusSource>,
    service_keys: std::sync::OnceLock<Vec<rsa::PublicKey>>,
    hooks: std::sync::OnceLock<Arc<dyn ChatHooks>>,
    // Whether logins run the key exchange and ask the session server.
    authenticate: bool,
    http: reqwest::Client,
    session_id: Uuid,
    gate: std::sync::OnceLock<Arc<dyn LoginGate>>,
    tap: std::sync::OnceLock<Arc<dyn PacketTap>>,
    pipes: std::sync::OnceLock<Arc<dyn Pipelines>>,
    ping: std::sync::OnceLock<Arc<dyn ping::PingHook>>,
    configure: std::sync::OnceLock<Arc<dyn configure::ConfigureHook>>,
    // Connections plugins act on before their players join.
    configuring:
        parking_lot::Mutex<std::collections::HashMap<i32, mpsc::UnboundedSender<configure::Order>>>,
}

impl Net {
    /// Builds network state.
    pub fn new(config: NetConfig, status: Arc<dyn StatusSource>) -> anyhow::Result<Arc<Self>> {
        let authenticate = config.online_mode && config.proxy.mode == ProxyMode::None;
        Ok(Arc::new(Self {
            live: Live::new(&config),
            config,
            joins: SegQueue::new(),
            idle_timeout_secs: AtomicI32::new(0),
            chat_events: SegQueue::new(),
            listing: parking_lot::Mutex::new(Vec::new()),
            service_keys: std::sync::OnceLock::new(),
            hooks: std::sync::OnceLock::new(),
            status,
            authenticate,
            http: reqwest::Client::builder().user_agent("magnetite").build()?,
            session_id: Uuid::new_v4(),
            gate: std::sync::OnceLock::new(),
            tap: std::sync::OnceLock::new(),
            pipes: std::sync::OnceLock::new(),
            ping: std::sync::OnceLock::new(),
            configure: std::sync::OnceLock::new(),
            configuring: parking_lot::Mutex::default(),
        }))
    }

    /// Installs the server list ping hook of plugins.
    pub fn set_ping_hook(&self, hook: Arc<dyn ping::PingHook>) {
        let _ = self.ping.set(hook);
    }

    /// The ping hook when a plugin listens to pings.
    pub(crate) fn ping_hook(&self) -> Option<&Arc<dyn ping::PingHook>> {
        self.ping.get().filter(|h| h.listening())
    }

    /// Installs plugin packet pipelines. New connections are offered to them from then on.
    pub fn set_pipelines(&self, pipes: Arc<dyn Pipelines>) {
        let _ = self.pipes.set(pipes);
    }

    /// The plugin packet pipelines, none before the bridge installed them.
    pub fn pipelines(&self) -> Option<&Arc<dyn Pipelines>> {
        self.pipes.get()
    }

    /// Installs the packet tap for plugin packet listeners.
    pub fn set_packet_tap(&self, tap: Arc<dyn PacketTap>) {
        let _ = self.tap.set(tap);
    }

    /// Installs the join check for bans, whitelist and full servers.
    pub fn set_gate(&self, gate: Arc<dyn LoginGate>) {
        let _ = self.gate.set(gate);
    }

    /// Installs the chat hooks.
    pub fn set_chat_hooks(&self, hooks: Arc<dyn ChatHooks>) {
        let _ = self.hooks.set(hooks);
    }

    /// Signable command arguments, see ChatHooks.
    pub fn signable_arguments(&self, command: &str) -> Vec<(String, String)> {
        self.hooks
            .get()
            .map_or_else(Vec::new, |h| h.signable_arguments(command))
    }

    /// Whether a player is an operator.
    pub fn is_op(&self, id: &Uuid) -> bool {
        self.hooks.get().is_some_and(|h| h.is_op(id))
    }

    /// Runs the text filter.
    pub fn filter_text(&self, player: &GameProfile, text: &str) -> ChatFilterMask {
        self.hooks
            .get()
            .map_or(ChatFilterMask::PassThrough, |h| h.filter_text(player, text))
    }

    /// Trusts these keys for checking player chat keys, which turns signed chat on.
    pub fn set_service_keys(&self, keys: Vec<rsa::PublicKey>) {
        let _ = self.service_keys.set(keys);
    }

    /// Trusts DER encoded keys, see set_service_keys.
    pub fn trust_service_keys_der(&self, ders: &[Vec<u8>]) -> anyhow::Result<()> {
        use rsa::pkcs8::DecodePublicKey;
        let keys = ders
            .iter()
            .map(|d| rsa::PublicKey::from_public_key_der(d))
            .collect::<Result<Vec<_>, _>>()?;
        self.set_service_keys(keys);
        Ok(())
    }

    /// Keys that sign player chat keys, once loaded.
    pub fn service_keys(&self) -> Option<&[rsa::PublicKey]> {
        self.service_keys.get().map(Vec::as_slice)
    }

    /// True when players without a chat key may not chat.
    pub fn enforce_secure_chat(&self) -> bool {
        self.config.enforce_secure_profile && self.service_keys.get().is_some()
    }

    /// Accepts connections forever.
    pub async fn listen(self: Arc<Self>, listener: TcpListener) -> std::io::Result<()> {
        // Behind an online proxy players keep their Mojang chat keys, so they are checked too.
        if self.config.online_mode && self.service_keys.get().is_none() {
            let net = self.clone();
            tokio::spawn(async move {
                match chat::fetch_service_keys(&net.http).await {
                    Ok(keys) => net.set_service_keys(keys),
                    Err(e) => {
                        tracing::warn!("Signed chat is off, services keys unavailable: {e:#}")
                    }
                }
            });
        }
        loop {
            let (stream, addr) = listener.accept().await?;
            let net = self.clone();
            tokio::spawn(async move {
                if let Err(e) = session::run(net, stream, addr).await {
                    tracing::debug!("{addr} closed: {e:#}");
                }
            });
        }
    }
}
