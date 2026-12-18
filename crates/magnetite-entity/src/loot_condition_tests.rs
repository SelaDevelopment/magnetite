// Loot conditions on the looted entity, its kill and place.

use super::*;
use std::collections::BTreeSet;

fn item(name: &str) -> i32 {
    ITEM.id(name).unwrap() as i32
}

fn mob(kind: &str) -> LootEntity {
    LootEntity {
        kind: full(kind),
        living: true,
        ..Default::default()
    }
}

// A melee kill by a player without gear.
fn melee() -> LootAttack {
    let player = mob("player");
    LootAttack {
        damage: "minecraft:player_attack".into(),
        source: Some(player.clone()),
        direct: Some(player.clone()),
        attacker: Some(player.clone()),
        direct_attacker: Some(player.clone()),
        player: Some(player),
    }
}

// Items of a kill over many seeds.
fn kill_drops(
    table: &str,
    this: &LootEntity,
    attack: &LootAttack,
    seeds: u64,
) -> HashMap<i32, i32> {
    let ctx = LootContext {
        killed_by_player: attack.player.is_some(),
        this: Some(this),
        origin: Some([0.5, 64.0, 0.5]),
        ..Default::default()
    };
    let mut out = HashMap::new();
    for seed in 0..seeds {
        let drops = roll_kill_loot(
            table,
            &ctx,
            &LootExtra::default(),
            attack,
            &mut Rng::xoroshiro(seed as i64),
        );
        for s in drops {
            *out.entry(s.item).or_insert(0) += s.count;
        }
    }
    out
}

#[test]
fn only_the_smallest_slime_drops_slime_balls() {
    let ball = item("slime_ball");
    let slime = |size| LootEntity {
        cube_size: Some(size),
        ..mob("slime")
    };
    let small = kill_drops("entities/slime", &slime(1), &melee(), 40);
    assert!(small.get(&ball).copied().unwrap_or(0) > 0, "{small:?}");
    for size in [2, 4] {
        let big = kill_drops("entities/slime", &slime(size), &melee(), 40);
        assert!(big.is_empty(), "size {size} dropped {big:?}");
    }
    // A mob that is no cube never passes a cube size check.
    assert!(kill_drops("entities/slime", &mob("slime"), &melee(), 10).is_empty());
}

#[test]
fn magma_cream_needs_size_two_and_a_frog_drops_its_froglight() {
    let cream = item("magma_cream");
    let cube = |size| LootEntity {
        cube_size: Some(size),
        ..mob("magma_cube")
    };
    let big = kill_drops("entities/magma_cube", &cube(2), &melee(), 60);
    assert!(big.get(&cream).copied().unwrap_or(0) > 0, "{big:?}");
    assert!(kill_drops("entities/magma_cube", &cube(1), &melee(), 60).is_empty());
    // A warm frog eats a small cube and leaves a pearlescent froglight.
    let frog = LootEntity {
        components: vec![("minecraft:frog/variant".into(), "minecraft:warm".into())],
        ..mob("frog")
    };
    let tongue = LootAttack {
        damage: "minecraft:mob_attack".into(),
        source: Some(frog.clone()),
        direct: Some(frog.clone()),
        attacker: Some(frog.clone()),
        direct_attacker: Some(frog),
        player: None,
    };
    let eaten = kill_drops("entities/magma_cube", &cube(1), &tongue, 5);
    assert_eq!(
        eaten.into_iter().collect::<Vec<_>>(),
        [(item("pearlescent_froglight"), 5)]
    );
}

#[test]
fn a_patrol_captain_away_from_raids_drops_an_ominous_bottle() {
    let bottle = item("ominous_bottle");
    let pillager = |near_raid, captain| LootEntity {
        raider: Some((near_raid, captain)),
        ..mob("pillager")
    };
    let roll = |e: &LootEntity| kill_drops("entities/pillager", e, &melee(), 8);
    assert_eq!(roll(&pillager(false, true)).get(&bottle), Some(&8));
    assert_eq!(roll(&pillager(true, true)).get(&bottle), None);
    assert_eq!(roll(&pillager(false, false)).get(&bottle), None);
    assert_eq!(roll(&mob("pillager")).get(&bottle), None);
}

#[test]
fn jockeys_drop_what_their_mount_promises() {
    let mushroom = item("red_mushroom");
    let disc = item("music_disc_lava_chicken");
    let riding = |kind: &str, baby| LootEntity {
        baby,
        vehicle: Some(Box::new(mob(kind))),
        ..mob("zombie")
    };
    let horseman = kill_drops(
        "entities/zombie",
        &riding("zombie_horse", false),
        &melee(),
        40,
    );
    assert!(horseman.contains_key(&mushroom), "{horseman:?}");
    let on_foot = kill_drops("entities/zombie", &mob("zombie"), &melee(), 40);
    assert!(!on_foot.contains_key(&mushroom) && !on_foot.contains_key(&disc));
    let jockey = kill_drops("entities/zombie", &riding("chicken", true), &melee(), 3);
    assert_eq!(jockey.get(&disc), Some(&3));
    // A grown zombie on a chicken or a kill without a player gives no disc.
    let grown = kill_drops("entities/zombie", &riding("chicken", false), &melee(), 3);
    assert!(!grown.contains_key(&disc));
    let fell = LootAttack {
        damage: "minecraft:fall".into(),
        ..LootAttack::default()
    };
    assert!(!kill_drops("entities/zombie", &riding("chicken", true), &fell, 3).contains_key(&disc));
}

#[test]
fn flags_follow_the_vanilla_living_rules() {
    let pred = |v: serde_json::Value| serde_json::json!({ "minecraft:flags": v });
    let baby_zombie = LootEntity {
        baby: true,
        ..mob("zombie")
    };
    assert!(baby_zombie.matches(&pred(serde_json::json!({"is_baby": true}))));
    assert!(!mob("zombie").matches(&pred(serde_json::json!({"is_baby": true}))));
    // Things that do not live pass baby and fall flying checks either way.
    let arrow = LootEntity {
        kind: "minecraft:arrow".into(),
        ..Default::default()
    };
    assert!(arrow.matches(&pred(
        serde_json::json!({"is_baby": true, "is_fall_flying": true})
    )));
    assert!(!arrow.matches(&pred(serde_json::json!({"is_flying": true}))));
    let glider = LootEntity {
        moving: MoveFlags {
            fall_flying: true,
            ..MoveFlags::default()
        },
        ..mob("player")
    };
    assert!(glider.matches(&pred(serde_json::json!({"is_flying": true}))));
    // An unknown part never holds.
    assert!(!mob("zombie").matches(&serde_json::json!({"minecraft:team": {}})));
}

// Biomes from a fixed list by x.
struct Biomes;

impl LootWorld for Biomes {
    fn biome(&self, pos: [i32; 3]) -> Option<String> {
        Some(
            if pos[0] < 100 {
                "minecraft:jungle"
            } else {
                "minecraft:plains"
            }
            .into(),
        )
    }
}

#[test]
fn location_checks_see_the_biome_at_the_origin() {
    let bamboo = item("bamboo");
    let fish = |x: f64, world: Option<&dyn LootWorld>| {
        let ctx = LootContext {
            origin: Some([x, 62.0, 0.5]),
            world,
            ..Default::default()
        };
        (0..300u64).any(|seed| {
            roll_loot("gameplay/fishing/junk", &ctx, &mut Rng::new(seed))
                .iter()
                .any(|s| s.item == bamboo)
        })
    };
    assert!(fish(0.5, Some(&Biomes)), "bamboo only comes up in jungles");
    assert!(!fish(500.5, Some(&Biomes)));
    assert!(!fish(0.5, None), "no world, no biome");
    // The offsets move the checked block and positions compare as doubles.
    let ctx = LootContext {
        origin: Some([98.5, 0.0, 0.0]),
        world: Some(&Biomes),
        ..Default::default()
    };
    let check = |c: serde_json::Value| location_check(&ctx, &c);
    assert!(check(
        serde_json::json!({"predicate": {"biomes": "minecraft:jungle"}})
    ));
    assert!(!check(
        serde_json::json!({"offsetX": 2, "predicate": {"biomes": "minecraft:jungle"}})
    ));
    assert!(check(
        serde_json::json!({"predicate": {"position": {"x": {"min": 98.0, "max": 99.0}}}})
    ));
    assert!(!check(serde_json::json!({"predicate": {"smokey": true}})));
}

#[test]
fn equipment_tables_fill_each_slot_once() {
    let mut rng = Rng::new(3);
    for _ in 0..20 {
        let gear = roll_equipment(
            "equipment/trial_chamber_melee",
            &LootContext::default(),
            &mut rng,
        );
        let slots: Vec<usize> = gear.iter().map(|g| g.0).collect();
        let mut unique = slots.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(slots.len(), unique.len(), "{slots:?}");
        // The melee table always hands out a sword.
        assert!(gear.iter().any(|(slot, s)| {
            *slot == 0
                && ITEM
                    .name(s.item as u32)
                    .is_some_and(|n| n.ends_with("_sword"))
        }));
        assert!(gear.iter().all(|(slot, s)| *slot == 0 || s.count == 1));
    }
}

// Unsupported kinds found in one condition.
fn check_condition(c: &Value, path: &str, missing: &mut BTreeSet<String>) {
    let kind = c
        .get("type")
        .or_else(|| c.get("condition"))
        .and_then(Value::as_str)
        .map_or("", short);
    if GENERIC_CONDITIONS.contains(&kind) {
        return;
    }
    let this = LootEntity::default();
    let attack = LootAttack::default();
    let ctx = LootContext {
        this: Some(&this),
        origin: Some([0.0; 3]),
        ..Default::default()
    };
    let extra = LootExtra::default();
    let mut rng = Rng::new(1);
    let mut env = MobEnv {
        ctx: &ctx,
        extra: &extra,
        rng: &mut rng,
        kill: Some(&attack),
    };
    if env.context_condition(kind, c).is_none() {
        missing.insert(format!("condition {kind} in {path}"));
    }
    match kind {
        "entity_properties" => check_entity(c.get("predicate"), path, missing),
        "damage_source_properties" => {
            for (k, v) in c
                .get("predicate")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                match k.as_str() {
                    "tags" | "is_direct" => {}
                    "direct_entity" | "source_entity" => check_entity(Some(v), path, missing),
                    other => {
                        missing.insert(format!("damage part {other} in {path}"));
                    }
                }
            }
        }
        "location_check" => {
            for (k, v) in c
                .get("predicate")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                if location_part(None, k, v, [0.0; 3]).is_none() {
                    missing.insert(format!("location part {k} in {path}"));
                }
            }
        }
        _ => {}
    }
}

fn check_entity(p: Option<&Value>, path: &str, missing: &mut BTreeSet<String>) {
    for (k, v) in p.and_then(Value::as_object).into_iter().flatten() {
        let key = short(k);
        if LootEntity::default().part(key, v).is_none() {
            missing.insert(format!("entity part {key} in {path}"));
        }
        match key {
            "vehicle" => check_entity(Some(v), path, missing),
            "equipment" => {
                for slot in v.as_object().into_iter().flat_map(|m| m.values()) {
                    check_item(slot, path, missing);
                }
            }
            _ => {}
        }
    }
}

fn check_item(p: &Value, path: &str, missing: &mut BTreeSet<String>) {
    let air = crate::item_nbt::item_to_nbt(&ItemStack::empty());
    for (k, v) in p.as_object().into_iter().flatten() {
        match k.as_str() {
            "items" | "count" | "components" => {}
            "predicates" => {
                for (sub, x) in v.as_object().into_iter().flatten() {
                    if item_sub_predicate(short(sub), x, &air).is_none() {
                        missing.insert(format!("item predicate {sub} in {path}"));
                    }
                }
            }
            other => {
                missing.insert(format!("item part {other} in {path}"));
            }
        }
    }
}

#[test]
fn every_vanilla_condition_kind_outside_block_tables_is_supported() {
    let mut missing = BTreeSet::new();
    let mut seen = 0;
    for path in files::list("loot_table/") {
        let Some(t) = files::data_json(&path) else {
            continue;
        };
        // Tables of blocks roll in the block loot of magnetite-block.
        let kind = t.get("type").and_then(Value::as_str).map_or("", short);
        if matches!(kind, "block" | "block_interact" | "archaeology") {
            continue;
        }
        for c in conditions_in(&t) {
            seen += 1;
            check_condition(c, &path, &mut missing);
        }
    }
    assert!(seen > 150, "found only {seen} conditions");
    assert!(missing.is_empty(), "unsupported: {missing:#?}");
    // The scan itself notices what it cannot test.
    let mut probe = BTreeSet::new();
    let odd = serde_json::json!({"type": "minecraft:entity_properties", "entity": "this",
        "predicate": {"minecraft:team": {}, "minecraft:vehicle": {"minecraft:nbt": "{}"}}});
    check_condition(&odd, "probe", &mut probe);
    check_condition(
        &serde_json::json!({"type": "minecraft:time_check"}),
        "probe",
        &mut probe,
    );
    assert_eq!(probe.len(), 3, "{probe:?}");
}

#[test]
fn rolls_know_the_tool_behind_them() {
    let rod = ItemStack::new(item("fishing_rod"), 1);
    let want = serde_json::json!({"condition": "minecraft:match_tool",
        "predicate": {"items": "minecraft:fishing_rod"}});
    for (tool, fits) in [(Some(&rod), true), (None, false)] {
        let ctx = LootContext {
            tool,
            ..Default::default()
        };
        let (extra, mut rng) = (LootExtra::default(), Rng::new(1));
        assert_eq!(
            test(&mut mob_env(&ctx, &extra, None, &mut rng), &want, 0),
            fits
        );
    }
}
