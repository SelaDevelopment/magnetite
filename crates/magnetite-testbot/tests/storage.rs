// World saving, blocks, entities, players and inventories survive a restart.

use magnetite::Config;
use magnetite_anvil::{ChunkStorage, Compression, read_chunk};
use magnetite_data::blocks::default_state;
use magnetite_data::registries::ITEM;
use magnetite_nbt::Tag;
use magnetite_testbot::Bot;
use magnetite_world::ChunkPos;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn server(dir: &Path) -> magnetite::Handle {
    magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        plugins: false,
        server_dir: dir.to_owned(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .expect("server starts")
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn dimension(dir: &Path) -> PathBuf {
    dir.join("world/dimensions/minecraft/overworld")
}

async fn wait_chunks(bot: &mut Bot, n: usize) {
    let start = Instant::now();
    while bot.chunks.len() < n && start.elapsed() < Duration::from_secs(60) {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
    assert!(bot.chunks.len() >= n, "chunks {}", bot.chunks.len());
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else if e.file_name() != "session.lock" {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

async fn settle(bot: &mut Bot, secs: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) {
        bot.poll_for(Duration::from_millis(100)).await.unwrap();
    }
}

#[test]
fn blocks_entities_and_player_persist_across_restart() {
    let dir = magnetite_testbot::temp_server_dir("persist");
    let gold = default_state("minecraft:gold_block").unwrap();
    // First run edits the world and moves the player away from the spawn.
    let handle = server(&dir);
    let spot = rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Saver").await.unwrap();
        handle.command("op Saver");
        wait_chunks(&mut bot, 20).await;
        handle.command("setblock 3 -60 3 minecraft:gold_block");
        handle.command("setblock 4 -60 3 minecraft:chest");
        handle.command("summon minecraft:cow 5 -60 5");
        handle.command("tp Saver 40.5 -60 -20.5");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        bot.pos
    });
    assert!((spot[0] - 40.5).abs() < 1.0, "teleported to {spot:?}");
    handle.shutdown();

    // The folder now holds a vanilla layout world.
    let world = dir.join("world");
    assert!(world.join("level.dat").exists());
    assert!(world.join("session.lock").exists());
    for f in [
        "game_rules",
        "weather",
        "world_clocks",
        "world_gen_settings",
    ] {
        assert!(
            world.join(format!("data/minecraft/{f}.dat")).exists(),
            "{f}"
        );
    }
    assert_eq!(
        std::fs::read_dir(world.join("players/data"))
            .unwrap()
            .count(),
        1,
        "one player file"
    );
    let storage = ChunkStorage::open(&dimension(&dir), Compression::Zlib);
    let tag = storage
        .load_raw(ChunkPos::new(0, 0))
        .unwrap()
        .expect("spawn chunk saved");
    let chunk = read_chunk(&tag, ChunkPos::new(0, 0), 0).unwrap();
    assert_eq!(chunk.block(3, -60, 3), gold, "edited block saved");
    let cows = storage.load_entities(ChunkPos::new(0, 0)).unwrap();
    assert_eq!(cows.len(), 1, "cow saved");
    assert_eq!(cows[0].get("id"), Some(&Tag::from("minecraft:cow")));
    storage.close();

    // Second run on the same folder.
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Saver").await.unwrap();
        wait_chunks(&mut bot, 20).await;
        assert!(
            (bot.pos[0] - spot[0]).abs() < 0.5 && (bot.pos[2] - spot[2]).abs() < 0.5,
            "rejoined at {:?}, left at {spot:?}",
            bot.pos
        );
        // The cow is in a chunk the bot sees only after walking, so check from the server side.
        handle.command("op Saver");
        handle.command("tp Saver 4.5 -59 4.5");
        let start = Instant::now();
        while bot.entity_of_type("minecraft:cow").is_none()
            && start.elapsed() < Duration::from_secs(10)
        {
            bot.poll_for(Duration::from_millis(100)).await.unwrap();
        }
        assert!(
            bot.entity_of_type("minecraft:cow").is_some(),
            "cow loaded again"
        );
    });
    handle.shutdown();
    let storage = ChunkStorage::open(&dimension(&dir), Compression::Zlib);
    let tag = storage.load_raw(ChunkPos::new(0, 0)).unwrap().unwrap();
    let chunk = read_chunk(&tag, ChunkPos::new(0, 0), 0).unwrap();
    assert_eq!(
        chunk.block(3, -60, 3),
        gold,
        "block still there after a second save"
    );
    storage.close();
    if let Ok(keep) = std::env::var("MAGNETITE_KEEP_WORLD") {
        copy_dir(&dir.join("world"), Path::new(&keep));
    }
}

// A generated world is saved and reloaded, set MAGNETITE_KEEP_WORLD to keep it for the vanilla server.
#[test]
fn generated_world_saves_and_reloads() {
    let dir = magnetite_testbot::temp_server_dir("generated");
    let config = |dir: &Path| Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        workers: 4,
        plugins: false,
        level_seed: "12345".into(),
        server_dir: dir.to_owned(),
        ..Config::default()
    };
    let handle = magnetite::start(config(&dir)).expect("server starts");
    let spot = rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Walker").await.unwrap();
        wait_chunks(&mut bot, 49).await;
        bot.pos
    });
    handle.shutdown();
    let storage = ChunkStorage::open(&dimension(&dir), Compression::Zlib);
    let saved = storage.list_chunks();
    assert!(saved.len() >= 49, "{} chunks saved", saved.len());
    let mut full = 0;
    for p in &saved {
        let tag = storage.load_raw(*p).unwrap().unwrap();
        if magnetite_anvil::stage_of(&tag) == Some(magnetite_anvil::Stage::Full) {
            full += 1;
            assert!(
                tag.get("Heightmaps")
                    .and_then(Tag::as_compound)
                    .is_some_and(|h| h.len() == 4)
            );
            assert!(tag.get("structures").is_some());
        }
    }
    assert!(full >= 25, "{full} full chunks");
    storage.close();
    // The same seed folder reopens at the saved position without generating new terrain first.
    let handle = magnetite::start(config(&dir)).expect("server restarts");
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Walker").await.unwrap();
        wait_chunks(&mut bot, 49).await;
        assert!((bot.pos[0] - spot[0]).abs() < 1.0 && (bot.pos[2] - spot[2]).abs() < 1.0);
    });
    handle.shutdown();
    if let Ok(keep) = std::env::var("MAGNETITE_KEEP_GENERATED") {
        copy_dir(&dir.join("world"), Path::new(&keep));
    }
}

#[test]
fn saved_inventory_is_sent_after_rejoin() {
    let dir = magnetite_testbot::temp_server_dir("inventory-restart");
    let diamond = ITEM.id("minecraft:diamond").unwrap() as i32;
    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Keeper").await.unwrap();
        handle.command("give Keeper minecraft:diamond 5");
        settle(&mut bot, 2).await;
        let s = bot.inventory.get(&0).cloned().unwrap_or_default();
        assert_eq!((s.item, s.count), (diamond, 5), "given before the restart");
    });
    handle.shutdown();

    let handle = server(&dir);
    rt().block_on(async {
        let mut bot = Bot::connect(handle.addr, "Keeper").await.unwrap();
        settle(&mut bot, 3).await;
        // The first hotbar slot is menu slot 36 in the inventory window.
        let s = bot.slot(0, 36);
        assert_eq!(
            (s.item, s.count),
            (diamond, 5),
            "the client sees the saved stack after rejoining"
        );
    });
    handle.shutdown();
}
