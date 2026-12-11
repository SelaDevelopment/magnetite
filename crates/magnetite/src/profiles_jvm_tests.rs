// Offline players and profiles by name through the Java bridge, with a local stand in service.

use super::tests::FakeService;
use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::{Decode, Packet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn chat(s: &mut TestServer) -> Vec<String> {
    let mut out = Vec::new();
    for b in s.packets(0) {
        let mut r = b.as_slice();
        if magnetite_protocol::read_varint(&mut r).ok() == Some(SystemChat::ID)
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            out.push(magnetite_command::lang::render(&c.message));
        }
    }
    out
}

#[test]
fn plugins_resolve_names_through_the_rust_cache() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_resolve_names_through_the_rust_cache",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("profile");
    let service = FakeService::start(false);
    let mut s = TestServer::with_config("profiles-jvm", |c| {
        // The joining player had another name the last time.
        let text = format!(
            r#"[{{"uuid":"{}","name":"OldName","expiresOn":"2999-01-01 00:00:00 +0000"}}]"#,
            magnetite_net::offline_uuid("p0")
        );
        std::fs::write(c.server_dir.join("usercache.json"), text).expect("write");
        c.online_mode = true;
        // Trusted chat keys up front, so the server fetches none from Mojang.
        c.chat_service_keys = vec![magnetite_net::Keys::generate().expect("key").public_der];
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    s.game
        .host
        .profiles
        .get()
        .expect("resolver")
        .use_repository(service.repository());
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    assert!(s.game.bridge.is_some(), "the bridge did not start");
    s.join(0, 1, false);
    let mut joined = Vec::new();
    for _ in 0..5 {
        s.tick();
        joined.extend(chat(&mut s));
    }
    // Java owns the join message and says the former name like vanilla.
    assert!(
        joined
            .iter()
            .any(|l| l == "p0 (formerly known as OldName) joined the game"),
        "{joined:#?}"
    );
    let id = *s.game.views.keys().next().expect("p0 joined");
    let link = s.game.views[&id].link.clone();
    s.game.lists.lock().op(magnetite_command::lists::Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    });
    s.drain();
    link.inbound
        .push(play::Inbound::ChatCommand("mt profiles".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) && !lines.iter().any(|l| l == "prof done") {
        s.tick();
        lines.extend(chat(&mut s).into_iter().filter(|l| l.starts_with("prof ")));
        std::thread::sleep(Duration::from_millis(5));
    }
    let rishon = super::tests::RISHON;
    let want = [
        "prof cached before null".to_owned(),
        format!("prof offline {rishon} ItsRishon"),
        format!("prof cached after {rishon} ItsRishon"),
        "prof unknown true".to_owned(),
        format!("prof uuid {rishon}"),
        format!("prof complete true {rishon} ItsRishon"),
        "prof name true ItsRishon".to_owned(),
        format!("prof update true {rishon} null"),
        format!(
            "prof textures true ItsRishon {} true",
            super::tests::TEXTURES
        ),
        "prof done".to_owned(),
    ];
    for w in &want {
        assert!(lines.contains(w), "missing {w:?} in {lines:#?}");
    }
    // One request each for the account and unknown name, the rest came from the cache.
    let session = format!(
        "/session/minecraft/profile/{}?unsigned=false",
        rishon.replace('-', "")
    );
    assert_eq!(
        service.paths(),
        [
            "/users/profiles/minecraft/itsrishon".to_owned(),
            "/users/profiles/minecraft/nosuchplayer".to_owned(),
            session.clone(),
            session,
        ]
    );
    // Rust owns the file and writes it like vanilla, uuid first.
    s.game.save_profiles();
    let text = std::fs::read_to_string(s.game.config.server_dir.join("usercache.json"))
        .expect("usercache.json");
    assert!(text.starts_with("[{\"uuid\":"), "{text}");
    assert!(text.contains("\"name\":\"ItsRishon\""), "{text}");
    drop(alive);
}
