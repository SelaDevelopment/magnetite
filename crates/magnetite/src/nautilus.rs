// Nautilus clicks and the dash of a steering rider on the game side.

use crate::feeding::{feed, use_food};
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_entity::Effect;
use magnetite_protocol::read_varint;
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;

/// Player command action of a riding jump start.
const START_RIDING_JUMP: i32 = 3;

fn selected(p: &GameEntity) -> (usize, bool) {
    p.player()
        .map_or((0, false), |s| (s.inventory.selected, s.creative))
}

// One in three tries tames the nautilus.
fn try_tame(p: &mut GameEntity, e: &mut GameEntity, fx: &mut Vec<Effect>) {
    if e.rng.next_int(3) == 0 && !crate::mobs::tame_cancelled(e, p.id) {
        if e.tame(p.id) {
            e.set_owner_uuid(p.uuid);
        }
        if let Some(m) = e.mob_mut() {
            m.x.fly_to = None;
        }
        crate::advancements::fire(p, "minecraft:tame_animal", || {
            vec![(
                "entity",
                crate::advancements::Arg::Entity(crate::advancements::EntF::of(e)),
            )]
        });
        e.broadcast_status(7, fx);
    } else {
        e.broadcast_status(6, fx);
    }
    e.nautilus_eat_sound(fx);
}

/// A right click on a nautilus or zombie nautilus.
pub(crate) fn click(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    sneaking: bool,
    fx: &mut Vec<Effect>,
) -> bool {
    // Any interaction keeps the nautilus around.
    if let Some(m) = e.mob_mut() {
        m.x.persistent = true;
    }
    if e.mob().is_some_and(|m| m.x.age < 0) {
        return feed(p, e, held, false, fx);
    }
    let tame = e.nautilus_tame();
    // The mount menu opened before this.
    if tame && sneaking {
        return true;
    }
    let food = e.nautilus_food(held);
    if !held.is_empty() {
        if !tame && food {
            use_food(p, e, held, fx);
            try_tame(p, e, fx);
            return true;
        }
        if food && e.mob().is_some_and(|m| m.health < m.max_health) {
            use_food(p, e, held, fx);
            let food = magnetite_entity::item_info::food(held);
            e.heal_by_food(food.map_or(1.0, |f| 2.0 * f.nutrition as f32));
            e.nautilus_eat_sound(fx);
            return true;
        }
    }
    // Saddles and armor go on by hand.
    if let Some(took) = crate::mounts::click(p, e, held, sneaking, false, fx) {
        if took {
            // Equippable equipOnTarget splits the stack even for creative players.
            let (slot, _) = selected(p);
            let mut left = held.clone();
            left.count -= 1;
            crate::mobs::set_slot(p, slot, left);
        }
        return true;
    }
    // A ride on a nautilus someone already rides still counts.
    if tame && !sneaking && !food {
        return true;
    }
    feed(p, e, held, false, fx)
}

/// A riding jump of a player steering a saddled nautilus.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let r = &mut &body[..];
    let (Ok(action), Ok(data)) = (read_varint(r), read_varint(r)) else {
        return;
    };
    if action != START_RIDING_JUMP {
        return;
    }
    let Some(vid) = ctx.player.vehicle else {
        return;
    };
    let Some(s) = ctx.shared.entities.published(vid).map(|p| p.read()) else {
        return;
    };
    if !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return;
    }
    // Safe because the nautilus sits in a chunk of this lease and is not the player.
    let Some(v) = (unsafe { ctx.shared.entities.get_unchecked(vid) }) else {
        return;
    };
    // Only the controlling rider of a saddled nautilus dashes.
    if !v.is_nautilus() || !v.player_rider || v.passengers.first() != Some(&ctx.id) {
        return;
    }
    let mut fx = Vec::new();
    v.nautilus_start_dash(data, &mut fx);
    ctx.out.effects.extend(fx);
}

#[cfg(test)]
#[path = "nautilus_tests.rs"]
mod tests;
