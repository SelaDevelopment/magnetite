// Data packs, the potion brewer and mob goals of the Paper server API through the bridge.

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

// Runs one command as the player and gathers the sapi lines until the last wanted one.
fn run(s: &mut TestServer, id: i32, command: &str, last: &str) -> Vec<String> {
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand(command.into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) && !lines.iter().any(|l: &String| l == last) {
        s.tick();
        lines.extend(chat(s).into_iter().filter(|l| l.starts_with("sapi ")));
        std::thread::sleep(Duration::from_millis(5));
    }
    lines
}

fn water() -> magnetite_protocol::types::ItemStack {
    let mut s = magnetite_inventory::stack::make("minecraft:potion", 1);
    let water = magnetite_data::registries::POTION
        .id("minecraft:water")
        .expect("water") as i32;
    magnetite_inventory::recipe::set_potion(&mut s, water);
    s
}

#[test]
fn plugins_use_data_packs_the_potion_brewer_and_mob_goals() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_use_data_packs_the_potion_brewer_and_mob_goals",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("server api");
    let mut s = TestServer::with_config("server-api", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    let pack = s.game.store.root.join("datapacks/magnetite_test");
    std::fs::create_dir_all(pack.join("data")).unwrap();
    let (major, _) = magnetite_data::version::DATA_PACK_FORMAT;
    std::fs::write(
        pack.join("pack.mcmeta"),
        format!(r#"{{"pack":{{"description":"Test","min_format":{major},"max_format":{major}}}}}"#),
    )
    .unwrap();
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
    let lines = run(&mut s, id, "mt serverapi", "sapi done");
    let want = [
        "sapi vanilla true true",
        "sapi pack true COMPATIBLE 2",
        "sapi disabled true",
        "sapi brew true true",
        "sapi effects 2",
        "sapi goals true false true",
        "sapi plugin goal true",
        "sapi goal ran true true true",
        "sapi goal removed true",
        "sapi done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    // The pack went off through the same list /datapack keeps, and the reload left it out.
    assert_eq!(
        s.game.world.cmd.packs_enabled.as_deref(),
        Some(&[][..] as &[String])
    );
    assert!(
        !s.game
            .world
            .cmd
            .library
            .packs
            .iter()
            .any(|(p, _)| p == "file/magnetite_test")
    );
    // The potion mix brews in a brewing stand, ahead of the vanilla recipes.
    let emerald = magnetite_inventory::stack::make("minecraft:emerald", 1);
    let mut stand = magnetite_inventory::furnace::Brewing {
        items: vec![
            water(),
            water(),
            magnetite_protocol::types::ItemStack::empty(),
            emerald.clone(),
            magnetite_inventory::stack::make("minecraft:blaze_powder", 1),
        ],
        ..Default::default()
    };
    stand.tick();
    stand.brew_time = 1;
    assert!(stand.tick().finished, "the stand brews the plugin mix");
    assert!(magnetite_inventory::stack::is(
        &stand.items[0],
        "minecraft:diamond"
    ));
    assert!(magnetite_inventory::recipes().accepts_reagent(&emerald));
    let lines = run(&mut s, id, "mt serverapi reset", "sapi reset true");
    assert!(
        lines.iter().any(|l| l == "sapi reset true"),
        "missing reset in {lines:#?}"
    );
    assert!(
        magnetite_inventory::recipes()
            .brew(&water(), &emerald)
            .is_none()
    );
    drop(alive);
}
