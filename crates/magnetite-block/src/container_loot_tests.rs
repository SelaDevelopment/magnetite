// Loot containers that blocks and breaking open without a player.

use super::unpack;
use crate::level::{Level, Pos};
use crate::redstone::container::{read_items, write_items};
use crate::redstone::testlevel::TestLevel;
use crate::ticking::testlevel::stack;
use magnetite_entity::loot::KillerGear;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

const TABLE: &str = "minecraft:chests/simple_dungeon";
const AT: Pos = [0, 1, 0];

// A container block at a position that still holds its loot table.
fn sealed(l: &mut TestLevel, pos: Pos, block: &str, props: &[(&str, &str)], table: &str) {
    l.put(pos, block, props);
    let mut be = BlockEntity::new(format!("minecraft:{block}"));
    be.data.insert("LootTable".into(), Tag::from(table));
    be.data.insert("LootTableSeed".into(), Tag::Long(5));
    l.set_block_entity(pos, be);
}

fn world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn counts(items: &[ItemStack]) -> Vec<(i32, i32)> {
    let mut out: Vec<_> = items
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| (s.item, s.count))
        .collect();
    out.sort_unstable();
    out
}

fn total(items: &[ItemStack]) -> i32 {
    items.iter().map(|s| s.count).sum()
}

fn filled(l: &TestLevel, pos: Pos, size: usize) -> Vec<ItemStack> {
    read_items(l.block_entity(pos).unwrap(), size)
}

#[test]
fn breaking_a_sealed_chest_drops_its_loot() {
    let mut l = world();
    sealed(&mut l, AT, "chest", &[], TABLE);
    assert_eq!(unpack(&mut l, AT, None).as_deref(), Some(TABLE));
    let loot = filled(&l, AT, 27);
    assert!(total(&loot) > 0);
    assert!(!l.block_entity(AT).unwrap().data.contains_key("LootTable"));
    assert_eq!(unpack(&mut l, AT, None), None, "a table rolls once");

    let mut l = world();
    sealed(&mut l, AT, "chest", &[], TABLE);
    l.put(AT, "air", &[]);
    assert_eq!(
        total(&l.drops),
        total(&loot),
        "the same seed gives the same loot"
    );
}

#[test]
fn the_loot_event_sees_and_changes_a_fill() {
    fake::listen();
    let mut l = world();
    sealed(&mut l, AT, "chest", &[], TABLE);
    fake::fired();
    let gold = stack("minecraft:gold_block", 2);
    fake::answer_with(ids::LOOT_GENERATE, 0, |p| {
        p.int(1).item(&gold);
    });
    unpack(&mut l, AT, None);
    let items = filled(&l, AT, 27);
    assert!(items.iter().all(|s| s.is_empty() || s.item == gold.item));
    assert_eq!(total(&items), 2, "{:?}", counts(&items));
    let fired = fake::fired();
    let (_, payload) = fired
        .iter()
        .find(|(k, _)| *k == ids::LOOT_GENERATE)
        .unwrap();
    let mut r = fake::read(payload);
    assert_eq!(r.str().as_deref(), Some(TABLE));
    assert!(
        r.int().unwrap() > 0,
        "the fill has a number to draw through"
    );
    assert_eq!(r.int(), Some(-1), "nobody opened it");
    assert_eq!(
        [r.int(), r.int(), r.int(), r.int()],
        [Some(0), Some(0), Some(1), Some(0)]
    );
    assert_eq!(
        [r.double(), r.double(), r.double()],
        [Some(0.5), Some(1.5), Some(0.5)]
    );
    assert_eq!(r.double(), Some(0.0));
    let n = r.int().unwrap();
    let rolled: Vec<_> = (0..n).map(|_| r.item().unwrap()).collect();

    // Without the event the same seed places what the event was shown.
    fake::clear_answers();
    sealed(&mut l, AT, "chest", &[], TABLE);
    unpack(&mut l, AT, None);
    assert_eq!(total(&filled(&l, AT, 27)), total(&rolled));
}

#[test]
fn a_cancelled_loot_event_leaves_the_container_empty() {
    fake::listen();
    fake::answer(ids::LOOT_GENERATE, vec![CANCELLED]);
    let mut l = world();
    sealed(&mut l, AT, "barrel", &[], TABLE);
    unpack(&mut l, AT, None);
    assert_eq!(total(&filled(&l, AT, 27)), 0);
    assert!(!l.block_entity(AT).unwrap().data.contains_key("LootTable"));
    fake::clear_answers();
}

#[test]
fn a_container_fills_only_once() {
    let mut l = world();
    sealed(&mut l, AT, "chest", &[], TABLE);
    let who = KillerGear::unknown(1);
    assert!(unpack(&mut l, AT, Some(&who)).is_some());
    let be = l.block_entity_mut(AT).unwrap();
    let Some(Tag::Compound(record)) = be.data.get("Paper.LootableData") else {
        panic!("the fill leaves its time");
    };
    assert!(record.contains_key("lastFill"));
    write_items(be, &vec![ItemStack::empty(); 27]);
    assert_eq!(unpack(&mut l, AT, Some(&who)), None);
    assert_eq!(total(&filled(&l, AT, 27)), 0);
}

#[test]
fn hoppers_and_comparators_roll_a_sealed_chest() {
    let mut l = world();
    l.put([0, 1, 0], "hopper", &[("facing", "down")]);
    sealed(&mut l, [0, 2, 0], "chest", &[], TABLE);
    l.run(12);
    assert!(
        total(&filled(&l, [0, 1, 0], 5)) > 0,
        "the hopper pulls loot"
    );

    let mut l = world();
    sealed(&mut l, [1, 1, 0], "chest", &[], TABLE);
    l.put([-1, 1, 0], "redstone_wire", &[]);
    l.put([0, 1, 0], "comparator", &[("facing", "east")]);
    l.run(4);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("true"));
    assert!(
        !l.block_entity([1, 1, 0])
            .unwrap()
            .data
            .contains_key("LootTable")
    );
}

#[test]
fn comparators_reach_past_a_solid_block_but_not_past_air() {
    for (between, rolled) in [("stone", true), ("air", false), ("glass", false)] {
        let mut l = world();
        sealed(&mut l, [2, 1, 0], "chest", &[], TABLE);
        l.put([1, 1, 0], between, &[]);
        l.put([0, 1, 0], "comparator", &[("facing", "east")]);
        l.run(4);
        let data = &l.block_entity([2, 1, 0]).unwrap().data;
        assert_eq!(!data.contains_key("LootTable"), rolled, "{between}");
    }
}

#[test]
fn a_dispenser_and_a_pot_give_their_loot() {
    let mut l = world();
    let table = "minecraft:chests/jungle_temple_dispenser";
    sealed(&mut l, AT, "dispenser", &[("facing", "east")], table);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
    assert_eq!(l.spawned.len(), 1, "an arrow flies out");
    assert!(total(&filled(&l, AT, 9)) > 0);

    let mut l = world();
    let table = "minecraft:pots/trial_chambers/corridor";
    sealed(&mut l, AT, "decorated_pot", &[], table);
    unpack(&mut l, AT, None);
    assert!(l.block_entity(AT).unwrap().data.contains_key("item"));
    l.put(AT, "air", &[]);
    assert!(total(&l.drops) > 0);
}
