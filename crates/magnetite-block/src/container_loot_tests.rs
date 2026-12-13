// Loot containers that blocks and breaking open without a player.

use super::unpack;
use crate::level::{Level, Pos};
use crate::redstone::container::read_items;
use crate::redstone::testlevel::TestLevel;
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
    assert_eq!(unpack(&mut l, AT, 0.0).as_deref(), Some(TABLE));
    let loot = filled(&l, AT, 27);
    assert!(total(&loot) > 0);
    assert!(!l.block_entity(AT).unwrap().data.contains_key("LootTable"));
    assert_eq!(unpack(&mut l, AT, 0.0), None, "a table rolls once");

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
    unpack(&mut l, AT, 0.0);
    assert!(l.block_entity(AT).unwrap().data.contains_key("item"));
    l.put(AT, "air", &[]);
    assert!(total(&l.drops) > 0);
}
