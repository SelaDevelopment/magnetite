// Menu behaviour tests over the public API.

use magnetite_inventory::stack::{self, make};
use magnetite_inventory::{Event, Kind, Menu, new_menu};
use magnetite_text::Component;

fn menu(kind: Kind) -> Menu {
    let mut m = new_menu(1, kind, Component::default());
    m.broadcast_full();
    m
}

#[test]
fn chest_shift_click_both_ways() {
    let mut m = menu(Kind::Generic(3));
    m.inv[0] = make("minecraft:stone", 20);
    // The hotbar starts after the 27 chest slots and 27 main slots.
    m.click(27 + 27, 0, 1);
    assert_eq!(m.own[0].count, 20);
    assert!(m.inv[0].is_empty());
    m.click(0, 0, 1);
    assert!(m.own[0].is_empty());
    // Shift click from a chest fills the hotbar slots from the end.
    assert_eq!(m.inv[8].count, 20);
}

#[test]
fn crafting_shift_click_crafts_all() {
    let mut m = menu(Kind::Crafting);
    m.inv[0] = make("minecraft:oak_planks", 8);
    m.click(37, 0, 0);
    m.click(1, 0, 0);
    // One stack of eight planks in one cell crafts nothing.
    let mut m = menu(Kind::Crafting);
    m.own[1] = make("minecraft:oak_planks", 3);
    m.own[4] = make("minecraft:oak_planks", 3);
    m.slots_changed();
    assert_eq!(stack::item_name(m.get(0).item), "minecraft:stick");
    m.click(0, 0, 1);
    let sticks: i32 = m
        .inv
        .iter()
        .filter(|s| stack::is(s, "minecraft:stick"))
        .map(|s| s.count)
        .sum();
    assert_eq!(sticks, 12);
}

#[test]
fn furnace_result_gives_experience() {
    let mut m = menu(Kind::Furnace(0));
    m.own[2] = make("minecraft:iron_ingot", 3);
    m.x.recipes_used = vec![("minecraft:iron_ingot_from_smelting_raw_iron".into(), 3)];
    m.click(2, 0, 0);
    assert_eq!(m.carried.count, 3);
    let used = m.events.iter().find_map(|e| match e {
        Event::Smelted(taken, used) => Some((taken.count, used.clone())),
        _ => None,
    });
    let (taken, used) = used.expect("the furnace event");
    assert_eq!(taken, 3);
    assert!(m.x.recipes_used.is_empty());
    let worth = |roll: f32| magnetite_inventory::furnace::experience(&used, || roll);
    assert_eq!((worth(0.0), worth(0.99)), (vec![3], vec![2]));
}

#[test]
fn anvil_repairs_with_material_and_enforces_levels() {
    let mut m = menu(Kind::Anvil);
    let mut sword = make("minecraft:iron_sword", 1);
    stack::set_damage(&mut sword, 100);
    m.own[0] = sword;
    m.own[1] = make("minecraft:iron_ingot", 2);
    m.slots_changed();
    assert!(!m.own[2].is_empty());
    assert!(stack::damage(&m.own[2]) < 100);
    m.player_level = 0;
    m.click(2, 0, 0);
    assert!(m.carried.is_empty(), "no levels so no result");
    m.player_level = 10;
    m.click(2, 0, 0);
    assert!(!m.carried.is_empty());
}

#[test]
fn enchanting_table_offers_and_applies() {
    let mut m = menu(Kind::Enchanting);
    m.x.levels = 15;
    m.x.seed = 12345;
    m.player_level = 30;
    m.own[0] = make("minecraft:diamond_sword", 1);
    m.own[1] = make("minecraft:lapis_lazuli", 3);
    m.slots_changed();
    assert!(m.x.costs[2] > 0);
    assert!(m.button(2));
    assert!(stack::is_enchanted(&m.own[0]));
    assert_eq!(m.own[1].count, 0);
}

#[test]
fn only_a_picked_up_result_counts_as_made_at_smithing_tables_and_stonecutters() {
    let made = |kind: Kind, shift: i32| {
        let mut m = menu(kind);
        let result = if kind == Kind::Smithing {
            m.own[0] = make("minecraft:netherite_upgrade_smithing_template", 1);
            m.own[1] = make("minecraft:diamond_sword", 1);
            m.own[2] = make("minecraft:netherite_ingot", 1);
            3
        } else {
            m.own[0] = make("minecraft:stone", 1);
            1
        };
        m.slots_changed();
        m.button(0);
        m.events.clear();
        m.click(result, 0, shift);
        assert!(m.own[0].is_empty());
        m.events.iter().any(|e| matches!(e, Event::Made(_)))
    };
    for kind in [Kind::Smithing, Kind::Stonecutter] {
        assert!(made(kind, 0));
        assert!(!made(kind, 1));
    }
}

#[test]
fn close_returns_inputs() {
    let mut m = menu(Kind::Crafting);
    m.own[3] = make("minecraft:stone", 2);
    m.removed();
    assert!(
        m.events
            .iter()
            .any(|e| matches!(e, Event::Give(s) if s.count == 2))
    );
}

#[test]
fn merchant_trade_flow() {
    use magnetite_protocol::types::{ItemCost, MerchantOffer};
    let mut m = menu(Kind::Merchant);
    m.x.offers = vec![MerchantOffer {
        cost_a: ItemCost {
            item: stack::item_id("minecraft:emerald"),
            count: 2,
            components: Vec::new(),
        },
        result: make("minecraft:bread", 3),
        cost_b: None,
        out_of_stock: false,
        uses: 0,
        max_uses: 5,
        xp: 4,
        special_price_diff: 0,
        price_multiplier: 0.05,
        demand: 0,
        no_orb: false,
    }];
    m.inv[0] = make("minecraft:emerald", 5);
    magnetite_inventory::merchant_select(&mut m, 0);
    // Selecting a trade moves every matching item.
    assert_eq!(m.own[0].count, 5);
    assert_eq!(stack::item_name(m.own[2].item), "minecraft:bread");
    m.click(2, 0, 0);
    assert_eq!(m.carried.count, 3);
    assert_eq!(m.own[0].count, 3);
    assert!(m.events.contains(&Event::Trade(0)));
    assert_eq!(m.x.offers[0].uses, 1);
}

#[test]
fn renaming_keeps_the_second_item_of_an_anvil() {
    for (name, left) in [(Some("Excalibur"), 1), (None, 0)] {
        let mut m = menu(Kind::Anvil);
        m.player_level = 50;
        let mut sword = make("minecraft:iron_sword", 1);
        if name.is_none() {
            stack::set_damage(&mut sword, 100);
        }
        m.own[0] = sword;
        m.own[1] = make("minecraft:iron_sword", 1);
        m.slots_changed();
        if let Some(name) = name {
            magnetite_inventory::anvil_rename(&mut m, name);
        }
        assert!(!m.own[2].is_empty());
        m.click(2, 0, 0);
        assert_eq!((m.own[0].count, m.own[1].count), (0, left));
    }
}

#[test]
fn a_picked_trade_is_the_only_one_tried() {
    use magnetite_inventory::merchant_active;
    use magnetite_protocol::types::{ItemCost, MerchantOffer};
    let cost = |name: &str| ItemCost {
        item: stack::item_id(name),
        count: 1,
        components: Vec::new(),
    };
    let offer = |a: &str, b: Option<&str>, sold_out: bool| MerchantOffer {
        cost_a: cost(a),
        result: make("minecraft:bread", 1),
        cost_b: b.map(cost),
        out_of_stock: sold_out,
        uses: 0,
        max_uses: 5,
        xp: 4,
        special_price_diff: 0,
        price_multiplier: 0.05,
        demand: 0,
        no_orb: false,
    };
    let (gem, book) = ("minecraft:emerald", "minecraft:book");
    let active = |offers: &[MerchantOffer], picked: i32, paid: [&str; 2]| {
        let mut m = menu(Kind::Merchant);
        m.x.offers = offers.to_vec();
        m.x.trade = picked;
        for (slot, name) in paid.into_iter().enumerate() {
            if !name.is_empty() {
                m.own[slot] = make(name, 1);
            }
        }
        merchant_active(&m)
    };
    let plain = [offer(gem, None, false), offer(book, None, false)];
    assert_eq!(active(&plain, 0, [book, ""]), Some(1), "no pick");
    assert_eq!(active(&plain, 1, [gem, ""]), None);
    assert_eq!(active(&plain, 1, ["", book]), Some(1), "the other slot");
    // A sold out trade gives way to one that takes the payment the other way around.
    let both = [offer(gem, Some(book), true), offer(book, Some(gem), false)];
    assert_eq!(active(&both, 0, [gem, book]), Some(1));
    assert_eq!(
        active(&both[..1], 0, [gem, book]),
        Some(0),
        "still sold out"
    );
}
