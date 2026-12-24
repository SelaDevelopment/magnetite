// Paper events of the enchanting table, the stations with a result slot and the merchant menu.

use crate::host::GameHost;
use crate::player_events::{self as pe, Offer};
use crate::plugin_menus::live;
use magnetite_inventory::{self as inv, Kind, Menu};
use magnetite_jvm::events as ev;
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

/// Asks plugins about the result of a crafting grid that changed.
pub(crate) fn grid_changed(id: i32, menu: &mut Menu, before: &[ItemStack]) {
    if before[1..] != menu.own[1..]
        && let Some(result) = crate::plugin_events::prepare_craft(id, menu)
    {
        menu.put(0, result);
    }
}

/// Asks plugins about the result a crafter shows once its items changed.
pub(crate) fn crafter_changed(id: i32, menu: &mut Menu) {
    if menu.kind != Kind::Crafter || !crate::plugin_events::listening(ev::PREPARE_CRAFT) {
        return;
    }
    let known = match &menu.x.asked {
        Some((grid, _)) => grid[..] == menu.own[..9],
        None => menu.own[..9].iter().all(ItemStack::is_empty),
    };
    if known {
        return;
    }
    let chosen = crate::plugin_events::prepare_craft(id, menu);
    menu.x.asked = Some((menu.own[..9].to_vec(), chosen));
    menu.slots_changed();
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
pub(crate) fn prepare(
    host: &GameHost,
    (id, pos): (i32, Option<[i32; 3]>),
    menu: &mut Menu,
    before: Option<Inputs>,
) {
    let Some(before) = before else {
        return;
    };
    let n = before.own.len();
    if menu.own.get(..n) == Some(&before.own[..]) && menu.x.text == before.text {
        return;
    }
    if menu.kind == Kind::Enchanting {
        prepare_enchant(host, (id, pos.unwrap_or_default()), menu);
    } else {
        prepare_result(host, id, menu);
    }
}

// Writes the offers into the menu and its data slots.
fn set_offers(menu: &mut Menu, offers: &[Offer; 3]) {
    menu.x.chosen_offers = true;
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
fn prepare_enchant(host: &GameHost, (id, pos): (i32, [i32; 3]), menu: &mut Menu) {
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
    let asked = live(host, id, menu, |m| {
        pe::prepare_enchant(id, pos, m, !enchantable, &offers)
    });
    match asked {
        Some(now) => set_offers(menu, &now),
        None => {
            let none = (String::new(), -1, 0);
            set_offers(menu, &[none.clone(), none.clone(), none]);
        }
    }
}

// The result of a station.
fn prepare_result(host: &GameHost, id: i32, menu: &mut Menu) {
    let Some(now) = live(host, id, menu, |m| pe::prepare_result(id, m)) else {
        return;
    };
    if let Some(stack) = now.result
        && let Some(slot) = menu.own.last_mut()
    {
        *slot = stack;
    }
    if let Some(cost) = now.cost {
        menu.x.cost = cost;
        if let Some(d) = menu.data.get_mut(0) {
            *d = cost;
        }
    }
    if now.resend {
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
pub(crate) fn enchant_click(
    host: &GameHost,
    (id, pos): (i32, Option<[i32; 3]>),
    menu: &mut Menu,
    row: i32,
) {
    let Some(list) = inv::enchant_list(menu, row) else {
        return;
    };
    let r = row as usize;
    let hint = (enchant_key(menu.x.clue[r]), menu.x.clue_level[r]);
    let found: Vec<pe::Ench> = list
        .iter()
        .map(|e| (enchant_key(e.enchantment), e.level))
        .collect();
    let who = (id, pos.unwrap_or_default());
    let cost = menu.x.costs[r];
    let asked = live(host, id, menu, |m| {
        pe::enchant_item(who, m, cost, hint, row, found)
    });
    let Some((cost, add)) = asked else {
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
    o.no_orb = !v.orb;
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
