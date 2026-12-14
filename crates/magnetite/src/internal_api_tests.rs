// The Paper internal bridge methods a real plugin reaches through the public API.

use super::hook_event_tests::{command, ticks};
use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_world::ChunkPos;
use std::path::PathBuf;

#[test]
fn internal_bridge_methods_answer_like_vanilla() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "internal_bridge_methods_answer_like_vanilla",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("internal api");
    let mut s = TestServer::with_config("internal-api", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    let bridge = s.game.bridge.expect("the bridge starts");
    s.join(0, 1, false);
    ticks(&mut s, 5);
    let id = *s.game.views.keys().next().expect("p0 joined");
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    s.drain();
    let dump = command(&mut s, id, "mt internalapi", "internalapi ");
    let seen: Vec<&str> = dump
        .trim_start_matches("internalapi ")
        .split(" | ")
        .collect();
    assert!(
        !seen.iter().any(|l| l.contains("FAIL")),
        "failed checks in {seen:#?}"
    );
    for want in [
        "effect.drowning ok",
        "type.drown ok",
        "type.cactus ok",
        "player.hurt_sound ok",
        "category.glow_squid ok",
        "zombie.max_health ok",
        "zombie.attack_damage ok",
        "readonly.modifier ok",
        "offers.row0.cost ok",
        "offers.stick ok",
        "criteria.play_time ok",
        "pdk.plain ok",
        "resolve.selector ok",
        "resolve.score ok",
        "resolve.score_star ok",
        "resolve.nbt ok",
    ] {
        assert!(seen.contains(&want), "{want} in {seen:#?}");
    }
    bridge.shutdown();
    drop(alive);
}
