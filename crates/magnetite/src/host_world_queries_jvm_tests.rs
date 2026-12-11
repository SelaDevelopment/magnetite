// Ops 136 to 139 through the real bridge. Needs cargo xtask java and one JVM.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{self, PostEffectsPlay, SetChunkCacheRadius, SystemChat};
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What player zero got while the checks ran.
#[derive(Default)]
struct Seen {
    lines: Vec<String>,
    radius: Vec<i32>,
    effects: Vec<Vec<String>>,
}

fn look(s: &mut TestServer, seen: &mut Seen) {
    for b in s.packets(0) {
        let mut r = b.as_slice();
        let Ok(id) = magnetite_protocol::read_varint(&mut r) else {
            continue;
        };
        if id == SystemChat::ID
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            let line = magnetite_command::lang::render(&c.message);
            if line.starts_with("wm ") {
                seen.lines.push(line);
            }
        } else if id == SetChunkCacheRadius::ID
            && let Ok(p) = SetChunkCacheRadius::decode(&mut r)
        {
            seen.radius.push(p.radius);
        } else if id == PostEffectsPlay::ID
            && let Ok(p) = PostEffectsPlay::decode(&mut r)
        {
            seen.effects.push(p.effects);
        }
    }
}

// An igloo start in chunk 5 5 that references itself, as a generated chunk saves it.
fn igloo() -> Compound {
    let mut piece = Compound::new();
    piece.insert("id".into(), Tag::String("minecraft:iglu".into()));
    piece.insert("BB".into(), Tag::IntArray(vec![80, -60, 80, 85, -55, 85]));
    let mut start = Compound::new();
    start.insert("id".into(), Tag::String("minecraft:igloo".into()));
    start.insert("ChunkX".into(), Tag::Int(5));
    start.insert("ChunkZ".into(), Tag::Int(5));
    start.insert("references".into(), Tag::Int(0));
    start.insert("Children".into(), Tag::List(vec![Tag::Compound(piece)]));
    let mut starts = Compound::new();
    starts.insert("minecraft:igloo".into(), Tag::Compound(start));
    let key = (5i64 & 0xffff_ffff) | (5i64 << 32);
    let mut refs = Compound::new();
    refs.insert("minecraft:igloo".into(), Tag::LongArray(vec![key]));
    let mut out = Compound::new();
    out.insert("starts".into(), Tag::Compound(starts));
    out.insert("References".into(), Tag::Compound(refs));
    out
}

fn named(s: &mut TestServer, kind: &str, name: &str) -> usize {
    let mut n = 0;
    for i in s.game.entities.ids() {
        if let Some(e) = s.game.entities.get(i)
            && e.kind.name == kind
            && !e.removed
            && format!(
                "{:?}",
                e.meta
                    .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
            )
            .contains(name)
        {
            n += 1;
        }
    }
    n
}

fn count(s: &mut TestServer, kind: &str) -> usize {
    named(s, kind, "")
}

#[test]
fn plugins_use_structures_entity_bytes_combat_and_world_settings_through_the_bridge() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_use_structures_entity_bytes_combat_and_world_settings_through_the_bridge",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("world queries");
    let mut s = TestServer::with_config("host-world-queries-jvm", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -1..=10 {
        for z in -1..=10 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    {
        let cell = s
            .game
            .chunks
            .get_mut(&ChunkPos::new(5, 5))
            .expect("chunk 5 5");
        cell.inner_mut().meta.structures = igloo();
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
    for l in [
        "gamerule spawn_mobs false",
        "tp p0 64 -60 64",
        "setblock 100 -60 100 minecraft:stone",
        "setblock 101 -60 100 minecraft:chest",
        "data merge block 101 -60 100 {Items:[{Slot:0b,id:\"minecraft:diamond\",count:5}]}",
        "summon minecraft:armor_stand 101.5 -60 101.5 {NoGravity:1b}",
        "setblock 90 -60 90 minecraft:oak_log[axis=x]",
        "setblock 12 -60 12 minecraft:torch",
    ] {
        s.game.console.push(l.into());
    }
    for _ in 0..4 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt worldqueries".into()));
    let mut seen = Seen::default();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) && !seen.lines.iter().any(|l| l == "wm done") {
        s.tick();
        look(&mut s, &mut seen);
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..5 {
        s.tick();
        look(&mut s, &mut seen);
    }
    drop(alive);
    let lines = &seen.lines;
    println!("{lines:#?}");
    for want in [
        "wm void true 4.0 -64.0 false 2.5 -32.0",
        "wm distance 6 5 4",
        "wm structures 1 true 80 -54 true false 1 0",
        "wm create false PIG true",
        "wm dragon true",
        "wm legacy 4 0",
        "wm collision none TORCH",
        "wm structure create 0 0 3 2 1 18 1 1 ARMOR_STAND",
        "wm structure register true true true",
        "wm structure files true 3 hello 18 true 1",
        "wm structure place CHEST AIR CHEST GOLD_BLOCK CHEST",
        "wm structure unregister true true true true true",
        "wm factory COW COW true",
        "wm queued true",
        "wm combat false 0 true true 2 3.0 true true death.fell.accident.ladder 2 false 0",
        "wm post true true false [minecraft:creeper] true true 1",
        "wm bytes true ZOMBIE true true true true true true true 1",
        "wm done",
    ] {
        assert!(
            lines.iter().any(|l| l == want),
            "missing {want} in {lines:#?}"
        );
    }
    // The void and the distances went back or reached the client.
    assert_eq!(
        magnetite_entity::void_damage::settings(0),
        (true, 4.0, -64.0)
    );
    assert!(seen.radius.contains(&4), "{:?}", seen.radius);
    assert_eq!(
        seen.effects.last(),
        Some(&vec!["minecraft:spider".to_owned()]),
        "{:?}",
        seen.effects
    );
    // The placed template holds the chest with its diamonds, the transformer made gold.
    let block = |s: &mut TestServer, p: [i32; 3]| {
        let st = s.game.with_level(|l| magnetite_block::Level::block(l, p));
        magnetite_block::state::name(st).to_owned()
    };
    assert_eq!(block(&mut s, [121, -60, 120]), "minecraft:chest");
    assert_eq!(block(&mut s, [120, -60, 120]), "minecraft:stone");
    assert_eq!(block(&mut s, [150, -60, 150]), "minecraft:gold_block");
    assert_eq!(block(&mut s, [131, -60, 130]), "minecraft:air");
    let be = s
        .game
        .with_level(|l| magnetite_block::Level::block_entity(l, [121, -60, 120]).cloned())
        .expect("placed chest");
    assert!(
        format!("{:?}", be.data.get("Items")).contains("diamond"),
        "{:?}",
        be.data
    );
    let be = s
        .game
        .with_level(|l| magnetite_block::Level::block_entity(l, [151, -60, 150]).cloned())
        .expect("transformed chest");
    assert!(
        format!("{:?}", be.data.get("Items")).contains("diamond"),
        "{:?}",
        be.data
    );
    // Made entities, the template copies and the deserialized zombies are in the world.
    assert_eq!(named(&mut s, "minecraft:pig", "Made"), 1);
    assert_eq!(named(&mut s, "minecraft:cow", "Bess"), 1);
    assert!(count(&mut s, "minecraft:armor_stand") >= 3);
    assert_eq!(count(&mut s, "minecraft:zombie"), 2);
    // The chicken came back riding the copy that kept its passengers.
    let mut rider = None;
    let mut riding = 0;
    for i in s.game.entities.ids() {
        if let Some(e) = s.game.entities.get(i)
            && !e.removed
        {
            if e.kind.name == "minecraft:zombie" && !e.passengers.is_empty() {
                rider = Some(e.pos.x);
            }
            if e.kind.name == "minecraft:chicken" && e.vehicle.is_some() {
                riding += 1;
            }
        }
    }
    assert_eq!(riding, 1);
    assert_eq!(rider, Some(70.5));
}
