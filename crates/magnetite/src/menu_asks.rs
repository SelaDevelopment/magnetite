// Questions to plugins about locks, buttons and choices in menus.

use crate::host::GameHost;
use crate::plugin_events::menu_code;
use crate::plugin_menus::live;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::plugin_hooks::{self as hooks, Payload, ids};
use magnetite_inventory::{self as inv, Kind, Menu, Pick};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

// Writes the player and the contents of the menu.
fn view<'a>(p: &'a mut Payload, player: i32, menu: &Menu) -> &'a mut Payload {
    p.int(player)
        .int(menu_code(menu.kind))
        .int(menu.own.len() as i32);
    for s in &menu.own {
        p.item(s);
    }
    p
}

/// What a listener says about the lock of a container.
#[derive(Default)]
pub(crate) struct Lock {
    /// Opens or keeps the container shut whatever the key is.
    pub open: Option<bool>,
    /// The stack that counts as the key.
    pub key: Option<ItemStack>,
    /// What a locked container shows. None shows nothing.
    pub message: Option<Component>,
    /// What a locked container plays. None plays nothing.
    pub sound: Option<(String, f32, f32)>,
}

/// Asks about the lock of a container before a player opens it.
pub(crate) fn lock(player: i32, pos: [i32; 3], name: Component) -> Lock {
    let message = Component::translate("container.isLocked", vec![name]);
    let sound = ("minecraft:block.chest.locked".to_owned(), 1.0, 1.0);
    let Some(mut a) = hooks::fire(ids::LOCK_CHECK, |p| {
        p.int(player).pos(pos).str(&message.to_json().to_string());
    })
    .filter(|a| !a.is_empty()) else {
        return Lock {
            message: Some(message),
            sound: Some(sound),
            ..Lock::default()
        };
    };
    let open = match a.int() {
        Some(1) => Some(true),
        Some(2) => Some(false),
        _ => None,
    };
    let custom = a.int() == Some(1);
    let key = a.item();
    let text = a.str().filter(|t| !t.is_empty());
    let sound = a.str().filter(|s| !s.is_empty());
    let mut level = || a.double().unwrap_or(1.0) as f32;
    let (volume, pitch) = (level(), level());
    Lock {
        open,
        key: key.filter(|_| custom),
        message: text.map(|t| Component::from_json_str(&t)),
        sound: sound.map(|s| (s, volume, pitch)),
    }
}

/// How worn an anvil gets from one use. The steps go from 0 for a new one to 3 for broken.
pub(crate) fn anvil_wear(player: i32, pos: [i32; 3], menu: &Menu, next: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::ANVIL_WEAR, |p| {
        view(p, player, menu).pos(pos).int(next);
    }) else {
        return Some(next);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(next))
}

/// A player presses a button of a menu.
pub(crate) fn button(
    host: &GameHost,
    (player, pos): (i32, Option<[i32; 3]>),
    builds: bool,
    menu: &mut Menu,
    n: i32,
) {
    match menu.kind {
        Kind::Enchanting if crate::player_events::enchant_listening() => {
            crate::menu_events::enchant_click(host, (player, pos), menu, n);
        }
        Kind::Lectern => lectern(host, (player, pos.unwrap_or_default()), builds, menu, n),
        Kind::Loom => loom(host, player, menu, n),
        Kind::Stonecutter => stonecutter(host, player, menu, n),
        _ => {
            menu.button(n);
        }
    }
}

fn lectern(host: &GameHost, (player, pos): (i32, [i32; 3]), builds: bool, menu: &mut Menu, n: i32) {
    let old = menu.x.page;
    let new = match n {
        1 => old - 1,
        2 => old + 1,
        3 => {
            let refused = |m: &Menu| {
                hooks::cancelled(ids::LECTERN_TAKE, |p| {
                    view(p, player, m).pos(pos);
                })
            };
            if builds && !live(host, player, menu, refused) {
                menu.button(n);
            }
            return;
        }
        _ => {
            menu.button(n);
            return;
        }
    };
    let asked = live(host, player, menu, |m| {
        hooks::fire(ids::LECTERN_PAGE, |p| {
            view(p, player, m).pos(pos).int(old).int(new);
        })
    });
    let Some(mut a) = asked else {
        menu.button(n);
        return;
    };
    if !a.cancelled() {
        menu.button(100 + a.int().unwrap_or(new).max(0));
    }
}

fn loom(host: &GameHost, player: i32, menu: &mut Menu, n: i32) {
    let patterns = magnetite_data::network::registry("minecraft:banner_pattern");
    let picked = usize::try_from(n)
        .ok()
        .and_then(|i| menu.x.patterns.get(i).copied());
    let entry = picked.and_then(|p| patterns?.entries.get(usize::try_from(p).ok()?));
    let Some(entry) = entry else { return };
    let asked = live(host, player, menu, |m| {
        hooks::fire(ids::LOOM_PATTERN, |p| {
            view(p, player, m).str(&entry.id);
        })
    });
    let Some(mut a) = asked else {
        menu.button(n);
        return;
    };
    if !a.cancelled() {
        let other = a.str().and_then(|key| patterns?.id_of(&key));
        match other.map(|i| i as i32).filter(|&o| Some(o) != picked) {
            Some(other) => inv::loom_pick(menu, other),
            None => {
                menu.button(n);
            }
        }
    }
    menu.broadcast_full();
}

fn stonecutter(host: &GameHost, player: i32, menu: &mut Menu, n: i32) {
    let all = &inv::recipes().all;
    let id = |&r: &usize| all.get(r).map(|r| r.id.as_str());
    let picked = usize::try_from(n)
        .ok()
        .and_then(|i| menu.x.options.get(i))
        .and_then(id);
    let Some(picked) = picked else { return };
    let asked = live(host, player, menu, |m| {
        hooks::fire(ids::STONECUTTER_PICK, |p| {
            view(p, player, m).str(picked);
        })
    });
    let Some(mut a) = asked else {
        menu.button(n);
        return;
    };
    if !a.cancelled() {
        let key = a.str().unwrap_or_default();
        let other = menu.x.options.iter().position(|r| id(r) == Some(&key));
        menu.button(other.map_or(n, |i| i as i32));
    }
    menu.broadcast_full();
}

/// A click on a recipe in the recipe book. None when it was cancelled.
pub(crate) fn recipe_click(player: i32, key: &str, all: bool) -> Option<(String, bool)> {
    let Some(mut a) = hooks::fire(ids::RECIPE_CLICK, |p| {
        p.int(player).str(key).int(i32::from(all));
    })
    .filter(|a| !a.is_empty()) else {
        return Some((key.to_owned(), all));
    };
    if a.cancelled() {
        return None;
    }
    let key = a.str().unwrap_or_else(|| key.to_owned());
    Some((key, a.int().map_or(all, |v| v != 0)))
}

/// A player opens, closes or filters a recipe book.
pub(crate) fn recipe_book(player: i32, book: i32, open: bool, filtering: bool) {
    hooks::fire(ids::RECIPE_BOOK, |p| {
        p.int(player)
            .int(book)
            .int(i32::from(open))
            .int(i32::from(filtering));
    });
}

/// A click on a trade in the list. True when it was cancelled.
pub(crate) fn trade_select(player: i32, menu: &Menu, index: i32) -> bool {
    hooks::cancelled(ids::TRADE_SELECT, |p| {
        view(p, player, menu).int(index);
    })
}

/// A player crafted, cooked, cut or forged a stack.
pub(crate) fn crafted(player: i32, s: &ItemStack) {
    hooks::fire(ids::ITEM_CRAFTED, |p| {
        p.int(player).item(s);
    });
}

/// The stack a creative player puts somewhere and whether its size no longer matters.
pub(crate) fn creative_slot(
    player: i32,
    menu: &Menu,
    slot: i32,
    s: ItemStack,
) -> Option<(ItemStack, bool)> {
    let Some(mut a) = hooks::fire(ids::CREATIVE_SLOT, |p| {
        view(p, player, menu).int(slot).item(&s);
    })
    .filter(|a| !a.is_empty()) else {
        return Some((s, false));
    };
    if a.cancelled() {
        return None;
    }
    let put = a.item().unwrap_or(s);
    Some((put, a.int() == Some(1)))
}

/// A player scrolls to another item in a bundle.
pub(crate) fn bundle_pick(player: i32, menu: &Menu, slot: i32, pick: &Pick) {
    hooks::fire(ids::BUNDLE_SELECT, |p| {
        view(p, player, menu).int(slot).item(&pick.bundle);
        for (index, s) in [&pick.before, &pick.now] {
            p.int(*index).item(s);
        }
        p.int(pick.size as i32);
    });
}

/// A stack in the inventory of a player changed. False when no advancement may see it.
pub(crate) fn slot_changed(player: i32, slot: i32, old: &ItemStack, new: &ItemStack) -> bool {
    hooks::fire(ids::SLOT_CHANGE, |p| {
        p.int(player).int(slot).item(old).item(new);
    })
    .and_then(|mut a| a.int())
        != Some(0)
}

/// The two effects a player picked for a beacon and whether that costs an item.
pub(crate) struct BeaconChoice {
    pub primary: Option<i32>,
    pub secondary: Option<i32>,
    pub pays: bool,
}

/// Asks about the effects a player picked for a beacon. None when it was cancelled.
pub(crate) fn beacon_choice(
    player: i32,
    pos: [i32; 3],
    primary: Option<i32>,
    secondary: Option<i32>,
) -> Option<BeaconChoice> {
    let name = |v: Option<i32>| v.and_then(|i| MOB_EFFECT.name(i as u32)).unwrap_or("");
    let Some(mut a) = hooks::fire(ids::BEACON_CHOICE, |p| {
        p.int(player)
            .pos(pos)
            .str(name(primary))
            .str(name(secondary));
    })
    .filter(|a| !a.is_empty()) else {
        return Some(BeaconChoice {
            primary,
            secondary,
            pays: true,
        });
    };
    if a.cancelled() {
        return None;
    }
    let mut effect = || a.str().and_then(|n| MOB_EFFECT.id(&n)).map(|i| i as i32);
    Some(BeaconChoice {
        primary: effect(),
        secondary: effect(),
        pays: a.int() != Some(0),
    })
}

#[cfg(test)]
#[path = "menu_asks_tests.rs"]
pub(crate) mod tests;
