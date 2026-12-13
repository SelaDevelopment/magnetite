use crate::entity::{Entity, spawned};
use crate::mob::{equip, new_mob};
use crate::{Rng, Vec3};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;

fn item(name: &str, count: i32) -> ItemStack {
    ItemStack::new(
        magnetite_data::registries::ITEM.id(name).unwrap() as i32,
        count,
    )
}

fn name(s: &ItemStack) -> &'static str {
    magnetite_data::registries::ITEM
        .name(s.item as u32)
        .unwrap_or("?")
}

fn mob(kind: &str) -> Entity<()> {
    let info = magnetite_data::entities::by_name(kind).unwrap();
    spawned(new_mob(1, info, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap())
}

#[test]
fn worn_slots_check_the_item_and_hands_take_anything() {
    let mut z = mob("zombie");
    let fx = &mut Vec::new();
    assert!(
        z.set_slot_item(103, item("stone", 1), fx),
        "heads take any item"
    );
    assert!(!z.set_slot_item(102, item("stone", 1), fx));
    assert!(z.set_slot_item(102, item("iron_chestplate", 1), fx));
    assert!(z.set_slot_item(98, item("dirt", 5), fx));
    assert_eq!(
        name(&z.equipment(equip::CHEST)),
        "minecraft:iron_chestplate"
    );
    assert_eq!(z.slot_item(98).map(|s| s.count), Some(5));
    assert_eq!(z.slot_item(300), None, "zombies have no inventory");
    assert_eq!(z.slot_item(499), None);
}

#[test]
fn saddles_need_a_mob_that_can_wear_them() {
    let mut pig = mob("pig");
    let fx = &mut Vec::new();
    assert!(pig.set_slot_item(106, item("saddle", 1), fx));
    assert!(!pig.set_slot_item(106, item("diamond", 1), fx));
    let mut baby = mob("pig");
    baby.apply_age(-24000);
    assert!(
        !baby.set_slot_item(106, item("saddle", 1), fx),
        "babies take no saddle"
    );
    let mut donkey = mob("donkey");
    assert!(
        !donkey.set_slot_item(106, item("saddle", 1), fx),
        "untamed donkeys take no saddle"
    );
}

#[test]
fn a_donkey_chest_comes_and_goes_through_slot_499() {
    let mut d = mob("donkey");
    let fx = &mut Vec::new();
    assert_eq!(d.slot_item(499).map(|s| s.is_empty()), Some(true));
    assert!(!d.set_slot_item(499, item("stone", 1), fx));
    assert!(d.set_slot_item(499, item("chest", 1), fx));
    assert!(d.has_chest());
    assert!(d.set_slot_item(500, item("apple", 3), fx));
    assert_eq!(d.slot_item(500).map(|s| name(&s)), Some("minecraft:apple"));
    assert!(d.set_slot_item(499, ItemStack::empty(), fx));
    assert!(!d.has_chest());
    assert_eq!(d.slot_item(500), None);
}

#[test]
fn piglin_inventories_save_load_and_drop() {
    let mut p = mob("piglin");
    let fx = &mut Vec::new();
    assert!(p.set_slot_item(300, item("gold_ingot", 70), fx));
    assert!(p.set_slot_item(307, item("gold_ingot", 10), fx));
    assert_eq!(
        p.slot_item(300).map(|s| s.count),
        Some(64),
        "a slot holds one full stack"
    );
    assert_eq!(p.slot_item(308), None);
    let mut tag = Compound::new();
    p.save_carried(&mut tag);
    let mut q = mob("piglin");
    q.load_carried(&tag);
    let loaded = q.carried_items().unwrap();
    assert_eq!(loaded[0].count, 64);
    assert_eq!(
        loaded[1].count, 10,
        "a full stack leaves the rest for the next slot"
    );
    let mut drops = Vec::new();
    q.drop_carried(&mut drops);
    assert_eq!(drops.len(), 2);
    assert!(q.carried_items().unwrap().iter().all(ItemStack::is_empty));
}

#[test]
fn armor_stands_and_frames_have_their_own_slots() {
    let fx = &mut Vec::new();
    let mut stand = crate::stand::new_stand(2, Vec3::new(0.5, 0.0, 0.5), Rng::new(1));
    assert!(stand.set_slot_item(103, item("pumpkin", 1), fx));
    assert!(!stand.set_slot_item(102, item("pumpkin", 1), fx));
    assert_eq!(
        stand.slot_item(103).map(|s| name(&s)),
        Some("minecraft:pumpkin")
    );
    assert_eq!(stand.slot_item(105), Some(ItemStack::empty()));
    assert!(!stand.set_slot_item(105, item("diamond_horse_armor", 1), fx));
    let mut frame = crate::hanging::new_frame(3, false, [0, 1, 0], 2, Rng::new(1));
    assert!(frame.set_slot_item(0, item("compass", 4), fx));
    assert_eq!(
        frame.slot_item(0).map(|s| s.count),
        Some(1),
        "frames hold one item"
    );
    assert_eq!(frame.slot_item(1), None);
}
