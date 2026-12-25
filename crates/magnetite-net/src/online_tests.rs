// Checks of online logins with the session service and the keys of a plugin.

use super::tests::{CLIENT_KEY, Pass, SERVER_KEY, listen_with};
use super::*;
use crate::auth::{SessionKeys, answer};
use crate::pipe::{EMIT_KEY, EMIT_TO_SERVER, emit, frames, pack};
use crate::{LoginGate, PipeEvent, Pipelines, split};
use magnetite_data::packets::configuration;
use magnetite_data::packets::login::{clientbound as cb, serverbound as sb};
use magnetite_protocol::crypto::StreamKey;
use magnetite_protocol::packets::handshake::Intention;
use magnetite_protocol::packets::login::{LoginAcknowledged, OptionsApplied};
use parking_lot::Mutex;

const PLAYER: &str = "Tester";

fn owner() -> GameProfile {
    GameProfile {
        id: Uuid::from_u128(77),
        name: PLAYER.into(),
        properties: Vec::new(),
    }
}

// The session service of a plugin with one answer.
struct Service {
    says: Account,
    asked: Mutex<Vec<Claim>>,
}

impl LoginGate for Service {
    fn account(&self, claim: &Claim) -> Account {
        self.asked.lock().push(claim.clone());
        self.says.clone()
    }

    fn login(&self, caller: &Caller) -> Result<GameProfile, Box<Component>> {
        Ok(caller.profile.clone())
    }

    fn admit(&self, _: &Caller) -> Option<Component> {
        None
    }

    fn enter(&self, _: &Configuring) -> Option<Component> {
        None
    }
}

// A plugin that agrees on keys of its own with the client and confirms the encryption itself.
struct Translator {
    ways: &'static [(i64, StreamKey)],
    confirms: AtomicBool,
}

impl Pipelines for Translator {
    fn open(&self, id: u64, remote: SocketAddr, local: SocketAddr) -> bool {
        Pass.open(id, remote, local)
    }

    fn inbound(&self, id: u64, batch: &[u8]) {
        for frame in frames(batch) {
            if frame.first() == Some(&(sb::KEY as u8)) {
                for (way, key) in self.ways {
                    let mut packed = Vec::new();
                    pack(&mut packed, &key.key);
                    pack(&mut packed, &key.iv);
                    emit(id, EMIT_KEY, *way, &packed);
                }
            }
            let mut one = Vec::new();
            pack(&mut one, frame);
            emit(id, EMIT_TO_SERVER, 0, &one);
        }
    }

    fn outbound(&self, id: u64, batch: &[u8]) {
        let first = frames(batch).next().and_then(|f| f.first().copied());
        if first == Some(cb::APPLY_OPTIONS as u8) {
            assert!(self.confirms.load(Ordering::Relaxed));
            let mut one = Vec::new();
            pack(&mut one, &[sb::OPTIONS_APPLIED as u8]);
            emit(id, EMIT_TO_SERVER, 0, &one);
        } else {
            Pass.outbound(id, batch);
        }
    }

    fn event(&self, id: u64, event: PipeEvent) {
        if event == PipeEvent::Confirm {
            self.confirms.store(true, Ordering::Relaxed);
        }
        assert!(event != PipeEvent::Encryption);
        Pass.event(id, event);
    }
}

async fn serve(says: Account) -> (Arc<Net>, SocketAddr, Arc<Service>) {
    let (net, addr) = listen_with(|config| config.online_mode = true).await;
    let service = Arc::new(Service {
        says,
        asked: Mutex::default(),
    });
    net.set_gate(service.clone());
    (net, addr, service)
}

// Logs in up to the answer of the client to the key request.
async fn greet(addr: SocketAddr) -> (Reader, Writer, SessionKeys) {
    let (mut r, mut w) = split(TcpStream::connect(addr).await.unwrap());
    w.push(&Intention {
        protocol: PROTOCOL_VERSION,
        host: "localhost".into(),
        port: addr.port(),
        intent: 2,
    });
    w.send(&LoginHello {
        name: PLAYER.into(),
        uuid: Uuid::nil(),
    })
    .await
    .unwrap();
    let (id, body) = r.next().await.unwrap();
    assert_eq!(id, cb::KEY);
    let asked: KeyRequest = decode_exact(&body).unwrap();
    let (client_key, keys) = answer(&asked.server_key, asked.salt, PLAYER);
    w.send(&KeyResponse {
        client_key,
        signature: keys.integrity,
    })
    .await
    .unwrap();
    (r, w, keys)
}

#[tokio::test]
async fn the_session_service_of_a_plugin_decides_about_an_account() {
    let (_net, addr, service) = serve(Account::Known(owner())).await;
    let (mut r, mut w, keys) = greet(addr).await;
    let (id, _) = r.next().await.unwrap();
    assert_eq!(id, cb::APPLY_OPTIONS);
    w.push(&OptionsApplied);
    w.enable_encryption(&keys.inbound);
    r.enable_encryption(&keys.outbound);
    w.flush().await.unwrap();
    let (id, body) = r.next().await.unwrap();
    assert_eq!(id, cb::LOGIN_FINISHED);
    let done: LoginFinished = decode_exact(&body).unwrap();
    assert_eq!(done.profile, owner());
    let asked = service.asked.lock();
    assert_eq!(asked[0].name, PLAYER);
    assert_eq!(asked[0].digest, keys.server_id);
    assert_eq!(asked[0].ip, None);
}

#[tokio::test]
async fn a_plugin_refuses_an_account_or_does_not_answer() {
    for (says, reason) in [
        (Account::Refused, "unverified_username"),
        (Account::Unreachable, "authservers_down"),
    ] {
        let (_net, addr, _service) = serve(says).await;
        let (mut r, _w, _keys) = greet(addr).await;
        let (id, body) = r.next().await.unwrap();
        assert_eq!(id, cb::LOGIN_DISCONNECT);
        let why: LoginDisconnect = decode_exact(&body).unwrap();
        assert!(why.reason_json.contains(reason), "{}", why.reason_json);
    }
}

#[tokio::test]
async fn the_keys_of_a_translator_stay_in_use() {
    let (net, addr, _service) = serve(Account::Known(owner())).await;
    net.set_pipelines(Arc::new(Translator {
        ways: &[(0, CLIENT_KEY), (1, SERVER_KEY)],
        confirms: AtomicBool::new(false),
    }));
    let (mut r, mut w, _keys) = greet(addr).await;
    w.enable_encryption(&CLIENT_KEY);
    r.enable_encryption(&SERVER_KEY);
    let (id, body) = r.next().await.unwrap();
    assert_eq!(id, cb::LOGIN_FINISHED);
    let done: LoginFinished = decode_exact(&body).unwrap();
    assert_eq!(done.profile, owner());
    w.push(&LoginAcknowledged);
    w.send(&default_info()).await.unwrap();
    let (id, _) = r.next().await.unwrap();
    assert_eq!(id, configuration::clientbound::CUSTOM_PAYLOAD);
}

#[tokio::test]
async fn a_translator_has_to_encrypt_both_directions() {
    let (net, addr, service) = serve(Account::Known(owner())).await;
    net.set_pipelines(Arc::new(Translator {
        ways: &[(0, CLIENT_KEY)],
        confirms: AtomicBool::new(false),
    }));
    let (mut r, _w, _keys) = greet(addr).await;
    let (id, _) = r.next().await.unwrap();
    assert_eq!(id, cb::LOGIN_DISCONNECT);
    assert!(service.asked.lock().is_empty());
}
