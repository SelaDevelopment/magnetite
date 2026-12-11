// In process checks of the name cache with local stand in services, so no test reaches Mojang.

use crate::game::test_server::TestServer;
use magnetite_command::lists::Profile;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::profiles::ProfileRepository;
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::{Decode, Packet};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(crate) const RISHON: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

/// Textures value the stand in session server signs.
pub(crate) const TEXTURES: &str = "dGV4dHVyZXM=";

/// A local profile and session service that knows one account and can hold its answers back.
pub(crate) struct FakeService {
    addr: SocketAddr,
    paths: Arc<Mutex<Vec<String>>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    stop: Arc<AtomicBool>,
}

impl FakeService {
    pub(crate) fn start(held: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("address");
        let paths = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new((Mutex::new(!held), Condvar::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log, open, quit) = (paths.clone(), gate.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if quit.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(conn) = conn else {
                    continue;
                };
                let (log, open) = (log.clone(), open.clone());
                std::thread::spawn(move || answer(conn, &log, &open));
            }
        });
        Self {
            addr,
            paths,
            gate,
            stop,
        }
    }

    pub(crate) fn url(&self) -> String {
        format!("http://{}/users/profiles/minecraft/{{name}}", self.addr)
    }

    /// Both services at the stand in.
    pub(crate) fn repository(&self) -> ProfileRepository {
        let session = format!(
            "http://{}/session/minecraft/profile/{{profileId}}",
            self.addr
        );
        ProfileRepository::at(&self.url()).with_session(&session)
    }

    pub(crate) fn release(&self) {
        let (open, cv) = &*self.gate;
        *open.lock().expect("gate") = true;
        cv.notify_all();
    }

    pub(crate) fn paths(&self) -> Vec<String> {
        self.paths.lock().expect("paths").clone()
    }
}

impl Drop for FakeService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.release();
        let _ = TcpStream::connect(self.addr);
    }
}

fn answer(mut conn: TcpStream, log: &Mutex<Vec<String>>, gate: &(Mutex<bool>, Condvar)) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let path = head.split(' ').nth(1).unwrap_or("").to_owned();
    log.lock().expect("paths").push(path.clone());
    let (open, cv) = gate;
    let mut ready = open.lock().expect("gate");
    while !*ready {
        ready = cv.wait(ready).expect("gate");
    }
    drop(ready);
    let undashed = RISHON.replace('-', "");
    let (code, body) = if path == "/users/profiles/minecraft/itsrishon" {
        (
            "200 OK",
            format!(r#"{{"id":"{undashed}","name":"ItsRishon"}}"#),
        )
    } else if path == format!("/session/minecraft/profile/{undashed}?unsigned=false") {
        (
            "200 OK",
            format!(
                r#"{{"id":"{undashed}","name":"ItsRishon","properties":[{{"name":"textures","value":"{TEXTURES}","signature":"c2lnbmVk"}}],"profileActions":[]}}"#
            ),
        )
    } else if path.starts_with("/session/") {
        ("204 No Content", String::new())
    } else {
        (
            "404 Not Found",
            format!(r#"{{"path":"{path}","errorMessage":"Couldn't find any profile with name"}}"#),
        )
    };
    let reply = format!(
        "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = conn.write_all(reply.as_bytes());
}

fn rishon() -> Profile {
    Profile {
        uuid: Uuid::parse_str(RISHON).expect("uuid"),
        name: "ItsRishon".into(),
    }
}

// An online mode server whose lookups go to the stand in, with one operator player.
fn online(name: &str, service: &FakeService) -> (TestServer, i32) {
    online_with(name, service, |_| {})
}

fn online_with(
    name: &str,
    service: &FakeService,
    edit: impl FnOnce(&std::path::Path),
) -> (TestServer, i32) {
    let mut s = TestServer::with_config(name, |c| {
        c.online_mode = true;
        // Trusted chat keys up front, so the server fetches none from Mojang.
        c.chat_service_keys = vec![magnetite_net::Keys::generate().expect("key").public_der];
        edit(&c.server_dir);
    });
    let profiles = s.game.host.profiles.get().expect("resolver").clone();
    profiles.use_repository(service.repository());
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("p0 joined");
    let link = s.game.views[&id].link.clone();
    s.game.lists.lock().op(Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    });
    s.drain();
    (s, id)
}

fn chat(s: &mut TestServer) -> Vec<String> {
    s.packets(0)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == SystemChat::ID).then_some(())?;
            let c = SystemChat::decode(&mut r).ok()?;
            Some(magnetite_command::lang::render(&c.message))
        })
        .collect()
}

fn command(s: &TestServer, id: i32, line: &str) {
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand(line.into()));
}

// Ticks until a check passes, gathering player chat, at most ten seconds.
fn tick_until(s: &mut TestServer, seen: &mut Vec<String>, done: impl Fn(&[String]) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) && !done(seen) {
        s.tick();
        seen.extend(chat(s));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn whitelisted(s: &TestServer) -> Vec<Profile> {
    s.game.lists.lock().whitelist.clone()
}

#[test]
fn whitelist_add_waits_for_the_lookup_while_ticks_run() {
    let service = FakeService::start(true);
    let (mut s, id) = online("profiles-wait", &service);
    command(&s, id, "whitelist add ItsRishon");
    let ticks = s.game.tick;
    let mut seen = Vec::new();
    // The service holds its answer, so ticks run on until the request reached it, at least twenty.
    let start = Instant::now();
    let mut ran = 0;
    while ran < 20 || (service.paths().is_empty() && start.elapsed() < Duration::from_secs(10)) {
        let t = Instant::now();
        s.tick();
        assert!(t.elapsed() < Duration::from_secs(2), "a tick waited");
        seen.extend(chat(&mut s));
        ran += 1;
        if ran >= 20 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(s.game.tick, ticks + ran);
    assert!(seen.is_empty(), "{seen:?}");
    assert!(whitelisted(&s).is_empty());
    assert_eq!(service.paths(), ["/users/profiles/minecraft/itsrishon"]);
    service.release();
    tick_until(&mut s, &mut seen, |c| !c.is_empty());
    assert_eq!(seen, ["Added ItsRishon to the whitelist"]);
    assert_eq!(whitelisted(&s), [rishon()]);
    // The cache answers the next line in the same tick, with no request.
    command(&s, id, "whitelist remove itsrishon");
    s.tick();
    assert_eq!(chat(&mut s), ["Removed ItsRishon from the whitelist"]);
    assert!(whitelisted(&s).is_empty());
    assert_eq!(service.paths().len(), 1);
    // The cache file gets the looked up account and the joined player.
    let file = s.game.config.server_dir.join("usercache.json");
    let start = Instant::now();
    let mut text = String::new();
    let both = |t: &str| {
        t.contains("\"name\":\"p0\"")
            && t.contains("\"name\":\"ItsRishon\"")
            && serde_json::from_str::<serde_json::Value>(t).is_ok()
    };
    while start.elapsed() < Duration::from_secs(5) && !both(&text) {
        s.tick();
        std::thread::sleep(Duration::from_millis(5));
        text = std::fs::read_to_string(&file).unwrap_or_default();
    }
    let entries: serde_json::Value = serde_json::from_str(&text).expect("json");
    let names: Vec<&str> = entries
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    assert!(
        names.contains(&"ItsRishon") && names.contains(&"p0"),
        "{text}"
    );
    let first = &entries[0];
    assert!(first["uuid"].is_string() && first["expiresOn"].is_string());
}

#[test]
fn unknown_names_fail_once_the_service_answers() {
    let service = FakeService::start(false);
    let (mut s, id) = online("profiles-unknown", &service);
    command(&s, id, "op NoSuchPlayer");
    let mut seen = Vec::new();
    tick_until(&mut s, &mut seen, |c| !c.is_empty());
    assert_eq!(seen, ["That player does not exist"]);
    assert_eq!(service.paths(), ["/users/profiles/minecraft/nosuchplayer"]);
    assert_eq!(s.game.lists.lock().ops.len(), 1);
    // A name no account can have fails at once, with no request.
    command(&s, id, "whitelist add seventeen_letters");
    s.tick();
    assert_eq!(chat(&mut s), ["That player does not exist"]);
    // A miss is not cached, so the next line asks again like vanilla.
    command(&s, id, "ban NoSuchPlayer");
    let mut seen = Vec::new();
    tick_until(&mut s, &mut seen, |c| !c.is_empty());
    assert_eq!(seen, ["That player does not exist"]);
    assert_eq!(service.paths().len(), 2);
}

#[test]
fn rcon_lines_reply_in_order_after_the_lookup() {
    let service = FakeService::start(true);
    let (mut s, _) = online("profiles-rcon", &service);
    let peer: SocketAddr = ([127, 0, 0, 1], 25575).into();
    let mut replies = Vec::new();
    for line in ["whitelist add ItsRishon", "whitelist list"] {
        let (reply, rx) = tokio::sync::oneshot::channel();
        s.game.admin.rcon.push(crate::remote::RconCommand {
            line: line.into(),
            peer,
            reply,
        });
        replies.push(rx);
    }
    for _ in 0..5 {
        s.tick();
    }
    assert!(replies.iter_mut().all(|r| r.try_recv().is_err()));
    service.release();
    let start = Instant::now();
    let mut out = Vec::new();
    while start.elapsed() < Duration::from_secs(10) && out.len() < 2 {
        s.tick();
        std::thread::sleep(Duration::from_millis(5));
        for r in &mut replies {
            if let Ok(text) = r.try_recv() {
                out.push(text);
            }
        }
    }
    assert_eq!(
        out,
        [
            "Added ItsRishon to the whitelist",
            "There are 1 whitelisted player(s): ItsRishon"
        ]
    );
}

#[test]
fn a_cached_file_answers_and_an_expired_entry_asks_again() {
    let service = FakeService::start(false);
    let (mut s, id) = online_with("profiles-file", &service, |dir| {
        let text = format!(
            r#"[{{"uuid":"{}","name":"Cached1","expiresOn":"2999-01-01 00:00:00 +0000"}},{{"uuid":"{RISHON}","name":"ItsRishon","expiresOn":"2000-01-01 00:00:00 +0000"}}]"#,
            Uuid::from_u128(77)
        );
        std::fs::write(dir.join("usercache.json"), text).expect("write");
    });
    command(&s, id, "whitelist add cached1");
    s.tick();
    assert_eq!(chat(&mut s), ["Added Cached1 to the whitelist"]);
    assert_eq!(
        whitelisted(&s),
        [Profile {
            uuid: Uuid::from_u128(77),
            name: "Cached1".into()
        }]
    );
    assert!(service.paths().is_empty());
    command(&s, id, "op ItsRishon");
    let mut seen = Vec::new();
    tick_until(&mut s, &mut seen, |c| !c.is_empty());
    assert_eq!(seen, ["Made ItsRishon a server operator"]);
    assert_eq!(service.paths(), ["/users/profiles/minecraft/itsrishon"]);
}

#[test]
fn offline_mode_makes_offline_accounts_without_asking() {
    let service = FakeService::start(false);
    let mut s = TestServer::new("profiles-offline");
    let profiles = s.game.host.profiles.get().expect("resolver").clone();
    profiles.use_repository(service.repository());
    s.game.run_command(None, "whitelist add Some.Body");
    let want = Profile {
        uuid: magnetite_net::offline_uuid("Some.Body"),
        name: "Some.Body".into(),
    };
    assert_eq!(whitelisted(&s).as_slice(), std::slice::from_ref(&want));
    assert_eq!(profiles.cached("some.body"), Some(want));
    s.tick();
    assert!(service.paths().is_empty());
}

// One host call of the name cache, the found flag, name and UUID read back.
fn call(s: &TestServer, op: i32, input: &WireWriter) -> Option<Profile> {
    let bytes = input.clone().finish();
    let out = s.game.host.host_call(op, 0, &bytes).expect("host call");
    let mut r = WireReader::new(&out);
    (r.int()? == 1).then(|| Profile {
        name: r.str().unwrap_or_default().to_owned(),
        uuid: Uuid::from_u64_pair(r.long().unwrap_or(0) as u64, r.long().unwrap_or(0) as u64),
    })
}

#[test]
fn plugin_calls_read_the_cache_and_look_up_names() {
    use crate::host_ops::op;
    let service = FakeService::start(false);
    let (s, _) = online("profiles-plugins", &service);
    let mut by_name = WireWriter::new();
    by_name.int(0).str("ItsRishon");
    assert_eq!(call(&s, op::PROFILE_CACHE, &by_name), None);
    let mut lookup = WireWriter::new();
    lookup.str("itsrishon");
    assert_eq!(call(&s, op::PROFILE_LOOKUP, &lookup), Some(rishon()));
    assert_eq!(call(&s, op::PROFILE_CACHE, &by_name), Some(rishon()));
    let mut unknown = WireWriter::new();
    unknown.str("NoSuchPlayer");
    assert_eq!(call(&s, op::PROFILE_LOOKUP, &unknown), None);
    let (hi, lo) = rishon().uuid.as_u64_pair();
    let mut by_id = WireWriter::new();
    by_id.int(1).long(hi as i64).long(lo as i64);
    let out = s
        .game
        .host
        .host_call(op::PROFILE_CACHE, 0, &by_id.finish())
        .expect("by id");
    let mut r = WireReader::new(&out);
    assert_eq!((r.int(), r.str()), (Some(1), Some("ItsRishon")));
    let mut list = WireWriter::new();
    list.int(2);
    let out = s
        .game
        .host
        .host_call(op::PROFILE_CACHE, 0, &list.finish())
        .expect("list");
    let mut r = WireReader::new(&out);
    let n = r.int().expect("count");
    let names: Vec<String> = (0..n)
        .map(|_| {
            let name = r.str().unwrap_or_default().to_owned();
            r.long();
            r.long();
            name
        })
        .collect();
    assert_eq!(names, ["ItsRishon", "p0"]);
    assert_eq!(service.paths().len(), 2);
}

#[test]
fn plugin_fetches_get_signed_textures_and_cache_the_account() {
    use crate::host_ops::op;
    let service = FakeService::start(false);
    let (s, _) = online("profiles-textures", &service);
    let fetch = |id: Uuid| {
        let (hi, lo) = id.as_u64_pair();
        let mut w = WireWriter::new();
        w.long(hi as i64).long(lo as i64);
        s.game
            .host
            .host_call(op::PROFILE_FETCH, 0, &w.finish())
            .expect("fetch")
    };
    let out = fetch(rishon().uuid);
    let mut r = WireReader::new(&out);
    assert_eq!((r.int(), r.str()), (Some(1), Some("ItsRishon")));
    let id = Uuid::from_u64_pair(r.long().unwrap_or(0) as u64, r.long().unwrap_or(0) as u64);
    assert_eq!(id, rishon().uuid);
    assert_eq!(r.int(), Some(1));
    assert_eq!((r.str(), r.str()), (Some("textures"), Some(TEXTURES)));
    assert_eq!((r.int(), r.str()), (Some(1), Some("c2lnbmVk")));
    // Like the Paper complete the account goes in the name cache.
    let profiles = s.game.host.profiles.get().expect("resolver");
    assert_eq!(profiles.cached("itsrishon"), Some(rishon()));
    let out = fetch(Uuid::from_u128(5));
    assert_eq!(WireReader::new(&out).int(), Some(0));
    let undashed = RISHON.replace('-', "");
    assert_eq!(
        service.paths(),
        [
            format!("/session/minecraft/profile/{undashed}?unsigned=false"),
            "/session/minecraft/profile/00000000000000000000000000000005?unsigned=false".into(),
        ]
    );
}

#[test]
fn a_renamed_player_joins_as_formerly_known() {
    let old = magnetite_net::offline_uuid("p0");
    let mut s = TestServer::with_config("profiles-renamed", |c| {
        let text = format!(
            r#"[{{"uuid":"{old}","name":"OldName","expiresOn":"2999-01-01 00:00:00 +0000"}}]"#
        );
        std::fs::write(c.server_dir.join("usercache.json"), text).expect("write");
    });
    s.join(0, 2, false);
    let mut seen = Vec::new();
    tick_until(&mut s, &mut seen, |c| c.len() >= 2);
    assert_eq!(
        seen,
        [
            "p0 (formerly known as OldName) joined the game",
            "p1 joined the game"
        ]
    );
    let profiles = s.game.host.profiles.get().expect("resolver");
    assert_eq!(
        profiles.cached("oldname"),
        Some(Profile {
            uuid: old,
            name: "OldName".into()
        })
    );
    assert_eq!(profiles.cached("P0").map(|p| p.uuid), Some(old));
}
