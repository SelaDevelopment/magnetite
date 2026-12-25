// Shift clicks and collecting in menus with work slots.

use crate::Menu;
use crate::menu::{Event, Kind};
use crate::stack::make;
use magnetite_protocol::types::{ComponentValue, EnchantmentLevel};
use magnetite_text::Component;

fn open(kind: Kind) -> Menu {
    crate::new_menu(1, kind, Component::default())
}

// Own slots before the player inventory.
fn first(m: &Menu) -> usize {
    m.len() - 36
}

#[test]
fn a_full_input_slot_stops_the_shift_click() {
    let mut m = open(Kind::Furnace(0));
    let main = first(&m);
    m.own[0] = make("minecraft:iron_ore", 64);
    m.inv[9] = make("minecraft:gold_ore", 5);
    m.inv[10] = make("minecraft:stick", 5);
    m.quick_move(main);
    assert_eq!(m.inv[9].count, 5, "the ore stays");
    m.own[1] = make("minecraft:coal", 64);
    m.quick_move(main + 1);
    assert_eq!(m.inv[10].count, 5, "the fuel stays");
    m.inv[11] = make("minecraft:apple", 5);
    m.quick_move(main + 2);
    assert_eq!(m.inv[0].count, 5, "other items change rows");
}

#[test]
fn trades_take_no_payment_by_shift_click_and_collect_nothing() {
    let mut m = open(Kind::Merchant);
    let main = first(&m);
    m.inv[9] = make("minecraft:emerald", 5);
    m.quick_move(main);
    assert!(m.own[0].is_empty());
    assert_eq!(m.inv[0].count, 5);
    m.carried = make("minecraft:emerald", 1);
    m.click(main as i32 + 5, 0, 6);
    assert_eq!((m.carried.count, m.inv[0].count), (1, 5));
}

#[test]
fn a_crafted_rest_without_room_is_dropped() {
    let mut m = open(Kind::Crafting);
    for slot in &mut m.inv[..36] {
        *slot = make("minecraft:dirt", 64);
    }
    m.inv[20] = make("minecraft:oak_planks", 62);
    m.own[1] = make("minecraft:oak_log", 1);
    m.slots_changed();
    assert_eq!(m.own[0].count, 4);
    m.events.clear();
    m.quick_move(0);
    assert_eq!(m.inv[20].count, 64);
    let dropped = m.events.iter().find_map(|e| match e {
        Event::Drop(s) => Some(s.count),
        _ => None,
    });
    assert_eq!(dropped, Some(2));
}

#[test]
fn anvils_drop_letters_no_name_may_have() {
    let mut m = open(Kind::Anvil);
    m.own[0] = make("minecraft:stick", 1);
    crate::anvil_rename(&mut m, "a\u{a7}b\u{7f}\nc");
    assert_eq!(m.x.text.as_deref(), Some("abc"));
    // A letter outside the basic plane counts twice.
    crate::anvil_rename(&mut m, &"\u{1f600}".repeat(26));
    assert_eq!(m.x.text.as_deref(), Some("abc"));
    crate::anvil_rename(&mut m, &"\u{1f600}".repeat(25));
    assert_ne!(m.x.text.as_deref(), Some("abc"));
}

#[test]
fn an_enchanted_book_keeps_its_name() {
    let mut m = open(Kind::Enchanting);
    m.creative = true;
    let mut book = make("minecraft:book", 1);
    let name = ComponentValue::Text(Component::text("Notes"));
    crate::stack::set_component(&mut book, "custom_name", name.clone());
    m.own[0] = book;
    let list = vec![EnchantmentLevel {
        enchantment: 0,
        level: 1,
    }];
    crate::enchant_apply(&mut m, 0, list);
    assert!(crate::stack::is(&m.own[0], "minecraft:enchanted_book"));
    let kept = crate::stack::component(&m.own[0], "custom_name");
    assert_eq!(kept, Some(&name));
}

#[test]
fn an_enchanted_item_gets_no_more_offers() {
    let mut m = open(Kind::Enchanting);
    m.creative = true;
    m.x.levels = 15;
    m.own[0] = make("minecraft:diamond_sword", 1);
    m.slots_changed();
    assert!(m.x.costs.iter().all(|c| *c > 0));
    assert!(m.button(2));
    let once = m.own[0].clone();
    assert!(crate::stack::is_enchanted(&once));
    assert_eq!((m.x.costs, m.x.clue), ([0; 3], [-1; 3]));
    crate::enchant_reseed(&mut m, 77);
    assert_eq!((m.data[..4].to_vec(), m.x.seed), (vec![0, 0, 0, 77], 77));
    m.x.costs = [1, 1, 1];
    for row in 0..3 {
        assert!(!m.button(row), "old prices count for nothing");
    }
    assert_eq!(m.own[0], once);
    m.put(0, make("minecraft:diamond_sword", 1));
    assert!(m.x.costs.iter().all(|c| *c > 0));
}
