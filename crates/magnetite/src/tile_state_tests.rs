// Block states of every block entity type, changed by a plugin and read back from the world.

use super::hook_event_tests::{click, command, spot, ticks};
use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_data::block_data::block_entity;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::OpenScreen;
use magnetite_world::{BlockEntity, ChunkPos, local_key};
use std::path::PathBuf;

type Pos = [i32; 3];

fn tile(s: &TestServer, p: Pos) -> BlockEntity {
    let cell = &s.game.chunks[&ChunkPos::new(p[0] >> 4, p[2] >> 4)];
    // Safe because this runs on the tick thread outside the stages.
    let c = unsafe { cell.get() };
    let found = c.block_entities.get(&local_key(p[0], p[1], p[2]));
    found.expect("a block entity").clone()
}

fn text<'a>(c: &'a Compound, key: &str) -> Option<&'a str> {
    c.get(key).and_then(Tag::as_str)
}

fn int(c: &Compound, key: &str) -> Option<i64> {
    c.get(key).and_then(Tag::as_i64)
}

fn child<'a>(c: &'a Compound, key: &str) -> &'a Compound {
    match c.get(key) {
        Some(Tag::Compound(v)) => v,
        other => panic!("{key} is {other:?} in {c:?}"),
    }
}

fn entries<'a>(c: &'a Compound, key: &str) -> Vec<&'a Compound> {
    let Some(Tag::List(list)) = c.get(key) else {
        panic!("no list {key} in {c:?}");
    };
    let maps = list.iter().filter_map(|t| match t {
        Tag::Compound(v) => Some(v),
        _ => None,
    });
    maps.collect()
}

#[test]
fn every_block_entity_has_a_state_plugins_can_change() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "every_block_entity_has_a_state_plugins_can_change",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("tile state");
    let mut s = TestServer::with_config("tile-states", |c| {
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
    s.drain();

    // A new block entity type needs its Bukkit interface, the end portal has none in Paper either.
    let blocks = magnetite_data::blocks::BLOCKS.iter();
    let tiles = blocks
        .filter(|b| block_entity(b.default_state).is_some())
        .count();
    let shapes = command(&mut s, id, "mt states shapes", "states ");
    assert_eq!(
        shapes,
        format!("states {tiles} plain end_portal holes none")
    );

    let at = s.game.entities.get(id).expect("p0").pos;
    let base = [at.x as i32 - 10, 150, at.z as i32 - 20];
    let line = format!("mt states {}", spot(base));
    let report = command(&mut s, id, &line, "states ");
    let Some(done) = report.strip_prefix("states ok ") else {
        panic!("{}", report.replace(" | ", "\n"));
    };
    let spots: std::collections::HashMap<&str, Pos> = done
        .split(' ')
        .map(|e| {
            let (name, at) = e.split_once('=').unwrap();
            let v: Vec<i32> = at.split(',').map(|n| n.parse().unwrap()).collect();
            (name, [v[0], v[1], v[2]])
        })
        .collect();
    // Hives count their bees once a second.
    ticks(&mut s, 25);

    let banner = tile(&s, spots["red_banner"]).data;
    let layers = entries(&banner, "patterns");
    assert_eq!(layers.len(), 2);
    assert_eq!(text(layers[1], "pattern"), Some("minecraft:creeper"));
    assert_eq!(text(layers[1], "color"), Some("lime"));
    assert_eq!(text(&banner, "CustomName"), Some("Flag"));

    let jukebox = tile(&s, spots["jukebox"]).data;
    let disc = child(&jukebox, "RecordItem");
    assert_eq!(text(disc, "id"), Some("minecraft:music_disc_cat"));
    let playing = int(&jukebox, "ticks_since_song_started");
    assert!(playing.is_some_and(|t| t > 0), "{jukebox:?}");

    let lectern = tile(&s, spots["lectern"]).data;
    assert_eq!(
        text(child(&lectern, "Book"), "id"),
        Some("minecraft:written_book")
    );
    assert_eq!(int(&lectern, "Page"), Some(2));

    let command = tile(&s, spots["command_block"]).data;
    assert_eq!(text(&command, "Command"), Some("say hello"));
    assert_eq!(int(&command, "SuccessCount"), Some(3));

    let hive = tile(&s, spots["bee_nest"]).data;
    let bees = entries(&hive, "bees");
    assert_eq!(bees.len(), 1);
    let bee = child(bees[0], "entity_data");
    assert_eq!(text(bee, "id"), Some("minecraft:bee"));
    assert!(bee.get("Pos").is_none());
    assert!(int(bees[0], "ticks_in_hive").is_some_and(|t| t > 0));

    let campfire = tile(&s, spots["campfire"]).data;
    let items = entries(&campfire, "Items");
    assert_eq!(items.len(), 1);
    assert_eq!(text(items[0], "id"), Some("minecraft:beef"));
    assert_eq!(int(items[0], "Slot"), Some(1));
    let Some(Tag::IntArray(times)) = campfire.get("CookingTimes") else {
        panic!("no times in {campfire:?}");
    };
    assert_eq!(times[1], 20, "a stopped slot does not cook");

    let chest = tile(&s, spots["chest"]).data;
    assert_eq!(
        text(&chest, "LootTable"),
        Some("minecraft:chests/simple_dungeon")
    );
    assert_eq!(int(&chest, "LootTableSeed"), Some(1234));
    assert!(chest.get("Items").is_none());
    let lock = child(child(&chest, "lock"), "components");
    assert_eq!(text(lock, "minecraft:custom_name"), Some("Sesame"));
    let looted = entries(child(&chest, "Paper.LootableData"), "lootedPlayers");
    assert_eq!(looted.len(), 1);
    assert!(crate::containers::lid_held(
        "minecraft:overworld",
        spots["chest"]
    ));

    let vault = tile(&s, spots["vault"]).data;
    assert_eq!(
        text(child(&vault, "config"), "loot_table"),
        Some("minecraft:chests/simple_dungeon")
    );
    bridge.shutdown();
    drop(alive);
}

// Whether a click on a block opens a menu.
fn opens(s: &mut TestServer, id: i32, at: Pos) -> bool {
    s.drain();
    click(s, id, at);
    s.packets(0).iter().any(|p| {
        let mut r = p.as_slice();
        magnetite_protocol::read_varint(&mut r).is_ok_and(|id| id == OpenScreen::ID)
    })
}

#[test]
fn a_lock_keeps_players_out_without_the_item() {
    let mut s = TestServer::new("tile-lock");
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let id = *s.game.views.keys().next().expect("p0 joined");
    let player = s.game.entities.get_mut(id).expect("p0");
    let at = player.pos;
    player.player_mut().expect("a player").awaiting_teleport = None;
    let [x, y, z] = [at.x, at.y, at.z].map(|v| v.floor() as i32);
    let (open, shut) = ([x + 2, y, z], [x - 2, y, z]);
    s.game
        .run_command(None, &format!("setblock {} chest", spot(open)));
    let lock = r#"{lock:{items:"minecraft:stick"}}"#;
    s.game
        .run_command(None, &format!("setblock {} chest{lock}", spot(shut)));
    s.tick();
    assert!(opens(&mut s, id, open));
    assert!(!opens(&mut s, id, shut));
    s.game.run_command(None, "give @a stick");
    s.tick();
    assert!(opens(&mut s, id, shut), "the held stick is the key");
}
