// The loot op with plugin contexts, plugin randoms, context keys and placement.

use super::{call, mode};
use crate::host_loot_env::{Facts, People, PluginEnv, Who, kind};
use crate::plugin_events::{item, parse_item};
use magnetite_entity::loot::{LootExtra, mob_env, place_in_slots, roll_loot_seeded, test};
use magnetite_entity::{LootContext, Rng};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use serde_json::{Value, json};
use std::cell::RefCell;

const CHEST: &str = "minecraft:chests/simple_dungeon";

thread_local! {
    // The random the fake Java stub of this thread draws from.
    static JAVA: RefCell<Rng> = RefCell::new(Rng::new(0));
}

extern "C" fn stub(what: i32, bound: i32) -> i64 {
    JAVA.with(|r| {
        let mut r = r.borrow_mut();
        match what {
            kind::BOUNDED => i64::from(r.next_int(bound)),
            kind::FLOAT => i64::from(r.next_float().to_bits()),
            kind::BOOL => i64::from(r.next_bool()),
            _ => 0,
        }
    })
}

// A random whose floats are always just below one.
extern "C" fn high(what: i32, _bound: i32) -> i64 {
    if what == kind::FLOAT {
        i64::from(0.999f32.to_bits())
    } else {
        0
    }
}

fn address(f: extern "C" fn(i32, i32) -> i64) -> i64 {
    f as usize as i64
}

/// The optional parts of a request, the rest goes out as absent.
#[derive(Default)]
struct Ask<'a> {
    random: i64,
    tool: Option<ItemStack>,
    state: Option<u32>,
    block_entity: Option<(&'a str, Compound)>,
    explosion: Option<f64>,
}

fn ask(table: &str, a: Ask) -> Vec<ItemStack> {
    let mut w = WireWriter::new();
    w.str(table).int(mode::ROLL).long(a.random);
    w.int(1).double(0.5).double(64.0).double(0.5);
    for _ in 0..6 {
        w.int(-1);
    }
    w.int(0).double(0.0);
    w.int(i32::from(a.tool.is_some()));
    if let Some(t) = &a.tool {
        item(&mut w, t);
    }
    w.int(a.state.map_or(-1, |s| s as i32));
    w.int(i32::from(a.block_entity.is_some()));
    if let Some((id, data)) = a.block_entity {
        let mut bytes = Vec::new();
        magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(data)));
        w.str(id).bytes(&bytes).int(1).int(2).int(3);
    }
    w.int(i32::from(a.explosion.is_some()));
    if let Some(r) = a.explosion {
        w.double(r);
    }
    w.int(0).int(-1).int(0);
    let bytes = run(&w.finish()).expect("the roll answers");
    let mut r = WireReader::new(&bytes);
    let n = r.int().unwrap();
    (0..n).map(|_| parse_item(r.bytes().unwrap())).collect()
}

fn run(request: &[u8]) -> Result<Vec<u8>, i32> {
    let mut w = WireWriter::new();
    call(Some(0), &mut WireReader::new(request), &mut w)?;
    Ok(w.finish())
}

fn names(items: &[ItemStack]) -> Vec<&'static str> {
    items
        .iter()
        .filter(|s| !s.is_empty())
        .filter_map(|s| magnetite_data::registries::ITEM.name(s.item as u32))
        .collect()
}

fn one(name: &str) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).unwrap();
    ItemStack::new(id as i32, 1)
}

fn state(name: &str, props: &[(&str, &str)]) -> u32 {
    let b = magnetite_data::blocks::by_name(name).unwrap();
    b.state_with(props).unwrap()
}

#[test]
fn a_plugin_random_drives_the_roll_draw_by_draw() {
    let mut own = Rng::new(5);
    let ctx = LootContext {
        origin: Some([0.5, 64.0, 0.5]),
        ..Default::default()
    };
    let want = roll_loot_seeded(CHEST, &ctx, &mut own);
    assert!(!want.is_empty());
    JAVA.with(|r| *r.borrow_mut() = Rng::new(5));
    let got = ask(
        CHEST,
        Ask {
            random: address(stub),
            ..Default::default()
        },
    );
    assert_eq!(format!("{got:?}"), format!("{want:?}"));
    let after = JAVA.with(|r| r.borrow_mut().next_long());
    assert_eq!(
        after,
        own.next_long(),
        "both randoms moved by the same draws"
    );
}

#[test]
fn a_plugin_random_also_places_the_stacks() {
    let items = vec![ItemStack::new(one("stone").item, 40), one("apple")];
    let free = vec![1usize, 4, 7, 9];
    let want = place_in_slots(items.clone(), free.clone(), &mut Rng::new(9));
    JAVA.with(|r| *r.borrow_mut() = Rng::new(9));
    for address in [address(stub), 0] {
        let mut w = WireWriter::new();
        w.str(CHEST).int(mode::PLACE).long(address);
        w.int(free.len() as i32);
        for s in &free {
            w.int(*s as i32);
        }
        super::items(&mut w, &items);
        let bytes = run(&w.finish()).unwrap();
        let mut r = WireReader::new(&bytes);
        let n = r.int().unwrap();
        let got: Vec<(usize, ItemStack)> = (0..n)
            .map(|_| (r.int().unwrap() as usize, parse_item(r.bytes().unwrap())))
            .collect();
        assert!(got.iter().all(|(slot, _)| free.contains(slot)));
        assert_eq!(got.iter().map(|(_, s)| s.count).sum::<i32>(), 41);
        if address != 0 {
            assert_eq!(format!("{got:?}"), format!("{want:?}"));
        }
    }
}

#[test]
fn rolls_without_a_plugin_random_work_and_unknown_tables_are_empty() {
    assert!(!ask(CHEST, Ask::default()).is_empty());
    assert!(ask("minecraft:chests/no_such_table", Ask::default()).is_empty());
    let mut w = WireWriter::new();
    w.str(CHEST).int(77);
    assert_eq!(run(&w.finish()), Err(-1));
}

// The set name, the required keys and the allowed keys of a table.
fn keys(table: &str) -> (String, Vec<String>, Vec<String>) {
    let mut w = WireWriter::new();
    w.str(table).int(mode::KEYS);
    let bytes = run(&w.finish()).unwrap();
    let mut r = WireReader::new(&bytes);
    let name = r.str().unwrap().to_owned();
    let mut list = || -> Vec<String> {
        let n = r.int().unwrap();
        (0..n).map(|_| r.str().unwrap().to_owned()).collect()
    };
    (name, list(), list())
}

#[test]
fn the_keys_come_from_the_set_of_the_table() {
    if !magnetite_data::loot_params::known() {
        eprintln!("loot parameter sets missing, run the extractor");
        return;
    }
    let (_, required, allowed) = keys(CHEST);
    assert_eq!(required, ["minecraft:origin"]);
    assert!(allowed.iter().any(|k| k == "minecraft:this_entity"));
    assert!(!allowed.iter().any(|k| k == "minecraft:tool"));
    let (_, required, allowed) = keys("minecraft:blocks/stone");
    for k in [
        "minecraft:block_state",
        "minecraft:origin",
        "minecraft:tool",
    ] {
        assert!(required.iter().any(|r| r == k), "{k} is required");
    }
    assert!(allowed.iter().any(|k| k == "minecraft:explosion_radius"));
    let (_, required, _) = keys("minecraft:no_such_table");
    assert!(required.is_empty());
}

#[test]
fn draws_without_a_fill_come_from_the_table() {
    let draw = |fill: i32, what: i32, arg: i64| {
        let mut w = WireWriter::new();
        w.str(CHEST).int(mode::DRAW).int(fill).int(what).long(arg);
        run(&w.finish()).map(|b| WireReader::new(&b).long().unwrap())
    };
    for _ in 0..50 {
        assert!((0..3).contains(&draw(0, kind::BOUNDED, 3).unwrap()));
        let f = f32::from_bits(draw(0, kind::FLOAT, 0).unwrap() as u32);
        assert!((0.0..1.0).contains(&f));
    }
    assert_eq!(
        draw(i32::MAX, kind::BOOL, 0),
        Err(-1),
        "a fill that is over"
    );
}

#[test]
fn the_tool_and_the_block_state_reach_the_table() {
    let grass = "minecraft:blocks/short_grass";
    let with = |tool: &str| {
        names(&ask(
            grass,
            Ask {
                random: address(high),
                tool: Some(one(tool)),
                state: Some(state("short_grass", &[])),
                ..Default::default()
            },
        ))
    };
    assert_eq!(with("shears"), ["minecraft:short_grass"]);
    assert!(with("stick").is_empty(), "the seed chance fails");
    let wheat = |age: &str| {
        names(&ask(
            "minecraft:blocks/wheat",
            Ask {
                tool: Some(one("stick")),
                state: Some(state("wheat", &[("age", age)])),
                ..Default::default()
            },
        ))
    };
    assert!(wheat("7").contains(&"minecraft:wheat"));
    assert!(!wheat("2").contains(&"minecraft:wheat"));
}

#[test]
fn the_explosion_radius_and_the_block_entity_reach_the_table() {
    let dirt = |explosion: Option<f64>| {
        ask(
            "minecraft:blocks/dirt",
            Ask {
                random: address(high),
                explosion,
                ..Default::default()
            },
        )
        .len()
    };
    assert_eq!(dirt(None), 1);
    assert_eq!(dirt(Some(4.0)), 0, "the blast destroys the drop");
    let mut data = Compound::new();
    data.insert("CustomName".into(), Tag::from("Vault"));
    let chest = ask(
        "minecraft:blocks/chest",
        Ask {
            state: Some(state("chest", &[])),
            block_entity: Some(("minecraft:chest", data)),
            ..Default::default()
        },
    );
    assert_eq!(names(&chest), ["minecraft:chest"]);
    let saved = magnetite_entity::item_to_nbt(&chest[0]);
    let name = saved.get("components").and_then(Tag::as_compound);
    let name = name.and_then(|c| c.get("minecraft:custom_name"));
    assert_eq!(name.and_then(Tag::as_str), Some("Vault"));
}

#[test]
fn entities_and_enchantment_keys_answer_conditions() {
    let who = |id, kind: &str| {
        Some(Who {
            id,
            kind: format!("minecraft:{kind}"),
        })
    };
    let facts = Facts {
        target: who(4, "cow"),
        interacting: who(5, "pig"),
        enchantment_level: Some(3),
        enchantment_active: Some(true),
        ..Default::default()
    };
    let people = People::of(&facts, None);
    let (ctx, extra) = (LootContext::default(), LootExtra::default());
    let mut rng = Rng::new(1);
    let mut mob = mob_env(&ctx, &extra, None, &mut rng);
    let mut env = PluginEnv {
        mob: &mut mob,
        facts: &facts,
        people: &people,
        game: None,
        dim: 0,
        random: None,
        head: None,
    };
    let mut holds = |c: Value| test(&mut env, &c, 0);
    let is = |entity: &str, kind: &str| {
        json!({"condition": "minecraft:entity_properties", "entity": entity,
            "predicate": {"minecraft:entity_type": kind}})
    };
    assert!(holds(is("target_entity", "minecraft:cow")));
    assert!(!holds(is("target_entity", "minecraft:pig")));
    assert!(holds(is("interacting_entity", "minecraft:pig")));
    assert!(!holds(is("this", "minecraft:pig")));
    let active = |v: bool| json!({"condition": "minecraft:enchantment_active_check", "active": v});
    assert!(holds(active(true)));
    assert!(!holds(active(false)));
}
