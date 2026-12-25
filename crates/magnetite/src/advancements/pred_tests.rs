// Tests of the predicates behind triggers.

use super::super::checks::{FluidP, UNKNOWN};
use super::super::facts::LocF;
use super::*;
use crate::game::test_server::TestServer;
use magnetite_entity::EffectSpec;
use magnetite_entity::loot::LootEntity;
use serde_json::json;

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("vanilla block")
}

fn item(id: &str, count: i32) -> ItemF {
    ItemF {
        id: format!("minecraft:{id}"),
        count,
        ..Default::default()
    }
}

fn ent(kind: &str, pos: [f64; 3]) -> EntF {
    EntF {
        seen: LootEntity {
            kind: format!("minecraft:{kind}"),
            living: true,
            ..Default::default()
        },
        pos,
        ..Default::default()
    }
}

fn props(p: Value) -> Value {
    json!({"type": "minecraft:entity_properties", "entity": "this", "predicate": p})
}

// Whether the conditions of a trigger hold for an event of a player.
fn judged(s: &TestServer, id: i32, conditions: Value, args: Vec<(&'static str, Arg)>) -> bool {
    let trigger = "minecraft:test";
    let e = s.game.adv_peek(id).expect("a player");
    let cx = Cx::new(&s.game, e, crate::dimension::name(e.dim));
    TriggerP::of(trigger, &conditions).matches(&cx, &Event { trigger, args })
}

fn server(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("a player");
    (s, id)
}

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
fn attribute_checks_read_the_world_of_the_subject() {
    let mut s = TestServer::new("predicates");
    let home = s.game.spawn;
    let check = |name: &str| {
        let attribute = format!("minecraft:gameplay/{name}");
        Cond::of(&json!({
            "type": "minecraft:environment_attribute_check",
            "attribute": attribute,
            "value": true
        }))
    };
    let holds = |s: &TestServer, c: &Cond, dim: u8, origin| {
        let subject = Subject {
            origin,
            ..Default::default()
        };
        c.test(&Cx::of_roll(&s.game, dim), &subject)
    };
    let (burn, dry) = (check("monsters_burn"), check("water_evaporates"));
    s.game.world.set_day_time(6000);
    assert!(holds(&s, &burn, 0, Some(home)));
    // Without a place the attribute keeps its default.
    assert!(!holds(&s, &burn, 0, None));
    assert!(!holds(&s, &dry, 0, Some(home)));
    assert!(holds(&s, &dry, 1, Some(home)));
    s.game.world.set_day_time(18000);
    assert!(!holds(&s, &burn, 0, Some(home)));
}

#[test]
fn one_item_must_be_the_changed_one() {
    let (s, id) = server("pred-items");
    let have = vec![item("stick", 3), item("diamond", 1)];
    let holds = |want: Value, changed: ItemF| {
        let args = vec![
            ("item", Arg::Item(changed)),
            ("items", Arg::Items(have.clone().into())),
        ];
        judged(&s, id, json!({ "items": want }), args)
    };
    let (stick, gem) = (
        json!({"items": "minecraft:stick", "count": {"min": 2}}),
        json!({"items": ["minecraft:diamond"]}),
    );
    assert!(holds(json!([stick]), item("stick", 3)));
    assert!(!holds(json!([stick]), item("stick", 1)));
    assert!(!holds(json!([stick]), item("diamond", 1)));
    assert!(!holds(json!([{}]), ItemF::air()));
    // Several items only need to be somewhere in the inventory.
    assert!(holds(json!([stick, gem]), ItemF::air()));
    assert!(!holds(
        json!([stick, {"items": "minecraft:apple"}]),
        item("stick", 3)
    ));
}

#[test]
fn each_ingredient_counts_once() {
    let (s, id) = server("pred-ingredients");
    let holds = |want: Value| {
        let used = vec![item("stick", 1), item("stick", 1), item("coal", 1)];
        let args = vec![("ingredients", Arg::Items(used.into()))];
        judged(&s, id, json!({ "ingredients": want }), args)
    };
    let stick = json!({"items": "minecraft:stick"});
    assert!(holds(json!([stick, stick])));
    assert!(!holds(json!([stick, stick, stick])));
    assert!(holds(json!([stick, {"items": "minecraft:coal"}])));
}

#[test]
fn ids_match_names_lists_and_tags() {
    let (s, id) = server("pred-ids");
    let holds = |want: Value, block: &str| {
        let args = vec![("blocks", Arg::Str(block.to_owned()))];
        judged(&s, id, json!({ "blocks": want }), args)
    };
    assert!(holds(json!("water"), "minecraft:water"));
    assert!(holds(json!(["minecraft:lava", "water"]), "minecraft:water"));
    assert!(holds(json!("#minecraft:logs"), "minecraft:oak_log"));
    assert!(!holds(json!("#minecraft:logs"), "minecraft:water"));
    assert!(!judged(&s, id, json!({"blocks": "water"}), Vec::new()));
}

#[test]
fn states_compare_by_the_order_of_their_values() {
    let (s, id) = server("pred-states");
    let grown = magnetite_block::state::with(state("wheat"), "age", "5");
    let holds = |want: Value, state: u32| {
        let at = Arg::Loc(LocF {
            state,
            ..Default::default()
        });
        judged(&s, id, json!({ "state": want }), vec![("state", at)])
    };
    assert!(holds(json!({"age": "5"}), grown));
    assert!(holds(json!({"age": {"min": "4", "max": "6"}}), grown));
    assert!(!holds(json!({"age": {"min": "6"}}), grown));
    assert!(!holds(json!({"lit": "true"}), grown));
    let lit = magnetite_block::state::with(state("campfire"), "lit", "true");
    assert!(holds(json!({"lit": "true"}), lit));
    assert!(!holds(json!({"lit": "false"}), lit));
    // True is the larger value.
    assert!(holds(json!({"lit": {"min": "true"}}), lit));
}

#[test]
fn fluids_know_their_level_and_source() {
    let water = state("water");
    let flowing = magnetite_block::state::with(water, "level", "3");
    let falling = magnetite_block::state::with(water, "level", "8");
    let is = |p: Value, s: u32| FluidP::of(&p).test(s);
    assert!(is(json!({"fluids": "minecraft:water"}), water));
    assert!(is(json!({"fluids": "#minecraft:water"}), flowing));
    assert!(!is(json!({"fluids": "minecraft:lava"}), flowing));
    let state_is = |level: &str, source: &str| json!({"state": {"level": level, "source": source}});
    assert!(is(state_is("8", "true"), water));
    assert!(is(state_is("5", "false"), flowing));
    assert!(is(state_is("8", "false"), falling));
    assert!(!is(state_is("8", "false"), state("stone")));
    assert!(is(json!({"fluids": "minecraft:empty"}), state("stone")));
    let wet = magnetite_block::state::with(state("oak_slab"), "waterlogged", "true");
    assert!(is(json!({"fluids": "minecraft:water"}), wet));
}

#[test]
fn damage_knows_its_source_and_tags() {
    let (s, id) = server("pred-damage");
    let at = s.game.ent(id).expect("a player").pos.to_array();
    let shot = DmgF {
        dealt: 6.0,
        taken: 4.0,
        blocked: false,
        kind: "minecraft:arrow".into(),
        source: Some(901),
        direct: Some(902),
        source_f: Some(ent("skeleton", at)),
        direct_f: Some(ent("arrow", at)),
    };
    let holds = |want: Value| {
        let args = vec![("damage", Arg::Dmg(shot.clone()))];
        judged(&s, id, json!({ "damage": want }), args)
    };
    assert!(holds(
        json!({"dealt": {"min": 5.5}, "taken": 4.0, "blocked": false})
    ));
    assert!(!holds(json!({"taken": {"min": 5.0}})));
    assert!(!holds(json!({"blocked": true})));
    let skeleton = json!({"minecraft:entity_type": "minecraft:skeleton"});
    assert!(holds(json!({ "source_entity": skeleton })));
    assert!(!holds(json!({"type": { "direct_entity": skeleton }})));
    let arrow = json!({"minecraft:entity_type": "#minecraft:arrows"});
    assert!(holds(
        json!({"type": {"direct_entity": arrow, "is_direct": false}})
    ));
    for id in ["#minecraft:is_projectile", "minecraft:arrow"] {
        let want = |expected: bool| json!({"type": {"tags": [{"id": id, "expected": expected}]}});
        assert!(holds(want(true)), "{id}");
        assert!(!holds(want(false)), "{id}");
    }
}

#[test]
fn entities_are_seen_with_their_riders_effects_and_distance() {
    let (mut s, id) = server("pred-entities");
    let at = s.game.ent(id).expect("a player").pos;
    let at = at.to_array();
    let boat = s.game.summon("minecraft:oak_boat", at).expect("a boat");
    let goat = s.game.summon("minecraft:goat", at).expect("a goat");
    s.game.entities.get_mut(boat).expect("a boat").passengers = vec![goat];
    s.game.entities.get_mut(goat).expect("a goat").vehicle = Some(boat);
    let holds = |s: &TestServer, who: i32, want: Value| {
        let e = EntF::of(s.game.ent(who).expect("an entity"));
        let conditions = json!({ "entity": props(want) });
        judged(s, id, conditions, vec![("entity", Arg::Entity(e))])
    };
    let is = |kind: &str| json!({"minecraft:entity_type": kind});
    assert!(holds(&s, boat, json!({"minecraft:passenger": is("goat")})));
    assert!(!holds(&s, boat, json!({"minecraft:passenger": is("pig")})));
    assert!(holds(
        &s,
        goat,
        json!({"minecraft:vehicle": is("#minecraft:boat")})
    ));
    assert!(!holds(&s, boat, json!({"minecraft:vehicle": {}})));
    assert!(holds(
        &s,
        goat,
        json!({"minecraft:distance": {"absolute": {"max": 1.0}}})
    ));
    assert!(!holds(
        &s,
        goat,
        json!({"minecraft:distance": {"y": {"min": 3.0}}})
    ));
    let speed = magnetite_data::registries::MOB_EFFECT
        .id("speed")
        .expect("speed");
    let given = EffectSpec {
        effect: speed as i32,
        amplifier: 1,
        duration: 200,
        ambient: false,
        visible: true,
        icon: true,
        hidden: None,
    };
    s.game.entities.get_mut(goat).expect("a goat").mob_effects = vec![given];
    let fast = |p: Value| json!({"minecraft:effects": {"minecraft:speed": p}});
    assert!(holds(&s, goat, fast(json!({}))));
    assert!(holds(
        &s,
        goat,
        fast(json!({"amplifier": {"min": 1}, "visible": true}))
    ));
    assert!(!holds(&s, goat, fast(json!({"duration": {"max": 100}}))));
    assert!(!holds(
        &s,
        goat,
        json!({"minecraft:effects": {"minecraft:haste": {}}})
    ));
}

#[test]
fn parents_match_in_any_order() {
    let (s, id) = server("pred-parents");
    let holds = |want: Value| {
        let args = vec![
            ("parent", Arg::Entity(ent("horse", [0.0; 3]))),
            ("partner", Arg::Entity(ent("donkey", [0.0; 3]))),
            ("child", Arg::Entity(ent("mule", [0.0; 3]))),
        ];
        judged(&s, id, want, args)
    };
    let is = |kind: &str| props(json!({ "minecraft:entity_type": kind }));
    assert!(holds(
        json!({"parent": is("horse"), "partner": is("donkey")})
    ));
    assert!(holds(
        json!({"parent": is("donkey"), "partner": is("horse")})
    ));
    assert!(!holds(
        json!({"parent": is("horse"), "partner": is("horse")})
    ));
    assert!(holds(json!({"child": is("mule")})));
}

#[test]
fn used_blocks_are_seen_with_the_tool() {
    let (s, id) = server("pred-place");
    let [x, y, z] = s.game.spawn.map(|v| v.floor() as i32);
    let holds = |want: Value| {
        let place = Arg::Loc(LocF {
            pos: [x, y - 1, z],
            state: s.game.bs([x, y - 1, z]),
            tool: Some(item("wooden_axe", 1)),
        });
        judged(
            &s,
            id,
            json!({ "location": want }),
            vec![("location", place)],
        )
    };
    let ground = magnetite_block::state::name(s.game.bs([x, y - 1, z]));
    let tool = |id: &str| json!({"type": "minecraft:match_tool", "predicate": {"items": id}});
    let block = |off: i32, id: &str| {
        let predicate = json!({"block": { "blocks": id }});
        json!({"type": "minecraft:location_check", "offsetY": off, "predicate": predicate})
    };
    assert!(holds(json!([
        tool("minecraft:wooden_axe"),
        block(0, ground)
    ])));
    assert!(!holds(tool("minecraft:stone_axe")));
    assert!(holds(block(1, "minecraft:air")));
    assert!(!holds(block(1, ground)));
    assert!(holds(
        json!({"type": "minecraft:match_block", "blocks": ground})
    ));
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
