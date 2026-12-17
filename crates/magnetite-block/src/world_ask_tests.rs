// Events before a block spawns a mob and when a block entity leaves.

use crate::level::{Level, Pos, flags};
use crate::redstone::container::{read_items, write_items};
use crate::state::default_of;
use crate::ticking::testlevel::{TestLevel, stack};
use crate::update::set_block;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_protocol::types::ItemStack;

const AT: Pos = [0, 5, 0];

fn world() -> TestLevel {
    fake::listen();
    fake::clear_answers();
    fake::fired();
    TestLevel::new()
}

// Type, block and reason of each asked spawn.
fn asked() -> Vec<(String, Pos, String)> {
    fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::PRE_SPAWN)
        .map(|(_, p)| {
            let mut r = fake::read(&p);
            let kind = r.str().expect("a type");
            let mut next = || r.int().expect("a coordinate");
            let pos = [next(), next(), next()];
            (kind, pos, r.str().expect("a reason"))
        })
        .collect()
}

fn dispenser(item: ItemStack) -> TestLevel {
    let mut l = world();
    l.put(AT, "minecraft:dispenser");
    let be = crate::behaviour(l.block(AT)).new_block_entity(l.block(AT));
    l.set_block_entity(AT, be.expect("a dispenser entity"));
    let mut items = vec![ItemStack::empty(); 9];
    items[0] = item;
    write_items(l.block_entity_mut(AT).expect("a dispenser"), &items);
    l
}

fn left(l: &TestLevel) -> i32 {
    read_items(l.block_entity(AT).expect("a dispenser"), 9)[0].count
}

#[test]
fn dispensers_ask_before_an_egg_hatches() {
    let mut l = dispenser(stack("minecraft:cow_spawn_egg", 2));
    crate::redstone::dispense_now(&mut l, AT, false);
    assert_eq!(l.spawned.len(), 1, "{:?}", l.spawned);
    assert_eq!(left(&l), 1);
    let all = asked();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].0, "minecraft:cow");
    assert_eq!(all[0].2, "DISPENSE_EGG");

    let mut l = dispenser(stack("minecraft:cow_spawn_egg", 2));
    fake::answer(ids::PRE_SPAWN, vec![CANCELLED]);
    crate::redstone::dispense_now(&mut l, AT, false);
    fake::clear_answers();
    assert!(l.spawned.is_empty(), "{:?}", l.spawned);
    assert_eq!(left(&l), 2, "a refused egg stays");
}

#[test]
fn a_nether_portal_asks_before_its_piglin() {
    let spawned = |cancel: bool| {
        let mut l = world();
        if cancel {
            fake::answer(ids::PRE_SPAWN, vec![CANCELLED]);
        }
        l.rules.insert("difficulty".into(), 1000);
        l.put([0, 4, 0], "minecraft:stone");
        l.put(AT, "minecraft:nether_portal");
        for _ in 0..40 {
            crate::blocks::portal_random_tick(&mut l, AT);
        }
        fake::clear_answers();
        l.spawned.len()
    };
    let some = spawned(false);
    assert!(some > 0);
    let all = asked();
    assert_eq!(all.len(), some);
    let want = ("minecraft:zombified_piglin", AT, "NETHER_PORTAL");
    let first = (all[0].0.as_str(), all[0].1, all[0].2.as_str());
    assert_eq!(first, want);
    assert_eq!(spawned(true), 0);
    assert_eq!(asked().len(), some);
}

#[test]
fn every_way_to_remove_a_beacon_tells_plugins() {
    for fl in [3, flags::CLIENTS | flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS] {
        for levels in [0, 2] {
            let mut l = world();
            set_block(&mut l, AT, default_of("minecraft:beacon"), 3);
            let be = l.block_entity_mut(AT).expect("a beacon entity");
            be.data
                .insert("Levels".into(), magnetite_nbt::Tag::Int(levels));
            l.sounds.clear();
            set_block(&mut l, AT, 0, fl);
            let states: Vec<_> = fake::fired()
                .into_iter()
                .filter(|(k, _)| *k == ids::BEACON_STATE)
                .collect();
            assert_eq!(states.len(), 1, "flags {fl} levels {levels}");
            let heard = l.sounds.iter().any(|s| s.ends_with("beacon.deactivate"));
            assert_eq!(heard, levels > 0, "only a lit beacon is heard");
        }
    }
}
