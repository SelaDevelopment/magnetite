// Plugin events of note blocks and dispensers through the fake hooks, which answer per thread.

use super::container::{read_items, write_items};
use super::testlevel::TestLevel;
use crate::level::{Level, Pos};
use crate::ticking::testlevel::stack;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;

fn world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn dispenser(l: &mut TestLevel, pos: Pos, item: ItemStack) {
    l.put(pos, "dispenser", &[("facing", "east")]);
    let mut items = vec![ItemStack::empty(); 9];
    items[0] = item;
    write_items(l.block_entity_mut(pos).unwrap(), &items);
}

fn first_count(l: &TestLevel, pos: Pos) -> i32 {
    read_items(l.block_entity(pos).unwrap(), 9)[0].count
}

fn fire(l: &mut TestLevel) {
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
}

fn motion(data: &magnetite_nbt::Compound) -> Vec<f64> {
    match data.get("Motion") {
        Some(Tag::List(v)) => v
            .iter()
            .filter_map(|t| match t {
                Tag::Double(d) => Some(*d),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn dispense_payloads() -> Vec<Vec<u8>> {
    fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::BLOCK_DISPENSE)
        .map(|(_, p)| p)
        .collect()
}

#[test]
fn a_cancelled_note_stays_silent_and_a_changed_one_plays_it() {
    fake::listen();
    fake::answer(ids::NOTE_PLAY, vec![CANCELLED]);
    let mut l = world();
    l.put([0, 1, 0], "note_block", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(1);
    assert!(
        !l.sounds.iter().any(|s| s.contains("note_block")),
        "{:?}",
        l.sounds
    );
    let fired = fake::fired();
    let (_, payload) = fired
        .iter()
        .find(|(k, _)| *k == ids::NOTE_PLAY)
        .expect("a note event");
    let mut r = fake::read(payload);
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
    assert_eq!(r.str().as_deref(), Some("harp"));
    assert_eq!(r.int(), Some(0));

    fake::clear_answers();
    fake::answer_with(ids::NOTE_PLAY, 0, |p| {
        p.str("bell").int(5);
    });
    l.put([1, 1, 0], "air", &[]);
    l.run(1);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(1);
    fake::clear_answers();
    fake::fired();
    assert!(
        l.sounds
            .iter()
            .any(|s| s == "minecraft:block.note_block.bell"),
        "{:?}",
        l.sounds
    );
}

#[test]
fn a_cancelled_dispense_keeps_the_item() {
    fake::listen();
    fake::answer(ids::BLOCK_DISPENSE, vec![CANCELLED]);
    let mut l = world();
    dispenser(&mut l, [0, 1, 0], stack("minecraft:snowball", 2));
    fire(&mut l);
    fake::clear_answers();
    assert!(l.spawned.is_empty(), "{:?}", l.spawned);
    assert_eq!(first_count(&l, [0, 1, 0]), 2);
    let payloads = dispense_payloads();
    assert_eq!(payloads.len(), 1);
    let mut r = fake::read(&payloads[0]);
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
    let item = r.item().expect("the dispensed item");
    assert_eq!(
        (item.item, item.count),
        (stack("minecraft:snowball", 1).item, 1)
    );
    assert_eq!(
        (r.double(), r.double(), r.double()),
        (Some(1.0), Some(0.0), Some(0.0))
    );
}

#[test]
fn a_changed_velocity_aims_the_projectile() {
    fake::listen();
    let one = stack("minecraft:snowball", 1);
    fake::answer_with(ids::BLOCK_DISPENSE, 0, |p| {
        p.item(&one).vec([0.0, 1.0, 0.0]);
    });
    let mut l = world();
    dispenser(&mut l, [0, 1, 0], stack("minecraft:snowball", 2));
    fire(&mut l);
    fake::clear_answers();
    fake::fired();
    let (kind, _, data) = l.spawned.first().expect("a snowball");
    assert_eq!(kind, "minecraft:snowball");
    let m = motion(data);
    assert!(m[1] > 1.0 && m[0].abs() < 0.2, "{m:?}");
    assert_eq!(first_count(&l, [0, 1, 0]), 1);
}

#[test]
fn a_dropped_item_takes_the_changed_motion() {
    fake::listen();
    let one = stack("minecraft:stick", 1);
    fake::answer_with(ids::BLOCK_DISPENSE, 0, |p| {
        p.item(&one).vec([0.0, 0.5, 0.0]);
    });
    let mut l = world();
    dispenser(&mut l, [0, 1, 0], stack("minecraft:stick", 3));
    fire(&mut l);
    fake::clear_answers();
    fake::fired();
    let (kind, _, data) = l.spawned.first().expect("an item");
    assert_eq!(kind, "minecraft:item");
    assert_eq!(motion(data), vec![0.0, 0.5, 0.0]);
    assert_eq!(first_count(&l, [0, 1, 0]), 2);
}

#[test]
fn a_swapped_item_dispenses_with_its_own_behaviour() {
    fake::listen();
    let ball = stack("minecraft:snowball", 1);
    fake::answer_with(ids::BLOCK_DISPENSE, 0, |p| {
        p.item(&ball).vec([0.1, 0.2, 0.0]);
    });
    let mut l = world();
    dispenser(&mut l, [0, 1, 0], stack("minecraft:stick", 3));
    fire(&mut l);
    fake::clear_answers();
    assert_eq!(dispense_payloads().len(), 1, "the swap asks once");
    let kinds: Vec<&str> = l.spawned.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(kinds, ["minecraft:snowball"]);
    assert_eq!(first_count(&l, [0, 1, 0]), 3, "the stick stays like Paper");
}
