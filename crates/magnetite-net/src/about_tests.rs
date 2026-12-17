// What clients tell about themselves over a real connection.

use super::tests::{configure_halves, listen, next_join, tell_and_configure};
use super::*;
use crate::configure::ConnectionHook;
use magnetite_protocol::packets::ServerLinkEntry;
use std::collections::BTreeSet;

type Heard = (String, BTreeSet<String>, String, Vec<u8>);

// Plugins that only listen to messages.
#[derive(Default)]
struct Ears(parking_lot::Mutex<Vec<Heard>>);

impl ConnectionHook for Ears {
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
        false
    }

    fn hold(&self, _: &Configuring) -> Option<Place> {
        None
    }

    fn came_back(&self, _: &Configuring) {}

    fn places(&self) -> bool {
        false
    }

    fn place(&self, _: &Configuring) -> Option<Place> {
        None
    }

    fn answer(&self, _: i32, _: Answer) {}

    fn hears_messages(&self, _: i32) -> bool {
        true
    }

    fn message(&self, c: &Configuring, channel: &str, data: &[u8]) {
        self.0.lock().push((
            c.brand.clone(),
            c.channels.clone(),
            channel.to_owned(),
            data.to_vec(),
        ));
    }
}

fn names(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|&n| n.to_owned()).collect()
}

const BRAND: (&str, &[u8]) = ("minecraft:brand", b"\x06fabric");

#[tokio::test]
async fn channels_and_the_brand_of_the_configuration_reach_the_game() {
    let (net, addr) = listen().await;
    let plugin = Arc::new(Ears::default());
    net.set_connection_hook(plugin.clone());
    net.live
        .set_channels(["shop:main", "shop:side"].into_iter());
    let told = [
        BRAND,
        (REGISTER, b"shop:main\0shop:old".as_slice()),
        (UNREGISTER, b"shop:old"),
        ("shop:main", b"hi"),
    ];
    let (seen, _r, _w) = tell_and_configure(addr, &told).await;
    assert!(seen.finished, "{seen:?}");
    let listed = (REGISTER.to_owned(), b"shop:main\0shop:side\0".to_vec());
    assert!(seen.told.contains(&listed), "{seen:?}");
    let link = next_join(&net).await.link;
    assert_eq!(*link.brand.lock(), "fabric");
    assert_eq!(link.channels, names(&["shop:main"]));

    let heard = plugin.0.lock();
    let channels: Vec<_> = heard.iter().map(|h| h.2.as_str()).collect();
    assert_eq!(channels, told.map(|t| t.0));
    let (brand, channels, _, data) = heard.last().unwrap();
    assert_eq!(brand, "fabric");
    assert_eq!(*channels, names(&["shop:main"]));
    assert_eq!(data, b"hi");
}

#[tokio::test]
async fn servers_without_plugin_channels_list_none() {
    let (_net, addr) = listen().await;
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.told.iter().all(|(channel, _)| channel != REGISTER));
}

#[tokio::test]
async fn broken_messages_end_the_configuration() {
    let more = [BRAND.1, b"!"].concat();
    let unnamed: &[(&str, &[u8])] = &[(REGISTER, b"nonsense")];
    for told in [&[BRAND, BRAND], unnamed, &[(BRAND.0, &more)]] {
        let (net, addr) = listen().await;
        let (seen, _r, _w) = tell_and_configure(addr, told).await;
        let Some(why) = seen.kicked else {
            panic!("no kick for {told:?}, only {seen:?}");
        };
        assert!(why.contains(BAD_PAYLOAD), "{why}");
        assert!(net.joins.is_empty());
    }
}

#[tokio::test]
async fn a_second_brand_in_the_game_ends_the_connection() {
    use magnetite_data::packets::play::clientbound as cb;
    let (net, addr) = listen().await;
    let (seen, mut r, mut w) = tell_and_configure(addr, &[BRAND]).await;
    assert!(seen.finished);
    let _join = next_join(&net).await;
    let mut raw = Vec::new();
    let id = magnetite_data::packets::play::serverbound::CUSTOM_PAYLOAD;
    magnetite_protocol::write_varint(&mut raw, id);
    magnetite_protocol::write_varint(&mut raw, BRAND.0.len() as i32);
    raw.extend_from_slice(BRAND.0.as_bytes());
    raw.extend_from_slice(BRAND.1);
    w.push_raw(&raw);
    w.flush().await.unwrap();
    loop {
        let (id, body) = r.next().await.unwrap();
        if id == cb::DISCONNECT {
            let why: play::DisconnectPlay = decode_exact(&body).unwrap();
            assert_eq!(why.reason.plain_text(), BAD_PAYLOAD);
            return;
        }
    }
}

#[test]
fn game_rules_are_named_by_known_ids() {
    let id = magnetite_data::packets::play::serverbound::SET_GAME_RULE;
    let body = |rule: i32| {
        let mut out = Vec::new();
        magnetite_protocol::write_varint(&mut out, 1);
        magnetite_protocol::write_varint(&mut out, rule);
        out.extend_from_slice(b"\x04true");
        out
    };
    check_play(id, &body(0)).unwrap();
    for rule in [-1, 100_000] {
        let e = check_play(id, &body(rule)).unwrap_err();
        let why = e
            .downcast_ref::<Kick>()
            .unwrap()
            .reason
            .to_json()
            .to_string();
        assert!(why.contains(&format!("No value with id {rule}")), "{why}");
    }
}
