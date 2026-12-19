// Wear of the items players use.

use crate::advancements::{Arg, fire, listens};
use crate::game::GameEntity;
use magnetite_entity::player_hooks::{self, Worn};
use magnetite_protocol::types::ItemStack;

/// Wears an item of a player and counts the change for advancements. True when it broke.
pub(crate) fn hurt(e: &mut GameEntity, item: &mut ItemStack, amount: i32) -> bool {
    let before = before(e, item);
    let rng = &mut e.rng;
    let worn = player_hooks::hurt(e.id, item, amount, &mut |b| rng.next_int(b));
    count(e, before, worn);
    worn.broke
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
