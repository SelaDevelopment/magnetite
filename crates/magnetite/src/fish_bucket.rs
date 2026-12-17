// Fish.

use crate::game::GameEntity;
use magnetite_entity::Effect;
use magnetite_entity::Gone;
use magnetite_entity::entity_hooks;
use magnetite_entity::mob::fish_bucket::{fish_bucket, pickup_sound};
use magnetite_protocol::types::ItemStack;

/// A player uses a water bucket on a mob. None leaves the click to others.
pub(crate) fn click(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    if held.is_empty()
        || magnetite_entity::item_info::item_name(held.item) != "water_bucket"
        || !e.is_alive()
    {
        return None;
    }
    let bucket = fish_bucket(e)?;
    // Paper asks before the sound.
    let hand = crate::vehicles::hand_of(p);
    let asked = magnetite_entity::player_hooks::bucket_entity(p.id, e.id, held, &bucket, hand);
    let Some(bucket) = asked else {
        crate::player_events::resync_hands(p);
        return Some(false);
    };
    let seed = e.rng.next_long();
    if let Some(packet) = magnetite_entity::sound_packet(
        pickup_sound(e.kind.name),
        magnetite_entity::NEUTRAL,
        e.pos,
        1.0,
        1.0,
        seed,
    ) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
    // The water bucket stays only in creative.
    let (selected, creative) = p
        .player()
        .map_or((0, false), |s| (s.inventory.selected, s.creative));
    let mut left = held.clone();
    if !creative {
        left.count -= 1;
    }
    if left.count <= 0 {
        crate::mobs::set_slot(p, selected, bucket.clone());
    } else {
        crate::mobs::set_slot(p, selected, left);
        crate::containers::give_or_toss(p, bucket.clone(), fx);
    }
    crate::advancements::fire(p, "minecraft:filled_bucket", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&bucket)),
        )]
    });
    let drop = entity_hooks::unleash(e, "LEASHED_GONE", None, true);
    e.unleash(drop.unwrap_or(true), fx);
    e.discard(Gone::Pickup, fx);
    Some(true)
}

#[cfg(test)]
#[path = "fish_bucket_tests.rs"]
mod tests;
