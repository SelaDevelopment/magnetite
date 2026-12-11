// The general World, Block, Chunk and BlockType API through the real bridge. Needs xtask java.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::LevelEvent;
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// Ticks until a file of the test plugin exists, gathering the level events player zero got.
fn wait_for(s: &mut TestServer, file: &Path, events: &mut Vec<(i32, i32)>) -> Vec<String> {
    let start = Instant::now();
    while !file.is_file() && start.elapsed() < Duration::from_secs(60) {
        s.tick();
        for b in s.packets(0) {
            let mut r = b.as_slice();
            if magnetite_protocol::read_varint(&mut r).ok() == Some(LevelEvent::ID)
                && let Ok(e) = LevelEvent::decode(&mut r)
            {
                events.push((e.kind, e.data));
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn run(s: &mut TestServer, lines: &[&str]) {
    for l in lines {
        s.game.console.push((*l).into());
    }
    for _ in 0..4 {
        s.tick();
    }
}

#[test]
fn plugins_use_the_world_block_chunk_and_spawner_api_through_the_bridge() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_use_the_world_block_chunk_and_spawner_api_through_the_bridge",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let _alive = watchdog("world api");
    let mut s = TestServer::with_config("host-level-jvm", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    assert!(s.game.bridge.is_some(), "the bridge started");
    s.join(0, 1, false);
    for _ in 0..10 {
        s.tick();
    }
    let seed = s.game.world.seed;
    // Nothing spawns on its own, and the player stands away from the spawners.
    run(
        &mut s,
        &[
            "gamerule spawn_mobs false",
            "tp p0 100 -60 100",
            "setblock 40 -60 40 minecraft:stone",
            "setblock 41 -60 40 minecraft:redstone_block",
            "setblock 50 -61 50 minecraft:farmland",
            "setblock 50 -60 50 minecraft:wheat",
            "setblock 60 -60 60 minecraft:dirt",
            "setblock 61 -60 60 minecraft:dirt",
            "setblock 70 -60 70 minecraft:obsidian",
            "setblock 75 -60 75 minecraft:lightning_rod",
            "setblock 8 -60 8 minecraft:chest",
            "data merge block 8 -60 8 {Items:[{Slot:0b,id:\"minecraft:diamond\",count:5}]}",
            "setblock 12 -60 12 minecraft:torch",
            "summon minecraft:pig 4.5 -60 4.5 {CustomName:\"Copyme\",NoAI:1b}",
            "summon minecraft:husk 20.5 -60 4.5 {NoAI:1b,PersistenceRequired:1b}",
            "setblock 2 -60 14 minecraft:spawner{SpawnData:{entity:{id:\"minecraft:zombie\"}},SpawnPotentials:[{data:{entity:{id:\"minecraft:zombie\"}},weight:3}]}",
            "setblock 4 -60 14 minecraft:spawner",
        ],
    );
    s.drain();
    let rod = s
        .game
        .with_level(|l| magnetite_block::Level::block(l, [75, -60, 75]));
    assert_eq!(magnetite_block::state::name(rod), "minecraft:lightning_rod");
    assert!(
        s.game.dims.cur.pois.at([75, -60, 75]).is_some(),
        "the rod is indexed"
    );
    let data = plugins.join("MagnetiteTest");
    let mut events = Vec::new();
    s.game.console.push("mt worldapi".into());
    let api = wait_for(&mut s, &data.join("worldapi.txt"), &mut events);
    s.game.console.push("mt worlddata".into());
    let world = wait_for(&mut s, &data.join("worlddata.txt"), &mut events);
    println!("worldapi {api:#?}\nworlddata {world:#?}");

    let mut slime = String::from("slime");
    for x in 0..16 {
        for z in 0..16 {
            if crate::spawning::rules::slime_chunk(seed, x, z) {
                slime.push_str(&format!(" {x},{z}"));
            }
        }
    }
    for want in [
        "facts stone 1.5 6.0 0.60 BASS_DRUM",
        "facts ice 0.98",
        "facts planks true true",
        "facts sand true false",
        "facts chest true false",
        "facts bedrock -1.0",
        "power false true 15 0",
        "canplace true false",
        "tool true false",
        "validtool false true 1",
        "suffocating true false",
        "push BLOCK",
        "climate 0.80 0.40 plains",
        "breakspeed GRASS_BLOCK true",
        "bonemeal true true",
        "explode true",
        "lightning LIGHTNING_BOLT",
        "falling FALLING_BLOCK",
        "arrow ARROW",
        "effects sent",
        "forced true 1",
        "tickets true false true 1",
        "ticket chunk true true",
        "loadlevel ENTITY_TICKING",
        slime.as_str(),
        "load true true true false",
        "biome plains true",
        "spawnlimit 0 20 15",
        "spawnreset 70",
        "monsters false true",
        "hardcore true",
        "save ok",
        "intersecting 2",
        "features true",
        "fluid empty",
        "state true true 1",
        "chunk pdc chunky",
        "inhabited true",
        "exploded AIR",
        "unforced false",
        "tree true OAK_LOG",
        "tree filtered true true AIR",
        "rod 75 -59 75",
        "target -60",
        "poi 75 -60 75",
        "poi all 1",
        "clock 2.0 false",
        "generation GENERATED NOT_GENERATED",
        "empty AIR 15 plains",
        "raytrace STONE",
        "weather times 4321 777 1234",
        "weather thunder true 0 0",
    ] {
        assert!(api.iter().any(|l| l == want), "missing {want} in {api:#?}");
    }
    // The level events reached the player, the step sound with the stone state as data.
    let stone = magnetite_data::blocks::default_state("stone").unwrap() as i32;
    assert!(events.contains(&(1505, 7)), "{events:?}");
    assert!(events.contains(&(2001, stone)), "{events:?}");
    // The plugin data and the inhabited time are on the chunk itself.
    let cell = s.game.chunks.get(&ChunkPos::new(2, 2)).expect("chunk 2 2");
    // Safe because no stage runs between ticks.
    let meta = unsafe { cell.get() }.meta.clone();
    assert!(
        (4321..4400).contains(&meta.inhabited_time),
        "{}",
        meta.inhabited_time
    );
    assert!(
        format!("{:?}", meta.plugin_values).contains("chunky"),
        "{:?}",
        meta.plugin_values
    );
    assert!(
        s.game.dims.cur.forced.is_empty(),
        "the plugin freed its chunk"
    );
    assert!(s.game.dims.cur.plugin_tickets.is_empty());
    assert_eq!(
        s.game.world.clock_rate, 1.0,
        "the plugin set the clock rate back"
    );

    // The spawner states from a plugin test that has no player.
    for want in [
        "biome before plains",
        "biome after desert",
        "torch light 14",
        "tiles chest true",
        "pdc update true",
        "copied items DIAMOND 5",
        "pdc hi",
        "snapshot name true",
        "spawner type ZOMBIE",
        "spawner entity ZOMBIE",
        "spawner potentials 1",
        "spawner active false",
        "spawner reset true",
        "spawner update true",
        "spawner item update true",
        "spawner potentials after 2",
        "spawner added ZOMBIE 5 7",
        "spawner delay kept true",
        "spawner item ITEM true",
    ] {
        assert!(
            world.iter().any(|l| l == want),
            "missing {want} in {world:#?}"
        );
    }
    // The reset delay and the new entry are in the saved spawner.
    let be = s
        .game
        .with_level(|l| magnetite_block::Level::block_entity(l, [2, -60, 14]).cloned())
        .expect("spawner block entity");
    let delay = be
        .data
        .get("Delay")
        .and_then(magnetite_nbt::Tag::as_i64)
        .unwrap_or(-1);
    assert!((100..120).contains(&delay), "delay {delay}");
    assert_eq!(
        be.data
            .get("MaxSpawnDelay")
            .and_then(magnetite_nbt::Tag::as_i64),
        Some(120)
    );
}
