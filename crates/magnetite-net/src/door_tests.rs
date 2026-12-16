// Checks of plugins that act on a connection from the handshake until the join.

use super::tests::{configure_halves, listen, next_join};
use super::*;
use crate::LoginGate;
use crate::configure::ConnectionHook;
use magnetite_protocol::packets::{ServerLinkEntry, ServerLinkKind};
use std::sync::mpsc;

const HOME: Place = Place {
    world: 1,
    pos: [1.0, 70.0, 2.0],
    turn: [90.0, 0.0],
};

// A plugin that reads handshakes, renames players and settles everything after.
struct Door {
    net: std::sync::Weak<Net>,
    full: bool,
    cookies: (
        mpsc::SyncSender<Answer>,
        parking_lot::Mutex<mpsc::Receiver<Answer>>,
    ),
}

fn install(net: &Arc<Net>, full: bool) {
    let (tx, rx) = mpsc::sync_channel(8);
    let door = Arc::new(Door {
        net: Arc::downgrade(net),
        full,
        cookies: (tx, parking_lot::Mutex::new(rx)),
    });
    net.set_connection_hook(door.clone());
    net.set_gate(door);
}

impl ConnectionHook for Door {
    fn reads_handshakes(&self) -> bool {
        true
    }

    fn handshake(&self, shake: &Shake) -> Option<Result<Shaken, Component>> {
        assert_eq!(shake.host, "localhost");
        assert!(!shake.proxied);
        Some(Ok(Shaken {
            host: Some("play.example".into()),
            address: Some("10.0.0.9".into()),
            id: Some(Uuid::from_u128(9)),
            properties: Some(r#"[{"name":"textures","value":"v"}]"#.into()),
        }))
    }

    fn begin(&self, connection: &Configuring) {
        assert_eq!(connection.caller.profile.name, "Renamed");
        let hello = CustomPayloadOut {
            channel: "shop:hello".into(),
            data: vec![1],
        };
        let net = self.net.upgrade().unwrap();
        assert!(net.order(connection.caller.id, Order::Send(hello.to_bytes())));
    }

    fn links(&self, _: &Configuring, mut links: Vec<ServerLinkEntry>) -> Vec<ServerLinkEntry> {
        links.push(ServerLinkEntry {
            kind: ServerLinkKind::Known(0),
            url: "https://example.com".into(),
        });
        links
    }

    fn conduct(&self, _: &Configuring, text: Option<String>) -> Option<String> {
        assert_eq!(text, None);
        Some("Be kind".into())
    }

    fn holds(&self) -> bool {
        true
    }

    fn hold(&self, _: &Configuring) -> Option<Place> {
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
        let _ = self.cookies.0.try_send(answer);
    }
}

impl LoginGate for Door {
    fn login(&self, caller: &Caller) -> Result<GameProfile, Box<Component>> {
        assert_eq!(caller.addr.ip().to_string(), "10.0.0.9");
        assert_eq!(caller.socket.ip().to_string(), "127.0.0.1");
        assert!(caller.virtual_host.starts_with("play.example:"));
        assert_eq!(caller.profile.id, Uuid::from_u128(9));
        assert_eq!(caller.profile.properties.len(), 1);
        let net = self.net.upgrade().unwrap();
        assert!(net.order(caller.id, Order::AskCookie("shop:id".into())));
        let patience = Duration::from_secs(10);
        let answer = self.cookies.1.lock().recv_timeout(patience).unwrap();
        let (key, data) = ("shop:id".to_owned(), Some(vec![7]));
        assert_eq!(answer, Answer::Cookie { key, data });
        let mut profile = caller.profile.clone();
        profile.name = "Renamed".into();
        Ok(profile)
    }

    fn admit(&self, caller: &Caller) -> Option<Component> {
        assert_eq!(caller.profile.name, "Renamed");
        None
    }

    fn enter(&self, connection: &Configuring) -> Option<Component> {
        assert_eq!(connection.info.language, "en_us");
        self.full.then(|| Component::text("Too late"))
    }
}

#[tokio::test]
async fn plugins_settle_a_connection_from_the_handshake_to_the_join() {
    use magnetite_data::packets::configuration::clientbound as cb;
    let (net, addr) = listen().await;
    install(&net, false);
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished, "{seen:?}");
    assert_eq!(seen.name, "Renamed");
    assert_eq!(seen.conduct.as_deref(), Some("Be kind"));
    assert!(seen.ids.contains(&cb::SERVER_LINKS));
    let payloads = seen.ids.iter().filter(|&&i| i == cb::CUSTOM_PAYLOAD);
    assert_eq!(payloads.count(), 2, "the brand and the plugin message");
    let join = next_join(&net).await;
    assert_eq!(join.place, Some(HOME));
    assert_eq!(join.link.profile.name, "Renamed");
    assert_eq!(join.link.addr.ip().to_string(), "10.0.0.9");
    assert!(net.lost.is_empty());
}

#[tokio::test]
async fn a_player_refused_at_the_last_check_is_told_in_the_play_phase() {
    use magnetite_data::packets::play::clientbound as cb;
    let (net, addr) = listen().await;
    install(&net, true);
    let (seen, mut r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let (id, body) = r.next().await.unwrap();
    assert_eq!(id, cb::DISCONNECT);
    let why: play::DisconnectPlay = decode_exact(&body).unwrap();
    assert_eq!(why.reason.plain_text(), "Too late");
    assert!(net.joins.is_empty());
    assert_eq!(net.lost.pop().unwrap().profile.name, "Renamed");
}

struct Closed;

impl LoginGate for Closed {
    fn login(&self, caller: &Caller) -> Result<GameProfile, Box<Component>> {
        Ok(caller.profile.clone())
    }

    fn admit(&self, _: &Caller) -> Option<Component> {
        Some(Component::text("Members only"))
    }

    fn enter(&self, _: &Configuring) -> Option<Component> {
        None
    }
}

#[tokio::test]
async fn a_player_the_checks_refuse_counts_as_lost() {
    let (net, addr) = listen().await;
    net.set_gate(Arc::new(Closed));
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.kicked.unwrap().contains("Members only"));
    for _ in 0..100 {
        if let Some(caller) = net.lost.pop() {
            assert_eq!(caller.profile.name, "Tester");
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nobody was lost");
}

#[test]
fn kicks_wait_for_the_game_once_plugins_listen() {
    let profile = GameProfile {
        id: Uuid::nil(),
        name: "Tester".into(),
        properties: Vec::new(),
    };
    let (link, _rx) = Link::detached(profile, "127.0.0.1:1".parse().unwrap());
    link.entity_id.store(4, Ordering::Relaxed);
    link.kicks.heard.store(true, Ordering::Relaxed);
    assert!(!link.expel(Component::text("Idle"), "IDLING"));
    assert!(!link.is_closed());
    let (player, why, cause) = link.kicks.waiting.pop().unwrap();
    assert_eq!(
        (player, why.plain_text().as_str(), cause),
        (4, "Idle", "IDLING")
    );
    link.kicks.heard.store(false, Ordering::Relaxed);
    assert!(link.expel(Component::text("Gone"), "TIMEOUT"));
    assert_eq!(link.quit_reason(), Link::QUIT_TIMED_OUT);
}
