// The common entity API through the Java bridge. Needs cargo xtask java and starts one JVM.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_nbt::Tag;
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
fn plugins_use_the_common_entity_api_on_mobs() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_use_the_common_entity_api_on_mobs",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("entity api");
    let mut s = TestServer::with_config("entity-api", |c| {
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
    assert!(s.game.bridge.is_some(), "the bridge did not start");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    s.game.world.cmd.rules.set(
        magnetite_command::rules::id::SPAWN_MOBS,
        magnetite_command::rules::Value::Bool(false),
    );
    // At night the sun can't set the zombie on fire.
    s.game.world.day_time = 18000;
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt entityapi".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60)
        && !lines.iter().any(|l: &String| l == "entityapi done")
    {
        s.tick();
        lines.extend(
            chat(&mut s)
                .into_iter()
                .filter(|l| l.starts_with("entityapi ")),
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(alive);
    let want = [
        "entityapi set 5.0 false true",
        "entityapi absorption 5.0 0.0",
        "entityapi damage ticks 40 true",
        "entityapi air 500 true",
        "entityapi killer true true",
        "entityapi cause true",
        "entityapi combat true 1",
        "entityapi arrows 3",
        "entityapi flags true false false true false true true",
        "entityapi yaw 90 10",
        "entityapi drop 1.0",
        "entityapi loot minecraft:empty",
        "entityapi by id true true true true",
        "entityapi pdc hi",
        "entityapi meta 7",
        "entityapi box 1.95 0.60 1.74",
        "entityapi near true",
        "entityapi tracked true",
        "entityapi sounds true true true",
        "entityapi category true true true",
        "entityapi scheduler true",
        "entityapi sender true false false",
        "entityapi path true",
        "entityapi done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    // Every common method of a zombie answers.
    let gaps = lines
        .iter()
        .find(|l| l.starts_with("entityapi gaps "))
        .expect("gap line");
    assert!(gaps.starts_with("entityapi gaps 0 "), "{gaps}");
    // The writes are real Rust state, saved with the entity.
    let marked = s
        .game
        .entities
        .ids()
        .into_iter()
        .find(|&e| {
            s.game.entities.get(e).is_some_and(|e| {
                e.kind.name == "minecraft:zombie" && e.kept("BukkitValues").is_some()
            })
        })
        .expect("the marked zombie");
    let zombie = s.game.entities.get(marked).expect("zombie");
    assert!(!zombie.plugin_aware());
    assert!(!zombie.persists());
    assert_eq!(zombie.absorption(), 5.0);
    assert_eq!(
        zombie.death_loot_table().as_deref(),
        Some("minecraft:empty")
    );
    match zombie.kept("BukkitValues") {
        Some(Tag::Compound(c)) => assert!(c.contains_key("magnetitetest:mark"), "{c:?}"),
        other => panic!("no BukkitValues, got {other:?}"),
    }
    assert!(magnetite_entity::nbt::entity_to_nbt(zombie).is_none());
}
