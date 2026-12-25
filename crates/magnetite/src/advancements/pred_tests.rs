// Tests of the predicates behind triggers.

use super::super::checks::UNKNOWN;
use super::*;
use crate::game::test_server::TestServer;
use serde_json::json;

// Every condition object or list a loot table holds.
fn loot_conditions(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                let held = matches!(k.as_str(), "condition" | "conditions" | "terms" | "term");
                if held && !x.is_string() {
                    out.push(x.clone());
                }
                loot_conditions(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| loot_conditions(x, out)),
        _ => {}
    }
}

#[test]
fn every_vanilla_condition_is_known() {
    UNKNOWN.with(|u| u.borrow_mut().clear());
    let reg = magnetite_command::advancement::registry();
    let (mut criteria, mut loot) = (0, Vec::new());
    for a in reg.map.values() {
        for c in &a.criteria {
            TriggerP::of(&c.trigger, &c.conditions);
            let seen = UNKNOWN.with(|u| std::mem::take(&mut *u.borrow_mut()));
            assert!(seen.is_empty(), "{} {}: {seen:?}", a.id, c.name);
            criteria += 1;
        }
    }
    for path in magnetite_data::files::list("loot_table/") {
        if let Some(v) = magnetite_data::files::data_json(&path) {
            loot_conditions(&v, &mut loot);
        }
    }
    let files = magnetite_data::files::list("predicate/");
    loot.extend(
        files
            .iter()
            .filter_map(|p| magnetite_data::files::data_json(p)),
    );
    for c in &loot {
        Cond::of(c);
        let seen = UNKNOWN.with(|u| std::mem::take(&mut *u.borrow_mut()));
        assert!(seen.is_empty(), "{c}: {seen:?}");
    }
    assert!(criteria > 1000 && loot.len() > 500);
}

#[test]
fn a_predicate_is_not_read_inside_itself() {
    let mut s = TestServer::new("predicate-loops");
    let own = json!({"type": "minecraft:reference", "name": "test:own"});
    let not_own = json!({"type": "minecraft:inverted", "term": own});
    let library = &mut s.game.world.cmd.library;
    library.json.entry("predicate".into()).or_default().insert(
        "test:own".into(),
        json!({"type": "minecraft:all_of", "terms": [not_own, not_own]}),
    );
    let cx = Cx::of_roll(&s.game, 0);
    assert!(Cond::of(&own).test(&cx, &Subject::default()));
}
