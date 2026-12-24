// Packet listeners on the network threads over a real connection.

use super::tests::{configure_halves, listen, listen_compressed, listen_with, next_join};
use super::*;
use crate::TapVerdict;
use magnetite_data::packets::play::serverbound as sb;
use std::sync::atomic::AtomicUsize;

const DROPPED: i32 = 50;
const SWAPPED: i32 = 51;
const OTHER: i32 = 52;

// Drops one packet of each direction and swaps another one.
#[derive(Default)]
struct Rules {
    asked: AtomicUsize,
}

impl PacketTap for Rules {
    fn active(&self, _: bool) -> bool {
        true
    }

    fn wants(&self, outbound: bool, id: i32) -> bool {
        if outbound {
            id == DROPPED || id == SWAPPED
        } else {
            id == sb::ATTACK || id == sb::PUNCH
        }
    }

    fn inbound(&self, _: &Link, id: i32, _: &[u8]) -> TapVerdict {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if id == sb::ATTACK {
            return TapVerdict::Cancel;
        }
        TapVerdict::Replace(vec![sb::CLIENT_TICK_END as u8])
    }

    fn outbound(&self, _: &Link, id: i32, body: &[u8]) -> TapVerdict {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if id == DROPPED {
            return TapVerdict::Cancel;
        }
        TapVerdict::Replace(vec![OTHER as u8, body[0] + 1])
    }
}

fn packet(id: i32, body: u8) -> Arc<Vec<u8>> {
    Arc::new(vec![id as u8, body])
}

#[tokio::test]
async fn listeners_drop_and_swap_only_the_packets_they_want() {
    let (net, addr) = listen().await;
    let rules = Arc::new(Rules::default());
    net.set_packet_ears(rules.clone());
    let (seen, mut r, mut w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let link = next_join(&net).await.link;

    link.send_raw(packet(DROPPED, 1));
    link.send_raw(packet(SWAPPED, 2));
    link.send_raw(packet(OTHER, 7));
    assert_eq!(r.next().await.unwrap(), (OTHER, vec![3]));
    assert_eq!(r.next().await.unwrap(), (OTHER, vec![7]));
    assert_eq!(rules.asked.load(Ordering::Relaxed), 2);

    // A batch keeps its order.
    let batch: Arc<[Arc<Vec<u8>>]> = [
        packet(OTHER, 1),
        packet(DROPPED, 2),
        packet(SWAPPED, 3),
        packet(OTHER, 5),
    ]
    .into();
    link.send_batch(&batch);
    for body in [1, 4, 5] {
        assert_eq!(r.next().await.unwrap(), (OTHER, vec![body]));
    }

    // Packets of a plugin skip the listeners.
    link.send_unheard(packet(DROPPED, 9));
    assert_eq!(r.next().await.unwrap(), (DROPPED, vec![9]));
    assert_eq!(rules.asked.load(Ordering::Relaxed), 4);

    // The client attacks and punches. Listeners turn the second into another packet.
    w.push_raw(&[sb::ATTACK as u8, 0]);
    w.push_raw(&[sb::PUNCH as u8, 0]);
    w.flush().await.unwrap();
    for _ in 0..500 {
        if let Some(p) = link.inbound.pop() {
            assert!(matches!(p, play::Inbound::ClientTickEnd));
            assert_eq!(rules.asked.load(Ordering::Relaxed), 6);
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the tick end never arrived");
}

// Takes every packet of the client away.
#[derive(Default)]
struct Greedy {
    asked: AtomicUsize,
}

impl PacketTap for Greedy {
    fn active(&self, outbound: bool) -> bool {
        !outbound
    }

    fn wants(&self, outbound: bool, _: i32) -> bool {
        !outbound
    }

    fn inbound(&self, _: &Link, _: i32, _: &[u8]) -> TapVerdict {
        self.asked.fetch_add(1, Ordering::Relaxed);
        TapVerdict::Cancel
    }

    fn outbound(&self, _: &Link, _: i32, _: &[u8]) -> TapVerdict {
        TapVerdict::Pass
    }
}

#[tokio::test]
async fn packets_that_listeners_take_away_count_for_the_rate_limit() {
    let (net, addr) = listen_with(|config| config.rate_limit = 100).await;
    let ears = Arc::new(Greedy::default());
    net.set_packet_ears(ears.clone());
    let (seen, mut r, mut w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let link = next_join(&net).await.link;
    for _ in 0..1000 {
        w.push_raw(&[sb::CLIENT_TICK_END as u8]);
    }
    w.flush().await.unwrap();
    // The average is made once a second.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    w.push_raw(&[sb::CLIENT_TICK_END as u8]);
    w.flush().await.unwrap();
    let (id, _) = r.next().await.unwrap();
    assert_eq!(id, magnetite_data::packets::play::clientbound::DISCONNECT);
    assert!(link.is_closed());
    let heard = ears.asked.load(Ordering::Relaxed);
    assert!(heard <= 1000, "{heard}");
}

// Notes the packets before the game and changes some of them.
#[derive(Default)]
struct Porter {
    heard: parking_lot::Mutex<Vec<(State, bool, i32, i32)>>,
}

impl PacketTap for Porter {
    fn active(&self, _: bool) -> bool {
        false
    }

    fn wants(&self, _: bool, _: i32) -> bool {
        false
    }

    fn inbound(&self, _: &Link, _: i32, _: &[u8]) -> TapVerdict {
        TapVerdict::Cancel
    }

    fn outbound(&self, _: &Link, _: i32, _: &[u8]) -> TapVerdict {
        TapVerdict::Cancel
    }

    fn wants_early(&self, _: State, _: bool, _: i32) -> bool {
        true
    }

    fn early(&self, from: &Early, outbound: bool, id: i32, _: &[u8]) -> TapVerdict {
        use magnetite_data::packets::{configuration, login, status};
        self.heard
            .lock()
            .push((from.state, outbound, id, from.connection));
        match (from.state, outbound) {
            (State::Login, false) if id == login::serverbound::HELLO => {
                let hello = LoginHello {
                    name: "Renamed".into(),
                    uuid: Uuid::nil(),
                };
                TapVerdict::Replace(hello.to_bytes())
            }
            (State::Configuration, true) if id == configuration::clientbound::UPDATE_TAGS => {
                TapVerdict::Cancel
            }
            (State::Status, true) if id == status::clientbound::STATUS_RESPONSE => {
                let json = "{}".to_owned();
                TapVerdict::Replace(StatusResponse { json }.to_bytes())
            }
            (State::Status, false) if id == status::serverbound::PING_REQUEST => TapVerdict::Cancel,
            _ => TapVerdict::Pass,
        }
    }
}

#[tokio::test]
async fn listeners_hear_a_connection_before_its_player_joins() {
    use magnetite_data::packets::configuration::{clientbound as cb, serverbound as csb};
    use magnetite_data::packets::login::clientbound as lcb;
    let (net, addr) = listen_compressed(Some(64)).await;
    let porter = Arc::new(Porter::default());
    net.set_packet_ears(porter.clone());
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    assert_eq!(seen.name, "Renamed");
    assert!(seen.ids.contains(&cb::REGISTRY_DATA));
    assert!(!seen.ids.contains(&cb::UPDATE_TAGS));
    let link = next_join(&net).await.link;
    let heard = porter.heard.lock().clone();
    for (state, outbound, id) in [
        (State::Handshake, false, handshake::serverbound::INTENTION),
        (State::Login, false, login::serverbound::HELLO),
        (State::Login, true, lcb::LOGIN_FINISHED),
        (State::Login, false, login::serverbound::LOGIN_ACKNOWLEDGED),
        (State::Configuration, true, cb::REGISTRY_DATA),
        (State::Configuration, true, cb::UPDATE_TAGS),
        (State::Configuration, false, csb::FINISH_CONFIGURATION),
    ] {
        assert!(heard.contains(&(state, outbound, id, link.connection)));
    }
    assert!(heard.iter().all(|h| h.3 == link.connection));
}

#[tokio::test]
async fn listeners_change_the_answer_to_a_status_request() {
    use magnetite_protocol::packets::handshake::Intention;
    let (net, addr) = listen().await;
    net.set_packet_ears(Arc::new(Porter::default()));
    let (mut r, mut w) = split(TcpStream::connect(addr).await.unwrap());
    w.push(&Intention {
        protocol: PROTOCOL_VERSION,
        host: "localhost".into(),
        port: addr.port(),
        intent: 1,
    });
    w.push_raw(&[status::serverbound::STATUS_REQUEST as u8]);
    w.push(&PingRequest { time: 5 });
    w.push(&PingRequest { time: 6 });
    w.flush().await.unwrap();
    let (id, body) = r.next().await.unwrap();
    assert_eq!(id, status::clientbound::STATUS_RESPONSE);
    assert_eq!(decode_exact::<StatusResponse>(&body).unwrap().json, "{}");
    // The dropped pings get no answer and end the connection.
    assert!(r.next().await.is_err());
}
