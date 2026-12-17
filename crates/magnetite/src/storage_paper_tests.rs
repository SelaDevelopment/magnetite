// Worlds that Paper or older builds saved.

use super::*;
use crate::worlds::{Gen, Worlds};

fn temp(name: &str) -> (PathBuf, crate::Config) {
    let dir = std::env::temp_dir().join(format!("magnetite-moved-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = crate::Config {
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Default::default()
    };
    (dir, config)
}

fn put(path: &Path, data: &Compound) {
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    std::fs::write(path, encode_file(&wrap_data(data))).expect("file");
}

fn data_of(path: &Path) -> Compound {
    saved_data(path).unwrap_or_else(|| panic!("{} holds data", path.display()))
}

fn rules(value: i32) -> Compound {
    compound(vec![("minecraft:some_future_rule", Tag::Int(value))])
}

fn settings(seed: i64, structures: bool) -> Compound {
    compound(vec![
        ("seed", Tag::Long(seed)),
        ("generate_structures", Tag::from(structures)),
        ("dimensions", Tag::Compound(default_dimensions(true))),
    ])
}

fn id_tag(id: uuid::Uuid) -> Compound {
    compound(vec![("uuid", uuid_tag(&id))])
}

// A world the way Paper leaves it with stale copies in the main data folder.
fn paper_world(config: &crate::Config) -> PathBuf {
    let mut store = WorldStore::open(config);
    store.save_level(&WorldState {
        seed: 1,
        game_time: 5,
        ..Default::default()
    });
    store.close();
    let root = config.server_dir.join(&config.level_name);
    let mut level = read_file(&root.join("level.dat")).expect("level");
    if let Some(Tag::Compound(data)) = level.get_mut("Data") {
        data.insert("ServerBrands".into(), Tag::List(vec![text("Paper")]));
    }
    std::fs::write(root.join("level.dat"), encode_file(&level)).expect("level");
    let own = root.join(OWN_DATA);
    put(
        &own.join("minecraft/world_gen_settings.dat"),
        &settings(4242, false),
    );
    put(&own.join("minecraft/game_rules.dat"), &rules(9));
    put(&root.join("data/minecraft/game_rules.dat"), &rules(1));
    root
}

#[test]
fn a_paper_world_keeps_its_seed_rules_and_generator() {
    let (dir, config) = temp("paper");
    let root = paper_world(&config);
    let mut store = WorldStore::open(&config);
    let mut w = WorldState::default();
    store.apply(&mut w);
    assert_eq!(w.seed, 4242);
    assert_eq!(
        store.game_rules.get("minecraft:some_future_rule"),
        Some(&Tag::Int(9))
    );
    let plan = store
        .plan("minecraft:overworld")
        .expect("a saved generator");
    assert!(matches!(plan.generator, Gen::Flat(_)));
    assert_eq!((plan.seed, plan.structures), (4242, false));

    w.game_time = 777;
    store.save_level(&w);
    store.close();
    let own = root.join(OWN_DATA);
    let back = data_of(&own.join("minecraft/world_gen_settings.dat"));
    assert_eq!(back.get("seed"), Some(&Tag::Long(4242)));
    let overrides = data_of(&own.join("paper/level_overrides.dat"));
    assert_eq!(overrides.get("game_time"), Some(&Tag::Long(777)));
    let main = data_of(&root.join("data/minecraft/game_rules.dat"));
    assert_eq!(main.get("minecraft:some_future_rule"), Some(&Tag::Int(9)));

    // Saved by Magnetite the main data folder comes first.
    put(&own.join("minecraft/game_rules.dat"), &rules(3));
    let mut again = WorldStore::open(&config);
    assert_eq!(again.saved_seed(), Some(4242));
    assert_eq!(
        again.game_rules.get("minecraft:some_future_rule"),
        Some(&Tag::Int(9))
    );
    again.close();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn older_builds_take_the_generator_from_the_settings() {
    let (dir, config) = temp("older");
    let mut store = WorldStore::open(&config);
    store.save_level(&WorldState::default());
    store.close();
    let mut store = WorldStore::open(&config);
    assert!(store.plan("minecraft:overworld").is_none());

    let mut worlds = Worlds::default();
    for d in crate::worlds::vanilla(&config, 6, false, |_| None) {
        worlds.insert(d);
    }
    store.set_generators(&worlds);
    store.save_level(&WorldState::default());
    store.world_files().keep("minecraft:overworld", "world");
    store.close();
    let mut again = WorldStore::open(&config);
    let plan = again.plan("minecraft:overworld").expect("a kept generator");
    assert!(matches!(plan.generator, Gen::Flat(_)));
    again.close();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_world_keeps_its_unique_id() {
    let (dir, config) = temp("ids");
    let mut store = WorldStore::open(&config);
    let files = store.world_files();
    let root = config.server_dir.join(&config.level_name);
    let named = magnetite_net::name_uuid(b"magnetite:world_nether");
    let nether = "minecraft:the_nether";
    let paper = root.join("dimensions/minecraft/the_nether/data/paper");

    // Older builds wrote an id they never used.
    put(
        &paper.join("metadata.dat"),
        &id_tag(uuid::Uuid::from_u128(1)),
    );
    assert_eq!(files.uuid(nether, "world_nether"), named);
    files.keep(nether, "world_nether");
    files.flush();
    assert_eq!(data_of(&paper.join("metadata.dat")), id_tag(named));
    assert!(paper.join("persistent_data_container.dat").exists());

    let moved = uuid::Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
    put(&paper.join("metadata.dat"), &id_tag(moved));
    assert_eq!(files.uuid(nether, "world_nether"), moved);

    let main = "minecraft:overworld";
    let spigot = uuid::Uuid::from_u128(0xfeed_0000_0000_0000_0000_0000_0000_beef);
    std::fs::write(root.join("uid.dat"), spigot.as_bytes()).expect("uid");
    assert_eq!(files.uuid(main, "world"), spigot);
    files.keep(main, "world");
    files.flush();
    std::fs::remove_file(root.join("uid.dat")).expect("uid");
    assert_eq!(files.uuid(main, "world"), spigot);

    let values = compound(vec![("shop:kept", Tag::Int(7))]);
    files.set_values(main, "world", values.clone());
    assert_eq!(files.values(main), Some(values));
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_nether_keeps_the_spawn_paper_saved() {
    let (dir, config) = temp("spawn");
    let root = config.server_dir.join(&config.level_name);
    let files = FileWriter::new();
    let nether = crate::worlds::vanilla(&config, 1, false, |_| None)
        .into_iter()
        .nth(1)
        .expect("the nether");
    let path = root.join("dimensions/minecraft/the_nether/data/paper/level_overrides.dat");
    let spawn = compound(vec![
        ("pos", Tag::IntArray(vec![22, 33, 0])),
        ("yaw", Tag::Float(0.0)),
        ("pitch", Tag::Float(0.0)),
    ]);
    put(
        &path,
        &compound(vec![
            ("spawn", Tag::Compound(spawn)),
            ("initialized", Tag::from(true)),
            ("game_type", Tag::Int(2)),
        ]),
    );
    crate::worlds::save_world_data(&root, &files, &nether, 50, ("hard", false), ("easy", false));
    files.flush();
    let saved = crate::worlds::saved_spawn(&root, &files, &nether.key);
    assert_eq!(saved, Some(([22, 33, 0], 0.0)));
    assert_eq!(data_of(&path).get("game_type"), Some(&Tag::Int(2)));

    // A spawn nobody found yet is left for Paper to find.
    std::fs::remove_file(&path).expect("file");
    crate::worlds::save_world_data(&root, &files, &nether, 50, ("hard", false), ("easy", false));
    files.flush();
    assert_eq!(data_of(&path).get("initialized"), Some(&Tag::from(false)));
    assert!(data_of(&path).contains_key("spawn"));
    assert_eq!(crate::worlds::saved_spawn(&root, &files, &nether.key), None);
    files.close();
    let _ = std::fs::remove_dir_all(dir);
}
