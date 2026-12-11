// Species, riding and common mob methods of the Bukkit API through the Java bridge.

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
fn plugins_read_and_write_mob_species_state() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_read_and_write_mob_species_state",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("mob api");
    let mut s = TestServer::with_config("mob-api", |c| {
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
    s.game.world.cmd.rules.set(
        magnetite_command::rules::id::SPAWN_MOBS,
        magnetite_command::rules::Value::Bool(false),
    );
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt mobs".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    let finished = |lines: &[String]| {
        ["mobs done", "mobs species done"]
            .iter()
            .all(|w| lines.iter().any(|l| l == w))
    };
    while start.elapsed() < Duration::from_secs(60) && !finished(&lines) {
        s.tick();
        lines.extend(chat(&mut s).into_iter().filter(|l| l.starts_with("mobs ")));
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(alive);
    let want = [
        "mobs set right away true RED true",
        "mobs creeper true true of 30",
        "mobs sheep RED true",
        "mobs wolf true true BLUE true",
        "mobs horse BLACK WHITE_DOTS 40 0.9",
        "mobs villager librarian 3",
        "mobs enderman TNT",
        "mobs stand true true true 30",
        "mobs slime 3",
        "mobs zombie true true true",
        "mobs ride true",
        "mobs riders 1 true",
        "mobs left true",
        "mobs done",
        "mobs species zombie true true 300",
        "mobs species peek 0.5",
        "mobs species fox SNOW true true",
        "mobs species panda WEAK WEAK true",
        "mobs species wolf minecraft:black",
        "mobs species bee true true true",
        "mobs species llama 4 GRAY",
        "mobs species shulker RED",
        "mobs species villager true 2 true 1",
        "mobs species merchant 1 DIAMOND 5 3",
        "mobs species zombify true farmer",
        "mobs species explode true",
        "mobs species stand true false",
        "mobs species raider 2 true",
        "mobs species piglin true false",
        "mobs species shear true",
        "mobs species age -100 true false",
        "mobs species inventory true 2 8",
        "mobs species warden 50 50",
        "mobs species done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    // The writes are real Rust state.
    let creepers: Vec<i32> = s
        .game
        .entities
        .ids()
        .into_iter()
        .filter(|&e| {
            s.game
                .entities
                .get(e)
                .is_some_and(|e| e.kind.name == "minecraft:creeper")
        })
        .collect();
    assert_eq!(creepers.len(), 1, "the second creeper blew up");
    let c = s.game.entities.get(creepers[0]).expect("creeper");
    assert!(c.mob().expect("mob").x.powered);
}
