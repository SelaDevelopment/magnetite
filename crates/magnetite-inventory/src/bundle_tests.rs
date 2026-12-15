// Bundles in menu slots and on the cursor.

use super::Bundle;
use crate::stack::{item_name, make};
use crate::{Event, Kind, Menu, new_menu};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

fn chest(there: ItemStack, held: ItemStack) -> Menu {
    let mut m = new_menu(1, Kind::Generic(3), Component::text("Chest"));
    m.put(0, there);
    m.carried = held;
    m
}

fn inside(s: &ItemStack) -> Vec<(&'static str, i32)> {
    let b = Bundle::open(s).expect("a bundle");
    b.items
        .iter()
        .map(|i| (item_name(i.item), i.count))
        .collect()
}

#[test]
fn a_bundle_holds_one_stack_of_mixed_items() {
    let mut b = Bundle::open(&make("minecraft:bundle", 1)).expect("a bundle");
    let mut stone = make("minecraft:stone", 40);
    assert_eq!(b.insert(&mut stone), 40);
    assert!(stone.is_empty());
    let mut pearls = make("minecraft:ender_pearl", 16);
    assert_eq!(
        b.insert(&mut pearls),
        6,
        "one pearl takes the space of four stones"
    );
    assert_eq!(pearls.count, 10);
    assert_eq!(b.insert(&mut make("minecraft:shulker_box", 1)), 0);
    assert_eq!(b.insert(&mut make("minecraft:diamond_sword", 1)), 0);
    assert!(Bundle::open(&make("minecraft:stone", 1)).is_none());
}

#[test]
fn a_bundle_in_a_bundle_takes_more_space() {
    let mut inner = make("minecraft:bundle", 1);
    let mut b = Bundle::open(&inner).expect("a bundle");
    b.insert(&mut make("minecraft:stone", 32));
    b.close(&mut inner);
    let mut outer = Bundle::open(&make("minecraft:bundle", 1)).expect("a bundle");
    assert_eq!(outer.insert(&mut inner), 1);
    assert_eq!(outer.insert(&mut make("minecraft:stone", 64)), 28);
}

#[test]
fn clicks_fill_and_empty_bundles() {
    let mut m = chest(make("minecraft:stone", 10), make("minecraft:bundle", 1));
    m.click(0, 0, 0);
    assert!(m.get(0).is_empty());
    assert_eq!(inside(&m.carried), [("minecraft:stone", 10)]);
    assert!(matches!(m.events[..], [Event::Bundle(_, true)]));
    m.put(1, make("minecraft:dirt", 3));
    m.click(1, 0, 0);
    m.click(2, 1, 0);
    assert_eq!(
        item_name(m.get(2).item),
        "minecraft:dirt",
        "the newest first"
    );
    assert_eq!(inside(&m.carried), [("minecraft:stone", 10)]);
    // The bundle goes into a slot and gives its stones back.
    m.click(1, 0, 0);
    assert!(m.carried.is_empty());
    m.click(1, 1, 0);
    assert_eq!(
        (item_name(m.carried.item), m.carried.count),
        ("minecraft:stone", 10)
    );
    m.click(1, 0, 0);
    assert!(m.carried.is_empty());
    assert_eq!(inside(m.get(1)), [("minecraft:stone", 10)]);
}

#[test]
fn the_picked_item_leaves_the_bundle_first() {
    let mut held = make("minecraft:bundle", 1);
    let mut b = Bundle::open(&held).expect("a bundle");
    for name in ["minecraft:stone", "minecraft:dirt", "minecraft:sand"] {
        b.insert(&mut make(name, 1));
    }
    b.close(&mut held);
    let mut m = chest(held, ItemStack::empty());
    let pick = m.pick_in_bundle(0, 2).expect("a pick");
    assert_eq!(pick.before.0, -1);
    assert_eq!(
        (pick.now.0, item_name(pick.now.1.item)),
        (2, "minecraft:stone")
    );
    m.click(0, 1, 0);
    assert_eq!(item_name(m.carried.item), "minecraft:stone");
    let pick = m.pick_in_bundle(0, 1).expect("a pick");
    assert_eq!(pick.before.0, -1, "taking an item drops the pick");
    let again = m.pick_in_bundle(0, 1).expect("a pick");
    assert_eq!((again.before.0, again.now.0), (1, -1));
    assert!(m.pick_in_bundle(1, 0).is_none());
}

#[test]
fn cursed_armor_stays_on() {
    use crate::stack::set_enchantments;
    use magnetite_protocol::types::EnchantmentLevel;
    let mut m = crate::inventory_menu(0);
    let mut helmet = make("minecraft:iron_helmet", 1);
    let curse = magnetite_data::network::registry("minecraft:enchantment")
        .and_then(|r| r.id_of("minecraft:binding_curse"))
        .expect("the curse") as i32;
    let list = vec![EnchantmentLevel {
        enchantment: curse,
        level: 1,
    }];
    set_enchantments(&mut helmet, list, false);
    m.put(5, helmet);
    m.click(5, 0, 0);
    assert!(m.carried.is_empty());
    assert_eq!(m.action(5, 0, 0), "NOTHING");
    m.creative = true;
    m.click(5, 0, 0);
    assert!(!m.carried.is_empty());
}
