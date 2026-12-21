// Crafters that hand out items and what comparators read.

use super::container::{read_items, write_items};
use super::eject::crafter_eject;
use super::testlevel::TestLevel;
use crate::level::{EntityRef, Level, Pos};
use crate::ticking::testlevel::stack;
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;

const AT: Pos = [0, 1, 0];
const FRONT: Pos = [1, 1, 0];

// A crafter that looks east at a block.
fn world(front: &str) -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-4..=4, -4..=4);
    l.put(AT, "crafter", &[("orientation", "east_up")]);
    l.put(FRONT, front, &[]);
    l
}

fn eject(l: &mut TestLevel, item: ItemStack) -> bool {
    let s = l.block(AT);
    crafter_eject(l, AT, s, item)
}

fn counts(l: &TestLevel, at: Pos, size: usize) -> Vec<i32> {
    let be = l.block_entity(at).expect("a container");
    read_items(be, size).iter().map(|i| i.count).collect()
}

// Counts of the items thrown into the world.
fn thrown(l: &TestLevel) -> Vec<i64> {
    let item = |e: &&(String, [f64; 3], magnetite_nbt::Compound)| e.0 == "minecraft:item";
    let count = |e: &(String, [f64; 3], magnetite_nbt::Compound)| {
        let item = e.2.get("Item").and_then(Tag::as_compound)?;
        item.get("count").and_then(Tag::as_i64)
    };
    l.spawned.iter().filter(item).filter_map(count).collect()
}

fn cart(kind: &str) -> EntityRef {
    EntityRef {
        id: 9,
        kind: kind.to_owned(),
        pos: [1.5, 1.1, 0.5],
        living: false,
        spectator: false,
        ignores_triggers: false,
        on_ground: true,
    }
}

// What a comparator reads from the block in front of it.
fn signal(l: &mut TestLevel) -> i32 {
    l.put(AT, "air", &[]);
    l.put([-1, 1, 0], "redstone_wire", &[]);
    l.put(AT, "comparator", &[("facing", "east")]);
    l.run(4);
    l.int([-1, 1, 0], "power")
}

#[test]
fn crafted_items_go_into_the_container_in_front() {
    let mut l = world("chest");
    assert!(!eject(&mut l, stack("minecraft:oak_planks", 4)));
    assert_eq!(counts(&l, FRONT, 27)[0], 4);
    assert!(thrown(&l).is_empty());
}

#[test]
fn what_a_full_container_refuses_flies_out() {
    let mut l = world("chest");
    let mut items = vec![stack("minecraft:dirt", 64); 27];
    items[5] = stack("minecraft:oak_planks", 62);
    write_items(l.block_entity_mut(FRONT).expect("a chest"), &items);
    assert!(eject(&mut l, stack("minecraft:oak_planks", 4)));
    assert_eq!(counts(&l, FRONT, 27)[5], 64);
    assert_eq!(thrown(&l), [2]);
}

#[test]
fn a_crafter_fills_the_next_one_evenly() {
    let mut l = world("crafter");
    assert!(!eject(&mut l, stack("minecraft:stick", 4)));
    assert_eq!(counts(&l, FRONT, 9), [1, 1, 1, 1, 0, 0, 0, 0, 0]);
}

#[test]
fn a_composter_takes_one_of_the_crafted_items() {
    let mut l = world("composter");
    assert!(eject(&mut l, stack("minecraft:cake", 3)));
    assert_eq!(l.int(FRONT, "level"), 0, "it only takes items from above");
    l.spawned.clear();
    let above = [1, 2, 0];
    l.put(above, "crafter", &[("orientation", "down_east")]);
    let s = l.block(above);
    assert!(crafter_eject(&mut l, above, s, stack("minecraft:cake", 3)));
    assert_eq!(l.int(FRONT, "level"), 1);
    assert_eq!(thrown(&l), [2]);
}

#[test]
fn crafted_items_without_a_container_fly_out() {
    let mut l = world("air");
    assert!(eject(&mut l, stack("minecraft:stick", 4)));
    assert_eq!(thrown(&l), [4]);
}

#[test]
fn comparators_read_carts_on_detector_rails() {
    let mut l = world("detector_rail");
    let chest = cart("minecraft:chest_minecart");
    l.mobs.push(chest.clone());
    let mut items = vec![ItemStack::empty(); 27];
    items[0] = stack("minecraft:dirt", 1);
    l.holds = vec![(chest.id, items)];
    let s = l.block(FRONT);
    crate::behaviour(s).entity_inside(&mut l, s, FRONT, &chest);
    assert_eq!(signal(&mut l), 1);
    // The result of a command cart comes first.
    let mut command = cart("minecraft:command_block_minecart");
    command.id = 10;
    l.mobs.push(command);
    l.successes = vec![(10, 7)];
    assert_eq!(signal(&mut l), 7);
}

#[test]
fn chests_under_a_cat_give_no_signal() {
    let mut l = world("chest");
    let full = vec![stack("minecraft:dirt", 64); 27];
    write_items(l.block_entity_mut(FRONT).expect("a chest"), &full);
    l.cat = true;
    assert_eq!(signal(&mut l), 0);
    l.cat = false;
    assert_eq!(signal(&mut l), 15);
}

#[test]
fn a_shut_half_keeps_a_double_chest_silent() {
    let mut l = world("air");
    let half = |side| [("facing", "east"), ("type", side)];
    l.put(FRONT, "chest", &half("left"));
    l.put([1, 1, 1], "chest", &half("right"));
    let full = vec![stack("minecraft:dirt", 64); 27];
    for at in [FRONT, [1, 1, 1]] {
        write_items(l.block_entity_mut(at).expect("a chest"), &full);
    }
    assert_eq!(signal(&mut l), 15);
    l.put([1, 2, 1], "stone", &[]);
    assert_eq!(signal(&mut l), 0);
}

#[test]
fn note_blocks_play_the_sound_of_the_head_above() {
    let mut l = world("note_block");
    l.put([1, 2, 0], "player_head", &[]);
    let head = l.block_entity_mut([1, 2, 0]).expect("a head");
    let sound = Tag::String("minecraft:entity.cow.ambient".into());
    head.data.insert("note_block_sound".into(), sound);
    l.put([2, 1, 0], "redstone_block", &[]);
    l.run(2);
    let heard = |s: &String| s == "minecraft:entity.cow.ambient";
    assert!(l.sounds.iter().any(heard), "{:?}", l.sounds);
}
