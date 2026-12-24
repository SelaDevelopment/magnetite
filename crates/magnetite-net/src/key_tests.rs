// Logins that a plugin encrypts itself.

use super::tests::{CLIENT_KEY, Pass, SERVER_KEY, configure_halves, listen_with, next_join};
use super::*;
use crate::pipe::{
    EMIT_KEY, EMIT_LOGIN, EMIT_TO_CLIENT, EMIT_TO_SERVER, KEY_FOR_CLIENT, KEY_FROM_CLIENT, emit,
    frames, pack,
};
use crate::{PipeEvent, Pipelines};
use magnetite_data::packets::login::serverbound as sb;
use magnetite_protocol::Encode;
use magnetite_protocol::crypto::StreamKey;
use parking_lot::Mutex;

const VOUCHED: i64 = 1;

fn packed(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    parts.iter().for_each(|p| pack(&mut out, p));
    out
}

fn give(id: u64, way: i64, key: &StreamKey) {
    emit(id, EMIT_KEY, way, &packed(&[&key.key, &key.iv]));
}

fn give_both(id: u64) {
    give(id, KEY_FROM_CLIENT, &CLIENT_KEY);
    give(id, KEY_FOR_CLIENT, &SERVER_KEY);
}

#[derive(Default)]
struct Login {
    greeted: bool,
    hello: Option<Vec<u8>>,
    done: bool,
    // The packet the client sent right behind its answer.
    second: Option<Vec<u8>>,
}

// A plugin that agrees on keys with a client before the server hears of the login.
struct Exchange {
    hand: Arc<dyn Fn(u64) + Send + Sync>,
    // Lets the player in without the account check.
    vouches: bool,
    login: Mutex<Login>,
}

impl Exchange {
    // Hands the keys over late and lets the login go on.
    fn finish(&self, id: u64, hello: Vec<u8>) {
        let (hand, vouches) = (self.hand.clone(), self.vouches);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            hand(id);
            if vouches {
                let mut profile = Vec::new();
                GameProfile {
                    id: Uuid::from_u128(5),
                    name: "Tester".into(),
                    properties: Vec::new(),
                }
                .encode(&mut profile);
                emit(id, EMIT_LOGIN, VOUCHED, &packed(&[&[], &profile]));
            } else {
                emit(id, EMIT_TO_SERVER, 0, &packed(&[&hello]));
            }
        });
    }
}

impl Pipelines for Exchange {
    fn open(&self, id: u64, remote: SocketAddr, local: SocketAddr) -> bool {
        Pass.open(id, remote, local)
    }

    fn inbound(&self, id: u64, batch: &[u8]) {
        let mut login = self.login.lock();
        for frame in frames(batch) {
            if !std::mem::replace(&mut login.greeted, true) {
                emit(id, EMIT_TO_SERVER, 0, &packed(&[frame]));
                continue;
            }
            match i32::from(frame[0]) {
                sb::HELLO if login.hello.is_none() => {
                    login.hello = Some(frame.to_vec());
                    let ask = KeyRequest {
                        salt: 1,
                        server_id: SERVER_NAME.into(),
                        server_key: vec![1],
                        should_authenticate: true,
                    };
                    emit(id, EMIT_TO_CLIENT, 0, &packed(&[&ask.to_bytes()]));
                }
                sb::KEY => {
                    let options = OPTION_ENCRYPTION;
                    let apply = ApplyOptions { options }.to_bytes();
                    emit(id, EMIT_TO_CLIENT, 0, &packed(&[&apply]));
                }
                sb::OPTIONS_APPLIED if !login.done => {
                    login.done = true;
                    self.finish(id, login.hello.clone().unwrap());
                }
                sb::HELLO if login.second.is_none() => login.second = Some(frame.to_vec()),
                _ => {
                    emit(id, EMIT_TO_SERVER, 0, &packed(&[frame]));
                }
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

async fn serve(
    online_mode: bool,
    compression_threshold: Option<usize>,
    vouches: bool,
    hand: impl Fn(u64) + Send + Sync + 'static,
) -> (Arc<Net>, SocketAddr, Arc<Exchange>) {
    let (net, addr) = listen_with(|config| {
        config.online_mode = online_mode;
        config.compression_threshold = compression_threshold;
    })
    .await;
    let plugin = Arc::new(Exchange {
        hand: Arc::new(hand),
        vouches,
        login: Mutex::default(),
    });
    net.set_pipelines(plugin.clone());
    (net, addr, plugin)
}

#[tokio::test]
async fn a_player_joins_over_the_encryption_of_a_plugin() {
    for threshold in [None, Some(8)] {
        let (net, addr, plugin) = serve(false, threshold, false, give_both).await;
        let (seen, mut r, _w) = configure_halves(addr, "en_us", &[]).await;
        assert!(seen.finished, "{threshold:?} {seen:?}");
        let link = next_join(&net).await.link;
        assert_eq!(link.profile.name, "Tester");
        link.send_raw(Arc::new(vec![50, 9]));
        assert_eq!(r.next().await.unwrap(), (50, vec![9]));
        // The packet right behind the answer came through the cipher.
        let second = plugin.login.lock().second.clone().unwrap();
        assert!(second.windows(5).any(|w| w == b"Again"));
    }
}

#[tokio::test]
async fn an_encrypted_connection_still_has_to_prove_its_account() {
    let (net, addr, _) = serve(true, None, false, give_both).await;
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.kicked.unwrap().contains("already encrypted"));
    assert!(net.joins.is_empty());

    let (net, addr, _) = serve(true, None, true, give_both).await;
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished, "{seen:?}");
    let link = next_join(&net).await.link;
    assert_eq!(link.profile.id, Uuid::from_u128(5));
}

#[tokio::test]
async fn only_whole_keys_are_taken_and_only_once() {
    let good: &[u8] = &[1; 16];
    let broken: [(i64, Vec<&[u8]>); 9] = [
        (KEY_FROM_CLIENT, vec![]),
        (KEY_FROM_CLIENT, vec![good]),
        (KEY_FROM_CLIENT, vec![&[1; 15], good]),
        (KEY_FROM_CLIENT, vec![&[1; 32], good]),
        (KEY_FOR_CLIENT, vec![good, &[1; 17]]),
        (KEY_FOR_CLIENT, vec![&[], &[]]),
        (KEY_FOR_CLIENT, vec![good; 3]),
        (2, vec![good; 2]),
        (-1, vec![good; 2]),
    ];
    for (way, parts) in broken {
        let data = packed(&parts);
        let hand = move |id| {
            emit(id, EMIT_KEY, way, &data);
        };
        let (net, addr, _) = serve(false, None, false, hand).await;
        let mut r = agreed(addr).await;
        let (id, body) = r.next().await.unwrap();
        assert_eq!(id, login::clientbound::LOGIN_DISCONNECT);
        let why: LoginDisconnect = decode_exact(&body).unwrap();
        assert!(why.reason_json.contains("broken encryption key"));
        assert!(net.joins.is_empty());
    }
    let (net, addr, _) = serve(false, None, false, |id| {
        give(id, KEY_FROM_CLIENT, &CLIENT_KEY);
        give(id, KEY_FROM_CLIENT, &SERVER_KEY);
    })
    .await;
    let (id, body) = agreed(addr).await.next().await.unwrap();
    assert_eq!(id, login::clientbound::LOGIN_DISCONNECT);
    let why: LoginDisconnect = decode_exact(&body).unwrap();
    assert!(why.reason_json.contains("at the wrong time"));
    assert!(net.joins.is_empty());
}

// A client that agreed to encrypt and still reads plain packets.
async fn agreed(addr: SocketAddr) -> Reader {
    use magnetite_protocol::packets::handshake::Intention;
    use magnetite_protocol::packets::login::OptionsApplied;
    let (mut r, mut w) = split(TcpStream::connect(addr).await.unwrap());
    w.push(&Intention {
        protocol: PROTOCOL_VERSION,
        host: "localhost".into(),
        port: addr.port(),
        intent: 2,
    });
    w.push(&LoginHello {
        name: "Tester".into(),
        uuid: Uuid::nil(),
    });
    w.push(&KeyResponse {
        client_key: vec![1],
        signature: [2; 32],
    });
    w.flush().await.unwrap();
    assert_eq!(r.next().await.unwrap().0, login::clientbound::KEY);
    let (id, body) = r.next().await.unwrap();
    assert_eq!(id, login::clientbound::APPLY_OPTIONS);
    assert_eq!(body, [OPTION_ENCRYPTION]);
    w.send(&OptionsApplied).await.unwrap();
    // The server ends the connection first.
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        drop(w);
    });
    r
}

#[tokio::test]
async fn no_key_counts_once_the_login_is_over() {
    let (net, addr) = listen_with(|_| {}).await;
    net.set_pipelines(Arc::new(Pass));
    let (seen, mut r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let link = next_join(&net).await.link;
    give(link.pipe_id(), KEY_FOR_CLIENT, &SERVER_KEY);
    // The player leaves over a plain connection.
    let mut last = r.next().await;
    while let Ok((id, _)) = &last {
        assert!(*id < 256, "the packets stay plain");
        last = r.next().await;
    }
    assert!(net.joins.is_empty());
}
