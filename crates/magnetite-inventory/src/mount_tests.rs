// Shift clicks and slot rules of the mount menu.

use crate::menu::{Kind, MountFacts};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

fn stack(name: &str, n: i32) -> ItemStack {
    ItemStack::new(magnetite_data::registries::ITEM.id(name).unwrap() as i32, n)
}

fn donkey_menu() -> crate::Menu {
    let mut m = crate::new_menu(1, Kind::Mount(5), Component::default());
    m.x.mount = MountFacts {
        kind: magnetite_data::entities::by_name("donkey").unwrap().id,
        saddle: true,
        body: false,
    };
    m
}

#[test]
fn a_donkey_menu_has_saddle_armor_chest_and_player_slots() {
    let m = donkey_menu();
    assert_eq!(m.own.len(), 2 + 15);
    assert_eq!(m.len(), 2 + 15 + 36);
    assert!(m.may_place(0, &stack("minecraft:saddle", 1)));
    assert!(!m.may_place(1, &stack("minecraft:iron_horse_armor", 1)));
    assert!(!m.may_place(0, &stack("minecraft:apple", 1)));
}

#[test]
fn shift_clicks_go_to_the_saddle_then_the_chest() {
    let mut m = donkey_menu();
    let first = m.own.len();
    m.inv[9] = stack("minecraft:saddle", 1);
    m.inv[10] = stack("minecraft:apple", 5);
    m.quick_move(first);
    assert_eq!(m.own[0].count, 1, "the saddle went on");
    m.quick_move(first + 1);
    assert_eq!(m.own[2].count, 5, "the apples went into the chest");
    m.quick_move(2);
    assert!(m.own[2].is_empty(), "back out to the player");
}

#[test]
fn a_horse_takes_armor_and_has_no_chest() {
    let mut m = crate::new_menu(1, Kind::Mount(0), Component::default());
    m.x.mount = MountFacts {
        kind: magnetite_data::entities::by_name("horse").unwrap().id,
        saddle: true,
        body: true,
    };
    let first = m.own.len();
    assert_eq!(first, 2);
    m.inv[9] = stack("minecraft:diamond_horse_armor", 1);
    m.quick_move(first);
    assert_eq!(m.own[1].count, 1);
    m.inv[10] = stack("minecraft:apple", 1);
    m.quick_move(first + 1);
    assert!(
        m.inv[10].is_empty(),
        "moved between the inventory and the hotbar"
    );
}
