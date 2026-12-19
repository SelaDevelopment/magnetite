// Plugin events about what players do with items and what tires them.

use crate::game::GameEntity;
use magnetite_entity::Vec3;
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::plugin_hooks::{self as hooks, Payload, ids};
use magnetite_entity::projectile_hooks::Named;
use magnetite_protocol::types::ItemStack;

/// Why a player gets hungry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tired {
    Mined,
    Hunger,
    Damaged,
    Attack,
    JumpSprint,
    Jump,
    Swim,
    WalkUnderwater,
    WalkOnWater,
    Sprint,
    Crouch,
    Walk,
    Regen,
    Enchantment,
}

impl Tired {
    fn name(self) -> &'static str {
        match self {
            Self::Mined => "BLOCK_MINED",
            Self::Hunger => "HUNGER_EFFECT",
            Self::Damaged => "DAMAGED",
            Self::Attack => "ATTACK",
            Self::JumpSprint => "JUMP_SPRINT",
            Self::Jump => "JUMP",
            Self::Swim => "SWIM",
            Self::WalkUnderwater => "WALK_UNDERWATER",
            Self::WalkOnWater => "WALK_ON_WATER",
            Self::Sprint => "SPRINT",
            Self::Crouch => "CROUCH",
            Self::Walk => "WALK",
            Self::Regen => "REGEN",
            Self::Enchantment => "ENCHANTMENT_EFFECT",
        }
    }
}

/// A player is about to get exhausted. Returns the amount and zero when cancelled.
pub(crate) fn exhaustion(player: i32, amount: f32, why: Tired) -> f32 {
    let fired = hooks::fire(ids::EXHAUSTION, |p| {
        p.int(player).str(why.name()).double(f64::from(amount));
    });
    match fired {
        Some(a) if a.cancelled() => 0.0,
        Some(mut a) => a.double().map_or(amount, |v| v as f32),
        None => amount,
    }
}

/// Whether an arrow may be shot with a weapon.
pub(crate) fn ready_arrow(player: i32, weapon: &ItemStack, arrow: &ItemStack) -> bool {
    !hooks::cancelled(ids::READY_ARROW, |p| {
        p.int(player).item(weapon).item(arrow);
    })
}

/// A crossbow is about to be loaded. Returns whether the ammo is used and none when cancelled.
pub(crate) fn load_crossbow(e: &GameEntity, item: &ItemStack, hand: u8) -> Option<bool> {
    let Some(mut a) = hooks::fire(ids::LOAD_CROSSBOW, |p| {
        p.entity(e.id, e.kind.name, e.pos.to_array())
            .item(item)
            .int(i32::from(hand));
    }) else {
        return Some(true);
    };
    (!a.cancelled()).then(|| a.int() != Some(0))
}

// Shows a fresh projectile. Returns whether the item is used and none when it does not fly.
fn thrown(e: Fresh, id: u16, write: impl FnOnce(&mut Payload)) -> Option<(Fresh, bool)> {
    let mut used = true;
    let e = if hooks::listening(id) {
        let (e, answer) = fresh::show(None, e, |shot: Named<'_>| {
            hooks::fire(id, |p| {
                write(p);
                p.entity(shot.id, shot.kind, shot.pos.to_array());
            })
        })?;
        if let Some(mut a) = answer {
            if a.cancelled() {
                crate::fresh::forget(e.id);
                return None;
            }
            used = a.int() != Some(0);
        }
        e
    } else {
        e
    };
    Some((crate::spawn_hooks::launch_now(e)?, used))
}

/// A player is about to throw something.
pub(crate) fn launch(e: Fresh, player: i32, item: &ItemStack) -> Option<(Fresh, bool)> {
    thrown(e, ids::PLAYER_LAUNCH, |p| {
        p.int(player).item(item);
    })
}

/// How an entity moves. A player moves by its client.
pub(crate) fn movement(e: &GameEntity) -> Vec3 {
    e.player()
        .map_or(e.vel, |p| p.survival.melee.known_movement)
}

/// Where the movement keys of a player point.
pub(crate) fn move_intent(e: &GameEntity) -> Vec3 {
    let keys = e.player().map_or(0, |p| p.plugin.input);
    let axis = |plus: u8, minus: u8| {
        let held = |bit: u8| f64::from(u8::from(keys & bit != 0));
        held(plus) - held(minus)
    };
    magnetite_entity::mob::input_vector(Vec3::new(axis(4, 8), 0.0, axis(1, 2)), 1.0, e.yaw)
}

/// Gives something a player throws the movement of the player.
pub(crate) fn carry(p: &GameEntity, thrown: &mut Fresh) {
    let moved = movement(p);
    let up = if p.on_ground { 0.0 } else { moved.y };
    thrown.vel = thrown.vel + Vec3::new(moved.x, up, moved.z);
}

/// A player is about to use a rocket while gliding.
pub(crate) fn boost(e: Fresh, player: i32, item: &ItemStack, hand: u8) -> Option<(Fresh, bool)> {
    thrown(e, ids::ELYTRA_BOOST, |p| {
        p.int(player).item(item).int(i32::from(hand));
    })
}

/// A player is about to pick up an arrow. Returns the stack it gets and none when cancelled.
pub(crate) fn pickup_arrow(player: i32, arrow: &GameEntity, stack: ItemStack) -> Option<ItemStack> {
    if !hooks::listening(ids::PICKUP_ARROW) {
        return Some(stack);
    }
    let rng = magnetite_entity::entity_rng();
    let shown = magnetite_entity::new_item(0, arrow.pos, stack, Some(Vec3::ZERO), 0, rng);
    let (item, refused) = fresh::show(None, shown, |item| {
        hooks::cancelled(ids::PICKUP_ARROW, |p| {
            p.int(player)
                .entity(item.id, item.kind, item.pos.to_array())
                .entity(arrow.id, arrow.kind.name, arrow.pos.to_array());
        })
    })?;
    crate::fresh::forget(item.id);
    if refused {
        return None;
    }
    item.item().map(|i| i.stack.clone())
}

/// A player looks through another entity or stops doing so. True when cancelled.
pub(crate) fn spectate(player: i32, old: Option<i32>, new: Option<i32>) -> bool {
    hooks::cancelled(ids::SPECTATE, |p| {
        p.int(player)
            .int(old.unwrap_or(player))
            .int(new.unwrap_or(-1));
    })
}

/// An attack is about to reset the strength of the next one. True when cancelled.
pub(crate) fn cooldown_reset(player: i32, victim: &GameEntity, strength: f32) -> bool {
    hooks::cancelled(ids::COOLDOWN_RESET, |p| {
        p.int(player)
            .entity(victim.id, victim.kind.name, victim.pos.to_array())
            .double(f64::from(strength));
    })
}

/// A shield is about to be disabled. Returns the ticks and none when cancelled.
pub(crate) fn shield_disable(player: i32, attacker: i32, ticks: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::SHIELD_DISABLE, |p| {
        p.int(player).int(attacker).int(ticks);
    }) else {
        return Some(ticks);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(ticks))
}

/// A player is about to wear the held item. True when cancelled.
pub(crate) fn equipment_swap(player: i32, held: &ItemStack, slot: &str, worn: &ItemStack) -> bool {
    hooks::cancelled(ids::EQUIPMENT_SWAP, |p| {
        p.int(player).item(held).str(slot).item(worn);
    })
}

/// A player slept long enough to skip the night. True when cancelled.
pub(crate) fn deep_sleep(player: i32) -> bool {
    hooks::cancelled(ids::DEEP_SLEEP, |p| {
        p.int(player);
    })
}

#[cfg(test)]
#[path = "deeds_tests.rs"]
mod tests;
