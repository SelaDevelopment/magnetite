// In process checks of plugin world unloading and data pack biomes.

use super::*;
use crate::game::test_server::TestServer;
use crate::host_ops::{NOT_NOW, op};
use crate::world_access;
use magnetite_command::datapack::Pack;
use magnetite_jvm::wire::WireWriter;
use magnetite_world::ChunkPos;
use magnetite_worldgen::biome::{BiomeSource, BiomeTable};

fn creator(key: &str) -> Creator {
    Creator {
        key: key.into(),
        name: key.replace(':', "_"),
        env: Env::Normal,
        seed: 7,
        kind: "flat".into(),
        settings: String::new(),
        structures: false,
        hardcore: false,
        plugin: 0,
    }
}

// Cows in the loaded chunk at the origin of the active world.
fn cows(g: &mut crate::game::Game) -> usize {
    g.ensure_chunk(ChunkPos::new(0, 0));
    let ids = match g.chunks.get_mut(&ChunkPos::new(0, 0)) {
        Some(c) => c.inner_mut().entities.clone(),
        None => return 0,
    };
    ids.iter()
        .filter(|&&id| {
            g.entities
                .get(id)
                .is_some_and(|e| e.kind.name == "minecraft:cow")
        })
        .count()
}

#[test]
fn unloading_without_save_drops_what_changed_since_the_last_save() {
    let mut s = TestServer::new("worlds-unload");
    let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap();
    let air = magnetite_data::blocks::default_state("minecraft:air").unwrap();
    let c = creator("worlds_test:unload");
    let (a, b) = ([2, -50, 2], [4, -50, 4]);
    let id = s.game.plugin_create_world(&c).expect("created").id;
    s.game.with_dim(id, |g| {
        g.ensure_chunk(ChunkPos::new(0, 0));
        g.apply_bulk_blocks(&[(a, stone)]);
        g.summon("minecraft:cow", [5.5, -60.0, 5.5]).expect("cow");
    });
    s.game.plugin_unload_world(id, true).expect("unloads");
    assert!(!s.game.loaded_dims().contains(&id));
    let id = s.game.plugin_create_world(&c).expect("loads again").id;
    let (kept, n) = s
        .game
        .with_dim(id, |g| {
            let n = cows(g);
            let kept = g.bs(a);
            g.apply_bulk_blocks(&[(b, stone)]);
            g.summon("minecraft:cow", [6.5, -60.0, 6.5]).expect("cow");
            (kept, n)
        })
        .unwrap();
    assert_eq!(kept, stone, "a saving unload keeps blocks");
    assert_eq!(n, 1, "a saving unload keeps entities");
    s.game.plugin_unload_world(id, false).expect("unloads");
    assert!(!s.game.loaded_dims().contains(&id));
    let id = s.game.plugin_create_world(&c).expect("loads again").id;
    let (first, second, n) = s
        .game
        .with_dim(id, |g| {
            let n = cows(g);
            (g.bs(a), g.bs(b), n)
        })
        .unwrap();
    assert_eq!(first, stone, "what was saved before stays");
    assert_eq!(second, air, "an unload without save drops new blocks");
    assert_eq!(n, 1, "an unload without save drops new entities");
    s.game.plugin_unload_world(id, true).expect("unloads");
    let border = s.game.world.cmd.border_of(&c.key);
    assert!(border.is_none(), "later saves leave the world alone");
}

#[test]
fn the_generator_of_an_unloaded_world_goes_away() {
    let mut s = TestServer::new("worlds-generators");
    let mut c = creator("worlds_test:generators");
    c.kind = "normal".into();
    let mut last = None;
    for round in 0..3 {
        let id = s.game.plugin_create_world(&c).expect("created").id;
        let made = s.game.with_dim(id, |g| {
            g.ensure_chunk(ChunkPos::new(0, 0));
            std::sync::Arc::downgrade(g.chunkgen.as_ref().expect("a generator").generator())
        });
        let made = made.expect("loaded");
        s.game.plugin_unload_world(id, round != 1).expect("unloads");
        let start = std::time::Instant::now();
        while made.strong_count() > 0 {
            assert!(start.elapsed().as_secs() < 60, "round {round} keeps it");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        last = Some(made);
    }
    assert!(last.is_some_and(|w| w.upgrade().is_none()));
}

// A data pack biome that uses vanilla features and carvers.
fn glade_json() -> Value {
    json!({
        "temperature": 0.1,
        "downfall": 0.6,
        "has_precipitation": true,
        "temperature_modifier": "frozen",
        "effects": {"water_color": "#3f76e4", "grass_color": 1234567},
        "attributes": {
            "minecraft:visual/sky_color": "#123456",
            "minecraft:gameplay/can_start_raid": false,
            "minecraft:gameplay/increased_fire_burnout": true,
            "minecraft:gameplay/natural_mob_spawns": {
                "spawns_by_category": {
                    "creature": [{"type": "minecraft:cow", "count": 4, "weight": 8}]
                }
            }
        },
        "carvers": ["minecraft:cave", "minecraft:canyon"],
        "features": [[], [], [], [], [], [], ["minecraft:ore_dirt"], [], [], ["minecraft:trees_plains"]]
    })
}

fn pack(files: &[(&str, Value)]) -> Pack {
    Pack {
        id: "file/test".into(),
        description: String::new(),
        files: files
            .iter()
            .map(|(p, v)| ((*p).to_owned(), serde_json::to_vec(v).unwrap()))
            .collect(),
        ..Pack::default()
    }
}

// The id of the test biome.
fn glade() -> u32 {
    register_biomes([("worlds_test:glade".to_owned(), glade_json())].into());
    magnetite_data::biomes::id_of("worlds_test:glade").unwrap()
}

#[test]
fn data_pack_biomes_load_after_the_vanilla_ones() {
    let mut broken = glade_json();
    broken["features"] = json!([["worlds_test:missing_feature"]]);
    let mut world_only = glade_json();
    world_only["attributes"] = json!({"minecraft:gameplay/fast_lava": true});
    let packs = [pack(&[
        ("worlds_test/worldgen/biome/glade.json", glade_json()),
        ("worlds_test/worldgen/biome/broken.json", broken),
        ("worlds_test/worldgen/biome/lava.json", world_only),
        (
            "minecraft/tags/worldgen/biome/is_overworld.json",
            json!({"values": ["worlds_test:glade"]}),
        ),
        (
            "minecraft/tags/worldgen/biome/is_nether.json",
            json!({"replace": true, "values": ["worlds_test:glade"]}),
        ),
    ])];
    let read = read_packs(&packs);
    assert_eq!(
        read.biomes.keys().collect::<Vec<_>>(),
        ["worlds_test:glade"],
        "biomes that fail the checks are left out"
    );
    assert!(
        read.overlay
            .contains_key("worldgen/biome/worlds_test:glade.json")
    );
    assert!(
        !read
            .overlay
            .contains_key("worldgen/biome/worlds_test:broken.json")
    );
    let tag = |k: &str| -> Vec<String> {
        let v: Value = serde_json::from_slice(&read.overlay[k]).unwrap();
        v["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_owned())
            .collect()
    };
    let overworld = tag("tags/worldgen/biome/is_overworld.json");
    assert!(overworld.contains(&"minecraft:plains".to_owned()) || overworld.len() > 2);
    assert_eq!(overworld.last().unwrap(), "worlds_test:glade");
    assert_eq!(
        tag("tags/worldgen/biome/is_nether.json"),
        ["worlds_test:glade"]
    );
    let id = glade();
    assert!(id as usize >= magnetite_data::biomes::vanilla_count());
    assert_eq!(
        magnetite_data::biomes::name_of(id),
        Some("worlds_test:glade")
    );
    // Clients get climate, effects and the syncable attributes only.
    let nbt = magnetite_data::biomes::custom(id).unwrap().nbt.clone();
    let tag = magnetite_nbt::read_network(&mut nbt.as_slice())
        .unwrap()
        .unwrap();
    let c = tag.as_compound().unwrap();
    assert_eq!(
        c.get("has_precipitation"),
        Some(&magnetite_nbt::Tag::Byte(1))
    );
    assert!(c.get("effects").is_some() && c.get("downfall").is_some());
    let attrs = c.get("attributes").and_then(|a| a.as_compound()).unwrap();
    assert!(attrs.contains_key("minecraft:visual/sky_color"));
    assert!(!attrs.contains_key("minecraft:gameplay/can_start_raid"));
    assert!(!attrs.contains_key("minecraft:gameplay/natural_mob_spawns"));
}

#[test]
fn data_pack_biomes_bring_their_climate_carvers_features_and_attributes() {
    let id = glade();
    let info = BiomeTable::get().info(id);
    assert_eq!(info.name, "worlds_test:glade");
    assert!(info.frozen && (info.temperature - 0.1).abs() < 1.0e-6);
    assert!(info.has_precipitation);
    assert!(info.temperature_at(0, 64, 0, 63) <= 0.2);
    assert_eq!(info.carvers, ["minecraft:cave", "minecraft:canyon"]);
    assert!(!info.flag("minecraft:gameplay/can_start_raid", true));
    assert!(info.flag("minecraft:gameplay/increased_fire_burnout", false));
    let order = magnetite_worldgen::feature::FeatureOrder::build(&[id]).unwrap();
    assert!(order.steps[6].index.contains_key("ore_dirt"));
    assert!(order.steps[9].index.contains_key("trees_plains"));
    // Every vanilla biome keeps its fire burnout flag from the attribute.
    let burnout = [
        "bamboo_jungle",
        "frozen_peaks",
        "jagged_peaks",
        "jungle",
        "mangrove_swamp",
        "mushroom_fields",
        "snowy_slopes",
        "swamp",
    ];
    for v in 0..magnetite_data::biomes::vanilla_count() as u32 {
        let b = BiomeTable::get().info(v);
        let short = b.name.strip_prefix("minecraft:").unwrap();
        assert_eq!(
            b.flag("minecraft:gameplay/increased_fire_burnout", false),
            burnout.contains(&short),
            "{short}"
        );
        assert!(b.flag("minecraft:gameplay/can_start_raid", true), "{short}");
    }
}

#[test]
fn biome_sources_take_data_pack_biomes() {
    let id = glade();
    let fixed = BiomeSource::from_json(&json!({"type": "fixed", "biome": "worlds_test:glade"}));
    assert_eq!(fixed.unwrap().possible_biome_ids(), [id]);
    let checker = BiomeSource::from_json(&json!({
        "type": "minecraft:checkerboard",
        "biomes": ["worlds_test:glade", "minecraft:plains"],
        "scale": 0
    }))
    .unwrap();
    let plains = magnetite_world::biome_id("minecraft:plains");
    assert_eq!(checker.possible_biome_ids(), [id, plains]);
    let span = json!([-1.0, 1.0]);
    let point = json!({
        "temperature": span, "humidity": span, "continentalness": span,
        "erosion": span, "depth": span, "weirdness": span, "offset": 0.0
    });
    let noise = BiomeSource::from_json(&json!({
        "type": "minecraft:multi_noise",
        "biomes": [{"biome": "worlds_test:glade", "parameters": point}]
    }))
    .unwrap();
    assert_eq!(noise.possible_biome_ids(), [id]);
    let missing = BiomeSource::from_json(&json!({"type": "fixed", "biome": "worlds_test:nope"}));
    assert!(missing.is_err());
}

#[test]
fn data_pack_biomes_generate_save_fill_and_locate() {
    let id = glade();
    let mut s = TestServer::new("worlds-biomes");
    // A flat world of the biome generates with it.
    let mut c = creator("worlds_test:glade_flat");
    c.settings = json!({
        "biome": "worlds_test:glade",
        "layers": [{"block": "minecraft:stone", "height": 3}]
    })
    .to_string();
    let flat = s.game.plugin_create_world(&c).expect("created").id;
    let here = s
        .game
        .with_dim(flat, |g| {
            g.ensure_chunk(ChunkPos::new(0, 0));
            g.cmd_biome_at([1, -60, 1])
        })
        .unwrap();
    assert_eq!(here.as_deref(), Some("worlds_test:glade"));
    s.game.plugin_unload_world(flat, false).expect("unloads");
    // Cells filled with it are saved by key and read back.
    let c = creator("worlds_test:filled");
    let world = s.game.plugin_create_world(&c).expect("created").id;
    let n = s
        .game
        .with_dim(world, |g| {
            g.ensure_chunk(ChunkPos::new(0, 0));
            g.cmd_fill_biome([0, -64, 0], [7, -57, 7], "worlds_test:glade", None)
        })
        .unwrap()
        .expect("filled");
    assert!(n > 0);
    s.game.plugin_unload_world(world, true).expect("unloads");
    let world = s.game.plugin_create_world(&c).expect("loads again").id;
    let (filled, other) = s
        .game
        .with_dim(world, |g| {
            g.ensure_chunk(ChunkPos::new(0, 0));
            (g.cmd_biome_at([5, -60, 5]), g.cmd_biome_at([12, -60, 12]))
        })
        .unwrap();
    assert_eq!(filled.as_deref(), Some("worlds_test:glade"));
    assert_eq!(other.as_deref(), Some("minecraft:plains"));
    let filtered = s
        .game
        .with_dim(world, |g| {
            g.cmd_fill_biome(
                [0, -64, 0],
                [3, -61, 3],
                "minecraft:plains",
                Some("worlds_test:glade"),
            )
        })
        .unwrap()
        .expect("filled");
    assert!(filtered > 0 && filtered < n);
    s.game.plugin_unload_world(world, false).expect("unloads");
    // A data pack dimension with a checkerboard source finds the biome.
    let key = "worlds_test:checker";
    let dim = dims::register(key, "minecraft:overworld").unwrap();
    let mut def = s.game.worlds.get(dims::OVERWORLD).unwrap().clone();
    def.id = dim;
    def.key = key.into();
    def.name = "checker".into();
    def.source = Source::Pack;
    def.generator = Gen::noise(
        "overworld",
        json!({
            "type": "minecraft:checkerboard",
            "biomes": ["minecraft:plains", "worlds_test:glade"],
            "scale": 1
        }),
    );
    s.game.worlds.insert(def);
    let found = s
        .game
        .with_dim(dim, |g| {
            g.cmd_locate("biome", "worlds_test:glade", [0, 64, 0])
        })
        .unwrap();
    let (pos, name) = found.expect("located");
    assert_eq!(name, "worlds_test:glade");
    assert!(pos[0].abs() <= 64 && pos[2].abs() <= 64);
    assert!(magnetite_data::biomes::name_of(id).is_some());
}

fn heavy_json() -> Value {
    json!({
        "description": {"text": "Heavy"},
        "supported_items": "#minecraft:enchantable/sword",
        "weight": 2,
        "max_level": 3,
        "min_cost": {"base": 1, "per_level_above_first": 10},
        "max_cost": {"base": 21, "per_level_above_first": 10},
        "anvil_cost": 4,
        "slots": ["mainhand"],
        "effects": {
            "minecraft:damage": [{
                "effect": {
                    "type": "minecraft:add",
                    "value": {"type": "minecraft:linear", "base": 2.0, "per_level_above_first": 1.5}
                }
            }]
        }
    })
}

#[test]
fn data_pack_enchantments_join_the_registry_and_work() {
    let mut broken = heavy_json();
    broken.as_object_mut().unwrap().remove("slots");
    let packs = [pack(&[
        ("worlds_test/enchantment/heavy.json", heavy_json()),
        ("worlds_test/enchantment/broken.json", broken),
        (
            "minecraft/tags/enchantment/in_enchanting_table.json",
            json!({"values": ["worlds_test:heavy"]}),
        ),
    ])];
    let read = read_packs(&packs);
    assert_eq!(
        read.enchantments.keys().collect::<Vec<_>>(),
        ["worlds_test:heavy"],
        "enchantments without their fields are left out"
    );
    assert!(
        read.overlay
            .contains_key("enchantment/worlds_test:heavy.json")
    );
    assert!(
        !read
            .overlay
            .contains_key("enchantment/worlds_test:broken.json")
    );
    assert!(
        read.overlay
            .contains_key("tags/enchantment/in_enchanting_table.json")
    );
    let vanilla = magnetite_data::network::registries()
        .iter()
        .find(|r| r.registry == "minecraft:enchantment")
        .unwrap()
        .entries
        .len();
    register_enchantments(read.enchantments);
    let reg = magnetite_data::network::registry("minecraft:enchantment").unwrap();
    let id = reg.id_of("worlds_test:heavy").unwrap();
    assert!(id as usize >= vanilla, "after the vanilla ones");
    assert_eq!(
        reg.id_of("minecraft:sharpness"),
        Some(
            magnetite_data::network::registries()
                .iter()
                .find(|r| r.registry == "minecraft:enchantment")
                .unwrap()
                .id_of("minecraft:sharpness")
                .unwrap()
        )
    );
    // Clients get its full definition in the registry sync.
    let entry = &reg.entries[id as usize];
    assert!(!entry.known_pack_core);
    let nbt = entry.nbt_bytes().unwrap();
    let tag = magnetite_nbt::read_network(&mut nbt.as_slice())
        .unwrap()
        .unwrap();
    let c = tag.as_compound().unwrap();
    assert!(c.contains_key("effects") && c.contains_key("max_level"));
    // A stack with it carries the new id and its damage effect applies.
    let sword =
        magnetite_entity::enchant_fx::enchanted_stack("iron_sword", &[("worlds_test:heavy", 2)]);
    assert_eq!(
        magnetite_entity::item_info::enchantments(&sword),
        vec![("worlds_test:heavy".to_owned(), 2)]
    );
    let mut rng = magnetite_entity::Rng::new(1);
    let ctx = magnetite_entity::enchant_fx::EnchantContext::default();
    let dmg = magnetite_entity::enchant_fx::modify_value("damage", &sword, ctx, 5.0, &mut rng);
    assert_eq!(dmg, 5.0 + 2.0 + 1.5);
}

#[test]
fn a_world_in_use_does_not_unload() {
    let mut s = TestServer::new("worlds-in-use");
    let id = s
        .game
        .plugin_create_world(&creator("worlds_test:used"))
        .expect("created")
        .id;
    let world = i32::from(id);
    let host = s.game.host.clone();
    let unload = |how: i32| {
        let mut input = WireWriter::new();
        input.int(how);
        host.host_call(op::WORLD_UNLOAD, world, &input.finish())
    };
    s.game.with_dim(id, |g| {
        g.ensure_chunk(ChunkPos::new(0, 0));
        let refused = world_access::lend(g, || (unload(2), unload(1)));
        assert_eq!(refused, (Err(NOT_NOW), Err(NOT_NOW)));
        // Another world is no way around it.
        let refused = world_access::lend(g, || {
            world_access::game_mut(|g| {
                g.with_dim(dims::OVERWORLD, |g| world_access::lend(g, || unload(1)))
            })
        });
        assert_eq!(refused, Some(Some(Err(NOT_NOW))));
        // A later event on the way is no way around it.
        let refused = world_access::lend(g, || {
            world_access::game_mut(|g| world_access::plugin_code(g, || unload(1)))
        });
        assert_eq!(refused, Some(Err(NOT_NOW)));
    });
    assert!(s.game.loaded_dims().contains(&id));
    assert!(world_access::plugin_code(&s.game, || unload(2)).is_ok());
    assert!(s.game.worlds.contains(id), "a question changes nothing");
    assert!(world_access::plugin_code(&s.game, || unload(1)).is_ok());
    assert!(!s.game.worlds.contains(id));
}

#[test]
fn a_failed_call_leaves_the_game_in_its_world_and_a_crash_saves() {
    let mut s = TestServer::new("worlds-crash");
    let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap();
    let c = creator("worlds_test:crash");
    let id = s.game.plugin_create_world(&c).expect("created").id;
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world_access::plugin_code(&s.game, || {
            world_access::game_mut(|g| {
                g.with_dim(id, |g| {
                    g.ensure_chunk(ChunkPos::new(0, 0));
                    g.apply_bulk_blocks(&[([2, -50, 2], stone)]);
                    panic!("a panic of the test");
                })
            });
        })
    }));
    assert!(failed.is_err());
    assert_eq!(s.game.dims.active, dims::OVERWORLD);
    // A tick that fails in the middle of a world.
    assert!(s.game.enter(id));
    s.game.stats.lock().loops = 1;
    s.game.end_after_crash();
    let folder = s.game.config.server_dir.clone();
    let region = files_below(&folder)
        .into_iter()
        .filter(|p| p.ends_with("region/r.0.0.mca") && p.to_string_lossy().contains("crash"))
        .count();
    assert_eq!(region, 1, "the changed world is saved");
}

fn files_below(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_below(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn a_function_of_many_lines_that_calls_itself_ends() {
    let mut s = TestServer::new("worlds-loop");
    let pack = s.game.config.server_dir.join("world/datapacks/loop");
    std::fs::create_dir_all(pack.join("data/demo/function")).unwrap();
    std::fs::write(
        pack.join("pack.mcmeta"),
        json!({"pack": {"description": "", "min_format": 82, "max_format": 9999}}).to_string(),
    )
    .unwrap();
    let mut text = "function demo:loop\n".to_owned();
    text.push_str(&"scoreboard players add n runs 1\n".repeat(20_000));
    std::fs::write(pack.join("data/demo/function/loop.mcfunction"), text).unwrap();
    s.game.run_command(None, "reload");
    s.game.run_command(None, "datapack enable \"file/loop\"");
    s.game
        .run_command(None, "scoreboard objectives add runs dummy");
    s.game.run_command(None, "scoreboard players set n runs 7");
    s.game.run_command(None, "function demo:loop");
    let (runs, _) = s.game.run_console_capture("scoreboard players get n runs");
    assert_eq!(runs, 7, "the calls use the sequence limit up");
}

#[test]
fn a_tower_as_high_as_data_may_nest_joins() {
    let tick = std::thread::Builder::new().stack_size(crate::TICK_STACK);
    assert!(tick.spawn(tower).unwrap().join().is_ok());
}

fn tower() {
    let mut s = TestServer::new("worlds-tower");
    s.game.run_command(None, "forceload add 0 0");
    let mut tower = "{id:\"minecraft:pig\"}".to_owned();
    for _ in 0..240 {
        tower = format!("{{id:\"minecraft:pig\",Passengers:[{tower}]}}");
    }
    let (n, said) = s
        .game
        .run_console_capture(&format!("summon minecraft:pig 1 -50 1 {tower}"));
    assert_eq!(n, 1, "{said}");
    let (pigs, _) = s
        .game
        .run_console_capture("execute if entity @e[type=minecraft:pig]");
    assert_eq!(pigs, 241);
    s.game.save_on_stop();
}
