// The triggers that come from watching a player every tick.

use super::{Arg, ItemF, LocF, fire, listens};
use crate::game::GameEntity;
use magnetite_inventory::stack::max_stack;
use magnetite_protocol::types::ItemStack;

const CHANGED: &str = "minecraft:inventory_changed";
// Slots every menu shows.
const SHOWN: usize = 36;

/// Runs the triggers of a player tick and looks for changed inventory slots.
pub(crate) fn watch(e: &mut GameEntity) {
    fire(e, "minecraft:tick", Vec::new);
    if e.age.is_multiple_of(20) {
        fire(e, "minecraft:location", Vec::new);
    }
    let counts = listens(e, CHANGED);
    let Some(p) = e.player_mut() else { return };
    let slots = &p.inventory.slots;
    if !counts {
        p.adv.seen_slots = None;
        return;
    }
    let Some(seen) = &mut p.adv.seen_slots else {
        p.adv.seen_slots = Some(slots.clone());
        return;
    };
    seen.resize(slots.len(), ItemStack::empty());
    let mut changed = Vec::new();
    for (old, now) in seen.iter_mut().zip(slots).filter(|(old, now)| old != now) {
        old.clone_from(now);
        changed.push(ItemF::of(now));
    }
    if changed.is_empty() {
        return;
    }
    let held = || slots.iter().filter(|s| !s.is_empty());
    let occupied = held().count();
    let full = held().filter(|s| s.count >= max_stack(s)).count();
    let items: std::sync::Arc<[ItemF]> = held().map(ItemF::of).collect();
    let empty = slots.len() - occupied;
    for item in changed {
        fire(e, CHANGED, || {
            vec![
                ("item", Arg::Item(item)),
                ("items", Arg::Items(items.clone())),
                ("slots_full", Arg::Num(full as f64)),
                ("slots_empty", Arg::Num(empty as f64)),
                ("slots_occupied", Arg::Num(occupied as f64)),
            ]
        });
    }
}

/// A menu that opens shows the main slots of a player anew.
pub(crate) fn menu_opened(p: &mut crate::game::PlayerSim) {
    for slot in p.adv.seen_slots.iter_mut().flatten().take(SHOWN) {
        *slot = ItemStack::empty();
    }
}

/// A player who respawned starts with nothing remembered of the fall and the slots.
pub(crate) fn reborn(e: &mut GameEntity) {
    if let Some(p) = e.player_mut() {
        p.adv.seen_slots = Some(Vec::new());
        (p.adv.fall_start, p.adv.lava_start, p.adv.lev) = (None, None, None);
    }
}

/// Counts the blocks a player passed this tick.
pub(crate) fn entered(e: &mut GameEntity, blocks: &[([i32; 3], u32)]) {
    for &(pos, state) in blocks {
        fire(e, "minecraft:enter_block", || {
            let tool = None;
            let name = magnetite_block::state::name(state).to_owned();
            vec![
                ("blocks", Arg::Str(name)),
                ("state", Arg::Loc(LocF { pos, state, tool })),
            ]
        });
    }
}
