use crate::about::{About, REGISTER, UNREGISTER};
use crate::auth::{KeyExchange, SERVER_NAME, has_joined};
use crate::chat::{self, ChatState, SessionChange, SessionData, Verified};
use crate::chunk_pace::ChunkPace;
use crate::configure::{
    self, Answer, Caller, Configuring, Order, Place, Route, Shake, Shaken, Step, Talk,
};
use crate::conn::split_id;
use crate::early::{self, Early};
use crate::late::LateState;
use crate::pipe::Keys;
use crate::proxy::{self, Forwarded, ForwardedKey, ProxyMode, bungee_fields};
use crate::terms::{self, Start, Terms};
use crate::{
    Account, Claim, Join, Link, Net, Out, PacketTap, Reader, Refused, Seat, Writer, legacy,
    offline_uuid, plain, split,
};
use anyhow::{Context, Result, bail, ensure};
use magnetite_data::network::{self, FromTags};
use magnetite_data::packets::{handshake, login, status};
use magnetite_data::version::{CORE_PACK_VERSION, PROTOCOL_VERSION, VERSION_NAME};
use magnetite_protocol::packets::config::{
    self, ClientInformation, CodeOfConduct, CustomPayloadOut, FinishConfigurationOut, RegistryData,
    RegistryEntry, SelectKnownPacksOut, UpdateEnabledFeatures, UpdateTags,
};
use magnetite_protocol::packets::login::{
    ApplyOptions, KeyRequest, KeyResponse, LoginDisconnect, LoginFinished, LoginHello,
    OPTION_COMPRESSION, OPTION_ENCRYPTION, SetupCompression,
};
use magnetite_protocol::packets::play;
use magnetite_protocol::packets::status::{PingRequest, PongResponse, StatusResponse};
use magnetite_protocol::packets::{
    CookieRequestConfig, CookieRequestLogin, CookieResponseConfig, CookieResponseLogin,
    CustomClickActionConfig, CustomQuery, CustomQueryAnswer, ResourcePackConfig,
    ResourcePackPushConfig, ServerLinksConfig,
};
use magnetite_protocol::types::{GameProfile, KnownPack, Raw, VarInt};
use magnetite_protocol::{
    Decode, Packet, State, decode_exact, read_string, read_varint, write_string,
};
use magnetite_text::Component;
use rand::Rng;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::timeout;
use uuid::Uuid;

pub(crate) async fn run(net: Arc<Net>, mut stream: TcpStream, mut addr: SocketAddr) -> Result<()> {
    let socket = addr;
    // The proxy address of a PROXY header.
    let mut haproxy = None;
    // Every player of a proxy comes from its address.
    let mut limited = net.config.proxy.mode == ProxyMode::None;
    if net.config.proxy.haproxy {
        // Only listed sources may send a PROXY header.
        if !net.config.proxy.trusts(addr.ip()) {
            tracing::warn!("Refused {addr}, it is not in proxy.haproxy_trusted");
            return Ok(());
        }
        let header = timeout(READ_TIMEOUT, read_proxy_header(&mut stream))
            .await
            .context("PROXY header timed out")??;
        if let Some(real) = header {
            addr = plain(real.source);
            haproxy = Some(plain(real.destination));
        } else {
            limited = false;
        }
    }
    let Ok(mut seat) = enter(&net, addr, limited) else {
        return Ok(());
    };
    if timeout(READ_TIMEOUT, legacy::is_legacy_ping(&stream))
        .await
        .context("handshake timed out")??
    {
        if !net.live.enable_status.load(Ordering::Relaxed) || !net.config.legacy_status {
            return Ok(());
        }
        return legacy_ping(&net, stream, addr).await;
    }
    let local = stream.local_addr()?;
    let (r, w) = split(stream);
    // Plugins that hook the pipeline see the connection from the handshake on.
    let (mut r, mut w) = match net.pipes.get() {
        Some(pipes) => crate::pipe::attach(pipes, r, w, addr, local).await,
        None => (r, w),
    };
    let mut from = Early {
        connection: configure::number(),
        addr,
        state: State::Handshake,
    };
    early::listen(&net, &mut r, &mut w, from);
    let (id, body) = timeout(READ_TIMEOUT, r.next())
        .await
        .context("handshake timed out")??;
    let Some((id, body)) = r.heard(id, body) else {
        return Ok(());
    };
    ensure!(
        id == handshake::serverbound::INTENTION,
        "expected handshake"
    );
    let bungee = net.config.proxy.mode == ProxyMode::Bungeecord;
    let reader = net.connections.get().filter(|h| h.reads_handshakes());
    let long_host = bungee || reader.is_some() || r.is_hooked();
    let intent = parse_handshake(&body, long_host)?;
    let (virtual_host, fields) = bungee_fields(&intent.host);
    let (virtual_host, query) = crate::address::split(virtual_host);
    // Vanilla closes the connection without a word when the address lacks an allowed id.
    if !crate::address::allowed(query, &net.config.allowed_connection_ids) {
        return Ok(());
    }
    from.state = if intent.intent == 1 {
        State::Status
    } else {
        State::Login
    };
    early::listen(&net, &mut r, &mut w, from);
    match intent.intent {
        1 => {
            if !net.live.enable_status.load(Ordering::Relaxed) {
                return Ok(());
            }
            let client = crate::ping::Client {
                addr,
                host: virtual_host,
                port: intent.port,
                protocol: intent.protocol,
            };
            status_loop(&net, r, w, &client).await
        }
        2 | 3 => {
            let transferred = intent.intent == 3;
            let refused = if transferred && !net.live.accept_transfers.load(Ordering::Relaxed) {
                Some(Component::translate(
                    "multiplayer.disconnect.transfers_disabled",
                    vec![],
                ))
            } else if intent.protocol != PROTOCOL_VERSION {
                let key = if intent.protocol < 754 {
                    "multiplayer.disconnect.outdated_client"
                } else {
                    "multiplayer.disconnect.incompatible"
                };
                Some(Component::translate(
                    key,
                    vec![Component::text(VERSION_NAME)],
                ))
            } else {
                None
            };
            if let Some(reason) = refused {
                return end(&mut r, &mut w, Phase::Login, kick_with(reason)).await;
            }
            let mut visitor = Visitor {
                addr,
                socket,
                haproxy,
                host: virtual_host.to_owned(),
                port: intent.port,
                transferred,
                forwarding: Forwarding::None,
            };
            if bungee {
                let fields = fields.into_iter().map(str::to_owned).collect();
                visitor.forwarding = Forwarding::Bungee(fields);
            }
            if reader.is_some() {
                let shake = Shake {
                    host: intent.host.clone(),
                    socket: addr,
                    proxied: bungee,
                };
                match net.hook(move |h| h.handshake(&shake)).await.flatten() {
                    Some(Ok(shaken)) => {
                        visitor.heed(shaken);
                        if let Some(s) = &mut seat {
                            s.belongs_to(visitor.addr.ip());
                        }
                    }
                    Some(Err(reason)) => {
                        return end(&mut r, &mut w, Phase::Login, kick_with(reason)).await;
                    }
                    None => {}
                }
            }
            if limited && net.entrance.too_soon(visitor.addr.ip()) {
                return end(&mut r, &mut w, Phase::Login, kick_text(TOO_SOON)).await;
            }
            let mut talk = Talk::open(&net, from.connection);
            let done = before_play(&net, &mut r, &mut w, visitor, &mut talk).await;
            let passed = talk.passed.take();
            talk.close(&net).await;
            match done {
                Ok((joined, done)) => {
                    drop(seat);
                    play(&net, r, w, joined, done).await
                }
                Err((phase, e)) => {
                    if let Some(caller) = passed {
                        net.lose(caller);
                    }
                    end(&mut r, &mut w, phase, e).await
                }
            }
        }
        other => bail!("unknown intent {other}"),
    }
}

// Counts a connection until its player joined.
fn enter(net: &Net, addr: SocketAddr, limited: bool) -> Result<Option<Seat>, Refused> {
    if !limited {
        return Ok(None);
    }
    let entered = net.entrance.enter(addr.ip());
    if let Err(Refused { report: Some(n) }) = &entered {
        let last = net.live.loggable(addr);
        tracing::warn!("Connections refused over the limits: {n}, the last from {last}");
    }
    entered.map(Some)
}

// What a player reads who logs in again at once.
const TOO_SOON: &str = "You are reconnecting too fast. Please wait a few seconds.";
/// Vanilla closes a connection that sends nothing for this long.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Vanilla gives up on a login after 600 ticks.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
/// Keep alive interval of the configuration phase.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
/// How long a kicked client gets to read the reason before the socket closes.
const LINGER: Duration = Duration::from_secs(5);
// Rest of a client that is ahead of the game.
const FLOOD_PAUSE: Duration = Duration::from_millis(10);
/// Largest plugin message payload vanilla takes from a client.
const MAX_PAYLOAD: usize = 32767;
const UNEXPECTED_QUERY: &str = "multiplayer.disconnect.unexpected_query_response";
const TIMED_OUT: &str = "disconnect.timeout";
const PACK_NEEDED: &str = "multiplayer.requiredTexturePrompt.disconnect";
const ILLEGAL: &str = "ILLEGAL_CHARACTERS";
const NEEDS_VELOCITY: &str = "This server requires you to connect with Velocity.";
const CHAT_FAILED: &str = "CHAT_VALIDATION_FAILED";

/// A client that wants to log in.
struct Visitor {
    addr: SocketAddr,
    socket: SocketAddr,
    haproxy: Option<SocketAddr>,
    host: String,
    port: u16,
    transferred: bool,
    forwarding: Forwarding,
}

/// What the handshake says about the player.
enum Forwarding {
    None,
    Bungee(Vec<String>),
    Plugin(Shaken),
}

impl Visitor {
    // Takes what a plugin read from the handshake.
    fn heed(&mut self, shaken: Shaken) {
        if let Some(host) = &shaken.host {
            self.host.clone_from(host);
        }
        if let Some(ip) = shaken.address.as_ref().and_then(|a| a.parse().ok()) {
            self.addr = plain(SocketAddr::new(ip, self.addr.port()));
        }
        self.forwarding = Forwarding::Plugin(shaken);
    }
}

// Plays until the connection ends. Plugins may send the player back to configuration in between.
async fn play(
    net: &Arc<Net>,
    mut r: Reader,
    mut w: Writer,
    mut joined: Joined,
    mut done: Configured,
) -> Result<()> {
    while let Some(back) = play_phase(net, r, w, &joined, done).await? {
        (r, w) = (back.reader, back.writer);
        let mut talk = Talk::open(net, configure::number());
        joined.caller.id = talk.id;
        let again = configure_again(net, &mut r, &mut w, &joined, back.done, &mut talk).await;
        talk.close(net).await;
        match again {
            Ok(settled) => done = settled,
            Err((phase, e)) => {
                net.lose(joined.caller);
                return end(&mut r, &mut w, phase, e).await;
            }
        }
    }
    Ok(())
}

/// Who logged in.
struct Joined {
    caller: Caller,
    key: Option<ForwardedKey>,
}

/// A connection that came back from the game.
struct Back {
    reader: Reader,
    writer: Writer,
    done: Configured,
}

// What a client reads after a broken plugin message.
const BAD_PAYLOAD: &str = "Invalid custom payload payload!";

/// What configuration settled.
struct Configured {
    info: ClientInformation,
    about: About,
    latency: i32,
    place: Option<Place>,
}

impl Configured {
    // What plugins see of the connection.
    fn shown(&self, joined: &Joined) -> Configuring {
        Configuring {
            caller: joined.caller.clone(),
            info: self.info.clone(),
            brand: self.about.brand().to_owned(),
            channels: self.about.channels().clone(),
        }
    }
}

fn log_bad_payload(channel: &str, e: &anyhow::Error) {
    // Client text stays on one line of the log.
    let e = e.to_string().replace(char::is_control, " ");
    tracing::error!("Couldn't handle custom payload on channel {channel}: {e}");
}

#[derive(Clone, Copy)]
enum Phase {
    Login,
    Config,
    Play,
}

/// A disconnect with a reason.
#[derive(Debug)]
struct Kick {
    reason: Component,
    // A protocol fault rather than a rule the player broke.
    fault: bool,
}

impl std::fmt::Display for Kick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "kicked, {}", self.reason.plain_text())
    }
}

impl std::error::Error for Kick {}

fn kick_with(reason: Component) -> anyhow::Error {
    Kick {
        reason,
        fault: false,
    }
    .into()
}

fn kick(key: &str) -> anyhow::Error {
    kick_with(Component::translate(key, vec![]))
}

fn kick_text(text: &str) -> anyhow::Error {
    kick_with(Component::text(text))
}

fn fault(cause: &str) -> anyhow::Error {
    Kick {
        reason: internal_reason(cause),
        fault: true,
    }
    .into()
}

fn internal_reason(cause: &str) -> Component {
    Component::translate(
        "disconnect.genericReason",
        vec![Component::text(format!("Internal Exception: {cause}"))],
    )
}

// Vanilla reports packets that come at the wrong time as an IllegalStateException.
fn illegal_state(msg: &str) -> anyhow::Error {
    fault(&format!("java.lang.IllegalStateException: {msg}"))
}

fn decoder_text(msg: &dyn std::fmt::Display) -> String {
    format!("io.netty.handler.codec.DecoderException: {msg}")
}

fn decoder_error(msg: &str) -> anyhow::Error {
    fault(&decoder_text(&msg))
}

// What a failed connection counts as.
fn quit_kind(e: &anyhow::Error) -> u8 {
    use std::io::ErrorKind;
    match e.downcast_ref::<std::io::Error>().map(std::io::Error::kind) {
        Some(ErrorKind::TimedOut) => Link::QUIT_TIMED_OUT,
        Some(ErrorKind::InvalidData | ErrorKind::ConnectionReset) => Link::QUIT_ERROR,
        // A client that closed the connection simply left.
        Some(_) => Link::QUIT_DISCONNECTED,
        None if e.downcast_ref::<Kick>().is_some_and(|k| !k.fault) => Link::QUIT_KICKED,
        None => Link::QUIT_ERROR,
    }
}

// The reason a failed connection is told.
fn fault_reason(e: &anyhow::Error) -> Option<Component> {
    if let Some(k) = e.downcast_ref::<Kick>() {
        return Some(k.reason.clone());
    }
    // A failed plugin handler.
    let io = e.downcast_ref::<std::io::Error>();
    if let Some(p) = io.and_then(|i| i.get_ref()?.downcast_ref::<crate::pipe::PipeFault>()) {
        return Some(internal_reason(&p.0));
    }
    let decoder = |m: &dyn std::fmt::Display| internal_reason(&decoder_text(m));
    match e.downcast_ref::<std::io::Error>() {
        Some(io) if io.kind() == std::io::ErrorKind::InvalidData => Some(decoder(io)),
        Some(_) => None,
        None if e.is::<magnetite_protocol::DecodeError>() => Some(decoder(e)),
        None => Some(internal_reason(&format!("{e:#}"))),
    }
}

fn timed_out() -> anyhow::Error {
    std::io::Error::from(std::io::ErrorKind::TimedOut).into()
}

// Ends login or configuration.
async fn end(r: &mut Reader, w: &mut Writer, phase: Phase, e: anyhow::Error) -> Result<()> {
    if let Some(reason) = fault_reason(&e) {
        let packet = match phase {
            Phase::Login => LoginDisconnect {
                reason_json: reason.to_json().to_string(),
            }
            .to_bytes(),
            Phase::Config => config::Disconnect { reason }.to_bytes(),
            Phase::Play => play::DisconnectPlay { reason }.to_bytes(),
        };
        close_with(r, w, &packet).await;
    }
    Err(e)
}

// Sends the last packet and closes our side.
async fn close_with(r: &mut Reader, w: &mut Writer, packet: &[u8]) {
    w.push_raw(packet);
    if timeout(READ_TIMEOUT, w.flush())
        .await
        .is_ok_and(|sent| sent.is_ok())
    {
        w.shutdown().await;
        linger(r).await;
    }
}

// Reads until the client closes.
async fn linger(r: &mut Reader) {
    let drain = async { while r.discard().await.is_ok_and(|n| n > 0) {} };
    let _ = timeout(LINGER, drain).await;
}

// Reads a packet and applies the rate limit.
async fn read(net: &Net, r: &mut Reader, rate: &mut RateTracker) -> Result<(i32, Vec<u8>)> {
    loop {
        let (id, body) = r.next().await?;
        count(net, rate)?;
        if let Some(packet) = r.heard(id, body) {
            return Ok(packet);
        }
    }
}

// Applies the rate limit to one more packet.
fn count(net: &Net, rate: &mut RateTracker) -> Result<()> {
    if net.config.rate_limit > 0 && rate.exceeded(Instant::now(), net.config.rate_limit) {
        tracing::warn!(
            "Player exceeded rate-limit, sent {:.0} packets per second",
            rate.average
        );
        return Err(kick("disconnect.exceeded_packet_rate"));
    }
    Ok(())
}

// Reads who wants to log in and what plugins settled about it.
async fn greeting(
    net: &Net,
    r: &mut Reader,
    rate: &mut RateTracker,
) -> Result<(LoginHello, Terms)> {
    let (start, terms) = terms::start(r).await?;
    let (id, body) = match start {
        Start::Packet(id, body) => (id, body),
        Start::Vouched(hello) => {
            if net.config.proxy.mode == ProxyMode::Velocity {
                return Err(kick_text(NEEDS_VELOCITY));
            }
            tracing::info!("A plugin vouches for {}", hello.name);
            return Ok((hello, terms));
        }
    };
    count(net, rate)?;
    let (id, body) = match r.heard(id, body) {
        Some(packet) => packet,
        None => read(net, r, rate).await?,
    };
    if id != login::serverbound::HELLO {
        return Err(unexpected_login(id));
    }
    let hello: LoginHello = decode_exact(&body)?;
    if !valid_name(&hello.name) && !terms.allows(&hello.name) {
        return Err(illegal_state("Invalid characters in username"));
    }
    Ok((hello, terms))
}

// What vanilla says about a login packet that came at the wrong time.
fn unexpected_login(id: i32) -> anyhow::Error {
    use login::serverbound as sb;
    match id {
        sb::HELLO => illegal_state("Unexpected hello packet"),
        sb::KEY => illegal_state("Unexpected key packet"),
        sb::LOGIN_ACKNOWLEDGED => illegal_state("Unexpected login acknowledgement packet"),
        sb::CUSTOM_QUERY_ANSWER | sb::COOKIE_RESPONSE => kick(UNEXPECTED_QUERY),
        other => decoder_error(&format!("Received unknown packet id {other}")),
    }
}

// Names are at most sixteen printable ASCII characters other than space.
fn valid_name(name: &str) -> bool {
    name.len() <= 16 && name.chars().all(|c| c > ' ' && c < '\u{7f}')
}

struct Handshake {
    protocol: i32,
    host: String,
    port: u16,
    intent: i32,
}

// BungeeCord packs extra fields into the host.
fn parse_handshake(body: &[u8], long_host: bool) -> Result<Handshake> {
    let mut b = body;
    let protocol = read_varint(&mut b)?;
    let host = read_string(&mut b, if long_host { 32767 } else { 255 })?;
    let port = u16::decode(&mut b)?;
    let intent = read_varint(&mut b)?;
    ensure!(b.is_empty(), "handshake with bytes left over");
    Ok(Handshake {
        protocol,
        host,
        port,
        intent,
    })
}

// Reads the PROXY protocol header.
async fn read_proxy_header(stream: &mut TcpStream) -> Result<Option<proxy::ProxyHeader>> {
    let mut head = [0u8; 12];
    stream.read_exact(&mut head).await?;
    if head == proxy::V2_SIGNATURE {
        let mut fixed = [0u8; 4];
        stream.read_exact(&mut fixed).await?;
        let len = u16::from_be_bytes([fixed[2], fixed[3]]) as usize;
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload).await?;
        return proxy::parse_proxy_v2(fixed[0], fixed[1], &payload);
    }
    ensure!(head.starts_with(b"PROXY "), "missing PROXY header");
    let mut line = head.to_vec();
    while !line.ends_with(b"\r\n") {
        ensure!(line.len() < 107, "PROXY header too long");
        line.push(stream.read_u8().await?);
    }
    line.truncate(line.len() - 2);
    proxy::parse_proxy_v1(std::str::from_utf8(&line)?)
}

async fn status_loop(
    net: &Net,
    mut r: Reader,
    mut w: Writer,
    client: &crate::ping::Client<'_>,
) -> Result<()> {
    let mut answered = false;
    let mut dropped = false;
    loop {
        let (id, body) = timeout(READ_TIMEOUT, r.next())
            .await
            .context("status timed out")??;
        let Some((id, body)) = r.heard(id, body) else {
            // A client has no more than two packets to say here.
            if std::mem::replace(&mut dropped, true) {
                return Ok(());
            }
            continue;
        };
        match id {
            status::serverbound::STATUS_REQUEST => {
                // Vanilla answers once and closes on a second request.
                if std::mem::replace(&mut answered, true) {
                    return Ok(());
                }
                let sample = if net.live.hide_online_players.load(Ordering::Relaxed) {
                    Vec::new()
                } else {
                    status_sample(net)
                };
                let mut s = crate::ping::Status {
                    motd: net.live.motd().0.to_json().to_string(),
                    online: net.status.online() as i32,
                    max: net.live.max_players() as i32,
                    version: format!("Magnetite {VERSION_NAME}"),
                    protocol: PROTOCOL_VERSION,
                    favicon: net.config.icon.clone().unwrap_or_default(),
                    contact: net.config.status_contact.clone(),
                    sample,
                    hide_players: false,
                };
                // Plugins see the answer first.
                if let Some(hook) = net.ping_hook().cloned() {
                    let payload = crate::ping::payload(client, &s);
                    let answer = tokio::task::spawn_blocking(move || hook.ping(&payload))
                        .await
                        .ok()
                        .flatten();
                    if let Some(a) = answer
                        && !crate::ping::apply(&a, &mut s)
                    {
                        return Ok(());
                    }
                }
                let json = crate::ping::json(&s, net.enforce_secure_chat());
                w.send(&StatusResponse {
                    json: json.to_string(),
                })
                .await?;
            }
            status::serverbound::PING_REQUEST => {
                let p: PingRequest = decode_exact(&body)?;
                w.send(&PongResponse { time: p.time }).await?;
                return Ok(());
            }
            other => bail!("unexpected status packet {other}"),
        }
    }
}

// Velocity asks for the player data on a login plugin channel and signs the answer.
async fn velocity_login(
    net: &Net,
    r: &mut Reader,
    w: &mut Writer,
    rate: &mut RateTracker,
) -> Result<Forwarded> {
    let tx = rand::rng().next_u32() as i32 & i32::MAX;
    w.send(&CustomQuery {
        transaction_id: tx,
        channel: proxy::VELOCITY_CHANNEL.into(),
        data: vec![proxy::VELOCITY_MAX_VERSION as u8],
    })
    .await?;
    let (id, body) = read(net, r, rate).await?;
    if id != login::serverbound::CUSTOM_QUERY_ANSWER {
        return Err(unexpected_login(id));
    }
    let answer: CustomQueryAnswer = decode_exact(&body)?;
    // Paper hands answers to other queries to vanilla.
    if answer.transaction_id != tx {
        return Err(kick(UNEXPECTED_QUERY));
    }
    let Some(payload) = answer.payload else {
        return Err(kick_text(NEEDS_VELOCITY));
    };
    let verified = proxy::verify_velocity(&net.config.proxy.secret, &payload)
        .context("bad Velocity forwarding signature")
        .and_then(proxy::parse_velocity);
    let f = match verified {
        Ok(f) => f,
        Err(e) => {
            tracing::debug!("Velocity forwarding refused: {e:#}");
            return Err(kick_text("Unable to verify player details"));
        }
    };
    // A linked chat key must carry a Mojang signature for the account it names.
    if let Some(k) = &f.key
        && !k.legacy
        && let Some(services) = net.service_keys()
        && !chat::key_signed_for(services, k.holder, k.expires_at, &k.key, &k.signature)
    {
        return Err(kick_text("Unable to validate forwarded player key"));
    }
    Ok(f)
}

async fn login_phase(
    net: &Net,
    r: &mut Reader,
    w: &mut Writer,
    rate: &mut RateTracker,
    visitor: Visitor,
    talk: &mut Talk,
) -> Result<Joined> {
    let (hello, terms) = greeting(net, r, rate).await?;
    let mut addr = terms.addr.unwrap_or(visitor.addr);
    let claimed = (hello.name.clone(), hello.uuid);
    let forwarded = match (net.config.proxy.mode, visitor.forwarding) {
        (ProxyMode::Velocity, _) => Some(velocity_login(net, r, w, rate).await?),
        (_, Forwarding::Plugin(shaken)) if !net.authenticate => {
            let json = shaken.properties.as_deref().unwrap_or("[]");
            Some(Forwarded {
                ip: addr.ip(),
                profile: GameProfile {
                    id: shaken.id.unwrap_or_else(|| offline_uuid(&hello.name)),
                    name: hello.name.clone(),
                    properties: proxy::properties(json)?,
                },
                key: None,
            })
        }
        (_, Forwarding::Bungee(fields)) => {
            let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
            let guard = &net.config.proxy.bungeeguard_tokens;
            match proxy::parse_bungee(&hello.name, &fields, guard) {
                Ok(f) => Some(f),
                Err(e) => {
                    tracing::debug!("BungeeCord forwarding refused: {e:#}");
                    let text = if fields.len() < 2 {
                        "If you wish to use IP forwarding, please enable it in your BungeeCord config as well!"
                    } else {
                        "Unable to verify player details"
                    };
                    return Err(kick_text(text));
                }
            }
        }
        _ => None,
    };
    let forwarded = terms.settle(net.authenticate, addr.ip(), forwarded);
    let mut key = None;
    let profile = match (forwarded, net.authenticate) {
        (Some(f), _) => {
            addr = plain(SocketAddr::new(f.ip, addr.port()));
            key = f.key;
            f.profile
        }
        (None, true) => {
            if r.keys() != Keys::None {
                return Err(illegal_state("The connection is already encrypted"));
            }
            let exchange = KeyExchange::new();
            r.encrypt_after(login::serverbound::OPTIONS_APPLIED);
            w.send(&KeyRequest {
                salt: exchange.salt,
                server_id: SERVER_NAME.into(),
                server_key: exchange.public_key.clone(),
                should_authenticate: true,
            })
            .await?;
            let (id, body) = read(net, r, rate).await?;
            if id != login::serverbound::KEY {
                return Err(unexpected_login(id));
            }
            let resp: KeyResponse = decode_exact(&body)?;
            // Vanilla calls every failure here a protocol error.
            let keys = exchange
                .session(&resp.client_key, &hello.name, PROTOCOL_VERSION, true)
                .ok_or_else(|| illegal_state("Protocol error"))?;
            if !proxy::ct_eq(&keys.integrity, &resp.signature) {
                tracing::warn!("Signature mismatch, potential tampering detected!");
                return Err(illegal_state("Protocol error"));
            }
            // A plugin that translates packets agrees on other keys with the client.
            let theirs = r.close_keys();
            if theirs == Keys::One {
                return Err(illegal_state("Only one direction is encrypted"));
            }
            let claim = Claim {
                name: hello.name.clone(),
                digest: keys.server_id.clone(),
                ip: net.config.prevent_proxy.then(|| addr.ip()),
            };
            let profile = match account(net, claim).await {
                Ok(Some(p)) => p,
                Ok(None) => {
                    tracing::error!(
                        "Username '{}' tried to join with an invalid session",
                        hello.name
                    );
                    return Err(kick("multiplayer.disconnect.unverified_username"));
                }
                Err(e) => {
                    tracing::error!(
                        "Couldn't verify username because servers are unavailable: {e:#}"
                    );
                    return Err(kick("multiplayer.disconnect.authservers_down"));
                }
            };
            // Both sides switch to encryption once the client confirms it did.
            w.await_confirm();
            w.send(&ApplyOptions {
                options: OPTION_ENCRYPTION,
            })
            .await?;
            let (id, _) = read(net, r, rate).await?;
            if id != login::serverbound::OPTIONS_APPLIED {
                return Err(unexpected_login(id));
            }
            if theirs == Keys::None {
                r.enable_encryption(&keys.inbound);
                w.enable_encryption(&keys.outbound);
            }
            profile
        }
        (None, false) => GameProfile {
            id: offline_uuid(&hello.name),
            name: hello.name,
            properties: Vec::new(),
        },
    };
    let mut caller = Caller {
        id: talk.id,
        profile,
        claimed,
        addr,
        socket: visitor.socket,
        haproxy: visitor.haproxy,
        virtual_host: format!("{}:{}", visitor.host, visitor.port),
        transferred: visitor.transferred,
        gone: Arc::default(),
        pipe: w.pipe_id(),
        route: Route::new(w.pipe_id(), net.config.compression_threshold, w.codec().1),
    };
    if let Some(gate) = net.gate.get().cloned() {
        let (judge, seen) = (gate.clone(), caller.clone());
        let job = spawn_blocking(move || judge.login(&seen));
        caller.profile = judged(net, r, w, rate, talk, job)
            .await?
            .map_err(|reason| kick_with(*reason))?;
        talk.passed = Some(caller.clone());
        let seen = caller.clone();
        let job = spawn_blocking(move || gate.admit(&seen));
        if let Some(reason) = judged(net, r, w, rate, talk, job).await? {
            return Err(kick_with(reason));
        }
    }
    r.close_keys();
    let threshold = net.config.compression_threshold;
    if let Some(t) = threshold {
        w.send(&SetupCompression {
            threshold: t as i32,
        })
        .await?;
        // The client compresses from its acknowledgement on.
        r.compress_after(login::serverbound::LOGIN_ACKNOWLEDGED, t);
    }
    w.send(&LoginFinished {
        profile: caller.profile.clone(),
        session_id: net.session_id,
        options: if threshold.is_some() {
            OPTION_COMPRESSION
        } else {
            0
        },
    })
    .await?;
    let (id, _) = read(net, r, rate).await?;
    if id != login::serverbound::LOGIN_ACKNOWLEDGED {
        return Err(unexpected_login(id));
    }
    // The server compresses from the first packet after the acknowledgement.
    if threshold.is_some() {
        w.set_threshold(threshold);
    }
    Ok(Joined { caller, key })
}

// The account of a client. None means that the client does not own it.
async fn account(net: &Net, claim: Claim) -> Result<Option<GameProfile>> {
    if let Some(gate) = net.gate.get().cloned() {
        let asked = claim.clone();
        match spawn_blocking(move || gate.account(&asked)).await? {
            Account::Unasked => {}
            Account::Known(profile) => return Ok(Some(profile)),
            Account::Refused => return Ok(None),
            Account::Unreachable => bail!("the session service of a plugin did not answer"),
        }
    }
    has_joined(&net.http, &claim).await
}

// Waits for a check whose listeners may ask the client for cookies.
async fn judged<R>(
    net: &Net,
    r: &mut Reader,
    w: &mut Writer,
    rate: &mut RateTracker,
    talk: &mut Talk,
    mut job: JoinHandle<R>,
) -> Result<R> {
    loop {
        tokio::select! {
            biased;
            step = talk.step() => match step {
                Step::Order(Order::AskCookie(key)) => {
                    talk.ask(&key);
                    w.send(&CookieRequestLogin { key }).await?;
                }
                Step::Order(Order::Kick(reason)) => return Err(kick_with(reason)),
                // Other orders wait for the configuration.
                Step::Order(Order::Send(_) | Order::Return) | Step::Done(_) => {}
            },
            done = &mut job => {
                let Some(Order::Kick(reason)) = talk.waiting() else {
                    return done.map_err(|_| illegal_state("The login check failed"));
                };
                return Err(kick_with(reason));
            }
            packet = read(net, r, rate) => {
                let (id, body) = packet?;
                if id != login::serverbound::COOKIE_RESPONSE {
                    return Err(unexpected_login(id));
                }
                let cookie: CookieResponseLogin = decode_exact(&body)?;
                if !talk.asked(&cookie.key) {
                    return Err(unexpected_login(id));
                }
                let (key, data) = (cookie.key, cookie.payload.map(|b| b.0));
                talk.answer(net, Answer::Cookie { key, data }).await;
            }
        }
    }
}

// Runs login and configuration.
async fn before_play(
    net: &Arc<Net>,
    r: &mut Reader,
    w: &mut Writer,
    visitor: Visitor,
    talk: &mut Talk,
) -> Result<(Joined, Configured), (Phase, anyhow::Error)> {
    let mut rate = RateTracker::new();
    let login = login_phase(net, r, w, &mut rate, visitor, talk);
    let joined = match timeout(LOGIN_TIMEOUT, login).await {
        Ok(done) => done.map_err(|e| (Phase::Login, e))?,
        Err(_) => {
            let e = kick("multiplayer.disconnect.slow_login");
            return Err((Phase::Login, e));
        }
    };
    hear_configuration(net, r, w, &joined, talk.id);
    let done = configuration(net, r, w, rate, &joined, talk)
        .await
        .map_err(|e| (Phase::Config, e))?;
    early::finish(r, w);
    pass_gate(net, &joined, &done).await?;
    Ok((joined, done))
}

fn hear_configuration(net: &Net, r: &mut Reader, w: &mut Writer, joined: &Joined, id: i32) {
    let from = Early {
        connection: id,
        addr: joined.caller.addr,
        state: State::Configuration,
    };
    early::listen(net, r, w, from);
}

// Checks a configured connection before its player joins.
async fn pass_gate(
    net: &Net,
    joined: &Joined,
    done: &Configured,
) -> Result<(), (Phase, anyhow::Error)> {
    let Some(gate) = net.gate.get().cloned() else {
        return Ok(());
    };
    let shown = done.shown(joined);
    let reason = spawn_blocking(move || gate.enter(&shown)).await;
    match reason.ok().flatten() {
        // The client already speaks the play protocol.
        Some(reason) => Err((Phase::Play, kick_with(reason))),
        None => Ok(()),
    }
}

// Configures a player who came back from the game.
async fn configure_again(
    net: &Net,
    r: &mut Reader,
    w: &mut Writer,
    joined: &Joined,
    done: Configured,
    talk: &mut Talk,
) -> Result<Configured, (Phase, anyhow::Error)> {
    hear_configuration(net, r, w, joined, talk.id);
    let shown = done.shown(joined);
    net.hook(move |h| h.came_back(&shown)).await;
    let stage = Stage {
        task: Task::Idle,
        rate: RateTracker::new(),
        done,
    };
    let done = settle(net, r, w, joined, talk, stage)
        .await
        .map_err(|e| (Phase::Config, e))?;
    early::finish(r, w);
    pass_gate(net, joined, &done).await?;
    Ok(done)
}

fn core_pack() -> KnownPack {
    KnownPack {
        namespace: "minecraft".into(),
        id: "core".into(),
        version: CORE_PACK_VERSION.into(),
    }
}

// Network NBT of a vanilla entry a data pack replaced.
fn replaced(registry: &str, id: &str) -> Option<&'static [u8]> {
    match registry {
        "minecraft:worldgen/biome" => magnetite_data::biomes::replaced_nbt(id),
        _ => None,
    }
}

// Paper's raw chat type.
const RAW_CHAT_TYPE: &str = "minecraft:raw";

fn raw_chat_type() -> Vec<u8> {
    use magnetite_nbt::{Compound, Tag};
    let decoration = |key: &str, params: &[&str]| {
        let params = params
            .iter()
            .map(|p| Tag::String((*p).to_owned()))
            .collect();
        Tag::Compound(Compound::from_iter([
            ("translation_key".to_owned(), Tag::String(key.to_owned())),
            ("parameters".to_owned(), Tag::List(params)),
        ]))
    };
    let raw = Tag::Compound(Compound::from_iter([
        ("chat".to_owned(), decoration("%s", &["content"])),
        (
            "narration".to_owned(),
            decoration("chat.type.text.narrate", &["sender", "content"]),
        ),
    ]));
    let mut out = Vec::new();
    magnetite_nbt::write_network(&mut out, Some(&raw));
    out
}

/// The id clients know Paper's raw chat type by.
pub fn raw_chat_type_id() -> i32 {
    let reg = network::registry("minecraft:chat_type");
    match reg.and_then(|r| r.id_of(RAW_CHAT_TYPE)) {
        Some(id) => id as i32,
        None => reg.map_or(0, |r| r.entries.len() as i32),
    }
}

// Registry packets for clients with and without the core pack.
fn registry_packets(known: bool) -> Arc<Vec<Vec<u8>>> {
    type Cache = std::sync::Mutex<Option<((u64, u64, u64), Arc<Vec<Vec<u8>>>)>>;
    static WITH: Cache = std::sync::Mutex::new(None);
    static WITHOUT: Cache = std::sync::Mutex::new(None);
    let generation = (
        magnetite_data::dims::types_generation(),
        magnetite_data::biomes::generation(),
        network::registry_generation(),
    );
    let cache = if known { &WITH } else { &WITHOUT };
    let mut slot = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((g, packets)) = slot.as_ref()
        && *g == generation
    {
        return packets.clone();
    }
    let custom = magnetite_data::dims::custom_types();
    let biomes = magnetite_data::biomes::custom_entries();
    let packets: Vec<Vec<u8>> = network::registries()
        .iter()
        .map(|reg| {
            // Registries with data pack entries.
            let reg = network::registry(&reg.registry).unwrap_or(reg);
            let mut entries: Vec<RegistryEntry> = reg
                .entries
                .iter()
                .map(|e| RegistryEntry {
                    id: e.id.clone(),
                    data: if let Some(n) = replaced(&reg.registry, &e.id) {
                        Some(Raw(n.to_vec()))
                    } else if known && e.known_pack_core {
                        None
                    } else {
                        e.nbt_bytes().map(Raw)
                    },
                })
                .collect();
            let extra = match reg.registry.as_str() {
                "minecraft:dimension_type" => custom.as_slice(),
                "minecraft:worldgen/biome" => biomes.as_slice(),
                _ => &[],
            };
            entries.extend(extra.iter().map(|(id, nbt)| RegistryEntry {
                id: (*id).to_owned(),
                data: Some(Raw(nbt.to_vec())),
            }));
            if reg.registry == "minecraft:chat_type" && reg.id_of(RAW_CHAT_TYPE).is_none() {
                entries.push(RegistryEntry {
                    id: RAW_CHAT_TYPE.to_owned(),
                    data: Some(Raw(raw_chat_type())),
                });
            }
            RegistryData {
                registry: reg.registry.clone(),
                entries,
            }
            .to_bytes()
        })
        .collect();
    let packets = Arc::new(packets);
    *slot = Some((generation, packets.clone()));
    packets
}

/// The registry data and tags packets a client without the core pack gets.
pub fn registry_payloads() -> (Arc<Vec<Vec<u8>>>, &'static [u8]) {
    (registry_packets(false), tags_packet())
}

/// A number that changes whenever the registry data clients get changes.
pub fn registry_generation() -> u64 {
    let (types, biomes, registries) = (
        magnetite_data::dims::types_generation(),
        magnetite_data::biomes::generation(),
        network::registry_generation(),
    );
    types
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(biomes)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(registries)
}

fn tags_packet() -> &'static [u8] {
    static T: FromTags<Vec<u8>> = FromTags::new();
    T.get(|| {
        UpdateTags {
            registries: network::tags()
                .iter()
                .map(|(reg, tags)| {
                    (
                        reg.clone(),
                        tags.iter()
                            .map(|(t, ids)| (t.clone(), ids.iter().map(|&i| VarInt(i)).collect()))
                            .collect(),
                    )
                })
                .collect(),
        }
        .to_bytes()
    })
}

fn default_info() -> ClientInformation {
    ClientInformation {
        language: "en_us".into(),
        view_distance: 10,
        chat_visibility: 0,
        chat_colors: true,
        skin_parts: 0x7f,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 0,
    }
}

/// The configuration task that has to finish next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    // Plugins have the connection for themselves.
    Idle,
    Registries,
    Conduct,
    Pack,
    Plugins,
    Join,
}

impl Task {
    fn id(self) -> &'static str {
        match self {
            Self::Idle => "null",
            Self::Registries => "synchronize_registries",
            Self::Conduct => "server_code_of_conduct",
            Self::Pack => "server_resource_pack",
            Self::Plugins => "plugins",
            Self::Join => "join_world",
        }
    }

    // A packet that finishes a task out of order is an error in vanilla.
    fn finish(self, wanted: Task) -> Result<()> {
        if self == wanted {
            return Ok(());
        }
        Err(illegal_state(&format!(
            "Unexpected request for task finish, current task: {}, requested: {}",
            self.id(),
            wanted.id()
        )))
    }
}

/// Keep alive of the configuration phase.
struct KeepAlive {
    sent: Instant,
    pending: Option<i64>,
    latency: i32,
}

impl KeepAlive {
    // The id to send now.
    fn due(&mut self, now: Instant) -> Result<Option<i64>> {
        if now.duration_since(self.sent) < KEEPALIVE_INTERVAL {
            return Ok(None);
        }
        if self.pending.is_some() {
            return Err(kick(TIMED_OUT));
        }
        let id = now_ms();
        self.sent = now;
        self.pending = Some(id);
        Ok(Some(id))
    }

    // Any answer but the pending one times the client out.
    fn answer(&mut self, id: i64, now: Instant) -> Result<()> {
        if self.pending != Some(id) {
            return Err(kick(TIMED_OUT));
        }
        let ms = now.duration_since(self.sent).as_millis().min(60_000) as i32;
        self.latency = (self.latency * 3 + ms) / 4;
        self.pending = None;
        Ok(())
    }
}

/// How far a configuration came.
struct Stage {
    task: Task,
    rate: RateTracker,
    done: Configured,
}

async fn configuration(
    net: &Net,
    r: &mut Reader,
    w: &mut Writer,
    rate: RateTracker,
    joined: &Joined,
    talk: &mut Talk,
) -> Result<Configured> {
    let done = Configured {
        info: default_info(),
        about: About::default(),
        latency: 0,
        place: None,
    };
    let shown = done.shown(joined);
    net.hook(move |h| h.begin(&shown)).await;
    let mut brand = Vec::new();
    write_string(&mut brand, "Magnetite");
    w.push(&CustomPayloadOut {
        channel: "minecraft:brand".into(),
        data: brand,
    });
    if let Some(data) = net.live.channels() {
        w.push(&CustomPayloadOut {
            channel: REGISTER.into(),
            data,
        });
    }
    let (links, shown) = (net.live.links(), done.shown(joined));
    let given = links.clone();
    let links = net.hook(move |h| h.links(&shown, given)).await;
    let links = links.unwrap_or_else(|| net.live.links());
    if !links.is_empty() {
        w.push(&ServerLinksConfig { links });
    }
    w.push(&UpdateEnabledFeatures {
        features: vec!["minecraft:vanilla".into()],
    });
    w.push(&SelectKnownPacksOut {
        packs: vec![core_pack()],
    });
    w.flush().await?;
    let stage = Stage {
        task: Task::Registries,
        rate,
        done,
    };
    settle(net, r, w, joined, talk, stage).await
}

// Runs the configuration until the client wants to play.
async fn settle(
    net: &Net,
    r: &mut Reader,
    w: &mut Writer,
    joined: &Joined,
    talk: &mut Talk,
    stage: Stage,
) -> Result<Configured> {
    use magnetite_data::packets::configuration::serverbound as sb;
    let Stage {
        mut task,
        mut rate,
        mut done,
    } = stage;
    let mut keep = KeepAlive {
        sent: Instant::now(),
        pending: None,
        latency: done.latency,
    };
    let mut last_read = Instant::now();
    let mut second = tokio::time::interval(Duration::from_secs(1));
    second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let (id, body) = tokio::select! {
            packet = read(net, r, &mut rate) => packet?,
            _ = second.tick() => {
                let now = Instant::now();
                // A silent client is dropped without a reason.
                if now.duration_since(last_read) >= READ_TIMEOUT {
                    return Err(timed_out());
                }
                if let Some(id) = keep.due(now)? {
                    w.send(&config::KeepAlive { id }).await?;
                }
                continue;
            }
            step = talk.step() => {
                match step {
                    Step::Order(Order::Kick(reason)) => return Err(kick_with(reason)),
                    // The client already waits for play packets.
                    Step::Order(_) if task == Task::Join => {}
                    Step::Order(Order::Return) if task == Task::Idle => {
                        task = return_to_world(net, w, joined, &done, talk);
                    }
                    Step::Order(Order::Return) => {}
                    Step::Order(Order::Send(packet)) => w.push_raw(&packet),
                    Step::Order(Order::AskCookie(key)) => {
                        talk.ask(&key);
                        w.push(&CookieRequestConfig { key });
                    }
                    Step::Done(place) => {
                        done.place = place;
                        w.push(&FinishConfigurationOut);
                        task = Task::Join;
                    }
                }
                w.flush().await?;
                continue;
            }
        };
        last_read = Instant::now();
        if id == sb::COOKIE_RESPONSE {
            let cookie: CookieResponseConfig = decode_exact(&body)?;
            if !talk.asked(&cookie.key) {
                return Err(kick(UNEXPECTED_QUERY));
            }
            let (key, data) = (cookie.key, cookie.payload.map(|b| b.0));
            talk.answer(net, Answer::Cookie { key, data }).await;
            continue;
        }
        if id == sb::RESOURCE_PACK {
            let answer: ResourcePackConfig = decode_exact(&body)?;
            let (id, action) = (answer.id, answer.action);
            if pack_refused(net, &joined.caller.profile.name, id, action) {
                return Err(kick(PACK_NEEDED));
            }
            // Only the server pack is a task of its own.
            let ours = task == Task::Pack && net.live.pack().is_some_and(|p| p.id == id);
            if !ours {
                talk.answer(net, Answer::Pack { id, action }).await;
                continue;
            }
            // Any answer but accepted or downloaded ends the pack task.
            if !matches!(action, PACK_ACCEPTED | PACK_DOWNLOADED) {
                task = start_plugins(net, w, joined, &done, talk);
                w.flush().await?;
            }
            continue;
        }
        if id == sb::CUSTOM_CLICK_ACTION {
            let click: CustomClickActionConfig = decode_exact(&body)?;
            tracing::debug!(
                "Received custom click action {} with payload {:?}",
                click.id,
                click.payload.0
            );
            let (id, payload) = (click.id, click.payload.0);
            talk.answer(net, Answer::Click { id, payload }).await;
            continue;
        }
        match config::Inbound::decode(id, &body)? {
            config::Inbound::ClientInformation(i) => done.info = i,
            config::Inbound::CustomPayload(p) => {
                if p.data.len() > MAX_PAYLOAD {
                    return Err(decoder_error(&format!(
                        "Payload may not be larger than {MAX_PAYLOAD} bytes"
                    )));
                }
                if let Err(e) = done.about.read(&p.channel, &p.data) {
                    log_bad_payload(&p.channel, &e);
                    return Err(kick_text(BAD_PAYLOAD));
                }
                if net.hears_messages(joined.caller.id) {
                    let shown = done.shown(joined);
                    net.hook(move |h| h.message(&shown, &p.channel, &p.data))
                        .await;
                }
            }
            config::Inbound::SelectKnownPacks(p) => {
                task.finish(Task::Registries)?;
                // Vanilla trusts the core pack only when the reply matches the offer exactly.
                let known = p.packs == [core_pack()];
                for packet in registry_packets(known).iter() {
                    w.push_raw(packet);
                }
                w.push_raw(tags_packet());
                let text = net.live.code_of_conduct(&done.info.language);
                let (given, shown) = (text.clone(), done.shown(joined));
                let settled = net.hook(move |h| h.conduct(&shown, given)).await;
                task = match settled.unwrap_or(text) {
                    Some(text) => {
                        w.push(&CodeOfConduct { text });
                        Task::Conduct
                    }
                    None => start_pack(net, w, joined, &done, talk),
                };
                w.flush().await?;
            }
            config::Inbound::AcceptCodeOfConduct => {
                task.finish(Task::Conduct)?;
                task = start_pack(net, w, joined, &done, talk);
                w.flush().await?;
            }
            config::Inbound::Finish => {
                task.finish(Task::Join)?;
                done.latency = keep.latency;
                return Ok(done);
            }
            config::Inbound::KeepAlive(id) => keep.answer(id, Instant::now())?,
            config::Inbound::Other(id) if !(0..=sb::ACCEPT_CODE_OF_CONDUCT).contains(&id) => {
                return Err(decoder_error(&format!("Received unknown packet id {id}")));
            }
            config::Inbound::Other(_) => {}
        }
    }
}

// Offers the server resource pack when there is one.
fn start_pack(
    net: &Net,
    w: &mut Writer,
    joined: &Joined,
    done: &Configured,
    talk: &mut Talk,
) -> Task {
    match net.live.pack() {
        Some(p) => {
            w.push(&ResourcePackPushConfig {
                id: p.id,
                url: p.url,
                hash: p.hash,
                required: p.required,
                prompt: p.prompt,
            });
            Task::Pack
        }
        None => start_plugins(net, w, joined, done, talk),
    }
}

// Runs the configuration listeners of plugins when there are any.
fn start_plugins(
    net: &Net,
    w: &mut Writer,
    joined: &Joined,
    done: &Configured,
    talk: &mut Talk,
) -> Task {
    if talk.hold(net, || done.shown(joined)) {
        return Task::Plugins;
    }
    w.push(&FinishConfigurationOut);
    Task::Join
}

// Settles where a player who came back enters and lets the client play.
fn return_to_world(
    net: &Net,
    w: &mut Writer,
    joined: &Joined,
    done: &Configured,
    talk: &mut Talk,
) -> Task {
    if talk.place(net, || done.shown(joined)) {
        return Task::Plugins;
    }
    w.push(&FinishConfigurationOut);
    Task::Join
}

/// Resource pack answer of a client that declined the pack.
const PACK_DECLINED: i32 = 1;
/// Resource pack answer of a client that accepted the pack.
const PACK_ACCEPTED: i32 = 3;
/// Resource pack answer of a client that downloaded the pack.
const PACK_DOWNLOADED: i32 = 4;

// A declined pack kicks the player when the server pack is required.
fn pack_refused(net: &Net, name: &str, id: Uuid, action: i32) -> bool {
    let refused = action == PACK_DECLINED && net.live.pack_required();
    if refused {
        tracing::info!("Disconnecting {name} due to resource pack {id} rejection");
    }
    refused
}

/// What the writer does after a message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    More,
    Close,
    Leave,
    Hooked,
}

// The id of a packet somebody listens for and its body.
fn heard<'a>(ears: &dyn PacketTap, outbound: bool, packet: &'a [u8]) -> Option<(i32, &'a [u8])> {
    let mut body = packet;
    let id = magnetite_protocol::read_varint(&mut body).ok()?;
    ears.wants(outbound, id).then_some((id, body))
}

// Queues what the listeners leave of a packet.
fn put_heard(w: &mut Writer, link: &Link, ears: &dyn PacketTap, packet: &[u8]) -> bool {
    let Some((id, body)) = heard(ears, true, packet) else {
        return false;
    };
    match ears.outbound(link, id, body) {
        crate::TapVerdict::Pass => w.push_raw(packet),
        crate::TapVerdict::Cancel => {}
        crate::TapVerdict::Replace(b) => w.push_raw(&b),
    }
    true
}

fn put(m: Out, w: &mut Writer, link: &Link, ears: Option<&dyn PacketTap>) -> After {
    let ears = ears.filter(|e| e.active(true));
    let one = |w: &mut Writer, p: &Arc<Vec<u8>>| {
        if !ears.is_some_and(|e| put_heard(w, link, e, p)) {
            w.push_arc(p);
        }
    };
    match m {
        Out::Packet(b) => one(w, &b),
        Out::Unheard(b) => w.push_arc(&b),
        Out::Batch(b) => {
            if ears.is_some_and(|e| b.iter().any(|p| heard(e, true, p).is_some())) {
                b.iter().for_each(|p| one(w, p));
            } else {
                w.push_batch(&b);
            }
        }
        Out::Burst(mut b) => {
            w.hold(b.ticket.take());
            b.for_each(|frame, shared| match shared {
                Some(p) => one(w, p),
                None => {
                    if !ears.is_some_and(|e| put_heard(w, link, e, frame)) {
                        w.push_raw(frame);
                    }
                }
            });
        }
        Out::Close(b) => {
            w.push_raw(&b);
            return After::Close;
        }
        Out::Leave(b) => {
            w.push_raw(&b);
            return After::Leave;
        }
        Out::Hooked => return After::Hooked,
    }
    After::More
}

// Lets everything from here on pass a pipeline that hooked the connection late.
fn switch(w: &mut Writer, late: &LateState) {
    if let Some((wire, down)) = late.take_writer() {
        let socket = std::mem::replace(w, Writer::wire(wire.clone()));
        tokio::spawn(crate::pipe::socket_writer(socket, down, wire));
    }
}

// Runs a player in the game. Returns the connection when the player goes back to configuration.
async fn play_phase(
    net: &Arc<Net>,
    mut r: Reader,
    mut w: Writer,
    joined: &Joined,
    done: Configured,
) -> Result<Option<Back>> {
    let Configured {
        info,
        mut about,
        latency,
        place,
    } = done;
    let mut settings = info.clone();
    let caller = joined.caller.clone();
    let (tx, mut rx) = mpsc::unbounded_channel::<Out>();
    switch(&mut w, &caller.route.0);
    // A pipeline that hooked the handshake learns that play packets follow.
    w.enter_play();
    let mut chat = ChatState::new(caller.profile.id);
    if let Some(key) = joined.key.clone() {
        chat.set_forwarded_key(key);
    }
    let link = Arc::new(Link {
        connection: caller.id,
        profile: caller.profile,
        inbound: Default::default(),
        out: tx,
        closed: AtomicBool::new(false),
        leaving: AtomicBool::new(false),
        left: Default::default(),
        keepalive_ack: AtomicI64::new(0),
        latency: AtomicI32::new(latency),
        chunks: ChunkPace::default(),
        addr: caller.addr,
        haproxy_address: caller.haproxy,
        virtual_host: caller.virtual_host,
        brand: parking_lot::Mutex::new(about.brand().to_owned()),
        channels: about.channels().clone(),
        chat: parking_lot::Mutex::new(chat),
        allows_listing: AtomicBool::new(info.allows_listing),
        chat_visibility: AtomicI32::new(info.chat_visibility),
        text_filtering: AtomicBool::new(info.text_filtering),
        client_view: AtomicI32::new(i32::from(info.view_distance)),
        chat_synced: AtomicBool::new(false),
        quit_reason: std::sync::atomic::AtomicU8::new(0),
        kicks: net.kicks.clone(),
        asked: Arc::default(),
        entity_id: AtomicI32::new(-1),
        last_action: parking_lot::Mutex::new(Instant::now()),
        transferred: caller.transferred,
        cookie_wait: parking_lot::Mutex::default(),
        cookies: parking_lot::Mutex::default(),
        won_game: AtomicBool::new(false),
        tap: net.tap.get().cloned(),
        late: caller.route.0,
        flight: Some(Arc::default()),
        answers: Default::default(),
        holds: AtomicBool::new(false),
        held: Default::default(),
    });
    let (threshold, encrypted) = w.codec();
    link.late.set_codec(threshold, encrypted);
    net.joins.push(Join {
        link: link.clone(),
        info,
        place,
    });

    let writer_link = link.clone();
    let writer_net = net.clone();
    // Told once nobody reads from this connection anymore.
    let over = Arc::new(tokio::sync::Notify::new());
    let writer_over = over.clone();
    let writer = tokio::spawn(async move {
        let ended = writer_over.notified();
        tokio::pin!(ended);
        loop {
            let msg = tokio::select! {
                m = rx.recv() => m,
                _ = &mut ended => None,
            };
            let Some(msg) = msg else { break };
            let ears = writer_net.ears.get().map(|e| &**e);
            let mut after = put(msg, &mut w, &writer_link, ears);
            while after == After::More
                && let Ok(m) = rx.try_recv()
            {
                after = put(m, &mut w, &writer_link, ears);
            }
            // A client that stops reading must not hold the socket.
            let sent = tokio::select! {
                r = w.flush() => r.is_ok(),
                _ = &mut ended => false,
            };
            if !sent || after == After::Close {
                break;
            }
            if after == After::Leave {
                return Some(w);
            }
            // A plugin hooked the passive channel.
            if after == After::Hooked {
                switch(&mut w, &writer_link.late);
            }
        }
        w.shutdown().await;
        writer_link.close();
        None
    });

    let result = async {
        let mut rate = RateTracker::new();
        let mut activity = Activity::new();
        let mut last_read = Instant::now();
        let mut second = tokio::time::interval(Duration::from_secs(1));
        second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            // The client waits until it read the answers and the game caught up.
            while link.holds_reader() {
                tokio::time::sleep(FLOOD_PAUSE).await;
                last_read = Instant::now();
            }
            // Nothing a kicked player sent counts any more.
            if link.is_closed() && !link.is_leaving() {
                return Ok::<_, anyhow::Error>(false);
            }
            let (mut id, mut body) = tokio::select! {
                packet = r.next() => packet?,
                _ = link.late.wake().notified() => {
                    if let Some((wire, up)) = link.late.take_reader() {
                        r.hook_late(wire, up);
                    }
                    continue;
                }
                _ = second.tick() => {
                    // Vanilla leaves players alone while the credits roll.
                    let secs = net.idle_timeout_secs.load(Ordering::Relaxed);
                    if secs > 0
                        && !link.is_leaving()
                        && !link.won_game.load(Ordering::Relaxed)
                        && link.idle() > Duration::from_secs(secs as u64)
                    {
                        let reason = Component::translate("multiplayer.disconnect.idling", vec![]);
                        if link.expel(reason, "IDLING") {
                            return Ok(false);
                        }
                        link.acted();
                    }
                    // A silent client is dropped without a reason.
                    if last_read.elapsed() >= READ_TIMEOUT {
                        return Err(timed_out());
                    }
                    if link.is_closed() && !link.is_leaving() {
                        return Ok(false);
                    }
                    continue;
                }
            };
            last_read = Instant::now();
            // Packets count before any listener runs for them.
            if net.config.rate_limit > 0 && rate.exceeded(Instant::now(), net.config.rate_limit) {
                tracing::warn!("{} exceeded rate-limit", link.profile.name);
                link.disconnect(Component::translate(
                    "disconnect.exceeded_packet_rate",
                    vec![],
                ));
                return Ok(false);
            }
            let mut dropped = false;
            for tap in [net.tap.get(), net.ears.get()].into_iter().flatten() {
                if !tap.active(false) || !tap.wants(false, id) {
                    continue;
                }
                match tap.inbound(&link, id, &body) {
                    crate::TapVerdict::Pass => {}
                    crate::TapVerdict::Cancel => {
                        dropped = true;
                        break;
                    }
                    crate::TapVerdict::Replace(b) => {
                        if let Ok(packet) = split_id(b) {
                            (id, body) = packet;
                        }
                    }
                }
            }
            if dropped {
                continue;
            }
            if id == magnetite_data::packets::play::serverbound::CONFIGURATION_ACKNOWLEDGED {
                let _: play::ConfigurationAcknowledged = decode_exact(&body)?;
                if link.is_leaving() {
                    return Ok(true);
                }
                return Err(illegal_state(
                    "Client acknowledged config, but none was requested",
                ));
            }
            // The player is out of the game already.
            if link.is_leaving() {
                continue;
            }
            // A cookie the server asked for is an answer.
            if id == magnetite_data::packets::play::serverbound::COOKIE_RESPONSE {
                let asked = answer_cookie(&link, &body);
                let reason = Component::translate(UNEXPECTED_QUERY, vec![]);
                if !asked && link.expel(reason, "INVALID_COOKIE") {
                    return Ok(false);
                }
                continue;
            }
            check_play(id, &body)?;
            // Vanilla answers a ping right on the network thread.
            if id == magnetite_data::packets::play::serverbound::PING_REQUEST {
                let p: play::PingRequestPlay = decode_exact(&body)?;
                link.answer(&play::PongResponsePlay { time: p.time });
                continue;
            }
            if id == magnetite_data::packets::play::serverbound::RESOURCE_PACK {
                let answer: play::ResourcePackPlay = decode_exact(&body)?;
                let name = &link.profile.name;
                if pack_refused(net, name, answer.id, answer.action)
                    && link.expel(
                        Component::translate(PACK_NEEDED, vec![]),
                        "RESOURCE_PACK_REJECTION",
                    )
                {
                    return Ok(false);
                }
            }
            if handle_chat(net, &link, id, &body)? {
                // Signed chat and commands count as activity.
                use magnetite_data::packets::play::serverbound as sb;
                let hidden = link.chat_visibility.load(Ordering::Relaxed) == 2;
                if id == sb::CHAT_COMMAND_SIGNED || (id == sb::CHAT && !hidden) {
                    link.acted();
                }
                continue;
            }
            let packet = play::Inbound::decode(id, &body)?;
            if activity.note(&packet) {
                link.acted();
            }
            if activity.respawned {
                activity.respawned = false;
                link.won_game.store(false, Ordering::Relaxed);
            }
            match &packet {
                play::Inbound::Chat(c) => {
                    if illegal_chat(&c.message) {
                        if link.expel(illegal_reason(), ILLEGAL) {
                            return Ok(false);
                        }
                        continue;
                    }
                    if spammed(net, &link, false) {
                        return Ok(false);
                    }
                    if chat_hidden(&link) {
                        continue;
                    }
                    link.acted();
                }
                play::Inbound::ChatCommand(c) => {
                    if illegal_chat(c) {
                        if link.expel(illegal_reason(), ILLEGAL) {
                            return Ok(false);
                        }
                        continue;
                    }
                    if spammed(net, &link, true) {
                        return Ok(false);
                    }
                    if net.enforce_secure_chat() && !net.signable_arguments(c).is_empty() {
                        send_red(&link, "chat.disabled.invalid_command_signature");
                        continue;
                    }
                }
                play::Inbound::ClientInformation(i) => {
                    link.allows_listing
                        .store(i.allows_listing, Ordering::Relaxed);
                    link.chat_visibility
                        .store(i.chat_visibility, Ordering::Relaxed);
                    link.text_filtering
                        .store(i.text_filtering, Ordering::Relaxed);
                    link.client_view
                        .store(i32::from(i.view_distance), Ordering::Relaxed);
                    settings = i.clone();
                }
                _ => {}
            }
            match packet {
                play::Inbound::ChunkBatchReceived(rate) => link.chunks.confirmed(rate),
                play::Inbound::KeepAlive(id) => {
                    link.keepalive_ack.store(id, Ordering::Relaxed);
                    // The game sends the time in milliseconds as the id.
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as i64);
                    if let Ok(ms) = i32::try_from(now - id)
                        && (0..60_000).contains(&ms)
                    {
                        let old = link.latency.load(Ordering::Relaxed);
                        link.latency.store((old * 3 + ms) / 4, Ordering::Relaxed);
                    }
                }
                play::Inbound::CustomPayload(p) => {
                    let lists = p.channel == REGISTER || p.channel == UNREGISTER;
                    // The plugin side refuses broken channel lists.
                    if let Err(e) = about.read(&p.channel, &p.data)
                        && !lists
                    {
                        log_bad_payload(&p.channel, &e);
                        if link.expel(Component::text(BAD_PAYLOAD), "INVALID_PAYLOAD") {
                            return Ok(false);
                        }
                        continue;
                    }
                    about.brand().clone_into(&mut link.brand.lock());
                    link.inbound
                        .add(play::Inbound::CustomPayload(p), body.len());
                }
                p => link.inbound.add(p, body.len()),
            }
        }
    }
    .await;
    if matches!(result, Ok(true))
        && let Ok(Ok(Some(mut w))) = timeout(READ_TIMEOUT, writer).await
        && timeout(READ_TIMEOUT, link.left.notified()).await.is_ok()
    {
        switch(&mut w, &link.late);
        if let Some((wire, up)) = link.late.take_reader() {
            r.hook_late(wire, up);
        }
        let done = Configured {
            info: settings,
            about,
            latency: link.latency.load(Ordering::Relaxed),
            place: None,
        };
        return Ok(Some(Back {
            reader: r,
            writer: w,
            done,
        }));
    }
    link.late.abandon();
    if link.is_leaving() {
        net.lose(joined.caller.clone());
    }
    let mut kicked = link.is_closed();
    if let Err(e) = &result {
        let _ = link.quit_reason.compare_exchange(
            0,
            quit_kind(e),
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        if !kicked && let Some(reason) = fault_reason(e) {
            let bytes = play::DisconnectPlay { reason }.to_bytes();
            kicked = link.out.send(Out::Close(Arc::new(bytes))).is_ok();
        }
    }
    link.close();
    // A kicked client is read until it closes.
    if kicked {
        linger(&mut r).await;
    }
    over.notify_one();
    result.map(|_| None)
}

// Stores the answer to a cookie request. False when nobody asked for that key.
fn answer_cookie(link: &Link, body: &[u8]) -> bool {
    let Ok(answer) = decode_exact::<play::CookieResponsePlay>(body) else {
        return false;
    };
    let mut wait = link.cookie_wait.lock();
    let Some(at) = wait.iter().position(|k| *k == answer.key) else {
        return false;
    };
    wait.remove(at);
    link.cookies
        .lock()
        .push((answer.key, answer.payload.map(|p| p.0)));
    true
}

// Play packets vanilla refuses before handling them.
fn check_play(id: i32, body: &[u8]) -> Result<()> {
    use magnetite_data::packets::play::serverbound as sb;
    if id == sb::SET_GAME_RULE {
        let changes: play::SetGameRule = decode_exact(body)?;
        let known = |c: &play::RuleChange| {
            let rule = u32::try_from(c.rule).ok();
            rule.and_then(|r| magnetite_data::registries::GAME_RULE.name(r))
                .is_some()
        };
        if let Some(c) = changes.entries.iter().find(|c| !known(c)) {
            return Err(decoder_error(&format!("No value with id {}", c.rule)));
        }
    }
    if id != sb::CUSTOM_PAYLOAD {
        return Ok(());
    }
    let mut r = body;
    read_string(&mut r, 32767)?;
    if r.len() > MAX_PAYLOAD {
        return Err(decoder_error(&format!(
            "Payload may not be larger than {MAX_PAYLOAD} bytes"
        )));
    }
    Ok(())
}

/// Packets per second.
struct RateTracker {
    average: f32,
    count: u32,
    window: Instant,
}

impl RateTracker {
    fn new() -> Self {
        Self {
            average: 0.0,
            count: 0,
            window: Instant::now(),
        }
    }

    // Counts a packet and tells whether the average passed the limit.
    fn exceeded(&mut self, now: Instant, limit: u32) -> bool {
        self.count += 1;
        let mut steps = 0;
        while now.duration_since(self.window) >= Duration::from_secs(1) {
            self.average = self.average * 0.75 + self.count as f32 * 0.25;
            self.count = 0;
            self.window += Duration::from_secs(1);
            steps += 1;
            if steps == 16 {
                self.window = now;
                break;
            }
        }
        self.average > limit as f32
    }
}

/// Time of the last player action for the idle timeout.
struct Activity {
    pos: Option<[f64; 3]>,
    vehicle: Option<[f64; 3]>,
    // The client asked to respawn.
    respawned: bool,
}

impl Activity {
    fn new() -> Self {
        Self {
            pos: None,
            vehicle: None,
            respawned: false,
        }
    }

    // Movement counts past the vanilla threshold.
    fn moved(last: &mut Option<[f64; 3]>, now: [f64; 3]) -> bool {
        let far = last.is_some_and(|p| {
            let d = [now[0] - p[0], now[1] - p[1], now[2] - p[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 9.999999747378752e-6
        });
        *last = Some(now);
        far
    }

    // True when the packet counts as an action.
    fn note(&mut self, p: &play::Inbound) -> bool {
        use magnetite_data::packets::play::serverbound as sb;
        use play::Inbound as I;
        match p {
            I::Move(m) => m.pos.is_some_and(|pos| Self::moved(&mut self.pos, pos)),
            // A teleport moves the player without counting.
            I::AcceptTeleportation(t) => {
                self.pos = Some([t.x, t.y, t.z]);
                false
            }
            I::SetCarriedItem(s) => (0..9).contains(&s.slot),
            I::PlayerInput(_)
            | I::Punch
            | I::PlayerCommand { .. }
            | I::Attack(_)
            | I::Interact(_)
            | I::ChatCommand(_) => true,
            I::Other(id, body) => match *id {
                sb::MOVE_VEHICLE => {
                    vehicle_pos(body).is_some_and(|pos| Self::moved(&mut self.vehicle, pos))
                }
                sb::CLIENT_COMMAND => {
                    self.respawned |= body.first() == Some(&0);
                    true
                }
                sb::PLAYER_ACTION
                | sb::USE_ITEM_ON
                | sb::USE_ITEM
                | sb::SPECTATOR_ACTION
                | sb::CONTAINER_CLICK
                | sb::PLACE_RECIPE
                | sb::CONTAINER_BUTTON_CLICK
                | sb::SIGN_UPDATE => true,
                _ => false,
            },
            _ => false,
        }
    }
}

// Position at the start of a vehicle move.
fn vehicle_pos(body: &[u8]) -> Option<[f64; 3]> {
    let mut r = body;
    Some([
        f64::decode(&mut r).ok()?,
        f64::decode(&mut r).ok()?,
        f64::decode(&mut r).ok()?,
    ])
}

// Vanilla allows every character from space up.
fn illegal_chat(s: &str) -> bool {
    s.chars().any(|c| c == '\u{a7}' || c < ' ' || c == '\u{7f}')
}

fn send_red(link: &Link, key: &str) {
    link.answer(&play::SystemChat {
        message: Component::translate(key, vec![]).color(magnetite_text::NamedColor::Red),
        overlay: false,
    });
}

// Hidden chat refuses messages with a note.
fn chat_hidden(link: &Link) -> bool {
    let hidden = link.chat_visibility.load(Ordering::Relaxed) == 2;
    if hidden {
        send_red(link, "chat.disabled.options");
    }
    hidden
}

// Counts a message for the spam kick.
fn spammed(net: &Net, link: &Link, command: bool) -> bool {
    let seconds = if command {
        net.config.command_spam_seconds
    } else {
        net.config.chat_spam_seconds
    };
    let over = link.chat.lock().spam(command, Instant::now(), seconds);
    if over && !net.is_op(&link.profile.id) {
        return link.expel(Component::translate("disconnect.spam", vec![]), "SPAM");
    }
    false
}

fn illegal_reason() -> Component {
    Component::translate("multiplayer.disconnect.illegal_characters", vec![])
}

fn validation_failed() -> Component {
    Component::translate("multiplayer.disconnect.chat_validation_failed", vec![])
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// Up to twelve random listed players. Answers an old client ping after the plugin event.
async fn legacy_ping(net: &Net, mut stream: TcpStream, addr: SocketAddr) -> Result<()> {
    let asked = legacy::read(&mut stream).await?;
    let (motd, raw) = net.live.motd();
    let mut s = crate::ping::Status {
        motd: motd.to_json().to_string(),
        online: net.status.online() as i32,
        max: net.live.max_players() as i32,
        version: VERSION_NAME.to_owned(),
        protocol: 127,
        favicon: String::new(),
        contact: String::new(),
        sample: Vec::new(),
        hide_players: false,
    };
    let before = s.motd.clone();
    if let Some(hook) = net.ping_hook().cloned() {
        let client = crate::ping::Client {
            addr,
            host: &asked.host,
            port: asked.port,
            protocol: asked.protocol,
        };
        let payload = crate::ping::payload(&client, &s);
        let answer = tokio::task::spawn_blocking(move || hook.ping(&payload))
            .await
            .ok()
            .flatten();
        if let Some(a) = answer
            && !crate::ping::apply(&a, &mut s)
        {
            return Ok(());
        }
    }
    // The configured text keeps its codes unless a listener wrote a new message.
    let text = if s.motd == before {
        raw.replace('\0', "")
    } else {
        legacy::legacy_text(&s.motd).replace('\0', "")
    };
    let a = legacy::Answer {
        motd: &text,
        online: s.online,
        max: s.max,
        version: &s.version,
        protocol: s.protocol,
    };
    timeout(READ_TIMEOUT, legacy::answer(stream, &asked, &a))
        .await
        .context("the answer timed out")??;
    Ok(())
}

fn status_sample(net: &Net) -> Vec<(String, Uuid)> {
    use rand::RngExt;
    let links = net.listing.lock();
    let take = links.len().min(12);
    let offset = rand::rng().random_range(0..=links.len() - take);
    let mut out: Vec<(String, Uuid)> = links[offset..offset + take]
        .iter()
        .map(|l| {
            if l.allows_listing.load(Ordering::Relaxed) {
                (l.profile.name.clone(), l.profile.id)
            } else {
                ("Anonymous Player".to_owned(), Uuid::nil())
            }
        })
        .collect();
    use rand::seq::SliceRandom;
    out.shuffle(&mut rand::rng());
    out
}

// Signed chat packets are handled here once Mojang keys are known. True means handled.
fn handle_chat(net: &Net, link: &Arc<Link>, id: i32, body: &[u8]) -> Result<bool> {
    use magnetite_data::packets::play::serverbound as sb;
    use magnetite_protocol::packets::play::{
        Chat, ChatAck, ChatCommandSigned, ChatIn, ChatSessionUpdate, SystemChat,
    };
    let Some(services) = net.service_keys() else {
        return Ok(false);
    };
    let refuse = |r: crate::chat::Refusal| {
        link.answer(&SystemChat {
            message: r.component().color(magnetite_text::NamedColor::Red),
            overlay: false,
        });
    };
    match id {
        sb::CHAT_ACK => {
            let ack: ChatAck = decode_exact(body)?;
            if let Err(e) = link.chat.lock().apply_offset(ack.offset) {
                tracing::error!("{}: bad chat acknowledgement, {e}", link.profile.name);
                link.expel(validation_failed(), CHAT_FAILED);
            }
        }
        sb::CHAT_SESSION_UPDATE => {
            let u: ChatSessionUpdate = decode_exact(body)?;
            let data = SessionData {
                id: u.session_id,
                expires_at: u.expires_at,
                key: u.public_key,
                key_signature: u.key_signature,
            };
            match link.chat.lock().update_session(data, services) {
                SessionChange::Accepted => {
                    net.chat_events.push(link.clone());
                }
                SessionChange::Unchanged => {}
                SessionChange::Kick(key) => {
                    let cause = if key.ends_with("expired_public_key") {
                        "EXPIRED_PROFILE_PUBLIC_KEY"
                    } else {
                        "INVALID_PUBLIC_KEY_SIGNATURE"
                    };
                    link.expel(Component::translate(key, vec![]), cause);
                }
            }
        }
        sb::CHAT => {
            let c: ChatIn = decode_exact(body)?;
            let seen = match link.chat.lock().apply_update(&c.last_seen) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("{}: bad last seen update, {e}", link.profile.name);
                    link.expel(validation_failed(), CHAT_FAILED);
                    return Ok(true);
                }
            };
            if illegal_chat(&c.message) {
                link.expel(illegal_reason(), ILLEGAL);
                return Ok(true);
            }
            // Messages count even when they are refused.
            if spammed(net, link, false) || chat_hidden(link) {
                return Ok(true);
            }
            let verified = {
                let mut st = link.chat.lock();
                if st.session().is_some() {
                    let sig = c.signature.as_ref().map(|s| &s.0);
                    st.unpack(&c.message, c.timestamp, c.salt, sig, &seen, now_ms())
                } else if net.enforce_secure_chat() {
                    Err(crate::chat::Refusal::MissingProfileKey)
                } else {
                    Ok(Verified::unsigned(&c.message))
                }
            };
            match verified {
                Ok(v) => {
                    link.chat.lock().push_verified(v);
                    link.inbound.add(
                        play::Inbound::Chat(Chat {
                            message: c.message,
                            timestamp: c.timestamp,
                        }),
                        body.len(),
                    );
                }
                Err(r) => {
                    tracing::warn!("{}: chat refused, {}", link.profile.name, r.key());
                    refuse(r);
                }
            }
        }
        sb::CHAT_COMMAND_SIGNED => {
            let c: ChatCommandSigned = decode_exact(body)?;
            let seen = match link.chat.lock().apply_update(&c.last_seen) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("{}: bad last seen update, {e}", link.profile.name);
                    link.expel(validation_failed(), CHAT_FAILED);
                    return Ok(true);
                }
            };
            if illegal_chat(&c.command) {
                link.expel(illegal_reason(), ILLEGAL);
                return Ok(true);
            }
            if spammed(net, link, true) {
                return Ok(true);
            }
            let signable = net.signable_arguments(&c.command);
            let sigs: Vec<(String, crate::chat::Sig)> = c
                .arguments
                .0
                .iter()
                .map(|a| (a.name.clone(), a.signature.0))
                .collect();
            let result = link.chat.lock().unpack_command(
                &signable,
                &sigs,
                crate::chat::SignedStamp {
                    timestamp: c.timestamp,
                    salt: c.salt,
                    last_seen: &seen,
                },
                net.enforce_secure_chat(),
                now_ms(),
            );
            match result {
                Ok(()) => {
                    link.chat.lock().keep_command(&c.command);
                    link.inbound
                        .add(play::Inbound::ChatCommand(c.command), body.len());
                }
                Err(crate::chat::CommandRefusal::Chat(r)) => refuse(r),
                Err(crate::chat::CommandRefusal::Signature) => {
                    send_red(link, "chat.disabled.invalid_command_signature")
                }
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::configure::ConnectionHook;
    use magnetite_protocol::crypto::StreamKey;
    use magnetite_protocol::packets::ServerLinkEntry;
    use magnetite_protocol::types::ByteArray;
    use std::sync::OnceLock;
    use std::sync::atomic::AtomicU64;

    type Payloads = (Arc<Vec<Vec<u8>>>, &'static [u8]);

    // The payloads before any test adds entries of its own.
    fn clean_payloads() -> &'static Payloads {
        static CLEAN: OnceLock<Payloads> = OnceLock::new();
        CLEAN.get_or_init(registry_payloads)
    }

    #[test]
    fn a_reset_connection_is_an_error_and_a_closed_one_is_not() {
        use std::io::ErrorKind::{ConnectionReset, InvalidData, TimedOut, UnexpectedEof};
        let of = |k| quit_kind(&std::io::Error::from(k).into());
        assert_eq!(of(UnexpectedEof), Link::QUIT_DISCONNECTED);
        assert_eq!(of(ConnectionReset), Link::QUIT_ERROR);
        assert_eq!(of(InvalidData), Link::QUIT_ERROR);
        assert_eq!(of(TimedOut), Link::QUIT_TIMED_OUT);
        assert_eq!(quit_kind(&decoder_error("x")), Link::QUIT_ERROR);
    }

    #[test]
    fn registry_payloads_carry_full_entries() {
        let (registries, tags) = clean_payloads();
        let added = b"session_test";
        let clean = |p: &Vec<u8>| p.windows(added.len()).all(|w| w != added);
        assert!(registries.iter().all(clean));
        assert!(registries.len() > 10);
        // Paper's raw chat type comes last among the chat types.
        let chat = network::registry("minecraft:chat_type").unwrap();
        assert_eq!(raw_chat_type_id() as usize, chat.entries.len());
        let packets = registry_packets(true);
        let raw = packets
            .iter()
            .find(|p| p.windows(17).any(|w| w == b"minecraft:chat_ty"))
            .expect("a chat type packet");
        assert!(raw.windows(13).any(|w| w == RAW_CHAT_TYPE.as_bytes()));
        assert!(registries.iter().all(|p| p.first() == Some(&7)));
        assert!(!tags.is_empty());
        // Writes the payloads for the vanilla codec checks when asked.
        if let Ok(path) = std::env::var("MAGNETITE_REGISTRY_PAYLOADS_OUT") {
            let mut out = Vec::new();
            for p in registries.iter().map(Vec::as_slice).chain([*tags]) {
                out.extend_from_slice(&(p.len() as u32).to_le_bytes());
                out.extend_from_slice(p);
            }
            std::fs::write(path, out).unwrap();
        }
    }

    #[test]
    fn rate_average_decays_like_vanilla() {
        let t0 = Instant::now();
        let mut r = RateTracker::new();
        for _ in 0..100 {
            assert!(!r.exceeded(t0, 40));
        }
        // The next packet closes the window and the average is 25.
        assert!(!r.exceeded(t0 + Duration::from_millis(1100), 40));
        let mut over = false;
        for sec in 2..6u64 {
            for _ in 0..200 {
                over |= r.exceeded(t0 + Duration::from_millis(sec * 1000 + 100), 40);
            }
        }
        assert!(over);
    }

    #[test]
    fn idle_ignores_housekeeping() {
        let mut a = Activity::new();
        assert!(!a.note(&play::Inbound::KeepAlive(1)));
        assert!(!a.note(&play::Inbound::ClientTickEnd));
        assert!(a.note(&play::Inbound::Punch));
    }

    #[test]
    fn idle_counts_movement_like_vanilla() {
        let mv = |pos: Option<[f64; 3]>, rot: Option<[f32; 2]>| {
            play::Inbound::Move(play::MovePlayer {
                pos,
                rot,
                on_ground: true,
                horizontal_collision: false,
            })
        };
        let mut a = Activity::new();
        a.note(&mv(Some([0.5, 64.0, 0.5]), None));
        // Turning on the spot and tiny steps do not count.
        assert!(!a.note(&mv(None, Some([90.0, 10.0]))));
        assert!(!a.note(&mv(Some([0.501, 64.0, 0.5]), Some([0.0, 0.0]))));
        // The position after a teleport is a new start.
        assert!(!a.note(&play::Inbound::AcceptTeleportation(
            play::AcceptTeleportation {
                id: 1,
                x: 100.0,
                y: 70.0,
                z: 100.0,
                yaw: 0.0,
                pitch: 0.0,
            },
        )));
        assert!(!a.note(&mv(Some([100.0, 70.0, 100.0]), None)));
        assert!(a.note(&mv(Some([100.2, 70.0, 100.0]), None)));
        assert!(
            !a.note(&play::Inbound::SetCarriedItem(play::SetCarriedItem {
                slot: 12,
            }))
        );
        assert!(
            !a.note(&play::Inbound::CommandSuggestion(play::CommandSuggestion {
                id: 1,
                command: "/he".into(),
            }))
        );
        assert!(a.note(&play::Inbound::Other(
            magnetite_data::packets::play::serverbound::CLIENT_COMMAND,
            vec![0],
        )));
        assert!(a.respawned);
    }

    #[test]
    fn data_pack_biomes_reach_the_registry_sync() {
        clean_payloads();
        magnetite_data::biomes::add("session_test:glade", Default::default(), vec![10, 0]);
        let key = b"session_test:glade";
        for known in [true, false] {
            let packets = registry_packets(known);
            assert!(
                packets
                    .iter()
                    .any(|p| p.windows(key.len()).any(|w| w == key))
            );
        }
    }

    #[test]
    fn data_pack_enchantments_reach_the_registry_sync() {
        clean_payloads();
        let id = magnetite_data::network::add_pack_entry(
            "minecraft:enchantment",
            "session_test:heavy",
            serde_json::Value::Null,
            &[10, 0],
        )
        .unwrap();
        let reg = magnetite_data::network::registry("minecraft:enchantment").unwrap();
        assert_eq!(reg.id_of("session_test:heavy"), Some(id));
        let key = b"session_test:heavy";
        for known in [true, false] {
            let packets = registry_packets(known);
            assert!(
                packets
                    .iter()
                    .any(|p| p.windows(key.len()).any(|w| w == key))
            );
        }
    }

    struct NoOne;

    impl crate::StatusSource for NoOne {
        fn online(&self) -> usize {
            0
        }
    }

    pub(super) async fn listen() -> (Arc<Net>, SocketAddr) {
        listen_compressed(None).await
    }

    pub(super) async fn listen_compressed(
        compression_threshold: Option<usize>,
    ) -> (Arc<Net>, SocketAddr) {
        listen_with(|config| config.compression_threshold = compression_threshold).await
    }

    /// Listens with changed settings.
    pub(super) async fn listen_with(
        change: impl FnOnce(&mut crate::NetConfig),
    ) -> (Arc<Net>, SocketAddr) {
        let mut config = crate::NetConfig {
            bind: "127.0.0.1:0".parse().unwrap(),
            online_mode: false,
            compression_threshold: None,
            motd: Component::text("Hi"),
            max_players: 20,
            code_of_conduct: None,
            motd_raw: "Hi".into(),
            proxy: Default::default(),
            rate_limit: 0,
            prevent_proxy: false,
            enable_status: true,
            hide_online_players: false,
            enforce_secure_profile: false,
            accept_transfers: false,
            icon: None,
            status_contact: String::new(),
            legacy_status: true,
            allowed_connection_ids: Vec::new(),
            chat_spam_seconds: 0,
            command_spam_seconds: 0,
            limits: Default::default(),
        };
        change(&mut config);
        let net = Net::new(config, Arc::new(NoOne)).unwrap();
        // Without keys an online server would ask Mojang for them.
        net.set_service_keys(Vec::new());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(net.clone().listen(listener));
        (net, addr)
    }

    /// What a raw client encrypts with.
    pub(super) const CLIENT_KEY: StreamKey = StreamKey {
        key: [3; 16],
        iv: [4; 16],
    };
    /// What a raw client decrypts with.
    pub(super) const SERVER_KEY: StreamKey = StreamKey {
        key: [5; 16],
        iv: [6; 16],
    };

    /// What a raw client saw in configuration.
    #[derive(Debug, Default)]
    pub(super) struct Seen {
        pub name: String,
        pub ids: Vec<i32>,
        /// Plugin messages of the server.
        pub told: Vec<(String, Vec<u8>)>,
        pub conduct: Option<String>,
        pack: Option<ResourcePackPushConfig>,
        pub kicked: Option<String>,
        pub finished: bool,
    }

    // Logs in offline and walks configuration.
    async fn configure(addr: SocketAddr, language: &str, pack_answers: &[i32]) -> Seen {
        configure_halves(addr, language, pack_answers).await.0
    }

    // The same walk.
    pub(super) async fn configure_halves(
        addr: SocketAddr,
        language: &str,
        pack_answers: &[i32],
    ) -> (Seen, Reader, Writer) {
        walk(addr, language, pack_answers, &[]).await
    }

    /// The same walk of a client that sends plugin messages first.
    pub(super) async fn tell_and_configure(
        addr: SocketAddr,
        messages: &[(&str, &[u8])],
    ) -> (Seen, Reader, Writer) {
        walk(addr, "en_us", &[], messages).await
    }

    async fn walk(
        addr: SocketAddr,
        language: &str,
        pack_answers: &[i32],
        messages: &[(&str, &[u8])],
    ) -> (Seen, Reader, Writer) {
        use magnetite_data::packets::configuration::{clientbound as cb, serverbound as csb};
        use magnetite_data::packets::login::clientbound as lcb;
        use magnetite_protocol::packets::config::{FinishConfigurationIn, SelectKnownPacksIn};
        use magnetite_protocol::packets::handshake::Intention;
        use magnetite_protocol::packets::login::{LoginAcknowledged, OptionsApplied};
        let (mut r, mut w) = split(TcpStream::connect(addr).await.unwrap());
        w.push(&Intention {
            protocol: PROTOCOL_VERSION,
            host: "localhost".into(),
            port: addr.port(),
            intent: 2,
        });
        w.send(&LoginHello {
            name: "Tester".into(),
            uuid: Uuid::nil(),
        })
        .await
        .unwrap();
        let mut threshold = None;
        let mut seen = Seen::default();
        loop {
            let (id, body) = r.next().await.unwrap();
            if id == lcb::SETUP_COMPRESSION {
                threshold = Some(read_varint(&mut body.as_slice()).unwrap() as usize);
            } else if id == lcb::COOKIE_REQUEST {
                let CookieRequestLogin { key } = decode_exact(&body).unwrap();
                let payload = Some(ByteArray(vec![7]));
                w.send(&CookieResponseLogin { key, payload }).await.unwrap();
            } else if id == lcb::KEY {
                w.send(&KeyResponse {
                    client_key: vec![1],
                    signature: [2; 32],
                })
                .await
                .unwrap();
            } else if id == lcb::APPLY_OPTIONS {
                // An encrypted packet follows the answer at once.
                w.push(&OptionsApplied);
                w.enable_encryption(&CLIENT_KEY);
                r.enable_encryption(&SERVER_KEY);
                w.send(&LoginHello {
                    name: "Again".into(),
                    uuid: Uuid::nil(),
                })
                .await
                .unwrap();
            } else if id == lcb::LOGIN_DISCONNECT {
                let why: LoginDisconnect = decode_exact(&body).unwrap();
                seen.kicked = Some(why.reason_json);
                return (seen, r, w);
            } else if id == lcb::LOGIN_FINISHED {
                let done: LoginFinished = decode_exact(&body).unwrap();
                seen.name = done.profile.name;
                break;
            }
        }
        // The settings leave together with the acknowledgement.
        w.push(&LoginAcknowledged);
        r.set_threshold(threshold);
        w.set_threshold(threshold);
        let mut info = default_info();
        info.language = language.into();
        for (channel, data) in messages {
            w.push(&config::CustomPayload {
                channel: (*channel).into(),
                data: data.to_vec(),
            });
        }
        w.send(&info).await.unwrap();
        loop {
            let Ok((id, body)) = r.next().await else {
                return (seen, r, w);
            };
            seen.ids.push(id);
            match id {
                cb::SELECT_KNOWN_PACKS => {
                    let packs: Vec<KnownPack> = Vec::decode(&mut body.as_slice()).unwrap();
                    w.send(&SelectKnownPacksIn { packs }).await.unwrap();
                }
                cb::CUSTOM_PAYLOAD => {
                    let p: CustomPayloadOut = decode_exact(&body).unwrap();
                    seen.told.push((p.channel, p.data));
                }
                cb::CODE_OF_CONDUCT => {
                    let c: CodeOfConduct = decode_exact(&body).unwrap();
                    seen.conduct = Some(c.text);
                    let mut raw = Vec::new();
                    magnetite_protocol::write_varint(&mut raw, csb::ACCEPT_CODE_OF_CONDUCT);
                    w.push_raw(&raw);
                    w.flush().await.unwrap();
                }
                cb::RESOURCE_PACK_PUSH => {
                    let push: ResourcePackPushConfig = decode_exact(&body).unwrap();
                    for &action in pack_answers {
                        w.send(&ResourcePackConfig {
                            id: push.id,
                            action,
                        })
                        .await
                        .unwrap();
                    }
                    seen.pack = Some(push);
                }
                cb::COOKIE_REQUEST => {
                    let asked: CookieRequestConfig = decode_exact(&body).unwrap();
                    w.send(&CookieResponseConfig {
                        key: asked.key,
                        payload: Some(magnetite_protocol::types::ByteArray(vec![1, 2])),
                    })
                    .await
                    .unwrap();
                }
                cb::DISCONNECT => {
                    let d: config::Disconnect = decode_exact(&body).unwrap();
                    seen.kicked = Some(d.reason.to_json().to_string());
                    return (seen, r, w);
                }
                cb::FINISH_CONFIGURATION => {
                    w.send(&FinishConfigurationIn).await.unwrap();
                    seen.finished = true;
                    return (seen, r, w);
                }
                _ => {}
            }
        }
    }

    // A pipeline that bumps the packet id of every frame.
    struct Bump;

    fn bumped(batch: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for f in crate::pipe::frames(batch) {
            let mut f = f.to_vec();
            f[0] += 1;
            crate::pipe::pack(&mut out, &f);
        }
        out
    }

    impl crate::Pipelines for Bump {
        fn open(&self, _: u64, _: SocketAddr, _: SocketAddr) -> bool {
            false
        }

        fn inbound(&self, id: u64, batch: &[u8]) {
            crate::pipe::emit(id, crate::pipe::EMIT_TO_SERVER, 0, &bumped(batch));
        }

        fn outbound(&self, id: u64, batch: &[u8]) {
            crate::pipe::emit(id, crate::pipe::EMIT_TO_CLIENT, 0, &bumped(batch));
        }

        fn event(&self, id: u64, event: crate::PipeEvent) {
            if event == crate::PipeEvent::Close {
                crate::pipe::emit(id, crate::pipe::EMIT_CLOSED, 0, &[]);
            }
        }
    }

    // A pipeline that passes every frame on as it is.
    pub(super) struct Pass;

    impl crate::Pipelines for Pass {
        fn open(&self, id: u64, _: SocketAddr, _: SocketAddr) -> bool {
            crate::pipe::emit(id, crate::pipe::EMIT_OPENED, 1, &[]);
            true
        }

        fn inbound(&self, id: u64, batch: &[u8]) {
            crate::pipe::emit(id, crate::pipe::EMIT_TO_SERVER, 0, batch);
        }

        fn outbound(&self, id: u64, batch: &[u8]) {
            crate::pipe::emit(id, crate::pipe::EMIT_TO_CLIENT, 0, batch);
        }

        fn event(&self, id: u64, event: crate::PipeEvent) {
            use crate::PipeEvent as E;
            let (kind, value) = match event {
                E::Close => (crate::pipe::EMIT_CLOSED, 0),
                E::Compression(t) => (crate::pipe::EMIT_COMPRESSION, t.map_or(-1, |t| t as i64)),
                E::Encryption => (crate::pipe::EMIT_ENCRYPTION, 0),
                E::Play | E::Confirm => return,
            };
            crate::pipe::emit(id, kind, value, &[]);
        }
    }

    #[tokio::test]
    async fn players_join_with_compression_on_hooked_and_direct_connections() {
        for hooked in [false, true] {
            let (net, addr) = listen_compressed(Some(8)).await;
            if hooked {
                net.set_pipelines(Arc::new(Pass));
            }
            let (seen, _r, _w) = configure_halves(addr, "he_il", &[]).await;
            assert!(seen.finished, "hooked {hooked} {seen:?}");
            let link = joined(&net).await;
            assert_eq!(link.pipe_id() != 0, hooked);
        }
    }

    async fn joined(net: &Net) -> Arc<Link> {
        next_join(net).await.link
    }

    pub(super) async fn next_join(net: &Net) -> Join {
        for _ in 0..500 {
            if let Some(j) = net.joins.pop() {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("nobody joined");
    }

    async fn ticks_ended(link: &Link, want: usize) {
        let mut seen = 0;
        for _ in 0..500 {
            while let Some(p) = link.inbound.pop() {
                if matches!(p, play::Inbound::ClientTickEnd) {
                    seen += 1;
                }
            }
            if seen >= want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("saw {seen} of {want} tick ends");
    }

    #[tokio::test]
    async fn a_player_hooked_in_play_routes_both_directions_from_the_next_packet() {
        use magnetite_data::packets::play::serverbound as sb;
        let (net, addr) = listen().await;
        let pipes: Arc<dyn crate::Pipelines> = Arc::new(Bump);
        net.set_pipelines(pipes.clone());
        let (seen, mut r, mut w) = configure_halves(addr, "en_us", &[]).await;
        assert!(seen.finished);
        let link = joined(&net).await;
        assert_eq!(link.pipe_id(), 0, "nothing hooked the handshake");

        // Before the hook frames go straight through.
        link.send_raw(Arc::new(vec![50, 1]));
        assert_eq!(r.next().await.unwrap(), (50, vec![1]));
        w.push_raw(&[sb::CLIENT_TICK_END as u8]);
        w.flush().await.unwrap();
        ticks_ended(&link, 1).await;

        let id = link.reserve_pipe();
        assert_eq!(link.hook(&pipes), Ok(id));
        link.send_raw(Arc::new(vec![50, 2]));
        assert_eq!(r.next().await.unwrap(), (51, vec![2]));
        // The client command id one below arrives as a tick end after the bump.
        w.push_raw(&[(sb::CLIENT_TICK_END - 1) as u8]);
        w.flush().await.unwrap();
        ticks_ended(&link, 1).await;
        assert_eq!(link.pipe_id(), id);
    }

    // A plugin that adds its handler while the player logs in.
    struct EarlyHook {
        pipes: Arc<dyn crate::Pipelines>,
        pipe: AtomicU64,
    }

    impl crate::LoginGate for EarlyHook {
        fn login(&self, caller: &Caller) -> Result<GameProfile, Box<Component>> {
            let link = Link::of_caller(caller);
            assert_eq!(link.codec(), (Some(64), false));
            let id = link.reserve_pipe();
            assert_eq!(link.hook(&self.pipes), Ok(id));
            self.pipe.store(id, Ordering::Relaxed);
            Ok(caller.profile.clone())
        }

        fn admit(&self, _: &Caller) -> Option<Component> {
            None
        }

        fn enter(&self, _: &Configuring) -> Option<Component> {
            None
        }
    }

    #[tokio::test]
    async fn a_player_hooked_at_the_login_event_keeps_the_pipeline_in_the_game() {
        use magnetite_data::packets::play::serverbound as sb;
        let (net, addr) = listen_compressed(Some(64)).await;
        let pipes: Arc<dyn crate::Pipelines> = Arc::new(Bump);
        net.set_pipelines(pipes.clone());
        let plugin = Arc::new(EarlyHook {
            pipes,
            pipe: AtomicU64::new(0),
        });
        net.set_gate(plugin.clone());
        let (seen, mut r, mut w) = configure_halves(addr, "en_us", &[]).await;
        assert!(seen.finished, "the login itself passes unchanged");
        let link = joined(&net).await;
        assert_eq!(link.pipe_id(), plugin.pipe.load(Ordering::Relaxed));
        assert_eq!(link.reserve_pipe(), link.pipe_id());
        link.send_raw(Arc::new(vec![50, 2]));
        assert_eq!(r.next().await.unwrap(), (51, vec![2]));
        w.push_raw(&[(sb::CLIENT_TICK_END - 1) as u8]);
        w.flush().await.unwrap();
        ticks_ended(&link, 1).await;
    }

    fn pack(required: bool) -> crate::ServerPack {
        crate::ServerPack {
            id: Uuid::from_u128(7),
            url: "https://example.com/pack.zip".into(),
            hash: "a".repeat(40),
            required,
            prompt: Some(Component::text("Please")),
        }
    }

    #[tokio::test]
    async fn links_and_pack_in_configuration_like_vanilla() {
        use magnetite_data::packets::configuration::clientbound as cb;
        let (net, addr) = listen().await;
        net.live
            .set_links(vec![magnetite_protocol::packets::ServerLinkEntry {
                kind: magnetite_protocol::packets::ServerLinkKind::Known(0),
                url: "https://example.com/bugs".into(),
            }]);
        net.live.set_pack(Some(pack(true)));
        // Accepted and loaded finishes the pack task.
        let seen = configure(addr, "en_us", &[3, 4, 0]).await;
        assert!(seen.finished, "{seen:?}");
        let at = |id: i32| seen.ids.iter().position(|&i| i == id).unwrap();
        assert!(at(cb::CUSTOM_PAYLOAD) < at(cb::SERVER_LINKS));
        assert!(at(cb::SERVER_LINKS) < at(cb::UPDATE_ENABLED_FEATURES));
        assert!(at(cb::SELECT_KNOWN_PACKS) < at(cb::RESOURCE_PACK_PUSH));
        assert!(at(cb::RESOURCE_PACK_PUSH) < at(cb::FINISH_CONFIGURATION));
        let push = seen.pack.unwrap();
        assert!(push.required && push.prompt.is_some());
        // Declining a required pack kicks.
        let seen = configure(addr, "en_us", &[1]).await;
        assert!(
            seen.kicked
                .as_deref()
                .is_some_and(|k| k.contains("multiplayer.requiredTexturePrompt.disconnect")),
            "{seen:?}"
        );
        // An optional pack may be declined.
        net.live.set_pack(Some(pack(false)));
        let seen = configure(addr, "en_us", &[1]).await;
        assert!(seen.finished, "{seen:?}");
        // Without links or a pack neither packet comes.
        net.live.set_links(Vec::new());
        net.live.set_pack(None);
        let seen = configure(addr, "en_us", &[]).await;
        assert!(seen.finished);
        assert!(!seen.ids.contains(&cb::SERVER_LINKS));
        assert!(!seen.ids.contains(&cb::RESOURCE_PACK_PUSH));
    }

    const HOME: Place = Place {
        world: 1,
        pos: [1.0, 70.0, 2.0],
        turn: [90.0, 0.0],
    };

    // A plugin that offers a pack, waits for it, asks for a cookie and kicks when told to.
    struct PackPlugin {
        net: std::sync::Weak<Net>,
        kick: bool,
        heard: parking_lot::Mutex<Vec<Answer>>,
        news: parking_lot::Condvar,
    }

    impl PackPlugin {
        fn install(net: &Arc<Net>, kick: bool) -> Arc<Self> {
            let plugin = Arc::new(Self {
                net: Arc::downgrade(net),
                kick,
                heard: Default::default(),
                news: Default::default(),
            });
            net.set_connection_hook(plugin.clone());
            plugin
        }

        fn wait_for(&self, wanted: &Answer) {
            let mut heard = self.heard.lock();
            while !heard.contains(wanted) {
                let late = self.news.wait_for(&mut heard, Duration::from_secs(10));
                assert!(!late.timed_out(), "{wanted:?} never came, only {heard:?}");
            }
        }
    }

    impl ConnectionHook for PackPlugin {
        fn reads_handshakes(&self) -> bool {
            false
        }

        fn handshake(&self, _: &Shake) -> Option<Result<Shaken, Component>> {
            None
        }

        fn begin(&self, _: &Configuring) {}

        fn links(&self, _: &Configuring, links: Vec<ServerLinkEntry>) -> Vec<ServerLinkEntry> {
            links
        }

        fn conduct(&self, _: &Configuring, text: Option<String>) -> Option<String> {
            text
        }

        fn holds(&self) -> bool {
            true
        }

        fn hold(&self, connection: &Configuring) -> Option<Place> {
            let net = self.net.upgrade().unwrap();
            let caller = &connection.caller;
            assert_eq!(caller.profile.name, "Tester");
            assert_eq!(connection.info.language, "en_us");
            let offer = pack(true);
            let packet = ResourcePackPushConfig {
                id: offer.id,
                url: offer.url,
                hash: offer.hash,
                required: offer.required,
                prompt: offer.prompt,
            };
            assert!(net.order(caller.id, Order::Send(packet.to_bytes())));
            let id = offer.id;
            self.wait_for(&Answer::Pack { id, action: 0 });
            assert!(net.order(caller.id, Order::AskCookie("shop:id".into())));
            let (key, data) = ("shop:id".to_owned(), Some(vec![1, 2]));
            self.wait_for(&Answer::Cookie { key, data });
            if self.kick {
                net.order(caller.id, Order::Kick(Component::text("Closed shop")));
            }
            Some(HOME)
        }

        fn came_back(&self, _: &Configuring) {}

        fn places(&self) -> bool {
            false
        }

        fn place(&self, _: &Configuring) -> Option<Place> {
            None
        }

        fn answer(&self, _: i32, answer: Answer) {
            self.heard.lock().push(answer);
            self.news.notify_all();
        }
    }

    #[tokio::test]
    async fn plugins_hold_a_join_until_their_pack_and_cookie_arrived() {
        use magnetite_data::packets::configuration::clientbound as cb;
        let (net, addr) = listen().await;
        let plugin = PackPlugin::install(&net, false);
        let seen = configure(addr, "en_us", &[3, 0]).await;
        assert!(seen.finished, "{seen:?}");
        let at = |id: i32| seen.ids.iter().position(|&i| i == id).unwrap();
        assert!(at(cb::RESOURCE_PACK_PUSH) < at(cb::COOKIE_REQUEST));
        assert!(at(cb::COOKIE_REQUEST) < at(cb::FINISH_CONFIGURATION));
        joined(&net).await;
        plugin.wait_for(&Answer::Closed);
        assert_eq!(plugin.heard.lock().len(), 4, "each answer comes once");
        assert!(!net.order(1, Order::AskCookie(String::new())), "joined");
    }

    #[tokio::test]
    async fn plugins_kick_before_the_join() {
        let (net, addr) = listen().await;
        let plugin = PackPlugin::install(&net, true);
        let seen = configure(addr, "en_us", &[0]).await;
        assert!(!seen.finished);
        assert!(seen.kicked.unwrap().contains("Closed shop"));
        plugin.wait_for(&Answer::Closed);
    }

    #[tokio::test]
    async fn code_of_conduct_follows_the_client_language() {
        let (net, addr) = listen().await;
        let texts = [("en_us", "Be nice"), ("de_de", "Sei nett")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into_iter()
            .collect();
        net.live.set_codes_of_conduct(texts);
        net.live.set_pack(Some(pack(false)));
        let seen = configure(addr, "de_DE", &[3, 0]).await;
        assert_eq!(seen.conduct.as_deref(), Some("Sei nett"));
        assert!(
            seen.pack.is_some() && seen.finished,
            "conduct comes before the pack"
        );
        let seen = configure(addr, "fr_fr", &[3, 0]).await;
        assert_eq!(seen.conduct.as_deref(), Some("Be nice"));
    }

    #[test]
    fn live_settings_and_loggable_addresses() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (net, _) = rt.block_on(listen());
        let addr: SocketAddr = "10.1.2.3:4567".parse().unwrap();
        assert_eq!(net.live.loggable(addr), "/10.1.2.3:4567");
        net.live.log_ips.store(false, Ordering::Relaxed);
        assert_eq!(net.live.loggable(addr), "IP hidden");
        net.live.set_motd("\u{a7}aNew");
        assert_eq!(net.live.motd().0.plain_text(), "New");
        assert!(!net.live.pack_required());
        net.live.set_pack(Some(pack(true)));
        assert!(net.live.pack_required());
        assert!(!pack_refused(&net, "x", Uuid::nil(), 3));
        assert!(pack_refused(&net, "x", Uuid::nil(), 1));
        assert_eq!(net.live.code_of_conduct("en_us"), None);
    }
}

#[cfg(test)]
#[path = "door_tests.rs"]
mod door_tests;

#[cfg(test)]
#[path = "terms_tests.rs"]
mod terms_tests;

#[cfg(test)]
#[path = "key_tests.rs"]
mod key_tests;

#[cfg(test)]
#[path = "online_tests.rs"]
mod online_tests;

#[cfg(test)]
#[path = "about_tests.rs"]
mod about_tests;

#[cfg(test)]
#[path = "back_tests.rs"]
mod back_tests;

#[cfg(test)]
#[path = "ears_tests.rs"]
mod ears_tests;

#[cfg(test)]
#[path = "limit_tests.rs"]
mod limit_tests;
