// Player, server and item methods of the Bukkit API through the Java bridge.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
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
fn plugins_use_the_player_server_and_item_api_through_the_bridge() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_use_the_player_server_and_item_api_through_the_bridge",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("player api");
    let mut s = TestServer::with_config("player-api", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    assert!(s.game.bridge.is_some(), "the bridge did not start");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt playerapi".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60)
        && !lines.iter().any(|l: &String| l == "papi done")
    {
        s.tick();
        lines.extend(chat(&mut s).into_iter().filter(|l| l.starts_with("papi ")));
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(alive);
    let want = [
        "papi time 6000",
        "papi food true 1600 true",
        "papi enchanted true",
        "papi json minecraft:diamond 3",
        "papi merchant 1",
        "papi tickrate 20.0",
        "papi craft minecraft:oak_planks",
        "papi map true FAR",
        "papi fire true",
        "papi freeze 30 true",
        "papi flags true true 400",
        "papi stat 7",
        "papi cooldown true",
        "papi order 3 5 2",
        "papi done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    // The writes are real Rust state.
    let e = s.game.entities.get(id).expect("player");
    let p = e.player().expect("player");
    assert!(p.plugin.glowing && p.plugin.invulnerable && p.plugin.freeze_locked);
    assert_eq!(p.plugin.max_air, 400);
    let jump = magnetite_data::registries::CUSTOM_STAT
        .id("minecraft:jump")
        .expect("jump") as i32;
    assert_eq!(p.stats.get(crate::stats::Kind::Custom, jump), 7);
}
