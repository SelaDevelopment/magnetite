// Wear of the items players use.

use crate::advancements::{Arg, fire, listens};
use crate::game::GameEntity;
use magnetite_entity::Effect;
use magnetite_entity::player_hooks::{self, Worn};
use magnetite_inventory::menu::OFFHAND;
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::ItemStack;

/// Wears an item a player has in a slot. True when it broke.
pub(crate) fn hurt(
    e: &mut GameEntity,
    item: &mut ItemStack,
    amount: i32,
    slot: &'static str,
    fx: &mut Vec<Effect>,
) -> bool {
    if e.player().is_none_or(|p| p.creative) {
        return false;
    }
    let (before, kind) = (before(e, item), item.item);
    let worn = player_hooks::wear(e.id, item, amount, &mut e.rng);
    count(e, before, worn);
    if worn.broke {
        broke(e, kind, slot, fx);
    }
    worn.broke
}

/// Wears an item of a player that never breaks from it.
pub(crate) fn hurt_safely(e: &mut GameEntity, item: &mut ItemStack, amount: i32) {
    if e.player().is_none_or(|p| p.creative) {
        return;
    }
    let before = before(e, item);
    let worn = player_hooks::wear_safely(e.id, item, amount, &mut e.rng);
    count(e, before, worn);
}

/// Counts an item of a player that broke and shows it breaking.
pub(crate) fn broke(e: &mut GameEntity, item: i32, slot: &str, fx: &mut Vec<Effect>) {
    if e.is_player() {
        crate::stats::item(e, crate::stats::Kind::Broken, item, 1);
    }
    let event = EntityEvent {
        entity_id: e.id,
        event: crate::combat::break_event(slot),
    };
    crate::survival::send_self(e, &event);
    fx.push(Effect::Tracking {
        id: e.id,
        packet: crate::survival::encode(&event),
    });
}

/// The equipment slot behind the inventory slot of a hand.
pub(crate) fn hand_slot(at: usize) -> &'static str {
    if at == OFFHAND { "offhand" } else { "mainhand" }
}

/// The item before it wears when an advancement waits for that.
pub(crate) fn before(e: &GameEntity, item: &ItemStack) -> Option<ItemStack> {
    listens(e, player_hooks::WEAR_TRIGGER).then(|| item.clone())
}

/// Counts the wear of an item for advancements.
pub(crate) fn count(e: &mut GameEntity, before: Option<ItemStack>, worn: Worn) {
    if let Some(before) = before.filter(|_| worn.change != 0) {
        fire(e, player_hooks::WEAR_TRIGGER, || {
            let facts = worn.facts(before).into_iter();
            facts.map(|(k, a)| (k, Arg::from_t(a))).collect()
        });
    }
}

#[cfg(test)]
#[path = "wear_tests.rs"]
mod tests;
