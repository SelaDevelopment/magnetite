// Paper events of the enchanting table, the stations with a result slot and the merchant menu.

use crate::player_events::{self as pe, AnvilFacts, Offer, ResultMenu, Table};
use magnetite_inventory::{self as inv, Kind, Menu};
use magnetite_protocol::types::{EnchantmentLevel, ItemStack};

fn enchant_key(id: i32) -> String {
    usize::try_from(id)
        .ok()
        .and_then(|i| {
            magnetite_data::network::registry("minecraft:enchantment")?
                .entries
                .get(i)
        })
        .map_or_else(String::new, |e| e.id.clone())
}

fn enchant_id(key: &str) -> Option<i32> {
    magnetite_data::network::registry("minecraft:enchantment")?
        .id_of(key)
        .map(|i| i as i32)
}

/// The inputs of a menu a prepare event depends on.
pub(crate) struct Inputs {
    own: Vec<ItemStack>,
    text: Option<String>,
}

/// Takes the inputs of a menu with a prepare event.
pub(crate) fn inputs(menu: &Menu) -> Option<Inputs> {
    let n = match menu.kind {
        Kind::Enchanting if pe::prepare_enchant_listening() => 2,
        Kind::Stonecutter if pe::prepare_result_listening() => 1,
        Kind::Anvil | Kind::Grindstone | Kind::Cartography if pe::prepare_result_listening() => 2,
        Kind::Smithing | Kind::Loom if pe::prepare_result_listening() => 3,
        _ => return None,
    };
    Some(Inputs {
        own: menu.own.get(..n)?.to_vec(),
        text: menu.x.text.clone(),
    })
}

/// Fires the prepare event of a menu whose inputs changed.
pub(crate) fn prepare(id: i32, pos: Option<[i32; 3]>, menu: &mut Menu, before: Option<Inputs>) {
    let Some(before) = before else {
        return;
    };
    let n = before.own.len();
    if menu.own.get(..n) == Some(&before.own[..]) && menu.x.text == before.text {
        return;
    }
    match menu.kind {
        Kind::Enchanting => prepare_enchant(id, pos.unwrap_or_default(), menu),
        Kind::Anvil => prepare_result(id, ResultMenu::Anvil, menu, 2),
        Kind::Smithing => prepare_result(id, ResultMenu::Smithing, menu, 3),
        Kind::Grindstone => prepare_result(id, ResultMenu::Grindstone, menu, 2),
        Kind::Cartography => prepare_result(id, ResultMenu::Cartography, menu, 2),
        Kind::Loom => prepare_result(id, ResultMenu::Loom, menu, 3),
        Kind::Stonecutter => prepare_result(id, ResultMenu::Stonecutter, menu, 1),
        _ => {}
    }
}

// Writes the offers into the menu and its data slots.
fn set_offers(menu: &mut Menu, offers: &[Offer; 3]) {
    for (i, (key, level, cost)) in offers.iter().enumerate() {
        let clue = if key.is_empty() {
            None
        } else {
            enchant_id(key)
        };
        menu.x.costs[i] = if clue.is_some() { *cost } else { 0 };
        menu.x.clue[i] = clue.unwrap_or(-1);
        menu.x.clue_level[i] = if clue.is_some() { *level } else { -1 };
    }
    for i in 0..3 {
        if let Some(d) = menu.data.get_mut(i) {
            *d = menu.x.costs[i];
        }
        if let Some(d) = menu.data.get_mut(4 + i) {
            *d = menu.x.clue[i];
        }
        if let Some(d) = menu.data.get_mut(7 + i) {
            *d = menu.x.clue_level[i];
        }
    }
}

// The offers of an enchanting table item. A bad item comes cancelled.
fn prepare_enchant(id: i32, pos: [i32; 3], menu: &mut Menu) {
    let item = menu.own[0].clone();
    if item.is_empty() {
        return;
    }
    let enchantable = inv::enchant::enchantability(&item) > 0 && !inv::stack::is_enchanted(&item);
    let offers: [Offer; 3] = std::array::from_fn(|i| {
        if menu.x.clue[i] < 0 {
            (String::new(), -1, 0)
        } else {
            (
                enchant_key(menu.x.clue[i]),
                menu.x.clue_level[i],
                menu.x.costs[i],
            )
        }
    });
    let lapis = menu.own[1].clone();
    let table = Table {
        pos,
        item: &item,
        lapis: &lapis,
        seed: menu.x.seed,
    };
    match pe::prepare_enchant(id, &table, menu.x.levels, !enchantable, &offers) {
        Some(now) => set_offers(menu, &now),
        None => {
            let none = (String::new(), -1, 0);
            set_offers(menu, &[none.clone(), none.clone(), none]);
        }
    }
}

// The result of a station.
fn prepare_result(id: i32, kind: ResultMenu, menu: &mut Menu, result: usize) {
    let Some(slots) = menu.own.get(..=result).map(<[ItemStack]>::to_vec) else {
        return;
    };
    let facts = AnvilFacts {
        cost: menu.x.cost,
        repair_count: menu.x.repair_count,
        rename: menu.x.text.clone().unwrap_or_default(),
        max_cost: menu.x.max_cost.unwrap_or(40),
        bypass: menu.x.bypass_levels,
    };
    let Some((stack, now, resend)) = pe::prepare_result(id, kind, &slots, &facts) else {
        return;
    };
    menu.own[result] = stack;
    if kind == ResultMenu::Anvil {
        menu.x.cost = now.cost;
        menu.x.repair_count = now.repair_count;
        if now.max_cost != facts.max_cost {
            menu.x.max_cost = Some(now.max_cost);
        }
        menu.x.bypass_levels = now.bypass;
        if let Some(d) = menu.data.get_mut(0) {
            *d = now.cost;
        }
    }
    if resend {
        menu.broadcast_full();
    }
}

/// A new trade result for the Paper trade result update event.
pub(crate) fn trade_result(id: i32, menu: &Menu, offer: Option<usize>, result: &ItemStack) {
    crate::plugin_events::fire(magnetite_jvm::events::TRADE_RESULT, |w| {
        w.int(id).int(menu.id).int(offer.map_or(-1, |i| i as i32));
        crate::plugin_events::item(w, result);
    });
}

/// A click on an enchanting row with the Paper enchant event.
pub(crate) fn enchant_click(id: i32, pos: Option<[i32; 3]>, menu: &mut Menu, row: i32) {
    let Some(list) = inv::enchant_list(menu, row) else {
        return;
    };
    let r = row as usize;
    let hint = (enchant_key(menu.x.clue[r]), menu.x.clue_level[r]);
    let found: Vec<pe::Ench> = list
        .iter()
        .map(|e| (enchant_key(e.enchantment), e.level))
        .collect();
    let (item, lapis) = (menu.own[0].clone(), menu.own[1].clone());
    let table = Table {
        pos: pos.unwrap_or_default(),
        item: &item,
        lapis: &lapis,
        seed: menu.x.seed,
    };
    let Some((cost, add)) = pe::enchant_item(id, &table, menu.x.costs[r], hint, row, found) else {
        return;
    };
    if (cost > menu.player_level && !menu.creative) || add.is_empty() {
        return;
    }
    let list = add
        .into_iter()
        .filter_map(|(key, level)| {
            Some(EnchantmentLevel {
                enchantment: enchant_id(&key)?,
                level,
            })
        })
        .collect();
    inv::enchant_apply(menu, row, list);
}

/// What a trade listener changed.
#[derive(Debug, Clone)]
pub(crate) struct TradeFix {
    pub offer: usize,
    uses: i32,
    pub count_use: bool,
    pub reward: bool,
}

/// A click about to take a merchant result. Err if cancelled.
pub(crate) fn trade_click(
    id: i32,
    merchant: i32,
    menu: &mut Menu,
    slot: i32,
    input: i32,
) -> Result<Option<TradeFix>, ()> {
    if menu.kind != Kind::Merchant
        || slot != 2
        || !matches!(input, 0 | 1 | 2 | 4)
        || menu.own[2].is_empty()
        || !pe::trade_listening()
    {
        return Ok(None);
    }
    let Some(i) = inv::merchant_active(menu) else {
        return Ok(None);
    };
    let offer = menu.x.offers[i].clone();
    let cost_a = ItemStack::new(offer.cost_a.item, offer.cost_a.count);
    let cost_b = offer
        .cost_b
        .as_ref()
        .map_or_else(ItemStack::empty, |c| ItemStack::new(c.item, c.count));
    let v = pe::trade(id, merchant, &offer, &cost_a, &cost_b).ok_or(())?;
    let o = &mut menu.x.offers[i];
    o.result = v.result;
    o.max_uses = v.max_uses;
    o.xp = v.xp;
    o.out_of_stock = o.uses >= o.max_uses;
    Ok(Some(TradeFix {
        offer: i,
        uses: offer.uses,
        count_use: v.increase_uses,
        reward: v.reward_exp,
    }))
}

/// Undoes the use count and merchant experience of a take a listener asked to skip.
pub(crate) fn trade_taken(menu: &mut Menu, fix: &TradeFix) -> bool {
    let Some(o) = menu.x.offers.get_mut(fix.offer) else {
        return false;
    };
    if o.uses <= fix.uses {
        return false;
    }
    if !fix.count_use {
        o.uses = fix.uses;
        o.out_of_stock = o.uses >= o.max_uses;
    }
    let xp = o.xp;
    if !fix.reward {
        menu.x.merchant_xp -= xp;
    }
    // A kept use may put the result back that the take left out of stock.
    menu.slots_changed();
    true
}

#[cfg(test)]
#[path = "menu_events_tests.rs"]
mod menu_events_tests;
