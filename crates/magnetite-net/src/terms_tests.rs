// Checks of logins that plugins settle in the pipeline of their connection.

use super::tests::{Pass, configure_halves, listen_with, next_join};
use super::*;
use crate::pipe::{EMIT_LOGIN, EMIT_TO_SERVER, emit, frames, pack};
use crate::{LoginGate, NetConfig, PipeEvent, Pipelines, offline_uuid, split};
use magnetite_data::packets::login::clientbound as cb;
use magnetite_protocol::Encode;
use magnetite_protocol::packets::handshake::Intention;
use magnetite_protocol::types::Property;
use std::sync::atomic::AtomicUsize;

const VOUCHED: i64 = 1;
const ANY_NAME: i64 = 2;
const PLAYER: &str = ".Far Away";

#[derive(Clone, Copy, PartialEq)]
enum When {
    // Takes the first login packet away.
    Instead,
    Before,
    After,
}

// A plugin that settles the login of every connection.
struct Plugin {
    when: When,
    flags: i64,
    terms: Vec<u8>,
    seen: AtomicUsize,
}

impl Pipelines for Plugin {
    fn open(&self, id: u64, remote: SocketAddr, local: SocketAddr) -> bool {
        Pass.open(id, remote, local)
    }

    fn inbound(&self, id: u64, batch: &[u8]) {
        for frame in frames(batch) {
            // The handshake comes before the login.
            let login = self.seen.fetch_add(1, Ordering::Relaxed) == 1;
            if login && self.when != When::After {
                emit(id, EMIT_LOGIN, self.flags, &self.terms);
            }
            if !login || self.when != When::Instead {
                let mut one = Vec::new();
                pack(&mut one, frame);
                emit(id, EMIT_TO_SERVER, 0, &one);
            }
            if login && self.when == When::After {
                emit(id, EMIT_LOGIN, self.flags, &self.terms);
            }
        }
    }

    fn outbound(&self, id: u64, batch: &[u8]) {
        Pass.outbound(id, batch);
    }

    fn event(&self, id: u64, event: PipeEvent) {
        Pass.event(id, event);
    }
}

fn profile(name: &str) -> GameProfile {
    GameProfile {
        id: Uuid::from_u128(77),
        name: name.into(),
        properties: vec![Property {
            name: "textures".into(),
            value: "skin".into(),
            signature: None,
        }],
    }
}

// The address and the profile the way the bridge packs them.
fn terms(addr: &[u8], profile: Option<GameProfile>) -> Vec<u8> {
    let mut packed = Vec::new();
    profile.inspect(|p| p.encode(&mut packed));
    let mut out = Vec::new();
    pack(&mut out, addr);
    pack(&mut out, &packed);
    out
}

const FAR: &[u8] = &[10, 0, 0, 9, 0x63, 0xdd];

fn online(config: &mut NetConfig) {
    config.online_mode = true;
}

async fn serve(
    change: impl FnOnce(&mut NetConfig),
    when: When,
    flags: i64,
    terms: Vec<u8>,
) -> (Arc<Net>, SocketAddr) {
    let (net, addr) = listen_with(change).await;
    net.set_pipelines(Arc::new(Plugin {
        when,
        flags,
        terms,
        seen: AtomicUsize::new(0),
    }));
    (net, addr)
}

async fn knock(addr: SocketAddr, packets: &[Vec<u8>]) -> Option<(i32, Vec<u8>)> {
    knock_through(addr, "localhost", packets).await
}

// Sends a handshake and then these packets. Returns what the server answers first.
async fn knock_through(
    addr: SocketAddr,
    host: &str,
    packets: &[Vec<u8>],
) -> Option<(i32, Vec<u8>)> {
    let (mut r, mut w) = split(TcpStream::connect(addr).await.unwrap());
    w.push(&Intention {
        protocol: PROTOCOL_VERSION,
        host: host.into(),
        port: addr.port(),
        intent: 2,
    });
    packets.iter().for_each(|p| w.push_raw(p));
    w.flush().await.unwrap();
    r.next().await.ok()
}

fn hello(name: &str) -> Vec<u8> {
    LoginHello {
        name: name.into(),
        uuid: Uuid::nil(),
    }
    .to_bytes()
}

fn told(body: &[u8]) -> String {
    decode_exact::<LoginDisconnect>(body).unwrap().reason_json
}

// Remembers who the checks saw and refuses when asked to.
#[derive(Default)]
struct Guard {
    seen: parking_lot::Mutex<Vec<Caller>>,
    banned: bool,
    uninvited: bool,
}

impl LoginGate for Guard {
    fn login(&self, caller: &Caller) -> Result<GameProfile, Box<Component>> {
        self.seen.lock().push(caller.clone());
        if self.uninvited {
            return Err(Box::new(Component::text("Not invited")));
        }
        Ok(caller.profile.clone())
    }

    fn admit(&self, caller: &Caller) -> Option<Component> {
        self.seen.lock().push(caller.clone());
        self.banned.then(|| Component::text("Banned"))
    }

    fn enter(&self, _: &Configuring) -> Option<Component> {
        None
    }
}

#[tokio::test]
async fn a_vouched_player_joins_without_the_account_check() {
    let given = terms(FAR, Some(profile(PLAYER)));
    let (net, addr) = serve(online, When::Instead, VOUCHED, given).await;
    let guard = Arc::new(Guard::default());
    net.set_gate(guard.clone());
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished, "{seen:?}");
    assert_eq!(seen.name, PLAYER);
    let link = next_join(&net).await.link;
    assert_eq!(link.profile, profile(PLAYER));
    assert_eq!(link.addr, "10.0.0.9:25565".parse().unwrap());
    let callers = guard.seen.lock();
    assert_eq!(callers.len(), 2, "both checks ran");
    for caller in callers.iter() {
        assert_eq!(caller.profile, profile(PLAYER));
        assert_eq!(caller.addr, link.addr);
        assert!(caller.socket.ip().is_loopback());
    }
}

#[tokio::test]
async fn the_checks_still_refuse_a_vouched_player() {
    for (banned, reason) in [(true, "Banned"), (false, "Not invited")] {
        let given = terms(&[], Some(profile(PLAYER)));
        let (net, addr) = serve(online, When::Instead, VOUCHED, given).await;
        net.set_gate(Arc::new(Guard {
            banned,
            uninvited: !banned,
            ..Guard::default()
        }));
        let (id, body) = knock(addr, &[hello("Tester")]).await.unwrap();
        assert_eq!(id, cb::LOGIN_DISCONNECT);
        assert!(told(&body).contains(reason));
        assert!(net.joins.is_empty());
    }
}

#[tokio::test]
async fn nobody_vouches_once_the_client_said_hello() {
    let given = terms(&[], Some(profile(PLAYER)));
    let (_net, addr) = serve(online, When::After, VOUCHED, given).await;
    let (id, _) = knock(addr, &[hello("Tester")]).await.unwrap();
    assert_eq!(id, cb::KEY, "the account check starts");
}

#[tokio::test]
async fn a_client_cannot_vouch_for_itself() {
    for hooked in [false, true] {
        let (net, addr) = listen_with(online).await;
        if hooked {
            net.set_pipelines(Arc::new(Pass));
        }
        let mut bodies = vec![terms(FAR, Some(profile(PLAYER))), Vec::new()];
        profile(PLAYER).encode(&mut bodies[1]);
        // The shape of a key.
        bodies.push(terms(&[7; 16], None));
        bodies.push([16, 0, 0, 0].iter().copied().chain([7; 16]).collect());
        for body in bodies {
            // The number of the signal itself is among the ids.
            for first in 0..=16u8 {
                let packet = [&[first], body.as_slice()].concat();
                let got = knock(addr, &[packet, hello("Tester")]).await;
                let id = got.map(|(id, _)| id);
                assert!(
                    matches!(id, None | Some(cb::LOGIN_DISCONNECT)),
                    "id {first} got {id:?}"
                );
            }
        }
        let (id, _) = knock(addr, &[hello("Tester")]).await.unwrap();
        assert_eq!(id, cb::KEY, "an honest client has to prove its account");
        assert!(net.joins.is_empty());
    }
}

#[tokio::test]
async fn a_profile_without_a_voucher_only_counts_offline() {
    let given = || terms(FAR, Some(profile("Tester")));
    let (_net, addr) = serve(online, When::Before, 0, given()).await;
    let (id, _) = knock(addr, &[hello("Tester")]).await.unwrap();
    assert_eq!(id, cb::KEY, "the account check starts");

    let (net, addr) = serve(|_| {}, When::Before, 0, given()).await;
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished, "{seen:?}");
    let link = next_join(&net).await.link;
    assert_eq!(link.profile, profile("Tester"));
    assert_eq!(link.addr.ip().to_string(), "10.0.0.9");
}

#[tokio::test]
async fn a_plugin_may_allow_names_that_clients_cannot_type() {
    let (_net, addr) = serve(|_| {}, When::Before, 0, terms(&[], None)).await;
    let (id, body) = knock(addr, &[hello(PLAYER)]).await.unwrap();
    assert_eq!(id, cb::LOGIN_DISCONNECT);
    assert!(told(&body).contains("Invalid characters in username"));

    let (_net, addr) = serve(|_| {}, When::Before, ANY_NAME, terms(&[], None)).await;
    let (id, body) = knock(addr, &[hello(PLAYER)]).await.unwrap();
    assert_eq!(id, cb::LOGIN_FINISHED);
    let done: LoginFinished = decode_exact(&body).unwrap();
    assert_eq!(done.profile.id, offline_uuid(PLAYER));
}

#[tokio::test]
async fn proxies_keep_their_say_over_vouched_players() {
    let given = || terms(&[], Some(profile(PLAYER)));
    for (mode, reason) in [
        (ProxyMode::Velocity, "connect with Velocity"),
        (ProxyMode::Bungeecord, "BungeeCord config"),
    ] {
        let change = |config: &mut NetConfig| config.proxy.mode = mode;
        let (net, addr) = serve(change, When::Instead, VOUCHED, given()).await;
        let (id, body) = knock(addr, &[hello("Tester")]).await.unwrap();
        assert_eq!(id, cb::LOGIN_DISCONNECT);
        assert!(told(&body).contains(reason));
        assert!(net.joins.is_empty());
    }
}

#[tokio::test]
async fn a_plugin_vouches_behind_a_proxy_that_forwards() {
    let given = terms(&[], Some(profile(PLAYER)));
    let change = |config: &mut NetConfig| config.proxy.mode = ProxyMode::Bungeecord;
    let (net, addr) = serve(change, When::Instead, VOUCHED, given).await;
    let guard = Arc::new(Guard::default());
    net.set_gate(guard.clone());
    let host = format!("localhost\x0010.0.0.7\0{}", Uuid::nil().simple());
    let (id, body) = knock_through(addr, &host, &[hello("Tester")])
        .await
        .unwrap();
    assert_eq!(id, cb::LOGIN_FINISHED);
    let done: LoginFinished = decode_exact(&body).unwrap();
    assert_eq!(done.profile, profile(PLAYER));
    assert_eq!(guard.seen.lock()[0].addr.ip().to_string(), "10.0.0.7");
}

#[tokio::test]
async fn a_broken_voucher_ends_the_login() {
    let long = "x".repeat(17);
    for given in [
        terms(&[], None),
        terms(&[], Some(profile(""))),
        terms(&[], Some(profile(&long))),
        terms(&[], Some(profile("a\nb"))),
        terms(&[1, 2, 3], Some(profile(PLAYER))),
        Vec::new(),
    ] {
        let (net, addr) = serve(online, When::Instead, VOUCHED, given).await;
        let (id, body) = knock(addr, &[hello("Tester")]).await.unwrap();
        assert_eq!(id, cb::LOGIN_DISCONNECT);
        assert!(told(&body).contains("broken profile"));
        assert!(net.joins.is_empty());
    }
}

#[test]
fn a_connection_that_ended_takes_no_terms() {
    let given = terms(&[], Some(profile(PLAYER)));
    assert_eq!(emit(u64::MAX, EMIT_LOGIN, VOUCHED, &given), -1);
}
