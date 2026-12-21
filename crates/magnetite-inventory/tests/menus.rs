// Menu behaviour tests over the public API.

use magnetite_inventory::stack::{self, make};
use magnetite_inventory::{Event, Kind, Menu, Out, new_menu};
use magnetite_protocol::types::ItemStack;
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
fn shulker_rejects_shulker() {
    let mut m = menu(Kind::Shulker);
    m.inv[0] = make("minecraft:red_shulker_box", 1);
    m.click(27 + 27, 0, 1);
    assert!(m.own.iter().all(|s| s.is_empty()));
    assert!(!m.inv[0].is_empty());
}

#[test]
fn crafting_table_shaped_pickaxe() {
    let mut m = menu(Kind::Crafting);
    let p = make("minecraft:oak_planks", 3);
    let st = make("minecraft:stick", 2);
    m.inv[0] = p;
    m.inv[1] = st;
    // Grid slots are 1 to 9.
    m.click(37, 0, 0);
    for g in 1..=3 {
        m.click(g, 1, 0);
    }
    m.click(37, 0, 0);
    m.click(38, 0, 0);
    m.click(5, 1, 0);
    m.click(8, 1, 0);
    m.click(38, 0, 0);
    assert_eq!(stack::item_name(m.get(0).item), "minecraft:wooden_pickaxe");
    m.click(0, 0, 0);
    assert_eq!(stack::item_name(m.carried.item), "minecraft:wooden_pickaxe");
    assert!(m.own[1..].iter().all(|s| s.is_empty()));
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
fn furnace_input_and_fuel_shift_clicks() {
    let mut m = menu(Kind::Furnace(0));
    m.inv[0] = make("minecraft:raw_iron", 5);
    m.inv[1] = make("minecraft:coal", 5);
    // The slots of the menu in order.
    m.click(30, 0, 1);
    m.click(31, 0, 1);
    assert_eq!(m.own[0].count, 5);
    assert_eq!(m.own[1].count, 5);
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
fn anvil_rename_costs_one_level() {
    let mut m = menu(Kind::Anvil);
    m.player_level = 5;
    m.own[0] = make("minecraft:iron_sword", 1);
    m.slots_changed();
    magnetite_inventory::anvil_rename(&mut m, "Excalibur");
    assert!(!m.own[2].is_empty());
    assert_eq!(m.x.cost, 1);
    m.click(2, 0, 0);
    assert!(stack::custom_name(&m.carried).is_some());
    assert!(m.events.contains(&Event::Levels(-1)));
}

#[test]
fn the_shown_name_of_an_item_is_no_new_name() {
    let mut m = menu(Kind::Anvil);
    m.own[0] = make("minecraft:diamond_sword", 1);
    magnetite_inventory::anvil_rename(&mut m, "Diamond Sword");
    assert!(m.own[2].is_empty());
    magnetite_inventory::anvil_rename(&mut m, "Diamond sword");
    assert!(!m.own[2].is_empty());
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
fn stonecutter_cuts_stone() {
    let mut m = menu(Kind::Stonecutter);
    m.own[0] = make("minecraft:stone", 4);
    m.slots_changed();
    assert!(!m.x.options.is_empty());
    assert!(m.button(0));
    assert!(!m.own[1].is_empty());
    m.click(1, 0, 0);
    assert!(!m.carried.is_empty());
    assert_eq!(m.own[0].count, 3);
}

#[test]
fn smithing_upgrades_to_netherite() {
    let mut m = menu(Kind::Smithing);
    m.own[0] = make("minecraft:netherite_upgrade_smithing_template", 1);
    m.own[1] = make("minecraft:diamond_sword", 1);
    m.own[2] = make("minecraft:netherite_ingot", 1);
    m.slots_changed();
    assert_eq!(stack::item_name(m.own[3].item), "minecraft:netherite_sword");
    m.click(3, 0, 0);
    assert!(m.own[0].is_empty() && m.own[1].is_empty() && m.own[2].is_empty());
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
fn grindstone_removes_enchantments() {
    let mut m = menu(Kind::Grindstone);
    let mut s = make("minecraft:diamond_sword", 1);
    stack::set_enchantments(
        &mut s,
        vec![magnetite_protocol::types::EnchantmentLevel {
            enchantment: 0,
            level: 2,
        }],
        false,
    );
    m.own[0] = s;
    m.slots_changed();
    assert!(!m.own[2].is_empty());
    assert!(!stack::is_enchanted(&m.own[2]));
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
fn recipes_cover_special_and_cooking() {
    let r = magnetite_inventory::recipes();
    assert!(
        r.all
            .iter()
            .any(|x| matches!(x.kind, magnetite_inventory::recipe::Kind::Special(..)))
    );
    assert!(r.smithing.len() > 20);
    assert!(r.stonecutting.len() > 300);
    let _ = ItemStack::empty();
}

#[test]
fn smoker_and_blast_furnace_accept_their_inputs() {
    let mut m = menu(Kind::Furnace(2));
    m.inv[0] = make("minecraft:beef", 3);
    m.click(30, 0, 1);
    assert_eq!(m.own[0].count, 3);
    let mut b = menu(Kind::Furnace(1));
    b.inv[0] = make("minecraft:raw_iron", 3);
    b.inv[1] = make("minecraft:coal", 3);
    b.click(30, 0, 1);
    b.click(31, 0, 1);
    assert_eq!(b.own[0].count, 3);
    assert_eq!(b.own[1].count, 3);
    assert!(
        magnetite_inventory::fuel_ticks(&make("minecraft:coal", 1), 1)
            < magnetite_inventory::fuel_ticks(&make("minecraft:coal", 1), 0)
    );
}

#[test]
fn brewing_slots_accept_the_right_items() {
    let mut m = menu(Kind::Brewing);
    m.inv[0] = make("minecraft:blaze_powder", 4);
    m.inv[1] = make("minecraft:nether_wart", 4);
    m.inv[2] = make("minecraft:potion", 1);
    m.click(5 + 27, 0, 1);
    m.click(5 + 28, 0, 1);
    m.click(5 + 29, 0, 1);
    assert_eq!(m.own[4].count, 4);
    assert_eq!(m.own[3].count, 4);
    assert!(stack::is(&m.own[0], "minecraft:potion"));
    assert!(!m.may_place(3, &make("minecraft:dirt", 1)));
}

#[test]
fn beacon_takes_one_payment() {
    let mut m = menu(Kind::Beacon);
    m.inv[0] = make("minecraft:iron_ingot", 5);
    m.click(1 + 27, 0, 1);
    // A stack of several shifts to the main inventory.
    assert!(m.own[0].is_empty());
    assert_eq!(m.inv[9].count, 5);
    m.inv[1] = make("minecraft:iron_ingot", 1);
    m.click(1 + 28, 0, 1);
    assert_eq!(m.own[0].count, 1);
    assert!(!m.may_place(0, &make("minecraft:dirt", 1)));
}

#[test]
fn lectern_pages_and_take_book() {
    use magnetite_protocol::types::{ComponentValue, Filterable};
    let mut m = menu(Kind::Lectern);
    let mut book = make("minecraft:writable_book", 1);
    let page = |t: &str| Filterable {
        raw: t.to_owned(),
        filtered: None,
    };
    stack::set_component(
        &mut book,
        "writable_book_content",
        ComponentValue::WritableBook(vec![page("a"), page("b"), page("c")]),
    );
    m.own[0] = book;
    assert!(m.button(2));
    assert!(m.button(2));
    assert_eq!(m.x.page, 2);
    // The page stops at the last one.
    assert!(m.button(2));
    assert_eq!(m.x.page, 2);
    assert!(m.button(1));
    assert_eq!(m.x.page, 1);
    assert!(m.button(3));
    assert!(m.own[0].is_empty());
    assert!(m.events.iter().any(|e| matches!(e, Event::Give(_))));
}

#[test]
fn loom_applies_a_pattern() {
    let mut m = menu(Kind::Loom);
    m.own[0] = make("minecraft:white_banner", 1);
    m.own[1] = make("minecraft:red_dye", 1);
    m.slots_changed();
    assert!(m.button(0));
    assert!(!m.own[3].is_empty());
    m.click(3, 0, 0);
    assert!(m.own[0].is_empty() && m.own[1].is_empty());
}

#[test]
fn cartography_copies_and_locks() {
    use magnetite_protocol::types::ComponentValue;
    let mut m = menu(Kind::Cartography);
    let mut map = make("minecraft:filled_map", 1);
    stack::set_component(&mut map, "map_id", ComponentValue::VarInt(3));
    m.x.maps = vec![(3, 0, false)];
    m.own[0] = map;
    m.own[1] = make("minecraft:map", 1);
    m.slots_changed();
    assert_eq!(m.own[2].count, 2);
    m.own[1] = make("minecraft:glass_pane", 1);
    m.slots_changed();
    assert_eq!(m.own[2].count, 1);
    // A locked map takes no glass and a filled map is no extra item.
    m.x.maps = vec![(3, 0, true)];
    m.slots_changed();
    assert!(m.own[2].is_empty());
    assert!(!m.may_place(1, &make("minecraft:filled_map", 1)));
}

#[test]
fn crafter_previews_and_toggles_slots() {
    let mut m = menu(Kind::Crafter);
    m.own[0] = make("minecraft:oak_planks", 1);
    m.own[3] = make("minecraft:oak_planks", 1);
    m.slots_changed();
    assert_eq!(stack::item_name(m.own[9].item), "minecraft:stick");
    // Only an empty slot can be turned off.
    m.slot_state(3, false);
    assert!(!m.x.disabled[3]);
    assert!(!m.events.contains(&Event::CrafterSlot));
    m.slot_state(1, false);
    assert!(m.x.disabled[1]);
    assert!(m.events.contains(&Event::CrafterSlot));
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
fn ender_chest_menu_is_a_plain_container() {
    let mut m = menu(Kind::Generic(3));
    m.inv[0] = make("minecraft:diamond", 3);
    m.click(27 + 27, 0, 1);
    assert_eq!(m.own[0].count, 3);
}

#[test]
fn jukebox_menu_is_a_chest_with_the_playlist_slot() {
    assert_eq!(Kind::Jukebox.menu_name(), "minecraft:jukebox");
    assert_eq!(
        Kind::Jukebox.menu_id(),
        magnetite_data::registries::MENU
            .id("minecraft:jukebox")
            .unwrap() as i32
    );
    let mut m = new_menu(1, Kind::Jukebox, Component::default());
    assert_eq!(m.own.len(), 27);
    assert_eq!(m.len(), 27 + 36);
    // The full sync sends the data slot with no playlist position yet.
    m.broadcast_full();
    let data: Vec<(i32, i32)> = m
        .out
        .iter()
        .filter_map(|o| match o {
            Out::Data { id, value } => Some((*id, *value)),
            _ => None,
        })
        .collect();
    assert_eq!(data, vec![(0, -1)]);
    m.out.clear();
    // A new position goes out once.
    m.data[0] = 4;
    m.broadcast_changes();
    m.broadcast_changes();
    assert_eq!(
        m.out
            .iter()
            .filter(|o| matches!(o, Out::Data { id: 0, value: 4 }))
            .count(),
        1
    );
    // Shift clicks move stacks like a chest.
    m.inv[0] = make("minecraft:music_disc_cat", 1);
    m.click(27 + 27, 0, 1);
    assert_eq!(stack::item_name(m.own[0].item), "minecraft:music_disc_cat");
    m.click(0, 0, 1);
    assert!(m.own[0].is_empty());
    assert_eq!(m.inv[8].count, 1);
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
