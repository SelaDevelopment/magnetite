// RCON and the GameSpy 4 query protocol, ported from vanilla RconThread, RconClient and QueryThreadGs4.

use crossbeam::queue::SegQueue;
use magnetite_net::Net;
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

/// An RCON command waiting for the main window, with where its output goes.
pub(crate) struct RconCommand {
    /// The command line.
    pub line: String,
    /// Address of the RCON client, which plugins see.
    pub peer: SocketAddr,
    /// Receives the output.
    pub reply: oneshot::Sender<String>,
}

/// Commands from RCON clients, drained by the game in the main window.
pub(crate) type RconQueue = Arc<SegQueue<RconCommand>>;

/// Address a listener binds, server-ip or every interface like vanilla.
fn bind_ip(server_ip: &str) -> String {
    if server_ip.is_empty() {
        "0.0.0.0".to_owned()
    } else {
        server_ip.to_owned()
    }
}

/// Starts RCON like vanilla RconThread.create, none when the port or password is unusable.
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
    let password: Arc<str> = password.into();
    tokio::spawn(async move {
        loop {
            let Ok((stream, peer)) = listener.accept().await else {
                continue;
            };
            let (password, queue) = (password.clone(), queue.clone());
            tokio::spawn(async move {
                rcon_client(stream, peer, &password, &queue).await;
                tracing::info!("Thread RCON Client /{} shutting down", peer.ip());
            });
        }
    });
    Some(addr)
}

// One RCON connection, like vanilla RconClient.run.
async fn rcon_client(
    mut stream: TcpStream,
    peer: SocketAddr,
    password: &str,
    queue: &SegQueue<RconCommand>,
) {
    let mut authed = false;
    while let Some((request, kind, body)) = read_rcon(&mut stream).await {
        let sent = match kind {
            SERVERDATA_EXECCOMMAND if authed => {
                let output = run(queue, peer, body.clone())
                    .await
                    .unwrap_or_else(|| format!("Error executing: {body} (the server is stopping)"));
                send_response(&mut stream, request, &output).await
            }
            SERVERDATA_EXECCOMMAND => send_auth_failure(&mut stream).await,
            SERVERDATA_AUTH => {
                authed = !body.is_empty() && body == password;
                if authed {
                    send_rcon(&mut stream, request, SERVERDATA_AUTH_RESPONSE, "").await
                } else {
                    send_auth_failure(&mut stream).await
                }
            }
            other => {
                let msg = format!("Unknown request {other:x}");
                send_response(&mut stream, request, &msg).await
            }
        };
        if sent.is_err() {
            return;
        }
    }
}

// Hands a command to the main window and waits for its output.
async fn run(queue: &SegQueue<RconCommand>, peer: SocketAddr, line: String) -> Option<String> {
    let (reply, rx) = oneshot::channel();
    queue.push(RconCommand { line, peer, reply });
    rx.await.ok()
}

/// Reads one RCON packet, none when the client is gone or sent a bad size like vanilla.
pub(crate) async fn read_rcon(stream: &mut TcpStream) -> Option<(i32, i32, String)> {
    let size = stream.read_i32_le().await.ok()?;
    // Vanilla needs at least ten bytes and reads one buffer of at most 1460.
    if !(6..=(MAX_PACKET - 4) as i32).contains(&size) {
        return None;
    }
    let mut buf = vec![0; size as usize];
    stream.read_exact(&mut buf).await.ok()?;
    let request = i32::from_le_bytes(buf[0..4].try_into().ok()?);
    let kind = i32::from_le_bytes(buf[4..8].try_into().ok()?);
    Some((request, kind, cstring(&buf[8..])))
}

/// Text up to the first zero byte, like vanilla PktUtils.stringFromByteArray.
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

// Output in pieces of 4096 characters, always at least one packet.
async fn send_response(stream: &mut TcpStream, request: i32, output: &str) -> std::io::Result<()> {
    for piece in response_pieces(output) {
        send_rcon(stream, request, SERVERDATA_RESPONSE_VALUE, &piece).await?;
    }
    Ok(())
}

/// Splits command output into response bodies like vanilla sendCmdResponse.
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

/// What the query protocol reports, read from the network layer.
pub(crate) struct QueryInfo {
    /// Network state with the motd, counts and online players.
    pub net: Arc<Net>,
    /// World folder name.
    pub level_name: String,
    /// Game port.
    pub server_port: u16,
    /// Max players at startup, vanilla reads it once.
    pub max_players: usize,
}

/// One client challenge of the query protocol.
struct Challenge {
    made: Instant,
    token: i32,
    ident: [u8; 4],
}

/// Query state of one socket, like vanilla QueryThreadGs4.
pub(crate) struct Query {
    info: QueryInfo,
    host_ip: String,
    challenges: HashMap<SocketAddr, Challenge>,
    last_prune: Instant,
    rules: Vec<u8>,
    rules_at: Option<Instant>,
}

impl Query {
    /// Query state, host ip is the address reported to clients.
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

    /// The answer to one datagram, none when vanilla stays silent.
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
                    Some(self.rules(ident, now))
                } else {
                    Some(self.basic(ident))
                }
            }
            _ => None,
        }
    }

    // Every thirty seconds all older challenges go, like vanilla pruneChallenges.
    fn prune(&mut self, now: Instant) {
        if now.duration_since(self.last_prune) >= Duration::from_secs(30) {
            self.last_prune = now;
            self.challenges.retain(|_, c| c.made >= now);
        }
    }

    fn basic(&self, ident: [u8; 4]) -> Vec<u8> {
        let net = &self.info.net;
        let mut out = vec![0];
        out.extend_from_slice(&ident);
        for s in [
            net.live.motd().1.as_str(),
            "SMP",
            self.info.level_name.as_str(),
            &players(net).len().to_string(),
            &self.info.max_players.to_string(),
        ] {
            put(&mut out, s);
        }
        out.extend_from_slice(&self.info.server_port.to_le_bytes());
        put(&mut out, &self.host_ip);
        out
    }

    // The full answer, cached for five seconds with the ident patched in.
    fn rules(&mut self, ident: [u8; 4], now: Instant) -> Vec<u8> {
        if let Some(at) = self.rules_at
            && now.duration_since(at) < Duration::from_secs(5)
        {
            let mut data = self.rules.clone();
            data[1..5].copy_from_slice(&ident);
            return data;
        }
        let net = &self.info.net;
        let names = players(net);
        let mut out = vec![0];
        out.extend_from_slice(&ident);
        put(&mut out, "splitnum");
        out.extend_from_slice(&[128, 0]);
        let pairs = [
            ("hostname", net.live.motd().1),
            ("gametype", "SMP".to_owned()),
            ("game_id", "MINECRAFT".to_owned()),
            ("version", magnetite_data::version::VERSION_NAME.to_owned()),
            ("plugins", String::new()),
            ("map", self.info.level_name.clone()),
            ("numplayers", names.len().to_string()),
            ("maxplayers", self.info.max_players.to_string()),
            ("hostport", self.info.server_port.to_string()),
            ("hostip", self.host_ip.clone()),
        ];
        for (k, v) in pairs {
            put(&mut out, k);
            put(&mut out, &v);
        }
        out.extend_from_slice(&[0, 1]);
        put(&mut out, "player_");
        out.push(0);
        for n in &names {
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

/// Big endian int at an offset, zero when the packet is too short, like vanilla intFromNetworkByteArray.
fn network_int(b: &[u8], at: usize) -> i32 {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, i32::from_be_bytes)
}

/// A random challenge below 16777216.
fn rand_token() -> i32 {
    (uuid::Uuid::new_v4().as_u128() % 16_777_216) as i32
}

/// The address vanilla reports without server-ip, the local address of the host.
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

/// Starts the query listener like vanilla QueryThreadGs4.create.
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
            if let Some(reply) = query.answer(&buf[..n], from, Instant::now()) {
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
            },
            Arc::new(NoPlayers),
        )
        .unwrap();
        QueryInfo {
            net,
            level_name: "world".into(),
            server_port: 25565,
            max_players: 20,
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
        // Port zero is refused like vanilla, so bind a free port first and reuse it.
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
