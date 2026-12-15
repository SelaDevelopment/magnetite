// Hopper minecarts pulling items from containers above and from item entities.

use crate::game::Game;
use magnetite_block::redstone::suck_into_cart;

/// One suction step of a hopper cart.
pub(crate) fn suck(game: &mut Game, cart: i32) {
    let Some(e) = game.entities.get_mut(cart) else {
        return;
    };
    if e.removed {
        return;
    }
    let pos = e.pos.to_array();
    let b = e.bbox();
    let area = (b.min.to_array(), b.max.to_array());
    crate::plugin_entity_ext::unpack(e, None);
    let Some(mut items) = e.chest_items().cloned() else {
        return;
    };
    let before = items.clone();
    game.with_level(|l| suck_into_cart(l, cart, pos, area, &mut items));
    if items != before
        && let Some(list) = game
            .entities
            .get_mut(cart)
            .and_then(|e| e.chest_items_mut())
    {
        *list = items;
    }
}

#[cfg(test)]
#[path = "carts_tests.rs"]
mod carts_tests;
