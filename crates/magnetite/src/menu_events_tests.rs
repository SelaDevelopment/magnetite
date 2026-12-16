// Tests of the events about the result slot of a station.

use super::*;
use crate::plugin_events::{fake, item, parse_item};
use magnetite_inventory::new_menu;
use magnetite_jvm::events as ev;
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
        (Kind::Smithing, 1, 3),
        (Kind::Grindstone, 2, 2),
        (Kind::Cartography, 3, 2),
        (Kind::Loom, 4, 3),
        (Kind::Stonecutter, 5, 1),
    ];
    for (kind, code, result) in stations {
        let mut menu = new_menu(3, kind, Component::text("station"));
        let before = inputs(&menu);
        prepare(7, None, &mut menu, before);
        assert!(asked.borrow().is_empty(), "nothing changed in {code}");
        let before = inputs(&menu);
        menu.own[0] = stack("stone", 4);
        prepare(7, None, &mut menu, before);
        let mut slots = vec![0; result + 1];
        slots[0] = 4;
        assert_eq!(asked.take(), [(code, slots)]);
        assert_eq!(menu.own[result], stack("diamond", 9));
    }
    fake::forget();
}
