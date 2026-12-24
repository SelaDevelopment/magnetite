// Events about entities that are pushed.

use crate::entity::Entity;
use crate::math::Vec3;
use crate::plugin_hooks::{self as hooks, Payload, ids};
use magnetite_protocol::types::ItemStack;

/// Who pushes an entity and why.
#[derive(Debug, Clone, Copy)]
pub struct Push {
    /// The entity behind the push.
    pub by: Option<i32>,
    /// The entity that touched it.
    pub via: Option<i32>,
    /// Name of the cause.
    pub cause: &'static str,
}

impl Push {
    /// A push with a cause.
    pub const fn new(by: Option<i32>, cause: &'static str) -> Self {
        Self { by, via: by, cause }
    }

    /// The push of an explosion with the bomb and whoever set it off.
    pub fn blast(bomb: Option<i32>, by: Option<i32>) -> Self {
        Self {
            by: by.or(bomb),
            via: bomb.or(by),
            cause: "EXPLOSION",
        }
    }

    /// The push of taking damage.
    pub const fn damage(by: Option<i32>) -> Self {
        match by {
            Some(_) => Self::new(by, "ENTITY_ATTACK"),
            None => Self::new(None, "DAMAGE"),
        }
    }
}

impl Payload {
    /// Appends an entity with its type and position.
    pub fn who<P>(&mut self, e: &Entity<P>) -> &mut Self {
        self.entity(e.id, e.kind.name, e.pos.to_array())
    }
}

/// What plugins leave of a push that adds to the velocity.
pub fn push<P>(e: &Entity<P>, why: Push, strength: f64, add: Vec3) -> Option<Vec3> {
    let Some(mut a) = hooks::fire(ids::KNOCKBACK, |p| {
        p.who(e)
            .int(why.by.unwrap_or(-1))
            .str(why.cause)
            .double(strength)
            .vec(add.to_array())
            .int(why.via.unwrap_or(-1));
    }) else {
        return Some(add);
    };
    if a.cancelled() {
        return None;
    }
    match (a.double(), a.double(), a.double()) {
        (Some(x), Some(y), Some(z)) => Some(Vec3::new(x, y, z)),
        _ => Some(add),
    }
}

/// An entity that is not a player takes another pose.
pub fn new_pose<P>(e: &Entity<P>, pose: i32) {
    const OF_ENTITY: i32 = 3;
    // Pose events start with the id of the entity.
    hooks::fire_in(e.id, ids::POSE, |p| {
        p.int(OF_ENTITY).int(pose).int(i32::from(e.dim));
        p.str(e.kind.name).vec(e.pos.to_array());
    });
}

/// A mob is about to start or stop swimming. True when cancelled.
pub fn swims<P>(e: &Entity<P>, on: bool) -> bool {
    const OF_MOB: i32 = 4;
    hooks::fire_in(e.id, ids::POSE, |p| {
        p.int(OF_MOB).int(i32::from(on)).int(i32::from(e.dim));
        p.str(e.kind.name).vec(e.pos.to_array());
    })
    .is_some_and(|a| a.cancelled())
}

/// An item goes into a composter. Returns the levels it adds. None when cancelled.
pub fn compost(pos: [i32; 3], item: &ItemStack, levels: i32, by: Option<i32>) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::COMPOST, |p| {
        p.pos(pos).item(item).int(levels).int(by.unwrap_or(-1));
    }) else {
        return Some(levels);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(levels).max(0))
}

/// The cracks an entity makes in a block change.
pub fn break_progress(entity: i32, pos: [i32; 3], stage: i32) {
    hooks::fire(ids::BREAK_PROGRESS, |p| {
        p.int(entity).pos(pos);
        p.double(f64::from(stage.clamp(0, 10)) / 10.0);
    });
}

/// True when plugins let a player tie an entity to a holder.
pub fn may_leash<P, Q>(e: &Entity<P>, holder: &Entity<Q>, player: (i32, u8)) -> bool {
    may_leash_at(e, (holder.id, holder.kind.name, holder.pos), player)
}

/// True when plugins let a player tie an entity with one hand to a holder that may not exist yet.
pub fn may_leash_at<P>(e: &Entity<P>, holder: (i32, &str, Vec3), player: (i32, u8)) -> bool {
    !hooks::cancelled(ids::LEASH, |p| {
        p.who(e)
            .entity(holder.0, holder.1, holder.2.to_array())
            .int(player.0)
            .int(i32::from(player.1));
    })
}

/// Whether a lead that comes off drops.
pub fn unleash<P>(
    e: &Entity<P>,
    reason: &str,
    player: Option<(i32, u8)>,
    drop: bool,
) -> Option<bool> {
    if e.leash.is_none() {
        return Some(drop);
    }
    let (player, hand) = player.unwrap_or((-1, 0));
    let Some(mut a) = hooks::fire(ids::UNLEASH, |p| {
        p.who(e)
            .str(reason)
            .int(player)
            .int(i32::from(drop))
            .int(i32::from(hand));
    }) else {
        return Some(drop);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().map_or(drop, |d| d != 0))
}

/// The color plugins leave a player to dye an entity in.
pub fn dye<P>(e: &Entity<P>, player: i32, color: u8) -> Option<u8> {
    let Some(mut a) = hooks::fire(ids::DYE, |p| {
        p.who(e).int(player).int(i32::from(color));
    }) else {
        return Some(color);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().map_or(color, |c| c as u8 & 15))
}

/// Tells plugins that an entity joined the world of this thread.
pub fn added<P>(e: &Entity<P>) {
    hooks::fire(ids::ADD_TO_WORLD, |p| {
        p.who(e);
    });
}

/// Tells plugins why an entity goes away.
pub fn gone<P>(e: &mut Entity<P>, why: crate::Gone) {
    // Paper names no cause for a broken armor stand.
    let quiet = why == crate::Gone::Death && e.kind.name == "minecraft:armor_stand";
    let heard = !quiet && hooks::listening(ids::ENTITY_REMOVE);
    // The entity still counts as valid while plugins hear about it.
    let removed = std::mem::take(&mut e.removed);
    if let Some(cause) = why.cause().filter(|_| heard) {
        let (id, kind, pos) = (e.id, e.kind.name, e.pos.to_array());
        crate::lend(e, || {
            hooks::fire(ids::ENTITY_REMOVE, |p| {
                p.entity(id, kind, pos).str(cause);
            })
        });
    }
    if why.destroys() {
        e.own_removed(why == crate::Gone::Death);
    }
    e.removed = removed;
}

/// Tells plugins that an entity is about to leave the world of this thread.
pub fn removed<P>(e: &mut Entity<P>) {
    let (id, kind, pos) = (e.id, e.kind.name, e.pos.to_array());
    crate::lend(e, || {
        hooks::fire(ids::REMOVE_FROM_WORLD, |p| {
            p.entity(id, kind, pos);
        })
    });
}

#[cfg(test)]
#[path = "entity_hooks_tests.rs"]
mod entity_hooks_tests;
