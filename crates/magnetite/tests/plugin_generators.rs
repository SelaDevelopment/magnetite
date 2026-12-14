// Plugin generators, a biome provider and populators through the Java bridge. One JVM per process.

use magnetite::Config;
use magnetite_world::ChunkPos;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn java_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../java")
}

fn artifacts() -> Option<(PathBuf, PathBuf)> {
    let bundle = java_dir().join("magnetite-bridge/build/bundle");
    let plugin = std::fs::read_dir(java_dir().join("magnetite-testplugin/build/libs"))
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".jar")
                && !name.ends_with("-sources.jar")
                && !name.ends_with("-javadoc.jar")
        })?;
    bundle.is_dir().then_some((bundle, plugin))
}

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap()
}

// Reads a saved chunk of a world folder.
fn saved_chunk(world: &Path, pos: ChunkPos) -> magnetite_world::Chunk {
    let storage =
        magnetite_anvil::ChunkStorage::open(world, magnetite_anvil::Compression::default());
    let tag = storage
        .load_raw(pos)
        .unwrap()
        .unwrap_or_else(|| panic!("chunk {pos:?} saved in {}", world.display()));
    magnetite_anvil::read_chunk(&tag, pos, 0).unwrap()
}

#[test]
fn plugin_generators_make_and_save_chunks() {
    let Some((bundle, plugin)) = artifacts() else {
        magnetite_data::skip_test(
            "the bridge bundle or test plugin is missing, run cargo xtask java",
        );
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-generators-server");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    std::fs::copy(
        &plugin,
        dir.join("plugins").join(plugin.file_name().unwrap()),
    )
    .unwrap();
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        simulation_distance: 3,
        workers: 4,
        worldgen_threads: 2,
        libraries_dir: bundle.display().to_string(),
        plugins_dir: dir.join("plugins").display().to_string(),
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .unwrap();
    let result = dir.join("plugins/MagnetiteTest/genworlds.txt");
    handle.command("mt genworlds");
    let start = Instant::now();
    while !result.is_file() && start.elapsed() < Duration::from_secs(180) {
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(200));
    let text = std::fs::read_to_string(&result).unwrap_or_default();
    handle.shutdown();
    let lines: Vec<&str> = text.lines().collect();
    for want in [
        "created true",
        "generator true",
        "provider true",
        "populators 1",
        "flat spawn 0 -60 0",
        "flat bedrock BEDROCK",
        "flat grass GRASS_BLOCK",
        "flat above AIR",
        "flat glowstone GLOWSTONE",
        "flat far BEDROCK",
        "old gold GOLD_BLOCK",
        "old air AIR",
        // Populators added to a vanilla world, old and new style.
        "pop chest CHEST",
        "pop gold GOLD_BLOCK",
        "pop log OAK_LOG",
        "pop tree true",
        "pop consumer true true true",
        "pop consumer log GOLD_BLOCK",
        "pop predicate true",
        "pop predicate log AIR true",
        "pop tiles true",
        "pop guard ZOMBIE",
        "pop events true",
        "pop raids 0",
        // A plugin generator on a flat world gets the flat layers as its noise step.
        "flatbase bottom BEDROCK",
        "flatbase top GRASS_BLOCK",
        "flatbase air AIR",
        "predicate added true",
        "predicate back true",
        "smith copy false",
    ] {
        assert!(lines.contains(&want), "missing {want} in {lines:?}");
    }
    assert!(
        lines.iter().any(|l| l.starts_with("old spawn ")),
        "{lines:?}"
    );

    // The chunks saved like any chunk, with the plugin blocks and the provider biome.
    let flat = dir.join("world/dimensions/minecraft/pgenflat");
    assert!(flat.join("data/minecraft/world_gen_settings.dat").is_file());
    let c = saved_chunk(&flat, ChunkPos::new(0, 0));
    assert_eq!(c.block(3, -64, 3), state("minecraft:bedrock"));
    assert_eq!(c.block(9, -61, 2), state("minecraft:grass_block"));
    assert_eq!(c.block(8, -60, 8), state("minecraft:glowstone"));
    assert_eq!(c.block(8, 30, 8), 0, "no vanilla terrain");
    let desert = magnetite_world::biome_id("minecraft:desert");
    assert!(c.sections.iter().all(|s| s.biomes.get(0) == desert));
    let far = saved_chunk(&flat, ChunkPos::new(62, 62));
    assert_eq!(far.block(8, -64, 8), state("minecraft:bedrock"));
    let old = saved_chunk(
        &dir.join("world/dimensions/minecraft/pgenold"),
        ChunkPos::new(0, 0),
    );
    assert_eq!(old.block(0, 64, 0), state("minecraft:gold_block"));
    assert_eq!(old.block(5, 64, 5), 0);

    // The populated chunk saved its chest with the loot table, its guard and its desert column.
    let pop = dir.join("world/dimensions/minecraft/pgenpop");
    let at = ChunkPos::new(40, 40);
    let c = saved_chunk(&pop, at);
    let chest = c.block_entity(2, 150, 2).expect("the populator chest");
    assert_eq!(chest.kind, "minecraft:chest");
    assert_eq!(
        chest
            .data
            .get("LootTable")
            .and_then(magnetite_nbt::Tag::as_str),
        Some("minecraft:chests/simple_dungeon")
    );
    assert_eq!(c.block(1, 200, 1), state("minecraft:gold_block"));
    assert_eq!(c.block(12, 161, 12), state("minecraft:oak_log"));
    // The nest of the grown birch kept its bees beside what the populator stored on it.
    let nest = c
        .block_entities
        .values()
        .find(|b| b.kind == "minecraft:beehive")
        .expect("the nest of the birch");
    let Some(magnetite_nbt::Tag::List(bees)) = nest.data.get("bees") else {
        panic!("no bees in {:?}", nest.data);
    };
    assert!(!bees.is_empty());
    assert!(nest.data.get("PublicBukkitValues").is_some());
    // The updates wait for the chunk to tick, with the block and the fluid that were there.
    let base = [at.x * 16, at.z * 16];
    let sand = magnetite_data::registries::BLOCK.id("sand").unwrap();
    let waits = |list: &[magnetite_world::ScheduledTick], p: [i32; 3]| {
        let found = list.iter().find(|t| t.pos == p);
        found.map(|t| t.kind)
    };
    assert_eq!(
        waits(&c.block_ticks, [base[0] + 2, 155, base[1] + 6]),
        Some(sand)
    );
    assert!(waits(&c.fluid_ticks, [base[0] + 6, 155, base[1] + 2]).is_some());
    let desert = magnetite_world::biome_id("minecraft:desert");
    // Populator biomes are per block, so two blocks of one quart cell keep different biomes.
    assert_eq!(c.biome(4, 100, 4), desert);
    assert_eq!(
        c.biome(5, 100, 4),
        magnetite_world::biome_id("minecraft:mushroom_fields")
    );
    let storage =
        magnetite_anvil::ChunkStorage::open(&pop, magnetite_anvil::Compression::default());
    let guards: Vec<_> = storage
        .load_entities(at)
        .unwrap()
        .into_iter()
        .filter(|e| e.get("id").and_then(magnetite_nbt::Tag::as_str) == Some("minecraft:zombie"))
        .collect();
    assert_eq!(guards.len(), 1, "the guard saved with its chunk");
    assert!(guards[0].get("CustomName").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
