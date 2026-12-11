// Non living entities through the Java bridge, spawned and changed behind mt things.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_entity::{Ext, ThingKind};
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::types::MetaValue;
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

// The one live entity of a type.
fn one<'a>(s: &'a TestServer, kind: &str) -> &'a crate::game::GameEntity {
    let ids = s.game.entities.ids();
    let found: Vec<i32> = ids
        .into_iter()
        .filter(|&e| {
            s.game
                .ent(e)
                .is_some_and(|e| e.kind.name == kind && !e.removed)
        })
        .collect();
    assert_eq!(found.len(), 1, "one {kind}, got {found:?}");
    s.game.ent(found[0]).expect("entity")
}

#[test]
fn plugins_spawn_and_change_non_living_entities() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_spawn_and_change_non_living_entities",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("thing api");
    let mut s = TestServer::with_config("thing-api", |c| {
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
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt things".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60)
        && !lines.iter().any(|l: &String| l == "things done")
    {
        s.tick();
        lines.extend(
            chat(&mut s)
                .into_iter()
                .filter(|l| l.starts_with("things ")),
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(alive);
    eprintln!("{lines:#?}");
    let want = [
        "things arrow fresh DISALLOWED 2.00",
        "things tntcart false -1",
        "things boat OAK_BOAT OAK_CHEST_BOAT 27",
        "things arrow 4.50 3 true CREATIVE_ONLY true SWIFTNESS",
        "things item EMERALD 3 true true true",
        "things chestcart DIAMOND 2 0.20 STONE 27",
        "things furnace true",
        "things boats 0.80 STICK 9",
        "things frame COMPASS 1 FLIPPED_45 0.50 SOUTH",
        "things text hi true RIGHT CENTER 2.00",
        "things displays STONE DIAMOND 1 GUI",
        "things falling STONE false true true 2.00",
        "things tnt true 6.00",
        "things cloud 5.00 400 SWIFTNESS 1 DUST",
        "things done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    // The writes are real Rust state.
    let diamond = magnetite_data::registries::ITEM
        .id("diamond")
        .expect("diamond") as i32;
    match one(&s, "minecraft:chest_minecart").ext() {
        Some(Ext::Cart(c)) => assert_eq!((c.items[4].item, c.items[4].count), (diamond, 2)),
        other => panic!("not a cart {other:?}"),
    }
    match one(&s, "minecraft:item_frame").ext() {
        Some(Ext::Frame(f)) => assert_eq!(f.rotation, 5),
        other => panic!("not a frame {other:?}"),
    }
    let text = one(&s, "minecraft:text_display");
    assert_eq!(
        text.meta
            .get(magnetite_data::entity_data::display_text_display::DATA_STYLE_FLAGS_ID.index),
        Some(&MetaValue::Byte(17)),
        "shadow and right alignment"
    );
    match one(&s, "minecraft:area_effect_cloud").ext() {
        Some(Ext::Cloud(c)) => assert_eq!(c.radius, 5.0),
        other => panic!("not a cloud {other:?}"),
    }
    match one(&s, "minecraft:arrow").thing().map(|t| &t.kind) {
        Some(ThingKind::Arrow { base_damage, .. }) => assert_eq!(*base_damage, 4.5),
        other => panic!("not an arrow {other:?}"),
    }
    let tnt_left = s.game.entities.ids().into_iter().any(|e| {
        s.game
            .ent(e)
            .is_some_and(|e| e.kind.name == "minecraft:tnt" && !e.removed)
    });
    assert!(!tnt_left, "the plugin removed the TNT");
}
