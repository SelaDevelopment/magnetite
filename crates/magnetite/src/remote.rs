// RCON and the GameSpy 4 query protocol.

use crossbeam::queue::SegQueue;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::ping::PingHook;
use magnetite_net::{Entrance, Limits, Net, Refused, Seat, hmac_sha256};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::oneshot;

/// Largest RCON or query packet vanilla reads.
const MAX_PACKET: usize = 1460;
/// RCON packet types.
const SERVERDATA_AUTH: i32 = 3;
const SERVERDATA_EXECCOMMAND: i32 = 2;
const SERVERDATA_RESPONSE_VALUE: i32 = 0;
const SERVERDATA_AUTH_RESPONSE: i32 = 2;
/// Characters of command output per RCON response packet.
const RESPONSE_CHUNK: usize = 4096;
/// Time an RCON client has to log in.
const RCON_LOGIN: Duration = Duration::from_secs(10);
/// Rest before the answer to a wrong password.
const RCON_PAUSE: Duration = Duration::from_secs(1);
/// Wrong passwords that end a connection.
const RCON_TRIES: u32 = 3;
/// Most RCON connections that did not log in yet.
const RCON_WAITING: usize = 64;
/// The same for one address.
const RCON_WAITING_PER_ADDRESS: usize = 4;

/// An RCON command waiting for the main window.
pub(crate) struct RconCommand {
    /// The command line.
    pub line: String,
    /// Address of the RCON client.
    pub peer: SocketAddr,
    /// Receives the output.
    pub reply: oneshot::Sender<String>,
}

/// Commands from RCON clients.
pub(crate) type RconQueue = Arc<SegQueue<RconCommand>>;

/// Address a listener binds.
fn bind_ip(server_ip: &str) -> String {
    if server_ip.is_empty() {
        "0.0.0.0".to_owned()
    } else {
        server_ip.to_owned()
    }
}

/// Starts RCON.
pub(crate) async fn start_rcon(
    server_ip: &str,
    port: i32,
    password: &str,
    queue: RconQueue,
) -> Option<SocketAddr> {
    let ip = bind_ip(server_ip);
    if !(1..=65535).contains(&port) {
        tracing::warn!("Invalid rcon port {port} found in server.properties, rcon disabled!");
        return None;
    }
    if password.is_empty() {
        tracing::warn!("No rcon password set in server.properties, rcon disabled!");
        return None;
    }
    let listener = match TcpListener::bind((ip.as_str(), port as u16)).await {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("Unable to initialise RCON on {ip}:{port}: {e}");
            return None;
        }
    };
    let addr = listener.local_addr().ok()?;
    tracing::info!("RCON running on {ip}:{port}");
    let rcon = Arc::new(Rcon {
        password: password.to_owned(),
        key: secret(),
        queue,
    });
    let entrance = Entrance::new(Limits {
        waiting: RCON_WAITING,
        waiting_per_address: RCON_WAITING_PER_ADDRESS,
        login_pause: Duration::ZERO,
    });
    tokio::spawn(async move {
        loop {
            let Ok((stream, peer)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let peer = SocketAddr::new(peer.ip().to_canonical(), peer.port());
            match entrance.enter(peer.ip()) {
                Ok(seat) => {
                    tokio::spawn(rcon_client(stream, peer, rcon.clone(), seat));
                }
                Err(Refused { report: Some(n) }) => tracing::warn!(
                    "Refused {n} RCON connections over the limit, the last from /{}",
                    peer.ip()
                ),
                Err(_) => {}
            }
        }
    });
    Some(addr)
}

/// What every RCON connection needs.
struct Rcon {
    password: String,
    key: [u8; 16],
    queue: RconQueue,
}

impl Rcon {
    // Compares in a time that tells nothing about the password.
    fn accepts(&self, typed: &str) -> bool {
        let sealed = |text: &str| hmac_sha256(&self.key, text.as_bytes());
        !typed.is_empty() && sealed(typed) == sealed(&self.password)
    }
}

// Random bytes nobody outside knows.
fn secret() -> [u8; 16] {
    uuid::Uuid::new_v4().into_bytes()
}

// One RCON connection.
async fn rcon_client(mut stream: TcpStream, peer: SocketAddr, rcon: Arc<Rcon>, seat: Seat) {
    let login = tokio::time::timeout(RCON_LOGIN, log_in(&mut stream, peer, &rcon));
    if !login.await.unwrap_or(false) {
        return;
    }
    drop(seat);
    serve(&mut stream, peer, &rcon).await;
    tracing::info!("Thread RCON Client /{} shutting down", peer.ip());
}

// Waits for the right password. False when the connection has to end.
async fn log_in(stream: &mut TcpStream, peer: SocketAddr, rcon: &Rcon) -> bool {
    let mut wrong = 0;
    while let Some((request, kind, body)) = read_rcon(stream).await {
        let sent = match kind {
            SERVERDATA_AUTH if rcon.accepts(&body) => {
                return send_rcon(stream, request, SERVERDATA_AUTH_RESPONSE, "")
                    .await
                    .is_ok();
            }
            SERVERDATA_AUTH => {
                wrong += 1;
                refuse_password(stream, peer).await
            }
            SERVERDATA_EXECCOMMAND => send_auth_failure(stream).await,
            other => send_unknown(stream, request, other).await,
        };
        if sent.is_err() || wrong >= RCON_TRIES {
            return false;
        }
    }
    false
}

// Runs the commands of a client that logged in.
async fn serve(stream: &mut TcpStream, peer: SocketAddr, rcon: &Rcon) {
    while let Some((request, kind, body)) = read_rcon(stream).await {
        let sent = match kind {
            SERVERDATA_EXECCOMMAND => {
                let output = run(&rcon.queue, peer, body.clone())
                    .await
                    .unwrap_or_else(|| format!("Error executing: {body} (the server is stopping)"));
                send_response(stream, request, &output).await
            }
            SERVERDATA_AUTH if rcon.accepts(&body) => {
                send_rcon(stream, request, SERVERDATA_AUTH_RESPONSE, "").await
            }
            SERVERDATA_AUTH => {
                let _ = refuse_password(stream, peer).await;
                return;
            }
            other => send_unknown(stream, request, other).await,
        };
        if sent.is_err() {
            return;
        }
    }
}

// Notes a wrong password and lets the client wait for the answer.
async fn refuse_password(stream: &mut TcpStream, peer: SocketAddr) -> std::io::Result<()> {
    tracing::warn!("Wrong RCON password from /{}", peer.ip());
    tokio::time::sleep(RCON_PAUSE).await;
    send_auth_failure(stream).await
}

async fn send_unknown(stream: &mut TcpStream, request: i32, kind: i32) -> std::io::Result<()> {
    send_response(stream, request, &format!("Unknown request {kind:x}")).await
}

// Hands a command to the main window and waits for its output.
async fn run(queue: &SegQueue<RconCommand>, peer: SocketAddr, line: String) -> Option<String> {
    let (reply, rx) = oneshot::channel();
    queue.push(RconCommand { line, peer, reply });
    rx.await.ok()
}

/// Reads one RCON packet.
pub(crate) async fn read_rcon(stream: &mut TcpStream) -> Option<(i32, i32, String)> {
    let size = stream.read_i32_le().await.ok()?;
    // Vanilla needs at least ten bytes and reads one buffer of at most 1460.
    if !(10..=(MAX_PACKET - 4) as i32).contains(&size) {
        return None;
    }
    let mut buf = vec![0; size as usize];
    stream.read_exact(&mut buf).await.ok()?;
    let request = i32::from_le_bytes(buf[0..4].try_into().ok()?);
    let kind = i32::from_le_bytes(buf[4..8].try_into().ok()?);
    Some((request, kind, cstring(&buf[8..])))
}

/// Text up to the first zero byte.
fn cstring(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Encodes one RCON packet.
pub(crate) fn rcon_packet(request: i32, kind: i32, body: &str) -> Vec<u8> {
    let bytes = body.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() + 14);
    out.extend_from_slice(&(bytes.len() as i32 + 10).to_le_bytes());
    out.extend_from_slice(&request.to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(bytes);
    out.extend_from_slice(&[0, 0]);
    out
}

async fn send_rcon(
    stream: &mut TcpStream,
    request: i32,
    kind: i32,
    body: &str,
) -> std::io::Result<()> {
    stream.write_all(&rcon_packet(request, kind, body)).await
}

async fn send_auth_failure(stream: &mut TcpStream) -> std::io::Result<()> {
    send_rcon(stream, -1, SERVERDATA_AUTH_RESPONSE, "").await
}

// Output in pieces of 4096 characters.
async fn send_response(stream: &mut TcpStream, request: i32, output: &str) -> std::io::Result<()> {
    for piece in response_pieces(output) {
        send_rcon(stream, request, SERVERDATA_RESPONSE_VALUE, &piece).await?;
    }
    Ok(())
}

/// Splits command output into response bodies.
pub(crate) fn response_pieces(output: &str) -> Vec<String> {
    let chars: Vec<char> = output.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(RESPONSE_CHUNK)
        .map(|c| c.iter().collect())
        .collect()
}

/// What the query protocol reports.
pub(crate) struct QueryInfo {
    /// Network state with the motd, counts and online players.
    pub net: Arc<Net>,
    /// World folder name.
    pub level_name: String,
    /// Game port.
    pub server_port: u16,
    /// Max players at startup.
    pub max_players: usize,
    /// Server name and plugins of the full answer.
    pub software: Arc<parking_lot::Mutex<String>>,
    /// Plugins that look at the answers.
    pub hook: Option<Arc<dyn PingHook>>,
}

// What the status answers tell.
#[derive(Debug, Clone, PartialEq)]
struct Status {
    motd: String,
    version: String,
    map: String,
    players: i32,
    max_players: i32,
    host: String,
    port: i32,
    // Server version and plugins of the full answer.
    plugins: String,
    names: Vec<String>,
}

impl Status {
    /// Lets plugins change the status.
    fn asked(self, hook: Option<&Arc<dyn PingHook>>, full: bool, from: SocketAddr) -> Self {
        let Some(hook) = hook.filter(|h| h.listening()) else {
            return self;
        };
        let mut w = WireWriter::new();
        w.int(0).int(i32::from(full)).str(&from.ip().to_string());
        w.str(&self.motd).str(&self.version).str(&self.map);
        w.int(self.players).int(self.max_players);
        w.str(&self.host).int(self.port);
        w.int(self.names.len() as i32);
        for name in &self.names {
            w.str(name);
        }
        let answer = hook.ping(&w.finish());
        let changed = answer.and_then(|a| Self::read(&mut WireReader::new(&a)));
        changed.unwrap_or(self)
    }

    // The status plugins chose. None when they left it alone.
    fn read(r: &mut WireReader<'_>) -> Option<Self> {
        if r.int()? == 0 {
            return None;
        }
        let text = |r: &mut WireReader<'_>| Some(r.str()?.replace('\0', ""));
        Some(Self {
            motd: text(r)?,
            version: text(r)?,
            map: text(r)?,
            players: r.int()?,
            max_players: r.int()?,
            host: text(r)?,
            port: r.int()?,
            plugins: text(r)?,
            names: {
                let n = r.int()?;
                (0..n).map_while(|_| text(r)).collect()
            },
        })
    }
}

/// One client challenge of the query protocol.
struct Challenge {
    made: Instant,
    token: i32,
    ident: [u8; 4],
}

/// Query state of one socket.
pub(crate) struct Query {
    info: QueryInfo,
    host_ip: String,
    challenges: HashMap<SocketAddr, Challenge>,
    last_prune: Instant,
    rules: Vec<u8>,
    rules_at: Option<Instant>,
}

impl Query {
    /// Query state.
    pub(crate) fn new(info: QueryInfo, host_ip: String) -> Self {
        Self {
            info,
            host_ip,
            challenges: HashMap::new(),
            last_prune: Instant::now(),
            rules: Vec::new(),
            rules_at: None,
        }
    }

    /// The answer to one datagram.
    pub(crate) fn answer(
        &mut self,
        packet: &[u8],
        from: SocketAddr,
        now: Instant,
    ) -> Option<Vec<u8>> {
        self.prune(now);
        if packet.len() < 3 || packet[0] != 0xFE || packet[1] != 0xFD {
            return None;
        }
        match packet[2] {
            9 => {
                let mut ident = [0u8; 4];
                for (i, b) in ident.iter_mut().enumerate() {
                    *b = packet.get(3 + i).copied().unwrap_or(0);
                }
                let token = rand_token();
                let text = String::from_utf8_lossy(&ident).into_owned();
                self.challenges.insert(
                    from,
                    Challenge {
                        made: now,
                        token,
                        ident,
                    },
                );
                Some(format!("\t{text}{token}\0").into_bytes())
            }
            0 => {
                let c = self.challenges.get(&from)?;
                if c.token != network_int(packet, 7) {
                    return None;
                }
                let ident = c.ident;
                if packet.len() == 15 {
                    Some(self.rules(ident, now, from))
                } else {
                    Some(self.basic(ident, from))
                }
            }
            _ => None,
        }
    }

    // Every thirty seconds all older challenges go.
    fn prune(&mut self, now: Instant) {
        if now.duration_since(self.last_prune) >= Duration::from_secs(30) {
            self.last_prune = now;
            self.challenges.retain(|_, c| c.made >= now);
        }
    }

    fn status(&self, full: bool, from: SocketAddr) -> Status {
        let net = &self.info.net;
        let names = players(net);
        Status {
            motd: net.live.motd().1,
            version: magnetite_data::version::VERSION_NAME.to_owned(),
            map: self.info.level_name.clone(),
            players: names.len() as i32,
            max_players: self.info.max_players as i32,
            host: self.host_ip.clone(),
            port: i32::from(self.info.server_port),
            plugins: self.info.software.lock().clone(),
            names,
        }
        .asked(self.info.hook.as_ref(), full, from)
    }

    fn basic(&self, ident: [u8; 4], from: SocketAddr) -> Vec<u8> {
        let status = self.status(false, from);
        let mut out = vec![0];
        out.extend_from_slice(&ident);
        for s in [
            status.motd.as_str(),
            "SMP",
            status.map.as_str(),
            &status.players.to_string(),
            &status.max_players.to_string(),
        ] {
            put(&mut out, s);
        }
        out.extend_from_slice(&(status.port as u16).to_le_bytes());
        put(&mut out, &status.host);
        out
    }

    // The full answer.
    fn rules(&mut self, ident: [u8; 4], now: Instant, from: SocketAddr) -> Vec<u8> {
        if let Some(at) = self.rules_at
            && now.duration_since(at) < Duration::from_secs(5)
        {
            let mut data = self.rules.clone();
            data[1..5].copy_from_slice(&ident);
            return data;
        }
        let status = self.status(true, from);
        let mut out = vec![0];
        out.extend_from_slice(&ident);
        put(&mut out, "splitnum");
        out.extend_from_slice(&[128, 0]);
        let pairs = [
            ("hostname", status.motd),
            ("gametype", "SMP".to_owned()),
            ("game_id", "MINECRAFT".to_owned()),
            ("version", status.version),
            ("plugins", status.plugins),
            ("map", status.map),
            ("numplayers", status.players.to_string()),
            ("maxplayers", status.max_players.to_string()),
            ("hostport", status.port.to_string()),
            ("hostip", status.host),
        ];
        for (k, v) in pairs {
            put(&mut out, k);
            put(&mut out, &v);
        }
        out.extend_from_slice(&[0, 1]);
        put(&mut out, "player_");
        out.push(0);
        for n in &status.names {
            put(&mut out, n);
        }
        out.push(0);
        self.rules = out.clone();
        self.rules_at = Some(now);
        out
    }
}

/// Names of the online players.
fn players(net: &Net) -> Vec<String> {
    net.listing
        .lock()
        .iter()
        .filter(|l| !l.is_closed())
        .map(|l| l.profile.name.clone())
        .collect()
}

fn put(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

/// Big endian int at an offset.
fn network_int(b: &[u8], at: usize) -> i32 {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, i32::from_be_bytes)
}

/// A random challenge below 16777216.
fn rand_token() -> i32 {
    (uuid::Uuid::new_v4().as_u128() % 16_777_216) as i32
}

/// The address vanilla reports without server-ip.
fn local_host_ip() -> String {
    let probe = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr());
    match probe {
        Ok(a) if !a.ip().is_unspecified() => a.ip().to_string(),
        _ => {
            tracing::warn!(
                "Unable to determine local host IP, please set server-ip in server.properties"
            );
            "0.0.0.0".to_owned()
        }
    }
}

/// Starts the query listener.
pub(crate) async fn start_query(server_ip: &str, port: i32, info: QueryInfo) -> Option<SocketAddr> {
    if !(1..=65535).contains(&port) {
        tracing::warn!("Invalid query port {port} found in server.properties (queries disabled)");
        return None;
    }
    let ip = bind_ip(server_ip);
    let host_ip = if server_ip.is_empty() || server_ip == "0.0.0.0" {
        local_host_ip()
    } else {
        server_ip.to_owned()
    };
    let socket = match UdpSocket::bind((ip.as_str(), port as u16)).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("Unable to initialise query system on {ip}:{port}: {e}");
            return None;
        }
    };
    let addr = socket.local_addr().ok()?;
    let shown: IpAddr = ip.parse().unwrap_or(IpAddr::from([0, 0, 0, 0]));
    tracing::info!("Query running on {shown}:{port}");
    let mut query = Query::new(info, host_ip);
    tokio::spawn(async move {
        let mut buf = [0u8; MAX_PACKET];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut buf).await else {
                continue;
            };
            let hooked = query.info.hook.as_ref().is_some_and(|h| h.listening());
            let reply = if hooked {
                // Plugins may take their time.
                let packet = buf[..n].to_vec();
                let asked = tokio::task::spawn_blocking(move || {
                    let reply = query.answer(&packet, from, Instant::now());
                    (query, reply)
                });
                let Ok((back, reply)) = asked.await else {
                    break;
                };
                query = back;
                reply
            } else {
                query.answer(&buf[..n], from, Instant::now())
            };
            if let Some(reply) = reply {
                let _ = socket.send_to(&reply, from).await;
            }
        }
    });
    Some(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_pieces_like_vanilla() {
        assert_eq!(response_pieces(""), vec![String::new()]);
        let long = "a".repeat(4096 * 2 + 5);
        let p = response_pieces(&long);
        assert_eq!(p.len(), 3);
        assert_eq!(p[2].len(), 5);
        assert_eq!(cstring(b"hello\0world"), "hello");
        assert_eq!(
            network_int(&[0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4], 7),
            0x0102_0304
        );
        assert_eq!(network_int(&[1, 2], 7), 0);
    }

    fn query_info() -> QueryInfo {
        let net = magnetite_net::Net::new(
            magnetite_net::NetConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                online_mode: false,
                compression_threshold: None,
                motd: magnetite_text::Component::text("Hi"),
                max_players: 20,
                code_of_conduct: None,
                motd_raw: "\u{a7}aHi".into(),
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
            },
            Arc::new(NoPlayers),
        )
        .unwrap();
        QueryInfo {
            net,
            level_name: "world".into(),
            server_port: 25565,
            max_players: 20,
            software: Arc::default(),
            hook: None,
        }
    }

    struct NoPlayers;

    impl magnetite_net::StatusSource for NoPlayers {
        fn online(&self) -> usize {
            0
        }
    }

    #[tokio::test]
    async fn rcon_over_a_local_socket() {
        let queue: RconQueue = Arc::new(SegQueue::new());
        let addr = start_rcon("127.0.0.1", 0x7fff_0000_u32 as i32, "pw", queue.clone()).await;
        assert!(addr.is_none(), "bad port is refused");
        assert!(
            start_rcon("127.0.0.1", 25575, "", queue.clone())
                .await
                .is_none()
        );
        // Port zero is refused.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let addr = start_rcon("127.0.0.1", i32::from(port), "pw", queue.clone())
            .await
            .expect("rcon listens");
        let game = queue.clone();
        let worker = tokio::spawn(async move {
            loop {
                if let Some(c) = game.pop() {
                    let _ = c.reply.send(format!("ran {}", c.line));
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(&rcon_packet(7, SERVERDATA_EXECCOMMAND, "list"))
            .await
            .unwrap();
        assert_eq!(read_rcon(&mut s).await.unwrap(), (-1, 2, String::new()));
        s.write_all(&rcon_packet(8, SERVERDATA_AUTH, "nope"))
            .await
            .unwrap();
        assert_eq!(read_rcon(&mut s).await.unwrap().0, -1);
        s.write_all(&rcon_packet(9, SERVERDATA_AUTH, "pw"))
            .await
            .unwrap();
        assert_eq!(read_rcon(&mut s).await.unwrap(), (9, 2, String::new()));
        s.write_all(&rcon_packet(10, SERVERDATA_EXECCOMMAND, "list"))
            .await
            .unwrap();
        assert_eq!(read_rcon(&mut s).await.unwrap(), (10, 0, "ran list".into()));
        s.write_all(&rcon_packet(11, 5, "")).await.unwrap();
        assert_eq!(
            read_rcon(&mut s).await.unwrap(),
            (11, 0, "Unknown request 5".into())
        );
        worker.await.unwrap();
    }

    async fn rcon(password: &str) -> SocketAddr {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        start_rcon("127.0.0.1", i32::from(port), password, Arc::default())
            .await
            .expect("rcon listens")
    }

    async fn try_password(s: &mut TcpStream, password: &str) -> Option<i32> {
        let packet = rcon_packet(1, SERVERDATA_AUTH, password);
        s.write_all(&packet).await.ok()?;
        Some(read_rcon(s).await?.0)
    }

    #[tokio::test]
    async fn wrong_rcon_passwords_wait_and_end_the_connection() {
        let addr = rcon("pw").await;
        let mut s = TcpStream::connect(addr).await.unwrap();
        for wrong in ["", "p", "pw2"] {
            let start = Instant::now();
            assert_eq!(try_password(&mut s, wrong).await, Some(-1));
            assert!(start.elapsed() >= RCON_PAUSE);
        }
        assert_eq!(try_password(&mut s, "pw").await, None);
        // A wrong password after the login ends it too.
        let mut s = TcpStream::connect(addr).await.unwrap();
        assert_eq!(try_password(&mut s, "pw").await, Some(1));
        assert_eq!(try_password(&mut s, "no").await, Some(-1));
        assert_eq!(try_password(&mut s, "pw").await, None);
    }

    #[tokio::test]
    async fn rcon_clients_that_do_not_log_in_are_few_and_short() {
        let addr = rcon("pw").await;
        let mut known = Vec::new();
        for _ in 0..2 * RCON_WAITING_PER_ADDRESS {
            let mut s = TcpStream::connect(addr).await.unwrap();
            assert_eq!(try_password(&mut s, "pw").await, Some(1));
            known.push(s);
        }
        let start = Instant::now();
        let mut silent = Vec::new();
        for _ in 0..RCON_WAITING_PER_ADDRESS {
            let mut s = TcpStream::connect(addr).await.unwrap();
            // An answer shows that the server has this connection.
            let packet = rcon_packet(1, SERVERDATA_EXECCOMMAND, "list");
            s.write_all(&packet).await.unwrap();
            assert_eq!(read_rcon(&mut s).await.unwrap().0, -1);
            silent.push(s);
        }
        let mut late = TcpStream::connect(addr).await.unwrap();
        assert_eq!(try_password(&mut late, "pw").await, None);
        for mut s in silent {
            assert!(read_rcon(&mut s).await.is_none());
        }
        assert!(start.elapsed() >= RCON_LOGIN - Duration::from_secs(1));
        let mut s = TcpStream::connect(addr).await.unwrap();
        assert_eq!(try_password(&mut s, "pw").await, Some(1));
        // Clients that logged in stay.
        assert_eq!(try_password(&mut known[0], "pw").await, Some(1));
    }

    struct Rewrite;

    impl PingHook for Rewrite {
        fn listening(&self) -> bool {
            true
        }

        fn ping(&self, payload: &[u8]) -> Option<Vec<u8>> {
            let mut r = WireReader::new(payload);
            let (_, full, from) = (r.int()?, r.int()?, r.str()?.to_owned());
            assert_eq!((full, from.as_str()), (1, "127.0.0.1"));
            let mut w = WireWriter::new();
            w.int(1).str("New").str("1.0").str("map");
            w.int(3).int(9).str("host").int(7).str("Plugins").int(1);
            w.str("Ste\0ve");
            Some(w.finish())
        }
    }

    #[test]
    fn plugins_change_the_query_answer() {
        let mut info = query_info();
        info.hook = Some(Arc::new(Rewrite));
        let q = Query::new(info, "10.0.0.5".into());
        let status = q.status(true, "127.0.0.1:5000".parse().unwrap());
        assert_eq!((status.motd.as_str(), status.players), ("New", 3));
        assert_eq!((status.port, status.plugins.as_str()), (7, "Plugins"));
        assert_eq!(status.names, ["Steve"]);
    }

    #[test]
    fn query_basic_and_full_stat() {
        let mut q = Query::new(query_info(), "10.0.0.5".into());
        let from: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        let now = Instant::now();
        assert!(q.answer(&[1, 2, 3], from, now).is_none());
        // Without a challenge vanilla stays silent.
        assert!(
            q.answer(&[0xFE, 0xFD, 0, 1, 2, 3, 4, 0, 0, 0, 0], from, now)
                .is_none()
        );
        let c = q.answer(&[0xFE, 0xFD, 9, 1, 2, 3, 4], from, now).unwrap();
        assert_eq!(c[0], b'\t');
        assert_eq!(&c[1..5], &[1, 2, 3, 4]);
        assert_eq!(*c.last().unwrap(), 0);
        let token: i32 = std::str::from_utf8(&c[5..c.len() - 1])
            .unwrap()
            .parse()
            .unwrap();
        let mut req = vec![0xFE, 0xFD, 0, 1, 2, 3, 4];
        req.extend_from_slice(&token.to_be_bytes());
        let basic = q.answer(&req, from, now).unwrap();
        let mut want = vec![0, 1, 2, 3, 4];
        for s in ["\u{a7}aHi", "SMP", "world", "0", "20"] {
            put(&mut want, s);
        }
        want.extend_from_slice(&25565u16.to_le_bytes());
        put(&mut want, "10.0.0.5");
        assert_eq!(basic, want);
        req.extend_from_slice(&[0, 0, 0, 0]);
        let full = q.answer(&req, from, now).unwrap();
        let text = String::from_utf8_lossy(&full);
        assert!(text.contains("hostname\0\u{a7}aHi\0gametype\0SMP\0game_id\0MINECRAFT\0"));
        assert!(text.contains("hostport\x0025565\0hostip\x0010.0.0.5\0\0\u{1}player_\0\0"));
        assert!(full.ends_with(&[0, 0]));
        *q.info.software.lock() = "Server on 26.4.1: Shop 1.0".into();
        let full = q.answer(&req, from, now + Duration::from_secs(6)).unwrap();
        let text = String::from_utf8_lossy(&full);
        assert!(text.contains("plugins\0Server on 26.4.1: Shop 1.0\0"));
        // A wrong token gets nothing.
        let mut bad = req.clone();
        bad[7] ^= 0x7f;
        assert!(q.answer(&bad, from, now).is_none());
        // Challenges go after the thirty second check.
        let later = now + Duration::from_secs(31);
        let _ = q.answer(&[0xFE, 0xFD, 1], from, later);
        let much_later = later + Duration::from_secs(31);
        assert!(q.answer(&req, from, much_later).is_none());
    }
}
