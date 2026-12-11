// A scan that every condition and predicate kind the vanilla tables use is one block loot can test.

use super::*;
use crate::ticking::testlevel::TestLevel;
use magnetite_entity::loot::{GENERIC_CONDITIONS, conditions_in};
use std::collections::BTreeSet;

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

// Keys of a JSON object that are not in a list.
fn odd_keys<'a>(v: Option<&'a Value>, known: &[&str]) -> Vec<&'a str> {
    v.and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, _)| k.as_str())
        .filter(|k| !known.contains(&short(k)))
        .collect()
}

fn check(level: &mut TestLevel, c: &Value, path: &str, missing: &mut BTreeSet<String>) {
    let kind = c.get("type").and_then(Value::as_str).map_or("", short);
    if GENERIC_CONDITIONS.contains(&kind) {
        return;
    }
    let tool = stack::stack_of("minecraft:diamond_pickaxe", 1);
    let params = LootParams {
        tool: Some(&tool),
        entity: true,
        ..Default::default()
    };
    let table = Value::Null;
    let mut cx = Cx::new(level, 0, [0, 0, 0], &params, &table);
    if cx.context_condition(kind, c).is_none() {
        missing.insert(format!("condition {kind} in {path}"));
    }
    let pred = c.get("predicate");
    let odd: Vec<String> = match kind {
        "match_tool" => {
            let mut odd: Vec<String> = odd_keys(pred, &["items", "count", "predicates"])
                .into_iter()
                .map(str::to_owned)
                .collect();
            let subs = pred.and_then(|p| p.get("predicates"));
            odd.extend(
                odd_keys(subs, &["enchantments", "damage"])
                    .into_iter()
                    .map(str::to_owned),
            );
            odd
        }
        "location_check" => {
            let mut odd: Vec<String> = odd_keys(pred, &["block"])
                .into_iter()
                .map(str::to_owned)
                .collect();
            let block = pred.and_then(|p| p.get("block"));
            odd.extend(
                odd_keys(block, &["blocks", "state"])
                    .into_iter()
                    .map(str::to_owned),
            );
            odd
        }
        // Block rolls only know whether an entity broke the block, so the predicate must be empty.
        "entity_properties" => odd_keys(pred, &[]).into_iter().map(str::to_owned).collect(),
        "match_block" | "block_state_property" => odd_keys(
            Some(c),
            &[
                "type",
                "condition",
                "blocks",
                "block",
                "state",
                "properties",
            ],
        )
        .into_iter()
        .map(str::to_owned)
        .collect(),
        _ => Vec::new(),
    };
    for k in odd {
        missing.insert(format!("{kind} part {k} in {path}"));
    }
}

#[test]
fn every_vanilla_block_table_condition_kind_is_supported() {
    let mut level = TestLevel::new();
    let mut missing = BTreeSet::new();
    let mut seen = 0;
    for path in files::list("loot_table/") {
        let Some(t) = files::data_json(&path) else {
            continue;
        };
        let kind = t.get("type").and_then(Value::as_str).map_or("", short);
        if !matches!(kind, "block" | "block_interact" | "archaeology") {
            continue;
        }
        for c in conditions_in(&t) {
            seen += 1;
            check(&mut level, c, &path, &mut missing);
        }
    }
    // Predicate files are whole conditions, block loot and block contexts read them.
    for path in files::list("predicate/") {
        let Some(p) = files::data_json(&path) else {
            continue;
        };
        let roots: Vec<&Value> = match &p {
            Value::Array(a) => a.iter().collect(),
            v => vec![v],
        };
        for r in roots {
            seen += 1;
            check(&mut level, r, &path, &mut missing);
            for c in conditions_in(r) {
                check(&mut level, c, &path, &mut missing);
            }
        }
    }
    assert!(seen > 1000, "found only {seen} conditions");
    assert!(missing.is_empty(), "unsupported: {missing:#?}");
    // The scan itself notices what it cannot test.
    let mut probe = BTreeSet::new();
    let odd = serde_json::json!({"type": "minecraft:location_check", "predicate": {"biomes": "minecraft:plains"}});
    check(&mut level, &odd, "probe", &mut probe);
    check(
        &mut level,
        &serde_json::json!({"type": "minecraft:killed_by_player"}),
        "probe",
        &mut probe,
    );
    assert_eq!(probe.len(), 2, "{probe:?}");
}
