// Fish, axolotls and tadpoles scooped up with a water bucket on the game side.

use crate::game::GameEntity;
use magnetite_entity::mob::fish_bucket::{fish_bucket, pickup_sound};
use magnetite_entity::{Effect, Vec3};
use magnetite_protocol::types::ItemStack;

/// A player uses a water bucket on a mob, like bucketMobPickup. None leaves the click to others.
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
    // Paper asks before the sound, and a cancel sends the hand again.
    let Some(bucket) = magnetite_entity::player_hooks::bucket_entity(p.id, e.id, held, &bucket, 0)
    else {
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
    // Like createFilledResult without the creative limit, the water bucket stays only in creative.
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
        let rest = crate::containers::give(p, bucket.clone());
        if !rest.is_empty() {
            let at = Vec3::new(p.pos.x, p.pos.y + p.eye_height() - 0.3, p.pos.z);
            let it =
                magnetite_entity::new_item(0, at, rest, None, 40, magnetite_entity::entity_rng());
            fx.push(Effect::Spawn(Box::new(it)));
        }
    }
    crate::advancements::fire(p, "minecraft:filled_bucket", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&bucket)),
        )]
    });
    e.unleash(true, fx);
    e.discard(fx);
    Some(true)
}

#[cfg(test)]
#[path = "fish_bucket_tests.rs"]
mod tests;
