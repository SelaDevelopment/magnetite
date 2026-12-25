mod about;
mod address;
mod auth;
mod burst;
pub mod chat;
mod chunk_pace;
pub mod configure;
mod conn;
mod early;
pub mod fetch;
mod flight;
mod late;
mod legacy;
mod limits;
pub mod ping;
mod pipe;
/// Account lookups by name at the Mojang profile service.
pub mod profiles;
mod proxy;
mod session;
mod shared;
mod terms;
pub mod websocket;

pub use address::parse_ids as parse_connection_ids;
pub use auth::{KeyExchange, SessionKeys, name_uuid, offline_uuid};
pub use burst::Burst;
pub use chunk_pace::ChunkPace;
pub use conn::{Reader, Writer, split};
pub use early::Early;
pub use late::HookError;
pub use limits::{Entrance, Limits, Refused, Seat};
pub use pipe::{
    EMIT_HANDLED, PipeEvent, Pipelines, emit as emit_frames, frames as pipe_frames, routed_batches,
};
pub use proxy::{Cidr, ForwardedKey, ProxyConfig, ProxyHeader, ProxyMode, hmac_sha256};
pub use session::{raw_chat_type_id, registry_generation, registry_payloads};

use crossbeam::queue::SegQueue;
use magnetite_protocol::packets::ServerLinkEntry;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::ChatFilterMask;
use magnetite_protocol::packets::play::{self, DisconnectPlay, StartConfiguration};
use magnetite_protocol::types::GameProfile;
use magnetite_protocol::{Packet, State};
use magnetite_text::Component;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// Most bytes of packets that wait for the game.
const MAX_WAITING: usize = 1 << 20;
// Rest after a connection that could not be accepted.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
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
    /// Compression threshold.
    pub compression_threshold: Option<usize>,
    /// Server list message.
    pub motd: Component,
    /// Max players shown in the server list.
    pub max_players: usize,
    /// Optional rules shown before joining.
    pub code_of_conduct: Option<String>,
    /// Server list message as typed.
    pub motd_raw: String,
    /// Proxy forwarding and PROXY protocol settings.
    pub proxy: ProxyConfig,
    /// Packets per second that get a player kicked.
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
    /// How to reach the server owner.
    pub status_contact: String,
    /// Answer the server list pings of clients older than 1.7.
    pub legacy_status: bool,
    /// Connection ids a client must put in its address.
    pub allowed_connection_ids: Vec<String>,
    /// Seconds of chat that kick a player who sends ten messages in them.
    pub chat_spam_seconds: u32,
    /// The same for commands.
    pub command_spam_seconds: u32,
    /// Limits of connections whose player has not joined.
    pub limits: Limits,
}

// A listener or proxy for both address kinds may give IPv4 in its IPv6 form.
fn plain(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(addr.ip().to_canonical(), addr.port())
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

/// A resource pack offered to every player.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerPack {
    /// Pack id.
    pub id: Uuid,
    /// Download url.
    pub url: String,
    /// Sha1 in hex.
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
    channels: parking_lot::RwLock<Vec<u8>>,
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
            channels: Default::default(),
        }
    }

    /// Replaces the plugin channels the server hears.
    pub fn set_channels<'a>(&self, names: impl IntoIterator<Item = &'a str>) {
        let mut list = Vec::new();
        for name in names {
            list.extend_from_slice(name.as_bytes());
            list.push(0);
        }
        *self.channels.write() = list;
    }

    /// Payload that tells a client the plugin channels the server hears.
    pub fn channels(&self) -> Option<Vec<u8>> {
        Some(self.channels.read().clone()).filter(|c| !c.is_empty())
    }

    /// Server list message.
    pub fn motd(&self) -> (Component, String) {
        self.motd.read().clone()
    }

    /// Sets the server list message from text with legacy codes.
    pub fn set_motd(&self, raw: &str) {
        *self.motd.write() = (Component::from_legacy(raw), raw.to_owned());
    }

    /// Shows another server list message until the saved one changes.
    pub fn show_motd(&self, message: Component) {
        self.motd.write().0 = message;
    }

    pub fn max_players(&self) -> usize {
        self.max_players.load(Ordering::Relaxed)
    }

    /// Links shown in the pause menu.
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

    /// The code of conduct for a language.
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

    /// An address for the log.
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

    /// Server side text filter. It runs on the tick thread.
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
    /// Use these bytes.
    Replace(Vec<u8>),
}

/// Sees the packets of every connection.
pub trait PacketTap: Send + Sync {
    /// True when anything may want packets of this direction.
    fn active(&self, outbound: bool) -> bool;

    /// True when a listener wants this packet id.
    fn wants(&self, outbound: bool, id: i32) -> bool;

    /// A packet from the client.
    fn inbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict;

    /// A packet to the client.
    fn outbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict;

    /// True when a listener wants this packet of a state before the game.
    fn wants_early(&self, _state: State, _outbound: bool, _id: i32) -> bool {
        false
    }

    /// A packet of a connection that is not in the game.
    fn early(&self, _from: &Early, _outbound: bool, _id: i32, _body: &[u8]) -> TapVerdict {
        TapVerdict::Pass
    }
}

/// The account a client says it owns.
#[derive(Debug, Clone)]
pub struct Claim {
    /// Account name.
    pub name: String,
    /// What the client told the session server.
    pub digest: String,
    /// The address the session server has to know as well.
    pub ip: Option<IpAddr>,
}

/// What the session service of a plugin says about an account.
#[derive(Debug, Clone, PartialEq)]
pub enum Account {
    /// No plugin has a service of its own.
    Unasked,
    /// The client owns this account.
    Known(GameProfile),
    /// The client does not own the account.
    Refused,
    /// The service did not answer.
    Unreachable,
}

/// Decides whether a player may join. Runs on a blocking worker.
pub trait LoginGate: Send + Sync {
    /// Asks the session service of a plugin for the account of a client.
    fn account(&self, _claim: &Claim) -> Account {
        Account::Unasked
    }

    /// Lets plugins see a login first. Returns the profile to join with or the reason of a refusal.
    fn login(&self, caller: &configure::Caller) -> Result<GameProfile, Box<Component>>;

    /// Checks a login. Returns the reason of a refusal.
    fn admit(&self, caller: &configure::Caller) -> Option<Component>;

    /// Checks a configured connection once more. Returns the reason of a refusal.
    fn enter(&self, connection: &configure::Configuring) -> Option<Component>;
}

/// Message from the game to a connection writer.
pub enum Out {
    /// Packet id and body.
    Packet(Arc<Vec<u8>>),
    /// A packet that no listener on the network threads sees.
    Unheard(Arc<Vec<u8>>),
    /// Packets sent in this order.
    Batch(Arc<[Arc<Vec<u8>>]>),
    /// Packets one tick gathered for this connection.
    Burst(Burst),
    /// Send and close.
    Close(Arc<Vec<u8>>),
    /// Send and leave the game while the connection stays open.
    Leave(Arc<Vec<u8>>),
    /// Everything from here on passes the pipeline a plugin hooked.
    Hooked,
}

/// Packets of one client that wait for the game.
#[derive(Default)]
pub struct Inbox {
    packets: SegQueue<(play::Inbound, usize)>,
    // Bytes of all waiting packets with their places in the queue.
    waiting: AtomicUsize,
}

impl Inbox {
    /// Adds a packet without a body.
    pub fn push(&self, packet: play::Inbound) {
        self.add(packet, 0);
    }

    // Adds a packet whose body has so many bytes.
    fn add(&self, packet: play::Inbound, body: usize) {
        let size = size_of::<(play::Inbound, usize)>() + body;
        self.waiting.fetch_add(size, Ordering::Relaxed);
        self.packets.push((packet, size));
    }

    /// Takes the oldest packet.
    pub fn pop(&self) -> Option<play::Inbound> {
        let (packet, size) = self.packets.pop()?;
        self.waiting.fetch_sub(size, Ordering::Relaxed);
        Some(packet)
    }

    // Whether the client sent more than the game keeps up with.
    fn is_full(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) > MAX_WAITING
    }
}

/// Shared handle between a connection and the game.
pub struct Link {
    /// Number of the connection.
    pub connection: i32,
    /// Player profile.
    pub profile: GameProfile,
    /// Packets from the client waiting for the game.
    pub inbound: Inbox,
    out: mpsc::UnboundedSender<Out>,
    closed: AtomicBool,
    // The player goes back to configuration.
    leaving: AtomicBool,
    // Told once the game removed the player.
    left: tokio::sync::Notify,
    /// Last keep alive id the client answered.
    pub keepalive_ack: AtomicI64,
    /// Smoothed round trip time in milliseconds.
    pub latency: AtomicI32,
    /// How fast the client takes chunks.
    pub chunks: ChunkPace,
    /// Remote address.
    pub addr: SocketAddr,
    /// Proxy address of a PROXY protocol header.
    pub haproxy_address: Option<SocketAddr>,
    /// Host and port the client typed.
    pub virtual_host: String,
    /// Client brand from the minecraft brand channel.
    pub brand: parking_lot::Mutex<String>,
    /// Plugin channels the client listed before the join.
    pub channels: std::collections::BTreeSet<String>,
    /// Signed chat state of this connection.
    pub chat: parking_lot::Mutex<chat::ChatState>,
    /// Whether the player allows being listed in the server list sample.
    pub allows_listing: AtomicBool,
    /// Chat visibility from the client settings.
    pub chat_visibility: AtomicI32,
    /// Whether the client asked for text filtering.
    pub text_filtering: AtomicBool,
    /// View distance from the client settings.
    pub client_view: AtomicI32,
    /// Set once the game sent this player the chat sessions of the others.
    pub chat_synced: AtomicBool,
    /// Why the connection ended.
    pub quit_reason: AtomicU8,
    // Kicks that wait for plugins.
    kicks: Arc<Kicks>,
    // Every waiting kick of this player holds one more.
    asked: Arc<()>,
    /// Entity id of the player.
    pub entity_id: AtomicI32,
    /// When the player last did something.
    pub last_action: parking_lot::Mutex<Instant>,
    /// The player came with a transfer packet from another server.
    pub transferred: bool,
    /// Cookie keys the server asked for that the client has not answered yet.
    pub cookie_wait: parking_lot::Mutex<Vec<String>>,
    /// Answers to those requests.
    pub cookies: parking_lot::Mutex<Vec<(String, Option<Vec<u8>>)>>,
    /// Set by the game while the credits show.
    pub won_game: AtomicBool,
    tap: Option<Arc<dyn PacketTap>>,
    late: Arc<late::LateState>,
    // None when nothing reports what left.
    flight: Option<Arc<flight::Flight>>,
    answers: flight::Answers,
    // Set while the client does not know its world.
    holds: AtomicBool,
    // What waits for the login packet meanwhile.
    held: parking_lot::Mutex<Option<Vec<Out>>>,
}

impl Link {
    /// A link without a connection. Its packets go to the receiver.
    pub fn detached(
        profile: GameProfile,
        addr: SocketAddr,
    ) -> (Arc<Link>, mpsc::UnboundedReceiver<Out>) {
        Self::detached_piped(profile, addr, 0)
    }

    /// A detached link that shows plugins who logs in. A pipeline it hooks stays for the session.
    pub fn of_caller(caller: &configure::Caller) -> Arc<Link> {
        let (link, _) = Self::detached(caller.profile.clone(), caller.addr);
        Arc::new(Link {
            connection: caller.id,
            haproxy_address: caller.haproxy,
            virtual_host: caller.virtual_host.clone(),
            transferred: caller.transferred,
            late: caller.route.0.clone(),
            ..Arc::into_inner(link).expect("a fresh link")
        })
    }

    /// A detached link that reports a plugin pipeline id.
    pub fn detached_piped(
        profile: GameProfile,
        addr: SocketAddr,
        pipe: u64,
    ) -> (Arc<Link>, mpsc::UnboundedReceiver<Out>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let chat = chat::ChatState::new(profile.id);
        let link = Arc::new(Link {
            connection: 0,
            profile,
            inbound: Default::default(),
            out: tx,
            closed: AtomicBool::new(false),
            leaving: AtomicBool::new(false),
            left: Default::default(),
            keepalive_ack: AtomicI64::new(0),
            latency: AtomicI32::new(0),
            chunks: ChunkPace::unlimited(),
            addr,
            haproxy_address: None,
            virtual_host: String::new(),
            brand: parking_lot::Mutex::new("vanilla".into()),
            channels: Default::default(),
            chat: parking_lot::Mutex::new(chat),
            allows_listing: AtomicBool::new(true),
            chat_visibility: AtomicI32::new(0),
            text_filtering: AtomicBool::new(false),
            client_view: AtomicI32::new(32),
            chat_synced: AtomicBool::new(false),
            quit_reason: AtomicU8::new(0),
            kicks: Arc::default(),
            asked: Arc::default(),
            entity_id: AtomicI32::new(-1),
            last_action: parking_lot::Mutex::new(Instant::now()),
            transferred: false,
            cookie_wait: Default::default(),
            cookies: Default::default(),
            won_game: AtomicBool::new(false),
            tap: None,
            late: Arc::new(late::LateState::new(pipe, false)),
            flight: None,
            answers: Default::default(),
            holds: AtomicBool::new(false),
            held: Default::default(),
        });
        (link, rx)
    }

    /// A detached link a plugin can hook after joining.
    pub fn detached_hookable(
        profile: GameProfile,
        addr: SocketAddr,
    ) -> (Arc<Link>, mpsc::UnboundedReceiver<Out>) {
        let (link, rx) = Self::detached(profile, addr);
        let (inner_tx, inner_rx) = mpsc::unbounded_channel();
        let (outer_tx, outer_rx) = mpsc::unbounded_channel();
        let link = Arc::new(Link {
            out: inner_tx,
            late: Arc::default(),
            flight: Some(Arc::default()),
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

    /// Keeps every packet back until begin sends the login packet.
    pub fn hold(&self) {
        let mut held = self.held.lock();
        held.get_or_insert_default();
        self.holds.store(true, Ordering::Release);
    }

    /// Sends the login packet and what plugins sent before it.
    pub fn begin<P: Packet>(&self, login: &P) {
        let bytes = self.tapped(Arc::new(login.to_bytes()));
        let mut held = self.held.lock();
        let first = bytes.map(Out::Packet);
        for m in first.into_iter().chain(held.take().into_iter().flatten()) {
            self.post(m);
        }
        self.holds.store(false, Ordering::Release);
    }

    // Queues a message for the writer unless it has to wait for the login packet.
    fn pass(&self, m: Out) {
        if self.holds.load(Ordering::Acquire)
            && let Some(held) = self.held.lock().as_mut()
        {
            held.push(m);
            return;
        }
        self.post(m);
    }

    fn post(&self, m: Out) {
        if self.out.send(m).is_err() {
            self.closed.store(true, Ordering::Relaxed);
        }
    }

    /// Sends a typed packet.
    pub fn send<P: Packet>(&self, p: &P) {
        self.send_raw(Arc::new(p.to_bytes()));
    }

    // Sends a packet the client asked for. The reader rests while too many of them wait.
    fn answer<P: Packet>(&self, p: &P) {
        let Some(bytes) = self.tapped(Arc::new(p.to_bytes())) else {
            return;
        };
        let mut burst = Burst::new();
        burst.push_shared(&bytes);
        burst.ticket = Some(self.answers.board(bytes.len()));
        if self.out.send(Out::Burst(burst)).is_err() {
            self.closed.store(true, Ordering::Relaxed);
        }
    }

    /// Plugin pipeline id of a hooked connection.
    pub fn pipe_id(&self) -> u64 {
        self.late.pipe()
    }

    /// How long the oldest burst for the client has been on its way out.
    pub fn behind(&self) -> Duration {
        self.flight.as_ref().map_or(Duration::ZERO, |f| f.behind())
    }

    /// The pipeline id of the passive channel of this connection.
    pub fn reserve_pipe(&self) -> u64 {
        self.late.reserve()
    }

    /// The id reserved for the passive channel of this connection.
    pub fn passive_pipe(&self) -> u64 {
        self.late.reserved()
    }

    /// Starts routing the frames of this connection through a plugin pipeline and returns its id.
    pub fn hook(&self, pipes: &Arc<dyn Pipelines>) -> Result<u64, HookError> {
        let fresh = self.late.pipe() == 0;
        let id = self.late.hook(pipes, self.is_closed())?;
        if fresh {
            // What the server sent before leaves first.
            self.pass(Out::Hooked);
        }
        Ok(id)
    }

    /// The compression threshold and whether the connection is encrypted.
    pub fn codec(&self) -> (Option<usize>, bool) {
        self.late.codec()
    }

    /// View distance the client asked for.
    pub fn view_distance(&self) -> i32 {
        self.client_view.load(Ordering::Relaxed)
    }

    /// Entity id of the player.
    pub fn entity_id(&self) -> i32 {
        self.entity_id.load(Ordering::Relaxed)
    }

    /// Sends pre-encoded packet bytes.
    pub fn send_raw(&self, bytes: Arc<Vec<u8>>) {
        if let Some(bytes) = self.tapped(bytes) {
            self.send_raw_now(bytes);
        }
    }

    // What packet listeners make of a packet. None when one cancels it.
    fn tapped(&self, bytes: Arc<Vec<u8>>) -> Option<Arc<Vec<u8>>> {
        let Some(tap) = self.tap.as_ref().filter(|t| t.active(true)) else {
            return Some(bytes);
        };
        let mut r = bytes.as_slice();
        match magnetite_protocol::read_varint(&mut r) {
            Ok(id) if tap.wants(true, id) => match tap.outbound(self, id, r) {
                TapVerdict::Pass => Some(bytes),
                TapVerdict::Cancel => None,
                TapVerdict::Replace(b) => Some(Arc::new(b)),
            },
            _ => Some(bytes),
        }
    }

    /// Runs leave and sends the player back to configuration. False when the player already leaves.
    pub fn reconfigure(&self, leave: impl FnOnce()) -> bool {
        if self.is_closed() || self.leaving.load(Ordering::Acquire) {
            return false;
        }
        let Some(bytes) = self.tapped(Arc::new(StartConfiguration.to_bytes())) else {
            return false;
        };
        if self.leaving.swap(true, Ordering::AcqRel) {
            return false;
        }
        leave();
        let _ = self.out.send(Out::Leave(bytes));
        self.closed.store(true, Ordering::Relaxed);
        true
    }

    /// True once the player goes back to configuration.
    pub fn is_leaving(&self) -> bool {
        self.leaving.load(Ordering::Acquire)
    }

    /// Tells the connection that the game removed the player.
    pub fn let_go(&self) {
        self.left.notify_one();
    }

    /// Sends shared packets in order as one message.
    pub fn send_batch(&self, batch: &Arc<[Arc<Vec<u8>>]>) {
        if self.tap.as_ref().is_some_and(|t| t.active(true)) {
            for p in batch.iter() {
                self.send_raw(p.clone());
            }
        } else {
            self.pass(Out::Batch(batch.clone()));
        }
    }

    /// Sends gathered packets in order as one message.
    pub fn send_burst(&self, mut burst: Burst) {
        if burst.is_empty() {
            return;
        }
        burst.ticket = self.flight.as_ref().map(|f| f.board());
        if self.tap.as_ref().is_some_and(|t| t.active(true)) {
            for p in burst.to_packets() {
                self.send_raw(p);
            }
        } else {
            self.pass(Out::Burst(burst));
        }
    }

    /// Sends packet bytes past every packet listener.
    pub fn send_unheard(&self, bytes: Arc<Vec<u8>>) {
        self.pass(Out::Unheard(bytes));
    }

    fn send_raw_now(&self, bytes: Arc<Vec<u8>>) {
        self.pass(Out::Packet(bytes));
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

    /// Kicks the player once plugins agree. False while the game asks them.
    pub fn expel(&self, reason: Component, cause: &'static str) -> bool {
        let player = self.entity_id();
        if player >= 0 && self.kicks.heard.load(Ordering::Relaxed) {
            let kick = (player, reason, cause, self.asked.clone());
            self.kicks.waiting.push(kick);
            return false;
        }
        self.disconnect_for(reason, cause);
        true
    }

    // Whether nothing more is read for now.
    fn holds_reader(&self) -> bool {
        let full = self.inbound.is_full() || self.answers.is_full();
        !self.is_closed() && (full || Arc::strong_count(&self.asked) > 1)
    }

    /// Kicks the player.
    pub fn disconnect(&self, reason: Component) {
        self.disconnect_for(reason, "");
    }

    /// Kicks the player for a cause of the kick event.
    pub fn disconnect_for(&self, reason: Component, cause: &str) {
        let kind = if cause == "TIMEOUT" {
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

    /// Counts the player as active now.
    pub fn acted(&self) {
        *self.last_action.lock() = Instant::now();
    }

    /// How long the player did nothing.
    pub fn idle(&self) -> Duration {
        self.last_action.lock().elapsed()
    }

    /// True once the connection is gone.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    /// Player UUID.
    pub fn uuid(&self) -> Uuid {
        self.profile.id
    }
}

/// Kicks of network and view threads that plugins may stop.
#[derive(Default)]
pub struct Kicks {
    /// Whether plugins want to hear about kicks.
    pub heard: AtomicBool,
    /// Player entity ids with the reason, the cause and what keeps the connection from reading.
    pub waiting: SegQueue<(i32, Component, &'static str, Arc<()>)>,
}

/// A player who finished configuration.
pub struct Join {
    /// Connection handle.
    pub link: Arc<Link>,
    /// Client settings.
    pub info: ClientInformation,
    /// Where a plugin lets the player enter.
    pub place: Option<configure::Place>,
}

/// Shared state for all connections.
pub struct Net {
    /// Settings.
    pub config: NetConfig,
    /// Players ready to enter the game.
    pub joins: SegQueue<Join>,
    /// Connections that passed the login and ended before the join.
    pub lost: SegQueue<configure::Caller>,
    /// Seconds without activity before a player is kicked.
    pub idle_timeout_secs: AtomicI32,
    /// Players that accepted a chat session and have to be announced to everyone.
    pub chat_events: SegQueue<Arc<Link>>,
    /// Kicks the game asks plugins about.
    pub kicks: Arc<Kicks>,
    /// Online players for the server list sample.
    pub listing: parking_lot::Mutex<Vec<Arc<Link>>>,
    /// Settings the game may change while running.
    pub live: Live,
    entrance: Arc<Entrance>,
    status: Arc<dyn StatusSource>,
    service_keys: std::sync::OnceLock<Vec<rsa::PublicKey>>,
    hooks: std::sync::OnceLock<Arc<dyn ChatHooks>>,
    // Whether logins run the key exchange and ask the session server.
    authenticate: bool,
    http: reqwest::Client,
    session_id: Uuid,
    gate: std::sync::OnceLock<Arc<dyn LoginGate>>,
    tap: std::sync::OnceLock<Arc<dyn PacketTap>>,
    ears: std::sync::OnceLock<Arc<dyn PacketTap>>,
    pipes: std::sync::OnceLock<Arc<dyn Pipelines>>,
    ping: std::sync::OnceLock<Arc<dyn ping::PingHook>>,
    connections: std::sync::OnceLock<Arc<dyn configure::ConnectionHook>>,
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
            entrance: Entrance::new(config.limits.clone()),
            config,
            joins: SegQueue::new(),
            lost: SegQueue::new(),
            idle_timeout_secs: AtomicI32::new(0),
            chat_events: SegQueue::new(),
            kicks: Arc::default(),
            listing: parking_lot::Mutex::new(Vec::new()),
            service_keys: std::sync::OnceLock::new(),
            hooks: std::sync::OnceLock::new(),
            status,
            authenticate,
            http: reqwest::Client::builder().user_agent("magnetite").build()?,
            session_id: Uuid::new_v4(),
            gate: std::sync::OnceLock::new(),
            tap: std::sync::OnceLock::new(),
            ears: std::sync::OnceLock::new(),
            pipes: std::sync::OnceLock::new(),
            ping: std::sync::OnceLock::new(),
            connections: std::sync::OnceLock::new(),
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

    /// The plugin packet pipelines.
    pub fn pipelines(&self) -> Option<&Arc<dyn Pipelines>> {
        self.pipes.get()
    }

    /// Installs the packet tap for plugin packet listeners.
    pub fn set_packet_tap(&self, tap: Arc<dyn PacketTap>) {
        let _ = self.tap.set(tap);
    }

    /// Installs the packet listeners that run on the network threads.
    pub fn set_packet_ears(&self, ears: Arc<dyn PacketTap>) {
        let _ = self.ears.set(ears);
    }

    /// Installs the join check for bans, whitelist and full servers.
    pub fn set_gate(&self, gate: Arc<dyn LoginGate>) {
        let _ = self.gate.set(gate);
    }

    /// Installs the chat hooks.
    pub fn set_chat_hooks(&self, hooks: Arc<dyn ChatHooks>) {
        let _ = self.hooks.set(hooks);
    }

    /// Signable command arguments.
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

    /// Trusts these keys for checking player chat keys.
    pub fn set_service_keys(&self, keys: Vec<rsa::PublicKey>) {
        let _ = self.service_keys.set(keys);
    }

    /// Trusts DER encoded keys.
    pub fn trust_service_keys_der(&self, ders: &[Vec<u8>]) -> anyhow::Result<()> {
        use rsa::pkcs8::DecodePublicKey;
        let keys = ders
            .iter()
            .map(|d| rsa::PublicKey::from_public_key_der(d))
            .collect::<Result<Vec<_>, _>>()?;
        self.set_service_keys(keys);
        Ok(())
    }

    /// Keys that sign player chat keys.
    pub fn service_keys(&self) -> Option<&[rsa::PublicKey]> {
        self.service_keys.get().map(Vec::as_slice)
    }

    /// True when players without a chat key may not chat.
    pub fn enforce_secure_chat(&self) -> bool {
        self.config.enforce_secure_profile && self.service_keys.get().is_some()
    }

    /// Accepts connections forever.
    pub async fn listen(self: Arc<Self>, listener: TcpListener) {
        // Behind an online proxy players keep their Mojang chat keys.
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
            let (stream, addr) = match listener.accept().await {
                Ok(c) => c,
                // A client that left at once or too many open files.
                Err(e) => {
                    tracing::warn!("Could not accept a connection: {e}");
                    tokio::time::sleep(ACCEPT_PAUSE).await;
                    continue;
                }
            };
            let addr = plain(addr);
            let net = self.clone();
            tokio::spawn(async move {
                if let Err(e) = session::run(net, stream, addr).await {
                    tracing::debug!("{addr} closed: {e:#}");
                }
            });
        }
    }
}
