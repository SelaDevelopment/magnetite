// Chat between bots through the real server, unsigned and signed.

use magnetite::Config;
use magnetite_protocol::packets::play::ChatAck;
use magnetite_testbot::Bot;
use magnetite_testbot::signed::{SignedClient, public_der};
use rsa::RsaPrivateKey;
use std::time::Duration;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn server(service_keys: Vec<Vec<u8>>) -> magnetite::Handle {
    let config = Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 2,
        workers: 2,
        plugins: false,
        level_type: "minecraft:flat".into(),
        chat_service_keys: service_keys,
        ..Config::default()
    };
    magnetite::start(config).expect("server starts")
}

async fn pump(a: &mut Bot, b: &mut Bot) {
    let (ra, rb) = tokio::join!(
        a.poll_for(Duration::from_millis(600)),
        b.poll_for(Duration::from_millis(600))
    );
    ra.unwrap();
    rb.unwrap();
}

#[test]
fn two_bots_chat_unsigned() {
    let handle = server(Vec::new());
    let addr = handle.addr;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        let mut b = Bot::connect(addr, "Bob").await.unwrap();
        pump(&mut a, &mut b).await;
        a.say("hello there").await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(
            b.chat.iter().any(|l| l == "<Alice> hello there"),
            "{:?}",
            b.chat
        );
        assert!(
            a.chat.iter().any(|l| l == "<Alice> hello there"),
            "{:?}",
            a.chat
        );
        let p = b.player_chats.last().unwrap();
        assert!(p.signature.is_none());
        // The server list sample shows the online players.
        let json: serde_json::Value =
            serde_json::from_str(&magnetite_testbot::edge::status(addr, &[]).await.unwrap())
                .unwrap();
        let names: Vec<&str> = json["players"]["sample"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert!(
            names.contains(&"Alice") && names.contains(&"Bob"),
            "{names:?}"
        );
    });
}

#[test]
fn signed_chat_chain_and_refusals() {
    let services = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let handle = server(vec![public_der(&services)]);
    let addr = handle.addr;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        let mut b = Bot::connect(addr, "Bob").await.unwrap();
        let mut ca = SignedClient::new(&services, magnetite_net::offline_uuid("Alice"));
        let mut cb = SignedClient::new(&services, magnetite_net::offline_uuid("Bob"));
        a.send_packet(&ca.session_packet()).await.unwrap();
        b.send_packet(&cb.session_packet()).await.unwrap();
        pump(&mut a, &mut b).await;

        let mut seen_a = 0;
        let mut seen_b = 0;
        let mut ts = 1_700_000_000_000i64;
        // Alternating messages keep the acknowledgements and the chain moving.
        for round in 0..3 {
            ts += 1000;
            let text = format!("from alice {round}");
            let pkt = ca.chat(&text, ts, false);
            a.send_packet(&pkt).await.unwrap();
            pump(&mut a, &mut b).await;
            assert!(
                b.chat.iter().any(|l| *l == format!("<Alice> {text}")),
                "{:?}",
                b.chat
            );
            for p in &b.player_chats[seen_b..] {
                cb.received(p);
            }
            for p in &a.player_chats[seen_a..] {
                ca.received(p);
            }
            seen_a = a.player_chats.len();
            seen_b = b.player_chats.len();
            ts += 1000;
            let text = format!("from bob {round}");
            let pkt = cb.chat(&text, ts, false);
            b.send_packet(&pkt).await.unwrap();
            pump(&mut a, &mut b).await;
            assert!(
                a.chat.iter().any(|l| *l == format!("<Bob> {text}")),
                "{:?}",
                a.chat
            );
            for p in &a.player_chats[seen_a..] {
                ca.received(p);
            }
            for p in &b.player_chats[seen_b..] {
                cb.received(p);
            }
            seen_a = a.player_chats.len();
            seen_b = b.player_chats.len();
        }
        assert!(b.player_chats.iter().all(|p| p.signature.is_some()));

        // A signature made for other text is refused and nobody sees the line.
        ts += 1000;
        let bad = ca.chat("forged", ts, true);
        a.send_packet(&bad).await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(!b.chat.iter().any(|l| l.contains("forged")));
        assert!(
            a.chat
                .iter()
                .any(|l| l.contains("invalid_signature") || l.contains("signature")),
            "{:?}",
            a.chat
        );

        // The chain is broken afterwards, so the next honest message is refused too.
        ts += 1000;
        let next = ca.chat("after", ts, false);
        a.send_packet(&next).await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(!b.chat.iter().any(|l| l.contains("after")));

        // A bogus acknowledgement offset is a kick.
        b.send_packet(&ChatAck { offset: 500 }).await.unwrap();
        let r = b.poll_for(Duration::from_secs(1)).await;
        assert!(r.is_err(), "Bob should have been kicked");
    });
}

#[test]
fn signed_commands_and_hidden_chat() {
    let services = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let handle = server(vec![public_der(&services)]);
    let addr = handle.addr;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        let mut b = Bot::connect(addr, "Bob").await.unwrap();
        let mut ca = SignedClient::new(&services, magnetite_net::offline_uuid("Alice"));
        a.send_packet(&ca.session_packet()).await.unwrap();
        pump(&mut a, &mut b).await;
        let mut ts = 1_700_000_000_000i64;

        // The message argument of msg is signed and the chain goes on afterwards.
        ts += 1000;
        let cmd = ca.command(
            "msg Bob hello world",
            &[("message", "hello world")],
            ts,
            false,
        );
        a.send_packet(&cmd).await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(
            b.chat.iter().any(|l| l.contains("hello world")),
            "{:?}",
            b.chat
        );
        ts += 1000;
        let pkt = ca.chat("still works", ts, false);
        a.send_packet(&pkt).await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(
            b.chat.iter().any(|l| l == "<Alice> still works"),
            "{:?}",
            b.chat
        );

        // A signature for other text is refused and the command does not run.
        ts += 1000;
        let forged = ca.command("msg Bob forged", &[("message", "forged")], ts, true);
        a.send_packet(&forged).await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(!b.chat.iter().any(|l| l.contains("forged")));
        assert!(
            a.chat.iter().any(|l| l.contains("signature")),
            "{:?}",
            a.chat
        );

        // Hidden chat refuses lines but is told why.
        let mut info = vec![];
        magnetite_protocol::write_varint(
            &mut info,
            magnetite_data::packets::play::serverbound::CLIENT_INFORMATION,
        );
        use magnetite_protocol::Encode;
        magnetite_protocol::packets::config::ClientInformation {
            language: "en_us".into(),
            view_distance: 4,
            chat_visibility: 2,
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: 1,
            text_filtering: false,
            allows_listing: true,
            particle_status: 0,
        }
        .encode(&mut info);
        b.send_raw(&info).await.unwrap();
        pump(&mut a, &mut b).await;
        b.say("muted").await.unwrap();
        pump(&mut a, &mut b).await;
        assert!(!a.chat.iter().any(|l| l.contains("muted")));
        assert!(
            b.chat
                .iter()
                .any(|l| l.contains("disabled") || l.contains("options")),
            "{:?}",
            b.chat
        );
    });
}
