// The recipe book, bundles and the creative inventory.

use super::{base_menu, interact, keep_base, open_id, send_out, sim};
use crate::menu_asks;
use crate::packets::PlayerCtx;
use magnetite_entity::known_item;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_inventory::{self as inv, Loc, Menu, Remote};
use magnetite_protocol::packets::play::{
    ContainerSetSlot, PlaceGhostRecipe, PlaceRecipe, SelectBundleItem, SetCreativeModeSlot,
    SetCursorItem,
};
use magnetite_protocol::types::ItemStack;

/// Ticks of waiting one item thrown from the creative inventory costs.
const DROP_COST: i32 = 20;
/// Ticks of waiting after which thrown items disappear.
const DROP_LIMIT: i32 = 1480;

/// Fills the open grid with a recipe of the recipe book.
pub(super) fn place_recipe(ctx: &mut PlayerCtx<'_, '_, '_>, p: PlaceRecipe) {
    let Some(r) = inv::recipes().by_display(p.recipe) else {
        return;
    };
    let allowed = sim(ctx).is_some_and(|s| {
        let spectator = s.game_mode == magnetite_command::GameMode::Spectator;
        s.menus.known.contains(&p.recipe) && !spectator
    });
    if !allowed || open_id(ctx) != p.container_id {
        return;
    }
    let Some((key, most)) = menu_asks::recipe_click(ctx.id, &r.id, p.use_max_items) else {
        return;
    };
    let Some(r) = inv::recipes().get(&key) else {
        return;
    };
    let selected = sim(ctx).map_or(0, |s| s.inventory.selected);
    let mut missing = false;
    let id = ctx.id;
    interact(ctx, p.container_id, |m| {
        let before = m.own.clone();
        missing = m.place_recipe(r, most, selected);
        if matches!(m.kind, inv::Kind::Inventory | inv::Kind::Crafting) {
            crate::menu_events::grid_changed(id, m, &before);
        }
    });
    if missing
        && let Some(d) = inv::display(r)
        && let Some(s) = sim(ctx)
    {
        s.link.send(&PlaceGhostRecipe {
            container_id: p.container_id,
            display: d.display,
        });
    }
}

/// The player scrolls to an item in a bundle.
pub(super) fn pick_in_bundle(ctx: &mut PlayerCtx<'_, '_, '_>, p: &SelectBundleItem) {
    let (id, cid) = (ctx.id, open_id(ctx));
    interact(ctx, cid, |m| {
        if let Some(pick) = m.pick_in_bundle(p.slot_id, p.selected_item_index) {
            menu_asks::bundle_pick(id, m, p.slot_id, &pick);
        }
    });
}

/// A creative player sets a slot or throws an item.
pub(super) fn creative_slot(ctx: &mut PlayerCtx<'_, '_, '_>, p: SetCreativeModeSlot) {
    let Some(s) = sim(ctx).filter(|s| s.creative) else {
        return;
    };
    // Other clients cannot read what no registry knows.
    let sent = if p.item.0.is_empty() {
        ItemStack::empty()
    } else {
        match known_item(&p.item.0) {
            Some(known) => known,
            None => return,
        }
    };
    let slot = usize::try_from(p.slot).ok();
    let valid = slot.filter(|i| (1..46).contains(i));
    let mut menu = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
    menu.reload_inv(&s.inventory.slots);
    menu.creative = true;
    let news = match valid {
        Some(i) => *menu.get(i) != sent,
        None => slot.is_none(),
    };
    let raw = if slot.is_none() {
        inv::OUTSIDE
    } else {
        i32::from(p.slot)
    };
    let answer = if news {
        menu_asks::creative_slot(ctx.id, &menu, raw, sent.clone())
    } else {
        Some((sent.clone(), false))
    };
    let mut thrown = None;
    match (answer, valid) {
        (None, Some(i)) => {
            let refused = ContainerSetSlot {
                container_id: 0,
                state_id: menu.next_state(),
                slot: p.slot,
                item: menu.get(i).clone(),
            };
            if let Some(s) = sim(ctx) {
                s.link.send(&refused);
                s.link.send(&SetCursorItem {
                    item: ItemStack::empty(),
                });
            }
        }
        (Some((put, any)), at) if any || put.count <= inv::stack::max_stack(&put) => match at {
            Some(i) => set_slot(ctx, &mut menu, i, &p.item.0, put),
            None if slot.is_none() => thrown = Some(put),
            None => {}
        },
        _ => {}
    }
    if let Some(s) = sim(ctx) {
        send_out(s, &mut menu);
        keep_base(s, menu);
    }
    if let Some(put) = thrown
        && let Some(s) = sim(ctx)
        && s.menus.thrown < DROP_LIMIT
    {
        s.menus.thrown += DROP_COST;
        crate::interact::throw(ctx, put, true);
    }
}

// Puts a stack into a slot of the inventory menu. The client already shows the stack it sent.
fn set_slot(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    menu: &mut Menu,
    i: usize,
    sent: &ItemStack,
    put: ItemStack,
) {
    menu.put(i, put);
    if let Some(seen) = menu.remote.get_mut(i) {
        *seen = Remote::Stack(sent.clone());
    }
    if let Loc::Inv(n) = menu.slots[i].loc {
        let old = match sim(ctx) {
            Some(s) => std::mem::replace(&mut s.inventory.slots[n], menu.inv[n].clone()),
            None => return,
        };
        if let Some(s) = sim(ctx) {
            s.host.inventory.lock()[n] = menu.inv[n].clone();
        }
        let seed = ctx.shared.tick as i64;
        let sound = crate::player_equip::equip_sound(ctx.player, n, &old, seed);
        ctx.out.effects.extend(sound);
    }
    menu.broadcast_changes();
}

/// Tells plugins which stacks of the inventory changed since the last tick.
pub(super) fn tell_slots(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let id = ctx.id;
    let Some(s) = sim(ctx) else { return };
    s.menus.thrown = (s.menus.thrown - 1).max(0);
    if !hooks::listening(ids::SLOT_CHANGE) {
        s.menus.told.clear();
        return;
    }
    let slots = s.inventory.slots.clone();
    let mut told = std::mem::take(&mut s.menus.told);
    told.resize(slots.len(), ItemStack::empty());
    let shown: Vec<Option<usize>> = {
        let menu = match &s.menus.open {
            Some(open) => &open.menu,
            None => base_menu(&mut s.menus),
        };
        let at = |n| menu.slots.iter().position(|slot| slot.loc == Loc::Inv(n));
        (0..slots.len()).map(at).collect()
    };
    for (n, now) in slots.into_iter().enumerate() {
        // Slots the open menu hides wait until it closes.
        let Some(raw) = shown[n].filter(|_| told[n] != now) else {
            continue;
        };
        let old = std::mem::replace(&mut told[n], now);
        let counts = menu_asks::slot_changed(id, raw as i32, &old, &told[n]);
        if !counts && let Some(s) = sim(ctx) {
            s.adv.skip_slot(n, &told[n]);
        }
    }
    if let Some(s) = sim(ctx) {
        s.menus.told = told;
    }
}
