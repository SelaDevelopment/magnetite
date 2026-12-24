// Tests of the events about the result slot of a station.

use super::*;
use crate::plugin_events::{fake, item, parse_item};
use magnetite_inventory::new_menu;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_text::Component;
use std::cell::RefCell;
use std::rc::Rc;

// The kinds plugins were asked about with the counts of the slots.
type Asked = Rc<RefCell<Vec<(i32, Vec<i32>)>>>;

fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).expect("item");
    ItemStack::new(id as i32, count)
}

#[test]
fn plugins_change_the_result_of_every_station() {
    let asked = Asked::default();
    let seen = asked.clone();
    fake::answer(ev::PREPARE_RESULT, move |payload| {
        let mut r = WireReader::new(payload);
        assert_eq!(r.int(), Some(7), "player");
        let kind = r.int().expect("kind");
        let n = r.int().expect("slots");
        let slots = (0..n).map(|_| parse_item(r.bytes().expect("slot")).count);
        seen.borrow_mut().push((kind, slots.collect()));
        let mut w = WireWriter::new();
        item(&mut w, &stack("diamond", 9));
        let mut out = vec![2];
        out.extend(w.finish());
        out
    });
    let stations = [
        (Kind::Smithing, 121, 3),
        (Kind::Grindstone, 118, 2),
        (Kind::Cartography, 120, 2),
        (Kind::Loom, 119, 3),
        (Kind::Stonecutter, 122, 1),
    ];
    let host = crate::fresh::fresh_tests::host("stations");
    for (kind, code, result) in stations {
        let mut menu = new_menu(3, kind, Component::text("station"));
        let before = inputs(&menu);
        prepare(&host, (7, None), &mut menu, before);
        assert!(asked.borrow().is_empty(), "nothing changed in {code}");
        let before = inputs(&menu);
        menu.own[0] = stack("stone", 4);
        prepare(&host, (7, None), &mut menu, before);
        let mut slots = vec![0; result + 1];
        slots[0] = 4;
        assert_eq!(asked.take(), [(code, slots)]);
        assert_eq!(menu.own[result], stack("diamond", 9));
    }
    fake::forget();
}

#[test]
fn plugin_writes_land_in_the_menu_an_event_is_about() {
    use crate::game::test_server::TestServer;
    use crate::plugin_menus::{Behind, op, publish};
    use magnetite_jvm::Host as _;
    let mut s = TestServer::new("menu-live");
    s.join(0, 1, false);
    s.tick();
    let host = s.game.host.clone();
    let id = *s.game.views.keys().next().expect("a player");
    let player = host.player(id).expect("the player");
    let mut menu = new_menu(3, Kind::Anvil, Component::text("station"));
    publish(&player, &menu, Behind::Nothing, -1);
    let told = host.clone();
    fake::answer(ev::PREPARE_RESULT, move |_| {
        let mut slot = WireWriter::new();
        slot.int(3).int(1);
        item(&mut slot, &stack("clay", 2));
        assert_eq!(told.player_menu(id, op::SLOT, &slot.finish()), 0);
        let mut cost = WireWriter::new();
        cost.int(3).int(2).int(17);
        assert_eq!(told.player_menu(id, op::FIELD, &cost.finish()), 0);
        let mut w = WireWriter::new();
        item(&mut w, &stack("diamond", 9));
        let mut out = vec![2];
        out.extend(w.finish());
        out
    });
    let before = inputs(&menu);
    menu.own[0] = stack("stone", 4);
    prepare(&host, (id, None), &mut menu, before);
    fake::forget();
    assert_eq!(menu.own[0], stack("stone", 4));
    assert_eq!(menu.own[1], stack("clay", 2));
    assert_eq!(menu.own[2], stack("diamond", 9));
    assert_eq!((menu.x.cost, menu.data[0]), (17, 17));
    assert!(host.menu_ops.lock().is_empty(), "nothing waits");
}

#[test]
fn plugins_choose_what_a_crafter_shows() {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = asked.clone();
    fake::answer(ev::PREPARE_CRAFT, move |payload| {
        let mut r = WireReader::new(payload);
        assert_eq!((r.int(), r.int()), (Some(7), Some(124)));
        let shown = parse_item(r.bytes().expect("result"));
        let n = r.int().expect("cells");
        let cells = (0..n).map(|_| parse_item(r.bytes().expect("cell")).count);
        seen.borrow_mut().push((shown, cells.sum::<i32>()));
        let mut w = WireWriter::new();
        item(&mut w, &stack("diamond", 9));
        let mut out = vec![2];
        out.extend(w.finish());
        out
    });
    let mut menu = new_menu(3, Kind::Crafter, Component::text("crafter"));
    crafter_changed(7, &mut menu);
    assert!(asked.borrow().is_empty(), "an empty crafter asks nothing");
    menu.own[4] = stack("oak_log", 2);
    menu.slots_changed();
    let planks = stack("oak_planks", 4);
    assert_eq!(menu.own[9], planks);
    crafter_changed(7, &mut menu);
    assert_eq!(asked.take(), [(planks, 2)]);
    // The choice stays until the items change.
    menu.slots_changed();
    crafter_changed(7, &mut menu);
    assert_eq!(menu.own[9], stack("diamond", 9));
    assert!(asked.borrow().is_empty());
    menu.own[4] = ItemStack::empty();
    menu.slots_changed();
    assert!(menu.own[9].is_empty());
    fake::forget();
}

#[test]
fn only_plugins_offer_more_to_an_enchanted_item() {
    let host = crate::fresh::fresh_tests::host("enchanted-twice");
    let enchanted = || {
        let mut menu = new_menu(3, Kind::Enchanting, Component::text("table"));
        menu.creative = true;
        let list = vec![EnchantmentLevel {
            enchantment: 0,
            level: 1,
        }];
        let before = Some(Inputs {
            own: menu.own[..2].to_vec(),
            text: None,
        });
        menu.own[0] = stack("diamond_sword", 1);
        inv::enchant_apply(&mut menu, 0, list);
        prepare(&host, (7, None), &mut menu, before);
        menu
    };
    let menu = enchanted();
    assert!((0..3).all(|row| inv::enchant_list(&menu, row).is_none()));
    fake::answer(ev::PREPARE_ENCHANT, |_| {
        let mut w = WireWriter::new();
        for level in 1..=3 {
            w.str("minecraft:unbreaking").int(level).int(5 * level);
        }
        let mut out = vec![2];
        out.extend(w.finish());
        out
    });
    let mut menu = enchanted();
    fake::forget();
    assert_eq!(menu.x.costs, [5, 10, 15]);
    assert!(inv::enchant_list(&menu, 2).is_some());
    inv::enchant_reseed(&mut menu, 9);
    assert_eq!((menu.x.costs, menu.data[3]), ([5, 10, 15], 9));
}
