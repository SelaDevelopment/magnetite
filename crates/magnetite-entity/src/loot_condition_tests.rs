// Loot conditions on the looted entity, its kill and place.

use super::*;
use std::collections::BTreeSet;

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
