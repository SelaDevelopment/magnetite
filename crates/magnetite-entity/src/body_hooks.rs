// Plugin events about the bodies of entities.

use crate::entity::{Effect, Entity};
use crate::entity_events::Who;
use crate::math::Vec3;
use crate::plugin_hooks::{self as hooks, Payload, ids};
use magnetite_protocol::types::ItemStack;

fn put<P>(p: &mut Payload, e: &Entity<P>) {
    p.entity(e.id, e.kind.name, e.pos.to_array());
}

fn who(p: &mut Payload, w: Who<'_>) {
    p.entity(w.id, w.kind, w.pos);
}

/// The number of arrows in a body changes. Returns the new number and none when it stays.
pub fn arrows<P>(e: &Entity<P>, old: i32, new: i32, reset: bool) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::BODY_ARROWS, |p| {
        put(p, e);
        p.int(old).int(new).int(i32::from(reset));
    }) else {
        return Some(new);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(new).max(0))
}

/// An entity lands on a block. Returns the fall that counts and zero when cancelled.
pub fn land<P>(e: &Entity<P>, block: [i32; 3], fall: f64) -> f64 {
    let Some(mut a) = hooks::fire(ids::LAND, |p| {
        put(p, e);
        p.pos(block).double(fall);
    }) else {
        return fall;
    };
    if a.cancelled() {
        return 0.0;
    }
    a.double().unwrap_or(fall).max(0.0)
}

/// An effect acts on an entity. True when cancelled.
pub fn effect<P>(e: &Entity<P>, effect: &str, amplifier: i32) -> bool {
    hooks::cancelled(ids::EFFECT_TICK, |p| {
        put(p, e);
        if effect.contains(':') {
            p.str(effect);
        } else {
            p.str(&format!("minecraft:{effect}"));
        }
        p.int(amplifier);
    })
}

/// An item of a mob wears. Returns the wear and zero when cancelled.
pub fn item_damage<P>(e: &Entity<P>, item: &ItemStack, wear: i32) -> i32 {
    let Some(mut a) = hooks::fire(ids::ITEM_DAMAGE, |p| {
        put(p, e);
        p.item(item).int(wear);
    }) else {
        return wear;
    };
    if a.cancelled() {
        return 0;
    }
    a.int().unwrap_or(wear).max(0)
}

/// An animal sits down or stands up. True when cancelled.
pub fn sit<P>(e: &Entity<P>, sits: bool) -> bool {
    hooks::cancelled(ids::SIT, |p| {
        put(p, e);
        p.int(i32::from(sits));
    })
}

/// A falling attacker hits with a mace. Returns whether it smashes.
pub fn smash<P, Q>(e: &Entity<P>, target: &Entity<Q>, weapon: &ItemStack, smashes: bool) -> bool {
    hooks::fire(ids::SMASH, |p| {
        put(p, e);
        put(p, target);
        p.item(weapon).int(i32::from(smashes));
    })
    .and_then(|mut a| a.int())
    .map_or(smashes, |v| v != 0)
}

/// A spinning attacker touches an entity. True when cancelled.
pub fn spin<P, Q>(e: &Entity<P>, target: &Entity<Q>) -> bool {
    hooks::cancelled(ids::SPIN, |p| {
        put(p, e);
        put(p, target);
    })
}

/// An attacker lunges with a spear. Returns the power and none when cancelled.
pub fn lunge<P>(e: &Entity<P>, power: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::LUNGE, |p| {
        put(p, e);
        p.int(power);
    }) else {
        return Some(power);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(power))
}

/// Two entities are about to push each other. True when cancelled.
pub fn collide<P>(e: &Entity<P>, other: Who<'_>) -> bool {
    bump(Who::of(e), other)
}

/// An entity is about to push another one. True when cancelled.
pub fn bump(pushed: Who<'_>, by: Who<'_>) -> bool {
    hooks::cancelled(ids::COLLIDE, |p| {
        who(p, pushed);
        who(p, by);
    })
}

/// An entity is about to use a block with its body. True when cancelled.
pub fn touches<P>(e: &Entity<P>, block: [i32; 3]) -> bool {
    hooks::cancelled(ids::PHYSICAL, |p| {
        put(p, e);
        p.pos(block);
    })
}

/// A geyser lifts an entity.
pub fn geyser(e: Who<'_>, sulfur: [i32; 3], top: Vec3, add: Vec3) {
    hooks::fire(ids::GEYSER, |p| {
        who(p, e);
        p.pos(sulfur).vec(top.to_array()).vec(add.to_array());
    });
}

/// A place with yaw and pitch.
pub type Spot = (Vec3, f32, f32);

fn spot(p: &mut Payload, at: Spot) {
    p.vec(at.0.to_array());
    p.double(f64::from(at.1)).double(f64::from(at.2));
}

/// What plugins made of a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Moved {
    /// It stands.
    Kept,
    /// The mob goes back.
    Back,
    /// The mob goes to another place.
    To(Spot),
}

/// True when plugins listen to mob moves.
pub(crate) fn move_listening() -> bool {
    hooks::listening(ids::ENTITY_MOVE)
}

/// A mob moved.
pub(crate) fn moved<P>(e: &Entity<P>, from: Spot, to: Spot) -> Moved {
    let Some(mut a) = hooks::fire(ids::ENTITY_MOVE, |p| {
        put(p, e);
        spot(p, from);
        spot(p, to);
    }) else {
        return Moved::Kept;
    };
    if a.cancelled() {
        return Moved::Back;
    }
    if a.int() != Some(1) {
        return Moved::Kept;
    }
    let mut next = || a.double();
    match (next(), next(), next(), next(), next()) {
        (Some(x), Some(y), Some(z), Some(yaw), Some(pitch)) => {
            Moved::To((Vec3::new(x, y, z), yaw as f32, pitch as f32))
        }
        _ => Moved::Kept,
    }
}

impl<P> Entity<P> {
    /// Runs a tick and tells plugins where the entity went. They may send it elsewhere.
    pub(crate) fn telling_moves(
        &mut self,
        fx: &mut Vec<Effect>,
        tick: impl FnOnce(&mut Self, &mut Vec<Effect>),
    ) {
        if !move_listening() {
            return tick(self, fx);
        }
        let from = (self.pos, self.yaw, self.pitch);
        tick(self, fx);
        let to = (self.pos, self.yaw, self.pitch);
        if self.removed || from == to {
            return;
        }
        let (pos, yaw, pitch) = match moved(self, from, to) {
            Moved::Kept => return,
            Moved::Back => from,
            Moved::To(spot) => spot,
        };
        self.yaw = yaw;
        self.pitch = pitch;
        self.needs_sync = true;
        self.pos = pos;
        self.start_way();
    }
}

/// Why an entity attached to a block breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakCause {
    /// An entity broke it.
    Entity,
    /// An explosion broke it.
    Explosion,
    /// A block took its place.
    Obstruction,
    /// The block that held it is gone.
    Physics,
    /// Anything else.
    Default,
}

impl BreakCause {
    fn name(self) -> &'static str {
        match self {
            Self::Entity => "ENTITY",
            Self::Explosion => "EXPLOSION",
            Self::Obstruction => "OBSTRUCTION",
            Self::Physics => "PHYSICS",
            Self::Default => "DEFAULT",
        }
    }
}

/// An entity attached to a block breaks. The remover comes with its damage type. True when cancelled.
pub fn breaks<P>(e: &Entity<P>, cause: BreakCause, by: Option<(Who<'_>, &str)>) -> bool {
    hooks::cancelled(ids::ENTITY_BREAK, |p| {
        put(p, e);
        p.str(cause.name());
        match by {
            Some((w, damage)) => {
                who(p, w);
                p.str(damage);
            }
            None => {
                p.entity(-1, "", [0.0; 3]).str("");
            }
        }
        p.int(0);
    })
}

#[cfg(test)]
#[path = "body_event_tests.rs"]
mod tests;
