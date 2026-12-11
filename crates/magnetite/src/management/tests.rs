// Method checks on an in process game, and socket checks against a live management server.

use super::rpc::{self, Step};
use super::{Management, methods};
use crate::game::Game;
use crate::game::test_server::TestServer;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const SECRET: &str = "abcdefghijABCDEFGHIJ0123456789abcdefghij";

// Runs one request through the same steps a connection uses.
fn call(game: &mut Game, method: &str, params: Value) -> Value {
    let mut req = json!({"jsonrpc": "2.0", "id": 1, "method": method});
    if !params.is_null() {
        req["params"] = params;
    }
    match rpc::step(req.as_object().expect("object"), 9) {
        Step::Reply(r) => r.expect("reply"),
        Step::Call { id, method, param } => rpc::answer(
            id.expect("id"),
            methods::run(game, method, param.as_ref(), 9),
        ),
    }
}

fn result(game: &mut Game, method: &str, params: Value) -> Value {
    let r = call(game, method, params);
    assert!(r.get("error").is_none(), "{method} failed with {r}");
    r["result"].clone()
}

fn names(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|p| {
            let p = if p.get("player").is_some() {
                &p["player"]
            } else {
                p
            };
            p["name"].as_str().expect("name").to_owned()
        })
        .collect()
}

fn joined(ts: &mut TestServer, n: usize) {
    ts.join(0, n, false);
    ts.ingest();
    ts.drain();
}

#[test]
fn lists_in_process() {
    let mut ts = TestServer::new("mgmt-lists");
    joined(&mut ts, 2);
    let g = &mut ts.game;
    let added = result(
        g,
        "allowlist/add",
        json!([[{"name": "Alice"}, {"name": "p0"}]]),
    );
    assert_eq!(names(&added), ["Alice", "p0"]);
    let alice = added[0]["id"].as_str().expect("id").to_owned();
    assert_eq!(alice, magnetite_net::offline_uuid("Alice").to_string());
    let set = result(
        g,
        "minecraft:allowlist/set",
        json!({"players": [{"name": "Bob"}, {"name": "p0"}]}),
    );
    assert_eq!(names(&set), ["p0", "Bob"]);
    assert_eq!(
        names(&result(g, "allowlist/remove", json!([[{"id": alice}]]))),
        ["p0", "Bob"]
    );
    assert_eq!(result(g, "allowlist/clear", json!([])), json!([]));

    let ops = result(
        g,
        "operators/add",
        json!([[{"player": {"name": "p1"}, "permissionLevel": 2}]]),
    );
    assert_eq!(ops[0]["permissionLevel"], 2);
    assert_eq!(ops[0]["bypassesPlayerLimit"], false);
    assert_eq!(g.lists.lock().level(magnetite_net::offline_uuid("p1")), 2);
    // Without a level the default op level applies.
    let ops = result(g, "operators/set", json!([[{"player": {"name": "Carol"}}]]));
    assert_eq!(names(&ops), ["Carol"]);
    assert_eq!(ops[0]["permissionLevel"], 4);
    assert_eq!(result(g, "operators/clear", json!(null)), json!([]));

    let bans = result(
        g,
        "bans/add",
        json!([[{"player": {"name": "p1"}, "reason": "grief"}]]),
    );
    assert_eq!(bans[0]["reason"], "grief");
    assert_eq!(bans[0]["source"], "Management server");
    let p1 = g
        .views
        .values()
        .find(|v| v.link.profile.name == "p1")
        .expect("p1")
        .link
        .clone();
    assert!(p1.is_closed(), "a banned player is kicked");
    assert_eq!(
        result(g, "bans/remove", json!([[{"name": "p1"}]])),
        json!([])
    );

    let ip = result(
        g,
        "ip_bans/add",
        json!([[{"ip": "10.0.0.9", "reason": "x"}, {"ip": "nope"}]]),
    );
    assert_eq!(
        ip,
        json!([{"ip": "10.0.0.9", "reason": "x", "source": "Management server"}])
    );
    let ip = result(g, "ip_bans/set", json!([[{"ip": "10.0.0.8"}]]));
    assert_eq!(ip[0]["ip"], "10.0.0.8");
    assert_eq!(ip.as_array().map(Vec::len), Some(1));
    assert_eq!(
        result(g, "ip_bans/remove", json!([["10.0.0.8"]])),
        json!([])
    );

    let bad = call(g, "bans/add", json!([[{"reason": "x"}]]));
    assert_eq!(bad["error"]["code"], -32602);
    assert_eq!(
        bad["error"]["data"],
        "No key player in MapLike[{\"reason\":\"x\"}]"
    );
}

#[test]
fn ban_expiry_and_limit_bypass_in_process() {
    use magnetite_command::lists::format_date;
    let mut ts = TestServer::new("mgmt-expiry");
    joined(&mut ts, 1);
    let g = &mut ts.game;
    let dave = magnetite_net::offline_uuid("Dave");
    let bans = result(
        g,
        "bans/add",
        json!([[{"player": {"name": "Dave"}, "expires": "2099-01-02T03:04:05.120Z"}]]),
    );
    assert_eq!(bans[0]["expires"], "2099-01-02T03:04:05.120Z");
    let ban = g.lists.lock().banned(dave).cloned().expect("banned");
    assert_eq!(
        ban.expires.map(format_date).as_deref(),
        Some("2099-01-02 03:04:05 +0000")
    );
    let text = magnetite_command::lang::render(&crate::admin::ban_reason(&ban, false));
    assert!(
        text.ends_with("Your ban will be removed on 2099-01-02 at 03:04:05 UTC"),
        "{text}"
    );
    // An offset turns into UTC, and a new end replaces the ban like vanilla set.
    let bans = result(
        g,
        "bans/set",
        json!([[{"player": {"name": "Dave"}, "expires": "2099-01-02T05:04:05+02:00"}]]),
    );
    assert_eq!(bans.as_array().map(Vec::len), Some(1));
    assert_eq!(bans[0]["expires"], "2099-01-02T03:04:05Z");
    // A ban that ended is listed until the next change but lets the address in.
    let ended = result(
        g,
        "ip_bans/add",
        json!([[{"ip": "10.0.0.7", "expires": "2001-01-01T00:00:00Z"}]]),
    );
    assert_eq!(ended[0]["expires"], "2001-01-01T00:00:00Z");
    assert!(g.lists.lock().ip_banned("10.0.0.7").is_none());
    let bad = call(
        g,
        "bans/add",
        json!([[{"player": {"name": "Dave"}, "expires": "tomorrow"}]]),
    );
    assert_eq!(bad["error"]["code"], -32602);

    let erin = magnetite_net::offline_uuid("Erin");
    let ops = result(
        g,
        "operators/add",
        json!([[{"player": {"name": "Erin"}, "bypassesPlayerLimit": true}]]),
    );
    assert_eq!(ops[0]["bypassesPlayerLimit"], true);
    // Without the flag an op keeps the bypass it had.
    let ops = result(
        g,
        "operators/add",
        json!([[{"player": {"name": "Erin"}, "permissionLevel": 3}]]),
    );
    assert_eq!(ops[0]["permissionLevel"], 3);
    assert_eq!(ops[0]["bypassesPlayerLimit"], true);
    assert!(g.lists.lock().bypasses_limit(erin));
    let ops = result(
        g,
        "operators/set",
        json!([[{"player": {"name": "Erin"}, "bypassesPlayerLimit": false}]]),
    );
    assert_eq!(ops[0]["bypassesPlayerLimit"], false);
    assert!(!g.lists.lock().bypasses_limit(erin));
}

#[test]
fn settings_rules_and_players_in_process() {
    let mut ts = TestServer::new("mgmt-settings");
    joined(&mut ts, 2);
    let g = &mut ts.game;
    assert_eq!(
        result(g, "serversettings/motd/set", json!(["Hello"])),
        "Hello"
    );
    assert_eq!(g.config.motd, "Hello");
    let props =
        std::fs::read_to_string(g.config.server_dir.join("server.properties")).expect("properties");
    assert!(props.contains("motd=Hello"));
    assert_eq!(
        result(g, "serversettings/difficulty/set", json!(["hard"])),
        "hard"
    );
    assert_eq!(result(g, "serversettings/difficulty", json!([])), "hard");
    assert_eq!(
        result(g, "serversettings/max_players/set", json!({"max": 7})),
        7
    );
    assert_eq!(g.net.live.max_players(), 7);
    assert_eq!(
        result(g, "serversettings/entity_broadcast_range/set", json!([5])),
        10
    );
    assert_eq!(
        result(
            g,
            "serversettings/operator_user_permission_level/set",
            json!([9])
        ),
        4
    );
    assert_eq!(
        result(g, "serversettings/autosave/set", json!([false])),
        false
    );
    assert_eq!(
        result(g, "serversettings/game_mode/set", json!(["creative"])),
        "creative"
    );
    assert_eq!(result(g, "serversettings/view_distance/set", json!([6])), 6);
    // There is no running management server to move the heartbeat.
    assert_eq!(
        result(
            g,
            "serversettings/status_heartbeat_interval/set",
            json!([5])
        ),
        0
    );
    let bad = call(g, "serversettings/difficulty/set", json!(["insane"]));
    assert_eq!(bad["error"]["data"], "Unknown element name:insane");

    let rules = result(g, "gamerules", json!([]));
    assert_eq!(
        rules.as_array().map(Vec::len),
        Some(magnetite_command::rules::RULES.len())
    );
    let up = result(
        g,
        "gamerules/update",
        json!([{"key": "keep_inventory", "value": true}]),
    );
    assert_eq!(
        up,
        json!({"key": "minecraft:keep_inventory", "type": "boolean", "value": true})
    );
    assert!(
        g.world
            .cmd
            .rules
            .bool(magnetite_command::rules::id::KEEP_INVENTORY)
    );
    let bad = call(
        g,
        "gamerules/update",
        json!([{"key": "keep_inventory", "value": "x"}]),
    );
    assert_eq!(bad["error"]["code"], -32602);

    let status = result(g, "server/status", json!([]));
    assert_eq!(status["started"], true);
    assert_eq!(names(&status["players"]), ["p0", "p1"]);
    assert_eq!(names(&result(g, "players", json!([]))), ["p0", "p1"]);
    assert_eq!(
        result(
            g,
            "server/system_message",
            json!([{"message": {"literal": "hi"}, "overlay": false}])
        ),
        true
    );
    let none = json!([{"message": {"literal": "hi"}, "overlay": true, "receivingPlayers": []}]);
    assert_eq!(result(g, "server/system_message", none), false);
    let kicked = result(
        g,
        "players/kick",
        json!([[{"player": {"name": "P0"}, "message": {"literal": "bye"}}, {"player": {"name": "nobody"}}]]),
    );
    assert_eq!(kicked, json!([{"name": "P0"}]));
    assert_eq!(result(g, "server/stop", json!([])), true);
    assert!(g.stopping);
}

// A blocking WebSocket client for the socket checks.
struct Client {
    s: TcpStream,
    seen: Vec<Value>,
}

fn head(s: &mut TcpStream) -> String {
    let mut out = Vec::new();
    let mut b = [0u8; 1];
    while !out.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).unwrap_or(0) == 0 {
            break;
        }
        out.push(b[0]);
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn open(port: u16, headers: &[&str]) -> (String, TcpStream) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let mut req = String::from(
        "GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n",
    );
    for h in headers {
        req.push_str(h);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).expect("request");
    (head(&mut s), s)
}

impl Client {
    fn connect(port: u16) -> Self {
        let (h, s) = open(port, &[&format!("Authorization: Bearer {SECRET}")]);
        assert!(h.starts_with("HTTP/1.1 101"), "{h}");
        Self {
            s,
            seen: Vec::new(),
        }
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) {
        let mask = [7u8, 1, 9, 3];
        let mut f = vec![0x80 | opcode];
        if payload.len() < 126 {
            f.push(0x80 | payload.len() as u8);
        } else {
            f.push(0x80 | 126);
            f.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        f.extend_from_slice(&mask);
        f.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i & 3]));
        self.s.write_all(&f).expect("send");
    }

    fn send(&mut self, v: &Value) {
        self.send_frame(1, v.to_string().as_bytes());
    }

    fn frame(&mut self) -> (u8, Vec<u8>) {
        let mut h = [0u8; 2];
        self.s.read_exact(&mut h).expect("frame head");
        let len = match h[1] & 0x7f {
            126 => {
                let mut b = [0u8; 2];
                self.s.read_exact(&mut b).expect("length");
                u16::from_be_bytes(b) as usize
            }
            127 => {
                let mut b = [0u8; 8];
                self.s.read_exact(&mut b).expect("length");
                u64::from_be_bytes(b) as usize
            }
            n => n as usize,
        };
        let mut payload = vec![0u8; len];
        self.s.read_exact(&mut payload).expect("payload");
        (h[0] & 0x0f, payload)
    }

    // The next control frame, heartbeats in between are skipped.
    fn control(&mut self) -> (u8, Vec<u8>) {
        loop {
            let f = self.frame();
            if f.0 != 1 {
                return f;
            }
        }
    }

    fn json(&mut self) -> Value {
        let (op, payload) = self.frame();
        assert_eq!(op, 1, "text frame");
        serde_json::from_slice(&payload).expect("json")
    }

    // Reads until the answer with this id, keeping notifications on the way.
    fn answer(&mut self, id: i64) -> Value {
        loop {
            let v = self.json();
            if v["id"] == id || (id < 0 && v.is_array()) {
                return v;
            }
            self.seen.push(v);
        }
    }

    fn request(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.answer(id)
    }

    // Waits for a notification, it may already have arrived.
    fn notified(&mut self, name: &str) -> Value {
        let method = format!("minecraft:notification/{name}");
        loop {
            if let Some(i) = self.seen.iter().position(|v| v["method"] == method) {
                return self.seen.remove(i);
            }
            let v = self.json();
            self.seen.push(v);
        }
    }
}

fn start(ts: &mut TestServer, rt: &tokio::runtime::Runtime) -> u16 {
    let mut config = ts.game.config.clone();
    config.remote.management_enabled = true;
    config.remote.management_tls = false;
    config.remote.management_secret = SECRET.into();
    config.remote.management_host = "127.0.0.1".into();
    config.remote.management_port = 0;
    config.remote.management_allowed_origins = "https://panel.example".into();
    let m = Management::start(&config, &ts.game.net, rt)
        .expect("start")
        .expect("enabled");
    let port = m.port;
    ts.game.admin.management = Some(m);
    port
}

// Ticks the management server until the client thread ends, then returns its result.
fn drive<T: Send + 'static>(
    ts: &mut TestServer,
    client: impl FnOnce() -> T + Send + 'static,
    mut each: impl FnMut(&mut TestServer, u64) -> bool,
) -> T {
    let t = std::thread::spawn(client);
    let start = Instant::now();
    let mut n = 0;
    while !t.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(30), "client stuck");
        n += 1;
        ts.game.tick += 1;
        if each(ts, n) {
            ts.game.management_tick();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    t.join().expect("client")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

#[test]
fn socket_auth_and_handshake() {
    let rt = runtime();
    let mut ts = TestServer::new("mgmt-auth");
    let port = start(&mut ts, &rt);
    let statuses = drive(
        &mut ts,
        move || {
            let refused = |headers: &[&str]| {
                let (h, mut s) = open(port, headers);
                let mut body = String::new();
                let _ = s.read_to_string(&mut body);
                (h.lines().next().unwrap_or("").to_owned(), body)
            };
            let proto = format!("Sec-WebSocket-Protocol: minecraft-v1,{SECRET}");
            let mut out = vec![
                refused(&[]),
                refused(&["Authorization: Bearer wrong"]),
                refused(&[&proto]),
                refused(&[&proto, "Origin: https://evil.example"]),
                refused(&[
                    "Sec-WebSocket-Protocol: minecraft-v1,bad",
                    "Origin: https://panel.example",
                ]),
            ];
            let (h, _s) = open(port, &[&proto, "Origin: https://panel.example"]);
            out.push((h, String::new()));
            out
        },
        |_, _| true,
    );
    let unauthorized = "HTTP/1.1 401 Unauthorized";
    let body = |m: &str| format!("{{\"error\":\"Unauthorized\",\"message\":\"{m}\"}}");
    assert_eq!(statuses[0], (unauthorized.into(), body("Missing API key")));
    assert_eq!(statuses[1], (unauthorized.into(), body("Invalid API key")));
    assert_eq!(
        statuses[2],
        (unauthorized.into(), body("Origin Not Allowed"))
    );
    assert_eq!(
        statuses[3],
        (unauthorized.into(), body("Origin Not Allowed"))
    );
    assert_eq!(statuses[4], (unauthorized.into(), body("Invalid API key")));
    assert!(statuses[5].0.starts_with("HTTP/1.1 101"));
    assert!(
        statuses[5]
            .0
            .contains("sec-websocket-protocol: minecraft-v1\r\n")
    );
}

#[test]
fn socket_rpc_end_to_end() {
    let rt = runtime();
    let mut ts = TestServer::new("mgmt-socket");
    let port = start(&mut ts, &rt);
    let mut first: Option<u64> = None;
    let out = drive(
        &mut ts,
        move || {
            let mut c = Client::connect(port);
            let mut out = Vec::new();
            c.notified("server/started");
            let doc = c.request(1, "rpc.discover", json!([]));
            out.push(doc["result"]["info"]["title"].clone());
            c.send_frame(1, b"{");
            out.push(c.json()["error"]["code"].clone());
            c.send_frame(1, b"5");
            out.push(c.json()["error"]["code"].clone());
            c.send(&json!([
                {"jsonrpc": "2.0", "id": 2, "method": "players"},
                {"jsonrpc": "2.0", "method": "players"},
                {"jsonrpc": "2.0", "id": 3, "method": "nope"}
            ]));
            let batch = c.answer(-1);
            out.push(json!(batch.as_array().map(Vec::len)));
            out.push(batch[1]["error"]["code"].clone());
            let added = c.request(4, "allowlist/add", json!([[{"name": "Alice"}]]));
            out.push(added["result"][0]["name"].clone());
            // The notification of the call comes before its answer.
            let note = c.seen.pop().expect("allowlist note");
            out.push(note["method"].clone());
            out.push(note["params"][0]["name"].clone());
            let rule = c.request(
                5,
                "gamerules/update",
                json!({"gamerule": {"key": "pvp", "value": false}}),
            );
            out.push(rule["result"]["value"].clone());
            out.push(c.notified("gamerules/updated")["params"][0]["key"].clone());
            let joined = c.notified("players/joined");
            out.push(joined["params"][0]["name"].clone());
            c.request(
                6,
                "serversettings/status_heartbeat_interval/set",
                json!([1]),
            );
            let beat = c.notified("server/status");
            out.push(beat["params"][0]["players"][0]["name"].clone());
            c.send_frame(9, b"hey");
            let (op, payload) = c.control();
            out.push(json!([op, String::from_utf8_lossy(&payload)]));
            c.send_frame(8, &1000u16.to_be_bytes());
            let (op, _) = c.control();
            out.push(json!(op));
            out
        },
        move |ts, n| {
            // Ticks wait for the client so it sees server started.
            let connected = ts
                .game
                .admin
                .management
                .as_ref()
                .is_some_and(|m| m.shared.has_clients());
            if !connected && first.is_none() {
                return false;
            }
            let since = *first.get_or_insert(n);
            // A player joins once the client is connected and waiting.
            if n == since + 200 {
                ts.join(0, 1, false);
                ts.ingest();
                ts.drain();
            }
            true
        },
    );
    assert_eq!(
        out,
        vec![
            json!("Minecraft Server JSON-RPC"),
            json!(-32700),
            json!(-32600),
            json!(2),
            json!(-32601),
            json!("Alice"),
            json!("minecraft:notification/allowlist/added"),
            json!("Alice"),
            json!(false),
            json!("minecraft:pvp"),
            json!("p0"),
            json!("p0"),
            json!([10, "hey"]),
            json!(8),
        ]
    );
    assert_eq!(ts.game.config.status_heartbeat_interval, 1);
}

#[test]
fn tls_and_secret_are_checked_at_start() {
    let rt = runtime();
    let ts = TestServer::new("mgmt-tls");
    let mut config = ts.game.config.clone();
    config.remote.management_enabled = true;
    config.remote.management_secret = "short".into();
    let err = |c: &crate::Config| {
        Management::start(c, &ts.game.net, &rt)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
    };
    assert_eq!(
        err(&config),
        "Invalid management server secret, must be 40 alphanumeric characters"
    );
    config.remote.management_secret = SECRET.into();
    assert!(err(&config).contains("TLS keystores are not supported by Magnetite yet"));
    config.remote.management_enabled = false;
    assert!(
        Management::start(&config, &ts.game.net, &rt)
            .expect("off")
            .is_none()
    );
}

// Players missing from the name cache wait for the services while ticks go on, answering in order.
#[test]
fn unknown_players_wait_for_the_profile_services() {
    use crate::profiles::tests::{FakeService, RISHON};
    let service = FakeService::start(true);
    let rt = runtime();
    let mut ts = TestServer::with_config("mgmt-profiles", |c| {
        c.online_mode = true;
        // Trusted chat keys up front, so the server fetches none from Mojang.
        c.chat_service_keys = vec![magnetite_net::Keys::generate().expect("key").public_der];
    });
    ts.game
        .host
        .profiles
        .get()
        .expect("resolver")
        .use_repository(service.repository());
    let port = start(&mut ts, &rt);
    let client = move || {
        let mut c = Client::connect(port);
        c.notified("server/started");
        let ban = json!([[{"player": {"id": RISHON}, "reason": "grief"}]]);
        let allow = json!([[{"name": "itsrishon"}, {"name": "NoSuchPlayer"}]]);
        c.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "bans/add", "params": ban}));
        c.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "allowlist/add", "params": allow}));
        c.send(&json!({"jsonrpc": "2.0", "id": 3, "method": "allowlist"}));
        let first = c.answer(1);
        let early = c.seen.iter().any(|v| v.get("id").is_some());
        let second = c.answer(2);
        let third = c.answer(3);
        (first, early, second, third)
    };
    let t = std::thread::spawn(client);
    let begun = Instant::now();
    let mut held = 0;
    let mut connected = false;
    while !t.is_finished() {
        assert!(begun.elapsed() < Duration::from_secs(30), "client stuck");
        // Ticks wait for the client so it sees server started.
        connected = connected
            || ts
                .game
                .admin
                .management
                .as_ref()
                .is_some_and(|m| m.shared.has_clients());
        if !connected {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let tick = Instant::now();
        ts.game.tick += 1;
        ts.game.profile_lookups();
        ts.game.management_tick();
        assert!(tick.elapsed() < Duration::from_secs(1), "a tick waited");
        // A connection reads its next request once the last answered, so the first waits alone.
        if !service.paths().is_empty() && held < 20 {
            held += 1;
            if held == 20 {
                service.release();
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let (first, early, second, third) = t.join().expect("client");
    assert_eq!(held, 20, "the calls did not wait for the services");
    assert_eq!(first["result"][0]["player"]["name"], json!("ItsRishon"));
    assert_eq!(first["result"][0]["player"]["id"], json!(RISHON));
    assert_eq!(first["result"][0]["reason"], json!("grief"));
    assert!(!early, "a later call answered first");
    assert_eq!(names(&second["result"]), ["ItsRishon"]);
    assert_eq!(names(&third["result"]), ["ItsRishon"]);
    let mut paths = service.paths();
    paths.sort();
    assert_eq!(
        paths,
        [
            format!(
                "/session/minecraft/profile/{}?unsigned=false",
                RISHON.replace('-', "")
            ),
            "/users/profiles/minecraft/itsrishon".into(),
            "/users/profiles/minecraft/nosuchplayer".into(),
        ]
    );
}
