// Nautilus clicks and the dash of a steering rider on the game side.

use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_data::entity_data::ageable_mob;
use magnetite_data::registries::ITEM;
use magnetite_entity::mob::nautilus::nautilus_bucket_food;
use magnetite_entity::mob::state::LOVE_TICKS;
use magnetite_entity::{Effect, Vec3, entity_rng, new_item};
use magnetite_protocol::read_varint;
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_world::ChunkPos;

/// Player command action of a riding jump start.
const START_RIDING_JUMP: i32 = 3;

fn selected(p: &GameEntity) -> (usize, bool) {
    p.player()
        .map_or((0, false), |s| (s.inventory.selected, s.creative))
}

// Gives a stack to a player and drops what does not fit, like Inventory add and drop.
fn give_or_drop(p: &mut GameEntity, stack: ItemStack, fx: &mut Vec<Effect>) {
    let left = crate::containers::give(p, stack);
    if !left.is_empty() {
        let at = Vec3::new(p.pos.x, p.pos.y + p.eye_height() - 0.3, p.pos.z);
        fx.push(Effect::Spawn(Box::new(new_item(
            0,
            at,
            left,
            None,
            40,
            entity_rng(),
        ))));
    }
}

// Eats one of the held food, a bucket of fish leaves its water, like usePlayerItem.
fn use_food(p: &mut GameEntity, held: &ItemStack, fx: &mut Vec<Effect>) {
    let (slot, creative) = selected(p);
    if !nautilus_bucket_food(held) {
        if !creative {
            let mut left = held.clone();
            left.count -= 1;
            crate::mobs::set_slot(p, slot, left);
        }
        return;
    }
    let Some(water) = ITEM.id("water_bucket") else {
        return;
    };
    let water = ItemStack::new(water as i32, 1);
    // Like createFilledResult, creative players keep the bucket and get one water bucket.
    if creative {
        let has = p
            .player()
            .is_some_and(|s| s.inventory.slots.iter().any(|i| i.item == water.item));
        if !has {
            crate::containers::give(p, water);
        }
        return;
    }
    let mut left = held.clone();
    left.count -= 1;
    if left.count <= 0 {
        crate::mobs::set_slot(p, slot, water);
    } else {
        crate::mobs::set_slot(p, slot, left);
        give_or_drop(p, water, fx);
    }
}

// Health a food heals a nautilus, twice its nutrition, like TamableAnimal feed.
fn heal_of(held: &ItemStack) -> f32 {
    magnetite_entity::item_info::default_component(held, "food")
        .and_then(|f| f.get("nutrition"))
        .and_then(serde_json::Value::as_f64)
        .map_or(1.0, |n| 2.0 * n as f32)
}

// One in three tries tames the nautilus, like tryToTame.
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

// Breeding food and growing babies, like Animal mobInteract.
fn animal_feed(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    fx: &mut Vec<Effect>,
) -> bool {
    if !e.nautilus_food(held) {
        return false;
    }
    let (age, love) = e.mob().map_or((0, 0), |m| (m.x.age, m.x.love));
    if age == 0 && love <= 0 {
        use_food(p, held, fx);
        if let Some(m) = e.mob_mut() {
            m.x.love = LOVE_TICKS;
        }
        let id = e.id;
        if let Some(sim) = p.player_mut() {
            sim.stats.fed.retain(|&f| f != id);
            sim.stats.fed.push(id);
            sim.stats.fed.truncate(16);
        }
        e.broadcast_love(fx);
        e.nautilus_eat_sound(fx);
        return true;
    }
    let locked = matches!(
        e.meta.get(ageable_mob::AGE_LOCKED.index),
        Some(MetaValue::Boolean(true))
    );
    if age < 0 && !locked {
        use_food(p, held, fx);
        // Like getSpeedUpSecondsWhenFeeding and ageUp.
        let seconds = ((-age / 20) as f32 * 0.1) as i32;
        e.apply_age((age + seconds * 20).min(0));
        e.nautilus_eat_sound(fx);
        return true;
    }
    false
}

/// A right click on a nautilus or zombie nautilus, true when the click was used.
pub(crate) fn click(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    sneaking: bool,
    fx: &mut Vec<Effect>,
) -> bool {
    // Any interaction keeps the nautilus around, like AbstractNautilus interact.
    if let Some(m) = e.mob_mut() {
        m.x.persistent = true;
    }
    if e.mob().is_some_and(|m| m.x.age < 0) {
        return animal_feed(p, e, held, fx);
    }
    let tame = e.nautilus_tame();
    // The mount menu opened before this, see mount_menu interact.
    if tame && sneaking {
        return true;
    }
    let food = e.nautilus_food(held);
    if !held.is_empty() {
        if !tame && food {
            use_food(p, held, fx);
            try_tame(p, e, fx);
            return true;
        }
        if food && e.mob().is_some_and(|m| m.health < m.max_health) {
            use_food(p, held, fx);
            e.heal_mob(
                heal_of(held),
                magnetite_entity::entity_events::regain::EATING,
            );
            e.nautilus_eat_sound(fx);
            return true;
        }
    }
    // Saddles and armor go on by hand, then a tamed nautilus takes its rider.
    if let Some(took) = crate::mounts::click(p, e, held, food, sneaking, fx) {
        if took {
            // Equippable equipOnTarget splits the stack even for creative players.
            let (slot, _) = selected(p);
            let mut left = held.clone();
            left.count -= 1;
            crate::mobs::set_slot(p, slot, left);
        }
        return true;
    }
    // A ride on a nautilus someone already rides still counts, like doPlayerRide.
    if tame && !sneaking && !food {
        return true;
    }
    animal_feed(p, e, held, fx)
}

/// A riding jump of a player steering a saddled nautilus, which starts a dash.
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
    // Only the controlling rider of a saddled nautilus dashes, like getControlledVehicle.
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
