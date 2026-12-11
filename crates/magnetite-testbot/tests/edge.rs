// Network layer alone, proxy forwarding, PROXY protocol, status, rate limits, kicks, timeouts, cookies and transfers.

use magnetite_data::packets::{configuration, login, play};
use magnetite_net::{
    Link, LoginGate, Net, NetConfig, ProxyConfig, ProxyMode, Reader, StatusSource, Writer,
};
use magnetite_protocol::packets::config::{Disconnect, FinishConfigurationIn, KeepAlive};
use magnetite_protocol::packets::login::{
    LoginAcknowledged, LoginCompression, LoginDisconnect, LoginHello,
};
use magnetite_protocol::packets::play::{ChatSessionUpdate, CookieResponsePlay, DisconnectPlay};
use magnetite_protocol::packets::{CookieResponseConfig, CookieResponseLogin};
use magnetite_protocol::types::{ByteArray, GameProfile, Property};
use magnetite_protocol::{
    Encode, PROTOCOL_VERSION, Packet, decode_exact, write_string, write_varint,
};
use magnetite_testbot::edge::{self, Opts, Outcome, Velocity};
use magnetite_text::Component;
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};
use sha1::{Digest, Sha1};
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::sleep;
use uuid::Uuid;

struct Three;

impl StatusSource for Three {
    fn online(&self) -> usize {
        3
    }
}

#[derive(Default)]
struct Seen(Mutex<Vec<(String, SocketAddr)>>);

impl LoginGate for Seen {
    fn check(&self, profile: &GameProfile, addr: SocketAddr) -> Option<Component> {
        self.0.lock().unwrap().push((profile.name.clone(), addr));
        None
    }
}

fn config() -> NetConfig {
    NetConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        online_mode: false,
        compression_threshold: Some(256),
        motd: Component::from_legacy("Hello"),
        max_players: 20,
        code_of_conduct: None,
        motd_raw: "Hello".into(),
        proxy: ProxyConfig::default(),
        rate_limit: 0,
        prevent_proxy: false,
        enable_status: true,
        hide_online_players: false,
        enforce_secure_profile: true,
        accept_transfers: false,
        icon: None,
        chat_spam_seconds: 10,
        command_spam_seconds: 10,
    }
}

async fn start(cfg: NetConfig) -> (SocketAddr, Arc<Seen>) {
    let net = Net::new(cfg, Arc::new(Three)).unwrap();
    let seen = Arc::new(Seen::default());
    net.set_gate(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(net.listen(listener));
    (addr, seen)
}

fn velocity_config() -> NetConfig {
    let mut c = config();
    c.proxy = ProxyConfig {
        mode: ProxyMode::Velocity,
        secret: b"hunter2".to_vec(),
        ..ProxyConfig::default()
    };
    c
}

fn steve() -> GameProfile {
    GameProfile {
        id: uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
        name: "Steve".into(),
        properties: vec![Property {
            name: "textures".into(),
            value: "skin".into(),
            signature: Some("sig".into()),
        }],
    }
}

fn bungee_config(tokens: &[&str]) -> NetConfig {
    let mut c = config();
    c.proxy = ProxyConfig {
        mode: ProxyMode::Bungeecord,
        bungeeguard_tokens: tokens.iter().map(|t| t.to_string()).collect(),
        ..ProxyConfig::default()
    };
    c
}

struct Nobody;

impl StatusSource for Nobody {
    fn online(&self) -> usize {
        0
    }
}

async fn start_net(cfg: NetConfig) -> (SocketAddr, Arc<Net>) {
    let net = Net::new(cfg, Arc::new(Nobody)).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(net.clone().listen(listener));
    (addr, net)
}

fn raw(id: i32, body: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = Vec::new();
    write_varint(&mut v, id);
    body(&mut v);
    v
}

fn frame(packet: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    write_varint(&mut v, packet.len() as i32);
    v.extend_from_slice(packet);
    v
}

fn handshake(intent: i32) -> Vec<u8> {
    raw(0, |b| {
        write_varint(b, PROTOCOL_VERSION);
        write_string(b, "localhost");
        25565u16.encode(b);
        write_varint(b, intent);
    })
}

fn hello(name: &str) -> Vec<u8> {
    LoginHello {
        name: name.into(),
        uuid: Uuid::nil(),
    }
    .to_bytes()
}

// Opens a connection and writes raw bytes before any framing.
async fn connect_raw(addr: SocketAddr, bytes: &[u8]) -> (Reader, Writer) {
    let mut sock = TcpStream::connect(addr).await.unwrap();
    sock.write_all(bytes).await.unwrap();
    magnetite_net::split(sock)
}

// Logs in up to the login result without acknowledging it. Returns the compression threshold.
async fn login_watch(addr: SocketAddr, name: &str) -> (Option<i32>, Reader, Writer) {
    let mut first = frame(&handshake(2));
    first.extend(frame(&hello(name)));
    let (mut r, mut w) = connect_raw(addr, &first).await;
    let mut threshold = None;
    loop {
        let (id, body) = r.next().await.unwrap();
        match id {
            login::clientbound::LOGIN_COMPRESSION => {
                let c: LoginCompression = decode_exact(&body).unwrap();
                threshold = Some(c.threshold);
                r.set_threshold(Some(c.threshold as usize));
                w.set_threshold(Some(c.threshold as usize));
            }
            login::clientbound::LOGIN_FINISHED => return (threshold, r, w),
            other => panic!("unexpected login packet {other}"),
        }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Login,
    Config,
    Play,
}

// Reads until the disconnect packet of the phase and returns its reason as JSON text.
async fn kicked(r: &mut Reader, phase: Phase) -> Result<String, String> {
    let wait = async {
        loop {
            let (id, body) = r
                .next()
                .await
                .map_err(|e| format!("closed without a reason, {e}"))?;
            let json = match phase {
                Phase::Login if id == login::clientbound::LOGIN_DISCONNECT => {
                    decode_exact::<LoginDisconnect>(&body).unwrap().reason_json
                }
                Phase::Config if id == configuration::clientbound::DISCONNECT => {
                    decode_exact::<Disconnect>(&body)
                        .unwrap()
                        .reason
                        .to_json()
                        .to_string()
                }
                Phase::Play if id == play::clientbound::DISCONNECT => {
                    decode_exact::<DisconnectPlay>(&body)
                        .unwrap()
                        .reason
                        .to_json()
                        .to_string()
                }
                _ => continue,
            };
            return Ok(json);
        }
    };
    tokio::time::timeout(Duration::from_secs(40), wait)
        .await
        .unwrap_or_else(|_| Err("no disconnect in time".into()))
}

async fn join(addr: SocketAddr, name: &str) -> (Reader, Writer) {
    let (outcome, mut r, mut w) = edge::login(addr, Opts::new(name)).await.unwrap();
    assert!(matches!(outcome, Outcome::Finished(_)), "{name} was kicked");
    edge::finish_config(&mut r, &mut w).await.unwrap();
    (r, w)
}

// Takes joined links off the queue until the named one shows up.
async fn link_of(net: &Net, seen: &mut Vec<Arc<Link>>, name: &str) -> Arc<Link> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        while let Some(j) = net.joins.pop() {
            seen.push(j.link);
        }
        if let Some(l) = seen.iter().find(|l| l.profile.name == name) {
            return l.clone();
        }
        assert!(Instant::now() < deadline, "{name} never joined");
        sleep(Duration::from_millis(20)).await;
    }
}

async fn flood(w: &mut Writer, packet: &[u8]) {
    for _ in 0..4 {
        for _ in 0..300 {
            w.push_raw(packet);
        }
        if w.flush().await.is_err() {
            return;
        }
        sleep(Duration::from_millis(700)).await;
    }
}

// Sends a packet every quarter second for the given time. Some means the server said goodbye.
async fn drive(
    r: &mut Reader,
    w: &mut Writer,
    secs: u64,
    mut packet: impl FnMut(u64) -> Vec<u8>,
) -> Option<Result<String, String>> {
    let send = async {
        for i in 0..secs * 4 {
            w.push_raw(&packet(i));
            w.push_raw(&raw(play::serverbound::CLIENT_TICK_END, |_| {}));
            if w.flush().await.is_err() {
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
    };
    tokio::select! {
        why = kicked(r, Phase::Play) => Some(why),
        _ = send => None,
    }
}

fn move_to(x: f64) -> Vec<u8> {
    raw(play::serverbound::MOVE_PLAYER_POS, |b| {
        x.encode(b);
        64.0f64.encode(b);
        0.5f64.encode(b);
        b.push(1);
    })
}

fn turn(yaw: f32) -> Vec<u8> {
    raw(play::serverbound::MOVE_PLAYER_ROT, |b| {
        yaw.encode(b);
        0.0f32.encode(b);
        b.push(1);
    })
}

const SHA1_PREFIX: [u8; 15] = [
    0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
];

fn sign_sha1(key: &RsaPrivateKey, data: &[u8]) -> Vec<u8> {
    let scheme = Pkcs1v15Sign {
        hash_len: Some(20),
        prefix: SHA1_PREFIX.to_vec().into_boxed_slice(),
    };
    key.sign(scheme, &Sha1::digest(data)).unwrap()
}

// Velocity data of version 3 carrying a chat key signed for the holder.
fn velocity_v3(
    profile: &GameProfile,
    holder: Uuid,
    expires: i64,
    der: &[u8],
    sig: &[u8],
) -> Vec<u8> {
    let mut d = Vec::new();
    write_varint(&mut d, 3);
    write_string(&mut d, "203.0.113.7");
    profile.encode(&mut d);
    expires.encode(&mut d);
    ByteArray(der.to_vec()).encode(&mut d);
    ByteArray(sig.to_vec()).encode(&mut d);
    true.encode(&mut d);
    holder.encode(&mut d);
    d
}

#[tokio::test]
async fn velocity_forwarding_versions_one_to_four() {
    let (addr, seen) = start(velocity_config()).await;
    for version in 1..=4 {
        let mut o = Opts::new("Ignored");
        let data = edge::velocity_data(version, "203.0.113.7", &steve());
        o.velocity = Velocity::Sign(b"hunter2".to_vec(), data);
        let (outcome, _, _) = edge::login(addr, o).await.unwrap();
        let Outcome::Finished(p) = outcome else {
            panic!("version {version} was kicked")
        };
        assert_eq!(p, steve());
    }
    let seen = seen.0.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert!(
        seen.iter()
            .all(|(n, a)| n == "Steve" && a.ip().to_string() == "203.0.113.7")
    );
}

#[tokio::test]
async fn velocity_kicks_bad_secret_and_missing_answer() {
    let (addr, _) = start(velocity_config()).await;
    let mut o = Opts::new("Steve");
    let data = edge::velocity_data(1, "203.0.113.7", &steve());
    o.velocity = Velocity::Sign(b"wrong".to_vec(), data);
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Kicked(r) if r.contains("verify")));

    let mut o = Opts::new("Steve");
    o.velocity = Velocity::Refuse;
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Kicked(r) if r.contains("Velocity")));
}

#[tokio::test]
async fn bungeecord_handshake_forwarding() {
    let (addr, seen) = start(bungee_config(&[])).await;
    let json = r#"[{"name":"textures","value":"skin","signature":"sig"}]"#;
    let mut o = Opts::new("Steve");
    o.host =
        format!("play.example.com\x00198.51.100.4\x00069a79f444e94726a5befca90e38aaf5\0{json}");
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    let Outcome::Finished(p) = outcome else {
        panic!("kicked")
    };
    assert_eq!(p, steve());
    assert_eq!(seen.0.lock().unwrap()[0].1.ip().to_string(), "198.51.100.4");

    // A client that skipped the proxy has no forwarding data.
    let (outcome, _, _) = edge::login(addr, Opts::new("Steve")).await.unwrap();
    assert!(matches!(outcome, Outcome::Kicked(r) if r.contains("BungeeCord")));
}

#[tokio::test]
async fn bungeeguard_token_is_checked() {
    let (addr, _) = start(bungee_config(&["tok"])).await;
    let host = |token: &str| {
        let json = format!(r#"[{{"name":"bungeeguard-token","value":"{token}"}}]"#);
        format!("h\x00198.51.100.4\x00069a79f444e94726a5befca90e38aaf5\0{json}")
    };
    let mut o = Opts::new("Steve");
    o.host = host("tok");
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    let Outcome::Finished(p) = outcome else {
        panic!("kicked")
    };
    assert!(p.properties.is_empty(), "the token is not passed on");
    let mut o = Opts::new("Steve");
    o.host = host("bad");
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Kicked(_)));
}

#[tokio::test]
async fn proxy_protocol_v1_and_v2() {
    let mut c = config();
    c.proxy.haproxy = true;
    let (addr, seen) = start(c).await;
    let mut o = Opts::new("Alice");
    o.prefix = edge::proxy_v2([192, 0, 2, 9], 4000);
    assert!(matches!(
        edge::login(addr, o).await.unwrap().0,
        Outcome::Finished(_)
    ));
    let mut o = Opts::new("Bob");
    o.prefix = b"PROXY TCP4 198.51.100.2 10.0.0.1 5000 25565\r\n".to_vec();
    assert!(matches!(
        edge::login(addr, o).await.unwrap().0,
        Outcome::Finished(_)
    ));
    {
        let seen = seen.0.lock().unwrap();
        assert_eq!(seen[0].1, "192.0.2.9:4000".parse().unwrap());
        assert_eq!(seen[1].1, "198.51.100.2:5000".parse().unwrap());
    }
    // Without the header the connection is dropped.
    assert!(edge::login(addr, Opts::new("Eve")).await.is_err());
    // Status works behind PROXY too.
    let json = edge::status(addr, &edge::proxy_v2([192, 0, 2, 9], 1))
        .await
        .unwrap();
    assert!(json.contains("\"online\":3"));
}

#[tokio::test]
async fn status_icon_hide_and_disable() {
    let dir = std::env::temp_dir().join("magnetite-edge-icon");
    std::fs::create_dir_all(&dir).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&64u32.to_be_bytes());
    png.extend_from_slice(&64u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    std::fs::write(dir.join("server-icon.png"), &png).unwrap();
    let icon = magnetite_net::load_icon(&dir.join("server-icon.png")).unwrap();
    assert!(icon.starts_with("data:image/png;base64,"));
    std::fs::write(dir.join("bad.png"), b"nope").unwrap();
    assert!(magnetite_net::load_icon(&dir.join("bad.png")).is_none());

    let mut c = config();
    c.icon = Some(icon);
    c.hide_online_players = true;
    let (addr, _) = start(c).await;
    let json: serde_json::Value =
        serde_json::from_str(&edge::status(addr, &[]).await.unwrap()).unwrap();
    assert!(
        json["favicon"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png")
    );
    assert_eq!(json["players"]["online"], 3);
    assert_eq!(json["players"]["max"], 20);
    assert_eq!(json["players"]["sample"].as_array().unwrap().len(), 0);
    assert_eq!(json["enforcesSecureChat"], false);

    let mut c = config();
    c.enable_status = false;
    let (addr, _) = start(c).await;
    assert!(edge::status(addr, &[]).await.is_err());
    assert!(edge::legacy_ping(addr, &[0xFE]).await.is_err());
}

#[tokio::test]
async fn legacy_pings_are_answered() {
    let (addr, _) = start(config()).await;
    let beta = edge::legacy_ping(addr, &[0xFE]).await.unwrap();
    assert_eq!(beta, "Hello\u{a7}3\u{a7}20");
    let v14 = edge::legacy_ping(addr, &[0xFE, 0x01]).await.unwrap();
    let parts: Vec<&str> = v14.split('\0').collect();
    assert_eq!(parts[0], "\u{a7}1");
    assert_eq!(&parts[3..], ["Hello", "3", "20"]);
    let v16 = edge::legacy_ping(addr, &[0xFE, 0x01, 0xFA, 0, 11])
        .await
        .unwrap();
    assert!(v16.starts_with("\u{a7}1\0"));
}

#[tokio::test]
async fn rate_limit_kicks_floods() {
    let mut c = config();
    c.rate_limit = 20;
    let (addr, _) = start(c).await;
    let (outcome, mut r, mut w) = edge::login(addr, Opts::new("Flood")).await.unwrap();
    assert!(matches!(outcome, Outcome::Finished(_)));
    edge::finish_config(&mut r, &mut w).await.unwrap();
    let mut tick_end = Vec::new();
    write_varint(&mut tick_end, play::serverbound::CLIENT_TICK_END);
    for _ in 0..4 {
        for _ in 0..300 {
            w.push_raw(&tick_end);
        }
        if w.flush().await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    // The kick arrives as a disconnect packet, not as a reset.
    let kicked = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match r.next().await {
                Ok((id, _)) if id == play::clientbound::DISCONNECT => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    })
    .await;
    assert_eq!(
        kicked.ok(),
        Some(true),
        "the flood was not kicked with a reason"
    );
}

#[tokio::test]
async fn transfers_and_cookies() {
    let (addr, _) = start(config()).await;
    let mut o = Opts::new("Mover");
    o.intent = 3;
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Kicked(r) if r.contains("transfers_disabled")));

    let mut c = config();
    c.accept_transfers = true;
    let (addr, seen) = start(c).await;
    let mut o = Opts::new("Mover");
    o.intent = 3;
    let (outcome, mut r, mut w) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Finished(_)));
    edge::finish_config(&mut r, &mut w).await.unwrap();
    assert_eq!(seen.0.lock().unwrap().len(), 1);
    // Vanilla never asks for cookies, so an answer is an unexpected query.
    let (_, mut r, mut w) = edge::login(addr, Opts::new("Baker")).await.unwrap();
    w.send(&CookieResponseConfig {
        key: "minecraft:session".into(),
        payload: Some(ByteArray(vec![1, 2, 3])),
    })
    .await
    .unwrap();
    let reason = loop {
        let (id, body) = r.next().await.unwrap();
        if id == configuration::clientbound::DISCONNECT {
            break decode_exact::<Disconnect>(&body)
                .unwrap()
                .reason
                .to_json()
                .to_string();
        }
    };
    assert!(reason.contains("unexpected_query_response"), "{reason}");
}

#[tokio::test]
async fn proxy_headers_only_from_trusted_sources() {
    let mut c = config();
    c.proxy.haproxy = true;
    c.proxy.haproxy_trusted = vec!["192.0.2.0/24".parse().unwrap()];
    let (addr, net) = start_net(c).await;
    let mut o = Opts::new("Spoof");
    o.prefix = edge::proxy_v2([203, 0, 113, 5], 4000);
    assert!(
        edge::login(addr, o).await.is_err(),
        "an untrusted source sent a PROXY header"
    );
    assert!(net.joins.pop().is_none());

    // Loopback is trusted by default and its header is believed.
    let mut c = config();
    c.proxy.haproxy = true;
    let (addr, net) = start_net(c).await;
    let mut o = Opts::new("Real");
    o.prefix = edge::proxy_v2([203, 0, 113, 5], 4000);
    let (outcome, mut r, mut w) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Finished(_)));
    edge::finish_config(&mut r, &mut w).await.unwrap();
    let link = link_of(&net, &mut Vec::new(), "Real").await;
    assert_eq!(link.addr, "203.0.113.5:4000".parse().unwrap());
}

#[tokio::test]
async fn rate_limit_kicks_carry_the_reason() {
    let mut c = config();
    c.rate_limit = 20;
    let (addr, _) = start_net(c).await;
    let (mut r, mut w) = join(addr, "Flood").await;
    flood(&mut w, &raw(play::serverbound::CLIENT_TICK_END, |_| {})).await;
    let why = kicked(&mut r, Phase::Play).await.unwrap();
    assert!(why.contains("disconnect.exceeded_packet_rate"), "{why}");

    // Configuration uses its own disconnect packet.
    let (_, mut r, mut w) = edge::login(addr, Opts::new("Flood2")).await.unwrap();
    flood(
        &mut w,
        &raw(configuration::serverbound::PONG, |b| 7i32.encode(b)),
    )
    .await;
    let why = kicked(&mut r, Phase::Config).await.unwrap();
    assert!(why.contains("disconnect.exceeded_packet_rate"), "{why}");
}

#[tokio::test]
async fn idle_timeout_kicks_only_idle_players() {
    let (addr, net) = start_net(config()).await;
    net.idle_timeout_secs.store(2, Ordering::Relaxed);
    let (mut ir, mut iw) = join(addr, "Idler").await;
    let (mut br, mut bw) = join(addr, "Walker").await;
    let (mut cr, mut cw) = join(addr, "Watcher").await;
    let mut seen = Vec::new();
    let watcher = link_of(&net, &mut seen, "Watcher").await;
    watcher.won_game.store(true, Ordering::Relaxed);
    let t0 = Instant::now();
    let (idler, walker, credits) = tokio::join!(
        // Turning on the spot and housekeeping packets are not activity.
        drive(&mut ir, &mut iw, 6, |i| turn(i as f32 * 10.0)),
        drive(&mut br, &mut bw, 6, |i| move_to(0.5 + i as f64 * 0.2)),
        drive(&mut cr, &mut cw, 6, |_| {
            raw(play::serverbound::CLIENT_TICK_END, |_| {})
        }),
    );
    let why = idler.expect("the idle player stayed").unwrap();
    assert!(why.contains("multiplayer.disconnect.idling"), "{why}");
    assert!(walker.is_none(), "the walking player was kicked {walker:?}");
    assert!(credits.is_none(), "the player in the credits was kicked");
    assert!(t0.elapsed() >= Duration::from_secs(5));
    let idler_link = link_of(&net, &mut seen, "Idler").await;
    assert_eq!(idler_link.quit_reason(), Link::QUIT_KICKED);

    // Leaving the credits counts as activity and the timer runs again.
    let t1 = Instant::now();
    let respawn = raw(play::serverbound::CLIENT_COMMAND, |b| write_varint(b, 0));
    let mut sent = false;
    let after = drive(&mut cr, &mut cw, 6, |_| {
        if std::mem::replace(&mut sent, true) {
            raw(play::serverbound::CLIENT_TICK_END, |_| {})
        } else {
            respawn.clone()
        }
    })
    .await;
    let why = after.expect("the credits player never idled").unwrap();
    assert!(why.contains("multiplayer.disconnect.idling"), "{why}");
    assert!(t1.elapsed() >= Duration::from_secs(2));
    assert!(!watcher.won_game.load(Ordering::Relaxed));
}

#[tokio::test]
async fn slow_clients_time_out_like_vanilla() {
    let (addr, _) = start_net(config()).await;
    let t0 = Instant::now();
    // A login that is never acknowledged ends with slow_login after 600 ticks.
    let slow_login = async {
        let (_, mut r, _w) = login_watch(addr, "Slow").await;
        let why = kicked(&mut r, Phase::Login).await.unwrap();
        assert!(why.contains("multiplayer.disconnect.slow_login"), "{why}");
        assert!(t0.elapsed() >= Duration::from_secs(29));
    };
    // A silent client gets a keep alive, then is dropped by the read timeout without a reason.
    let silent = async {
        let (_, mut r, _w) = edge::login(addr, Opts::new("Silent")).await.unwrap();
        let mut keepalive = None;
        let end = loop {
            match r.next().await {
                Ok((id, _)) if id == configuration::clientbound::KEEP_ALIVE => {
                    keepalive = Some(t0.elapsed())
                }
                Ok((id, _)) if id == configuration::clientbound::DISCONNECT => {
                    panic!("silent client got a reason")
                }
                Ok(_) => {}
                Err(_) => break t0.elapsed(),
            }
        };
        let keepalive = keepalive.expect("no configuration keep alive");
        assert!(keepalive >= Duration::from_secs(14), "{keepalive:?}");
        assert!(end >= Duration::from_secs(29), "{end:?}");
    };
    // Answering keep alives keeps an unfinished configuration open, as in vanilla.
    let patient = async {
        let (_, mut r, mut w) = edge::login(addr, Opts::new("Patient")).await.unwrap();
        let read = async {
            loop {
                let (id, body) = r.next().await?;
                if id == configuration::clientbound::KEEP_ALIVE {
                    let k: KeepAlive = decode_exact(&body).unwrap();
                    w.push_raw(&raw(configuration::serverbound::KEEP_ALIVE, |b| {
                        k.id.encode(b)
                    }));
                    w.flush().await?;
                }
                if id == configuration::clientbound::DISCONNECT {
                    return Ok::<_, std::io::Error>(());
                }
            }
        };
        let got = tokio::time::timeout(Duration::from_secs(33), read).await;
        assert!(got.is_err(), "the patient client was dropped {got:?}");
    };
    // A wrong keep alive answer times the client out with a reason.
    let wrong = async {
        let (_, mut r, mut w) = edge::login(addr, Opts::new("Wrong")).await.unwrap();
        w.push_raw(&raw(configuration::serverbound::KEEP_ALIVE, |b| {
            42i64.encode(b)
        }));
        w.flush().await.unwrap();
        let why = kicked(&mut r, Phase::Config).await.unwrap();
        assert!(why.contains("disconnect.timeout"), "{why}");
    };
    tokio::join!(slow_login, silent, patient, wrong);
}

#[tokio::test]
async fn protocol_faults_are_explained() {
    let (addr, _) = start_net(config()).await;
    let after_handshake = |tail: &[u8]| {
        let mut b = frame(&handshake(2));
        b.extend_from_slice(tail);
        b
    };
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (vec![0xff, 0xff, 0xff, 0x7f], "length wider than 21-bit"),
        (vec![0x00], "Frame length cannot be zero"),
        (frame(&raw(9, |_| {})), "Received unknown packet id 9"),
        (frame(&hello("bad name")), "Invalid characters in username"),
        (
            frame(&[0xff, 0xff, 0xff, 0xff, 0xff, 0x01]),
            "DecoderException",
        ),
        (
            frame(&raw(login::serverbound::KEY, |_| {})),
            "Unexpected key packet",
        ),
    ];
    for (tail, want) in cases {
        let (mut r, _w) = connect_raw(addr, &after_handshake(&tail)).await;
        let why = kicked(&mut r, Phase::Login).await.unwrap();
        assert!(why.contains(want), "{want} not in {why}");
    }

    // A compressed frame that claims less than the threshold is refused in configuration.
    let (_, mut r, mut w) = edge::login(addr, Opts::new("Squeeze")).await.unwrap();
    w.set_threshold(None);
    w.push_raw(&[10, 0x78, 0x9c, 0x03, 0x00]);
    w.flush().await.unwrap();
    let why = kicked(&mut r, Phase::Config).await.unwrap();
    assert!(why.contains("disconnect.genericReason"), "{why}");

    // More than the protocol maximum of 8 MiB is refused too.
    let (_, mut r, mut w) = edge::login(addr, Opts::new("Balloon")).await.unwrap();
    w.set_threshold(None);
    let mut claim = Vec::new();
    write_varint(&mut claim, 8_388_609);
    claim.extend_from_slice(&[0x78, 0x9c, 0x03, 0x00]);
    w.push_raw(&claim);
    w.flush().await.unwrap();
    let why = kicked(&mut r, Phase::Config).await.unwrap();
    assert!(why.contains("disconnect.genericReason"), "{why}");

    // A broken packet id in play is answered with the play disconnect packet.
    let (mut r, mut w) = join(addr, "Garbled").await;
    w.push_raw(&[0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    w.flush().await.unwrap();
    let why = kicked(&mut r, Phase::Play).await.unwrap();
    assert!(why.contains("Internal Exception"), "{why}");

    // An oversized plugin message is refused like vanilla.
    let (mut r, mut w) = join(addr, "Chatty").await;
    w.push_raw(&raw(play::serverbound::CUSTOM_PAYLOAD, |b| {
        write_string(b, "test:big");
        b.extend(std::iter::repeat_n(7u8, 40_000));
    }));
    w.flush().await.unwrap();
    let why = kicked(&mut r, Phase::Play).await.unwrap();
    assert!(
        why.contains("Payload may not be larger than 32767 bytes"),
        "{why}"
    );
}

#[tokio::test]
async fn compression_thresholds_follow_the_setting() {
    for threshold in [None, Some(0), Some(64)] {
        let mut c = config();
        c.compression_threshold = threshold;
        let (addr, net) = start_net(c).await;
        let (seen, mut r, mut w) = login_watch(addr, "Squash").await;
        assert_eq!(seen, threshold.map(|t| t as i32));
        w.send(&LoginAcknowledged).await.unwrap();
        edge::finish_config(&mut r, &mut w).await.unwrap();
        // Small and large packets both pass in play.
        let brand = |len: usize| {
            raw(play::serverbound::CUSTOM_PAYLOAD, |b| {
                write_string(b, "test:any");
                b.extend(std::iter::repeat_n(1u8, len));
            })
        };
        w.push_raw(&brand(3));
        w.push_raw(&brand(5000));
        w.flush().await.unwrap();
        let link = link_of(&net, &mut Vec::new(), "Squash").await;
        let deadline = Instant::now() + Duration::from_secs(3);
        while link.inbound.len() < 2 {
            assert!(Instant::now() < deadline, "packets lost at {threshold:?}");
            assert!(!link.is_closed(), "kicked at {threshold:?}");
            sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test]
async fn cookies_transfers_and_task_order() {
    let mut c = config();
    c.accept_transfers = true;
    let (addr, net) = start_net(c).await;
    let unexpected = "multiplayer.disconnect.unexpected_query_response";
    let cookie = || Some(ByteArray(vec![1, 2, 3]));

    // Vanilla never asks for cookies, so an answer in any phase is a kick.
    let (_, mut r, mut w) = login_watch(addr, "Biscuit").await;
    w.send(&CookieResponseLogin {
        key: "minecraft:session".into(),
        payload: cookie(),
    })
    .await
    .unwrap();
    let why = kicked(&mut r, Phase::Login).await.unwrap();
    assert!(why.contains(unexpected), "{why}");

    let (_, mut r, mut w) = edge::login(addr, Opts::new("Cracker")).await.unwrap();
    w.send(&CookieResponseConfig {
        key: "minecraft:session".into(),
        payload: cookie(),
    })
    .await
    .unwrap();
    let why = kicked(&mut r, Phase::Config).await.unwrap();
    assert!(why.contains(unexpected), "{why}");

    let (mut r, mut w) = join(addr, "Wafer").await;
    w.send(&CookieResponsePlay {
        key: "minecraft:session".into(),
        payload: cookie(),
    })
    .await
    .unwrap();
    let why = kicked(&mut r, Phase::Play).await.unwrap();
    assert!(why.contains(unexpected), "{why}");

    // Finishing before the registries were sent breaks the vanilla task order.
    let (_, mut r, mut w) = edge::login(addr, Opts::new("Hasty")).await.unwrap();
    w.send(&FinishConfigurationIn).await.unwrap();
    let why = kicked(&mut r, Phase::Config).await.unwrap();
    assert!(
        why.contains("current task: synchronize_registries"),
        "{why}"
    );

    // A transferred player is marked as such.
    let mut o = Opts::new("Mover");
    o.intent = 3;
    let (outcome, mut r, mut w) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Finished(_)));
    edge::finish_config(&mut r, &mut w).await.unwrap();
    let mut seen = Vec::new();
    assert!(link_of(&net, &mut seen, "Mover").await.transferred);
    join(addr, "Walker").await;
    assert!(!link_of(&net, &mut seen, "Walker").await.transferred);
}

#[tokio::test]
async fn velocity_chat_key_is_kept_and_checked() {
    let mut rng = rand::thread_rng();
    let services = RsaPrivateKey::new(&mut rng, 1024).unwrap();
    let player_key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
    let der = RsaPublicKey::from(&player_key)
        .to_public_key_der()
        .unwrap()
        .as_bytes()
        .to_vec();
    let services_der = RsaPublicKey::from(&services)
        .to_public_key_der()
        .unwrap()
        .as_bytes()
        .to_vec();
    let mut c = config();
    c.proxy = ProxyConfig {
        mode: ProxyMode::Velocity,
        secret: b"hunter2".to_vec(),
        ..ProxyConfig::default()
    };
    let (addr, net) = start_net(c).await;
    net.trust_service_keys_der(&[services_der]).unwrap();
    let profile = GameProfile {
        id: uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
        name: "Steve".into(),
        properties: vec![Property {
            name: "textures".into(),
            value: "skin".into(),
            signature: None,
        }],
    };
    // The proxy names another account as the key holder, as Velocity does for linked keys.
    let holder = Uuid::new_v4();
    let expires = 4_000_000_000_000i64;
    let mut payload = holder.as_bytes().to_vec();
    payload.extend_from_slice(&expires.to_be_bytes());
    payload.extend_from_slice(&der);
    let sig = sign_sha1(&services, &payload);

    let mut o = Opts::new("Steve");
    o.velocity = Velocity::Sign(
        b"hunter2".to_vec(),
        velocity_v3(&profile, holder, expires, &der, &sig),
    );
    let (outcome, mut r, mut w) = edge::login(addr, o).await.unwrap();
    assert!(matches!(outcome, Outcome::Finished(_)), "{outcome:?}");
    edge::finish_config(&mut r, &mut w).await.unwrap();
    let link = link_of(&net, &mut Vec::new(), "Steve").await;
    let kept = link.chat.lock().forwarded_key().cloned().expect("key kept");
    assert_eq!((kept.holder, kept.legacy), (holder, false));

    // The client sends the same key as its chat session, which is checked for the holder.
    w.send(&ChatSessionUpdate {
        session_id: Uuid::new_v4(),
        expires_at: expires,
        public_key: der.clone(),
        key_signature: sig.clone(),
    })
    .await
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(l) = net.chat_events.pop() {
            assert_eq!(l.profile.name, "Steve");
            break;
        }
        assert!(!link.is_closed(), "the session was refused");
        assert!(Instant::now() < deadline, "the session was never accepted");
        sleep(Duration::from_millis(20)).await;
    }
    assert!(link.chat.lock().session().is_some());

    // A key that Mojang did not sign for the holder is refused at login, like Paper.
    let mut o = Opts::new("Steve");
    o.velocity = Velocity::Sign(
        b"hunter2".to_vec(),
        velocity_v3(&profile, Uuid::new_v4(), expires, &der, &sig),
    );
    let (outcome, _, _) = edge::login(addr, o).await.unwrap();
    assert!(
        matches!(&outcome, Outcome::Kicked(r) if r.contains("Unable to validate forwarded player key")),
        "{outcome:?}"
    );
}
