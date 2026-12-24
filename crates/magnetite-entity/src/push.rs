// Entities that touch push each other apart.

use crate::body_hooks;
use crate::entity::{DamageSource, Effect, Entity, Level, kind_name};
use crate::entity_events::Who;
use crate::entity_events::reason;
use crate::ext::Ext;
use crate::math::{Aabb, Vec3};
use crate::size::Size;
use crate::vehicle_events::{self, Ref};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

/// Strength of one push.
const PUSH: f64 = 0.05000000074505806;
/// Closer entities do not push each other.
const TOO_CLOSE: f64 = 0.009999999776482582;
/// Most entities one vehicle pushes in a tick.
pub(crate) const MAX_PUSHES: usize = 8;
/// Damage of a crowd.
pub const CRAMMING_DAMAGE: f32 = 6.0;

/// How an entity takes part in pushing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Contact {
    /// It pushes what it touches.
    pub pushes: bool,
    /// Others may push it.
    pub pushable: bool,
    /// Others stand on it and stop at it.
    pub solid: bool,
    /// Something rides it.
    pub carries: bool,
    /// The entity it rides.
    pub vehicle: Option<i32>,
}

/// A neighbour that takes part in pushing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    /// Network id.
    pub id: i32,
    /// Entity type registry id.
    pub kind: u32,
    /// Feet position.
    pub pos: Vec3,
    /// How large it is now.
    pub size: Size,
    /// How it takes part.
    pub contact: Contact,
}

impl Touch {
    /// The bounding box.
    pub fn bbox(&self) -> Aabb {
        self.size.at(self.pos)
    }

    /// How vehicle events name it.
    pub(crate) fn met(&self) -> Ref<'static> {
        Ref {
            id: self.id,
            kind: kind_name(self.kind),
            pos: self.pos.to_array(),
        }
    }

    pub(crate) fn who(&self) -> Who<'static> {
        Who {
            id: self.id,
            kind: kind_name(self.kind),
            pos: self.pos.to_array(),
        }
    }
}

// The push one entity gives another.
fn shove(from: Vec3, to: Vec3) -> Option<Vec3> {
    let (x, z) = (to.x - from.x, to.z - from.z);
    let far = x.abs().max(z.abs());
    if far < TOO_CLOSE {
        return None;
    }
    let root = far.sqrt();
    let scale = (1.0 / root).min(1.0) / root * PUSH;
    Some(Vec3::new(x * scale, 0.0, z * scale))
}

// The push between a minecart and something else.
fn cart_shove(from: Vec3, to: Vec3) -> Option<Vec3> {
    let (x, z) = (to.x - from.x, to.z - from.z);
    let square = x * x + z * z;
    if square < 9.999999747378752e-5 {
        return None;
    }
    let far = square.sqrt();
    let scale = (1.0 / far).min(1.0) / far * 0.10000000149011612 * 0.5;
    Some(Vec3::new(x * scale, 0.0, z * scale))
}

// True once a plugin exempted somebody.
static EXEMPTED: AtomicBool = AtomicBool::new(false);

/// True when pairs of entities need a look at their exemptions.
pub fn any_exempt() -> bool {
    EXEMPTED.load(Ordering::Relaxed)
}

impl<P> Entity<P> {
    /// False when plugins keep this entity from pushing another one.
    pub fn collides_with(&self, other: &Self) -> bool {
        self.plugin_state()
            .is_none_or(|p| p.collidable != p.exempt.contains(&other.uuid))
    }

    /// Turns the collision with one entity around or back.
    pub fn exempt(&mut self, other: Uuid, on: bool) {
        let p = self.plugin_state_mut();
        if on {
            p.exempt.insert(other);
            EXEMPTED.store(true, Ordering::Relaxed);
        } else {
            p.exempt.remove(&other);
        }
    }

    /// How this entity takes part in pushing right now.
    pub fn contact(&self) -> Contact {
        let name = self.kind.name;
        let vehicle = matches!(self.ext(), Some(Ext::Boat(_) | Ext::Cart(_)));
        let living = self.kind.is_living()
            && !matches!(
                name,
                "minecraft:bat" | "minecraft:armor_stand" | "minecraft:ender_dragon"
            );
        // Each pair gets its own look when somebody is exempt.
        let allowed = self
            .plugin_state()
            .is_none_or(|p| p.collidable || !p.exempt.is_empty())
            && !self.no_physics();
        let touches = self.is_alive() && !self.touchless && living && allowed;
        Contact {
            pushes: touches,
            pushable: vehicle && !self.removed || touches && self.yields(),
            solid: !self.removed && self.is_solid(),
            carries: self.is_vehicle(),
            vehicle: self.vehicle,
        }
    }

    // True for boats and the mobs that others can stand on.
    fn is_solid(&self) -> bool {
        match self.kind.name {
            "minecraft:shulker" => self.is_alive(),
            "minecraft:happy_ghast" => {
                self.is_alive() && !self.is_baby() && self.happy_ghast_still()
            }
            _ => matches!(self.ext(), Some(Ext::Boat(_))),
        }
    }

    // False for mobs that stand their ground.
    fn yields(&self) -> bool {
        match self.kind.name {
            "minecraft:shulker" => false,
            "minecraft:creaking" => self.creaking_can_move() && !self.climbs,
            "minecraft:warden" => !self.warden_hidden() && !self.climbs,
            "minecraft:parrot" => true,
            "minecraft:horse"
            | "minecraft:donkey"
            | "minecraft:mule"
            | "minecraft:skeleton_horse"
            | "minecraft:zombie_horse"
            | "minecraft:llama"
            | "minecraft:trader_llama"
            | "minecraft:camel"
            | "minecraft:camel_husk" => !self.is_vehicle(),
            _ => !self.climbs,
        }
    }

    pub(crate) fn rides_with(&self, n: &Touch) -> bool {
        self.vehicle == Some(n.id)
            || n.contact.vehicle == Some(self.id)
            || self.vehicle.is_some() && self.vehicle == n.contact.vehicle
    }

    /// Pushes a mob away from what it touches and hurts it in a crowd.
    pub(crate) fn push_touching(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.climbs = self.on_climbable(level);
        let me = self.contact();
        if self.removed || !me.pushes {
            return;
        }
        let mut near = Vec::new();
        level.touching(&self.bbox(), self.id, &mut near);
        if near.is_empty() {
            return;
        }
        near.retain(|n| level.may_push(self.id, n.id));
        self.suffer_crowd(level, &near, fx);
        let climbs = self.climbs;
        let moves = me.pushable && !me.carries && !climbs;
        let parrot = self.kind.name == "minecraft:parrot";
        for n in &near {
            let other = kind_name(n.kind);
            let mine = n.contact.pushable && !(parrot && other == "minecraft:player");
            let theirs = n.contact.pushes && me.pushable && !climbs;
            if self.rides_with(n) || !mine && !theirs {
                continue;
            }
            if body_hooks::collide(self, n.who()) {
                continue;
            }
            if mine
                && self.kind.name == "minecraft:iron_golem"
                && other != "minecraft:creeper"
                && magnetite_data::entity_facts::of(n.kind).enemy
                && self.rng.next_int(20) == 0
            {
                self.set_target(level, Some(n.id), reason::COLLISION);
            }
            if !moves {
                continue;
            }
            let push = if other.ends_with("minecart") {
                cart_shove(n.pos, self.pos).map(|v| v * 0.25)
            } else if n.contact.pushes || self.pos.y <= n.pos.y {
                shove(n.pos, self.pos).map(|v| v * f64::from(i32::from(mine) + i32::from(theirs)))
            } else {
                None
            };
            if let Some(push) = self.own_push(n.id, push) {
                self.vel = self.vel + push;
                self.needs_sync = true;
            }
        }
    }

    /// True on one of four ticks for a player in a crowd that hurts.
    pub fn crowded(&mut self, level: &impl Level) -> bool {
        let most = level.max_cramming();
        if most <= 0 || !self.contact().pushes || self.rng.next_int(4) != 0 {
            return false;
        }
        // The player counts as one of them.
        if level.most_touching(&self.bbox()) <= most as usize {
            return false;
        }
        let mut near = Vec::new();
        level.touching(&self.bbox(), self.id, &mut near);
        near.retain(|n| n.contact.pushable && n.contact.vehicle.is_none());
        if near.len() < most as usize {
            return false;
        }
        near.retain(|n| level.may_push(self.id, n.id));
        near.len() >= most as usize
    }

    // Too many entities in one place hurt each other.
    fn suffer_crowd(&mut self, level: &impl Level, near: &[Touch], fx: &mut Vec<Effect>) {
        let most = level.max_cramming();
        let crowd = near.iter().filter(|n| n.contact.pushable);
        if most <= 0 || crowd.clone().count() < most as usize || self.rng.next_int(4) != 0 {
            return;
        }
        if crowd.filter(|n| n.contact.vehicle.is_none()).count() >= most as usize {
            let src = DamageSource::named("cramming");
            self.hurt(&src, CRAMMING_DAMAGE, level.tick(), fx);
        }
    }

    /// Pushes a vehicle and what it touches apart. What carries somebody stays in place.
    pub(crate) fn part_from(&mut self, n: &Touch, carries: bool, fx: &mut Vec<Effect>) {
        let Some(push) = shove(n.pos, self.pos) else {
            return;
        };
        if !carries {
            self.vel = self.vel + push;
            self.needs_sync = true;
        }
        if !n.contact.carries {
            fx.push(Effect::Push {
                target: n.id,
                vel: push * -1.0,
            });
        }
    }

    /// Moves a boat or minecart that living entities walk into.
    pub(crate) fn shoved_by_living(&mut self, level: &impl Level, cart: bool) {
        let mut near = Vec::new();
        level.touching(&self.bbox(), self.id, &mut near);
        for n in near.iter().filter(|n| n.contact.pushes) {
            if self.rides_with(n) || !cart && n.pos.y > self.pos.y {
                continue;
            }
            let push = if cart {
                cart_shove(n.pos, self.pos)
            } else if self.is_vehicle() {
                None
            } else {
                shove(n.pos, self.pos)
            };
            let Some(push) = push else { continue };
            if !level.may_push(n.id, self.id) {
                continue;
            }
            if !vehicle_events::collision(Ref::of(self), n.met()).no_push
                && !body_hooks::collide(self, n.who())
            {
                self.vel = self.vel + push;
                self.needs_sync = true;
            }
        }
    }
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
