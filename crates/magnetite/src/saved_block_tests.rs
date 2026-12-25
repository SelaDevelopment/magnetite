use crate::cmd_host::bounds_tests::{load_square, state};
use crate::game::test_server::TestServer;
use magnetite_entity::item_fn::json_to_nbt;
use magnetite_nbt::Tag;
use magnetite_world::{BlockEntity, ChunkPos};
use serde_json::{Value, json};

const EXTREMES: [Tag; 9] = [
    Tag::Double(f64::NAN),
    Tag::Double(f64::INFINITY),
    Tag::Float(-1.0e30),
    Tag::Double(1.0e300),
    Tag::Int(i32::MAX),
    Tag::Int(i32::MIN),
    Tag::Int(-1),
    Tag::Long(i64::MAX),
    Tag::Long(i64::MIN),
];

fn stack(name: &str, slot: i32) -> Value {
    json!({"id": name, "count": 1, "Slot": slot})
}

// Blocks with the data they save.
fn samples() -> Vec<(&'static str, &'static str, Value)> {
    let raw = stack("minecraft:raw_iron", 0);
    let coal = stack("minecraft:coal", 1);
    let burning = json!({"Items": [raw, coal], "lit_time_remaining": 2, "lit_total_time": 200,
        "cooking_time_spent": 3, "cooking_total_time": 200, "speed_multiplier": 1.0,
        "RecipesUsed": {"minecraft:iron_ingot_from_smelting_raw_iron": 3}});
    let cold = json!({"Items": [raw], "lit_time_remaining": 0, "cooking_time_spent": 9,
        "cooking_total_time": 200});
    let cow = json!({"entity": {"id": "minecraft:cow"}});
    vec![
        ("furnace", "furnace", burning),
        ("smoker", "smoker", cold),
        (
            "brewing_stand",
            "brewing_stand",
            json!({"BrewTime": 9, "Fuel": 3,
            "Items": [stack("minecraft:potion", 0), stack("minecraft:nether_wart", 3)]}),
        ),
        (
            "campfire",
            "campfire",
            json!({"Items": [stack("minecraft:beef", 0)],
            "CookingTimes": [5, 0, 0, 0], "CookingTotalTimes": [600, 0, 0, 0]}),
        ),
        (
            "hopper",
            "hopper",
            json!({"TransferCooldown": 3, "Items": [raw]}),
        ),
        ("chest", "chest", json!({"Items": [raw]})),
        (
            "beehive",
            "beehive",
            json!({"flower_pos": [1, 2, 3], "bees": [{"ticks_in_hive": 5,
            "min_ticks_in_hive": 600, "entity_data": {"id": "minecraft:bee", "Age": 3,
            "InLove": 2}}]}),
        ),
        (
            "vault",
            "vault",
            json!({"config": {"activation_range": 4.0, "deactivation_range": 4.5},
            "server_data": {"state_updating_resumes_at": 1, "total_ejections_needed": 1}}),
        ),
        (
            "trial_spawner",
            "trial_spawner",
            json!({"required_player_range": 14,
            "target_cooldown_length": 40, "total_mobs_spawned": 1, "next_mob_spawns_at": 1,
            "cooldown_ends_at": 1, "spawn_data": cow, "normal_config": {"spawn_range": 4,
            "total_mobs": 6.0, "simultaneous_mobs": 2.0, "total_mobs_added_per_player": 2.0,
            "simultaneous_mobs_added_per_player": 1.0, "ticks_between_spawn": 40,
            "spawn_potentials": [{"data": cow, "weight": 1}]}}),
        ),
        (
            "spawner",
            "mob_spawner",
            json!({"Delay": 1, "MinSpawnDelay": 200, "MaxSpawnDelay": 800,
            "SpawnCount": 1, "MaxNearbyEntities": 1, "RequiredPlayerRange": 16, "SpawnRange": 4,
            "SpawnData": cow, "SpawnPotentials": [{"data": cow, "weight": 1}]}),
        ),
        (
            "sculk_catalyst",
            "sculk_catalyst",
            json!({"cursors": [{"charge": 5, "decay_delay": 1,
            "update_delay": 0, "pos": [1, 2, 3]}]}),
        ),
        (
            "sculk_sensor",
            "sculk_sensor",
            json!({"last_vibration_frequency": 3,
            "Paper.ListenerRange": 8, "listener": {"event_delay": 2, "event": {"distance": 4.0,
            "game_event": "minecraft:step", "pos": [1.0, 2.0, 3.0]}}}),
        ),
        (
            "sculk_shrieker",
            "sculk_shrieker",
            json!({"warning_level": 1}),
        ),
        (
            "beacon",
            "beacon",
            json!({"Levels": 1, "Paper.Range": 20.0}),
        ),
        (
            "jukebox",
            "jukebox",
            json!({"ticks_since_song_started": 4,
            "RecordItem": stack("minecraft:music_disc_13", 0)}),
        ),
        ("lectern", "lectern", json!({"Page": 1})),
        (
            "crafter",
            "crafter",
            json!({"crafting_ticks_remaining": 2, "triggered": 1,
            "disabled_slots": [1]}),
        ),
        (
            "end_gateway",
            "end_gateway",
            json!({"Age": 300, "exit_portal": [1, 2, 3]}),
        ),
        (
            "moving_piston",
            "piston",
            json!({"progress": 0.5, "facing": 1, "extending": 1,
            "source": 0, "blockState": {"Name": "minecraft:stone"}}),
        ),
        (
            "chiseled_bookshelf",
            "chiseled_bookshelf",
            json!({"last_interacted_slot": 1}),
        ),
        ("comparator", "comparator", json!({"OutputSignal": 4})),
        ("dried_ghast", "dried_ghast", json!({"hydration": 1})),
    ]
}

// Copies of some data with one number of it changed.
fn changed(tag: &Tag, new: &Tag, out: &mut Vec<Tag>) {
    match tag {
        Tag::Compound(c) => {
            for (k, v) in c {
                let mut inner = Vec::new();
                changed(v, new, &mut inner);
                out.extend(inner.into_iter().map(|v| {
                    let mut c = c.clone();
                    c.insert(k.clone(), v);
                    Tag::Compound(c)
                }));
            }
        }
        Tag::List(l) => {
            for (i, v) in l.iter().enumerate() {
                let mut inner = Vec::new();
                changed(v, new, &mut inner);
                out.extend(inner.into_iter().map(|v| {
                    let mut l = l.clone();
                    l[i] = v;
                    Tag::List(l)
                }));
            }
        }
        Tag::IntArray(a) => {
            let mut a = a.clone();
            a[0] = new.as_i64().unwrap_or(0) as i32;
            out.push(Tag::IntArray(a));
        }
        Tag::String(_) => {}
        _ => out.push(new.clone()),
    }
}

// Lists of whole numbers save as arrays.
fn packed(tag: Tag) -> Tag {
    match tag {
        Tag::Compound(c) => Tag::Compound(c.into_iter().map(|(k, v)| (k, packed(v))).collect()),
        Tag::List(l) if !l.is_empty() && l.iter().all(|t| matches!(t, Tag::Int(_))) => {
            Tag::IntArray(l.iter().filter_map(Tag::as_i64).map(|n| n as i32).collect())
        }
        Tag::List(l) => Tag::List(l.into_iter().map(packed).collect()),
        tag => tag,
    }
}

#[test]
fn any_saved_number_makes_a_block_that_can_tick() {
    let mut s = TestServer::new("saved-block-numbers");
    s.join(0, 1, false);
    s.tick();
    load_square(&mut s.game, 2);
    let mut spots = (0..).map(|i| [i % 20 * 2 - 20, 60 + i / 400 * 3, i / 20 % 20 * 2 - 20]);
    let mut tried = 0;
    for (block, kind, data) in samples() {
        let state = state(&format!("minecraft:{block}"));
        let data = packed(json_to_nbt(&data));
        let mut wild = Vec::new();
        for new in &EXTREMES {
            changed(&data, new, &mut wild);
        }
        for (data, p) in wild.into_iter().zip(&mut spots) {
            let Tag::Compound(data) = data else {
                unreachable!()
            };
            s.game.set_blocks_with_light(&[(p, state)]);
            let at = ChunkPos::new(p[0] >> 4, p[2] >> 4);
            let c = s.game.chunks.get_mut(&at).expect("chunk").inner_mut();
            let mut be = BlockEntity::new(format!("minecraft:{kind}"));
            be.data = data;
            c.set_block_entity(p[0], p[1], p[2], be);
            if kind == "beehive" {
                s.game.dims.cur.spawners.hives.insert(p);
            }
            tried += 1;
        }
    }
    assert!(tried > 700, "{tried}");
    for _ in 0..45 {
        s.tick();
        s.drain();
    }
}
