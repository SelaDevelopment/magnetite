// Spear charges of zombies, like the vanilla SpearUseGoal and the kinetic weapon in use.

use super::nav;
use super::random_pos;
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer};
use crate::gameevent::GameEvent;
use crate::item_info;
use crate::math::{Vec3, mth};

// Ticks a mob runs away after its charge at most.
const MAX_FLEEING: i32 = 50;

/// A kinetic weapon a mob holds up, like its use item and the entities it stabbed.
#[derive(Debug, Clone, Default)]
pub struct Charge {
    /// Item it uses, the charge ends when the hand holds another.
    item: i32,
    /// Ticks the weapon is in use.
    used: i32,
    /// Entities it touched with the tick, they are spared for a while.
    pub stabbed: Vec<(i32, u64)>,
}

/// Charges at the target with a spear, then runs off for another go, like SpearUseGoal.
#[derive(Debug, Default)]
pub(crate) struct SpearUse {
    // Goal ticks of the charge left, none before it started.
    engage: Option<i32>,
    // Goal ticks spent running away, zero while charging.
    fleeing: i32,
    // Where it runs to.
    away: Option<Vec3>,
    done: bool,
}

// Distances of the goal, squared where the goal compares them so.
const APPROACH_SQR: f64 = 100.0;
const IN_RANGE_SQR: f64 = 4.0;

// Goal ticks are halved because goals update every other tick.
fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

// The target while the mob holds a spear, like ableToAttack.
fn prey<P>(e: &Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    let id = e.mob()?.x.target?;
    item_info::kinetic_weapon(&e.equipment(super::equip::MAINHAND))?;
    level.player(id).or_else(|| level.living(id))
}

// How much faster a mount charges, like chargeSpeedModifier.
fn charge_speed<P>(e: &Entity<P>, level: &impl Level) -> f64 {
    let mount = e.vehicle.and_then(|v| level.kind_of(v));
    match mount.map(crate::entity::kind_name) {
        Some("minecraft:camel_husk") => 4.0,
        Some("minecraft:zombie_horse") => 1.4,
        _ => 1.0,
    }
}

/// Vanilla canUse of the spear goal.
pub(crate) fn can_use<P>(e: &Entity<P>, level: &impl Level) -> bool {
    !e.using_item() && prey(e, level).is_some()
}

/// Vanilla canContinueToUse of the spear goal.
pub(crate) fn can_continue<P>(g: &SpearUse, e: &Entity<P>, level: &impl Level) -> bool {
    !g.done && prey(e, level).is_some()
}

/// Vanilla start of the spear goal.
pub(crate) fn start<P>(g: &mut SpearUse, e: &mut Entity<P>) {
    *g = SpearUse::default();
    e.set_aggressive(true);
}

/// Vanilla stop of the spear goal.
pub(crate) fn stop<P>(e: &mut Entity<P>, fx: &mut Vec<Effect>) {
    e.m().nav.stop();
    e.set_aggressive(false);
    e.lower_spear(fx);
}

/// Vanilla tick of the spear goal.
pub(crate) fn tick<P>(
    g: &mut SpearUse,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    let Some(t) = prey(e, level) else {
        return;
    };
    let dist_sqr = e.pos.distance_sqr(t.pos);
    let dist = dist_sqr.sqrt();
    let speed = charge_speed(e, level);
    let mounted = if e.vehicle.is_some() { 2.0 } else { 0.0 };
    face(e, &t);
    if g.engage.is_none() {
        if dist_sqr > APPROACH_SQR {
            nav::keep_moving_to(e, level, t.pos, speed);
            return;
        }
        let k = item_info::kinetic_weapon(&e.equipment(super::equip::MAINHAND));
        g.engage = Some(reduced(k.map_or(0, |k| k.damage_ticks())));
        e.raise_spear(fx);
    }
    if let Some(left) = g.engage.as_mut().filter(|left| **left > 0) {
        *left -= 1;
        if *left == 0 {
            e.lower_spear(fx);
            let range = (
                (9.0 + mounted - dist).max(0.0),
                (11.0 + mounted - dist).max(1.0),
            );
            g.away = random_pos::land_away(e, level, range, 7, t.pos);
            g.fleeing = 1;
        }
    }
    if g.fleeing > 0 {
        g.fleeing += 1;
        if g.fleeing > MAX_FLEEING {
            g.done = true;
            return;
        }
    }
    if let Some(to) = g.away {
        nav::keep_moving_to(e, level, to, speed);
        if e.m().nav.is_done() {
            if g.fleeing > 0 {
                g.done = true;
                return;
            }
            g.away = None;
        }
        return;
    }
    nav::keep_moving_to(e, level, t.pos, speed);
    if dist_sqr < IN_RANGE_SQR || e.m().nav.is_done() {
        let range = (6.0 + mounted - dist, 7.0 + mounted - dist);
        g.away = random_pos::land_away(e, level, range, 7, t.pos);
    }
}

// Turns the body and head to the target at thirty degrees a tick, like Mob lookAt and the look control.
fn face<P>(e: &mut Entity<P>, t: &NearPlayer) {
    let d = t.pos - e.pos;
    let up = d.y + t.eye_height - e.eye_height();
    let turn = (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0;
    let tilt = -(up.atan2((d.x * d.x + d.z * d.z).sqrt()) * 57.2957763671875) as f32;
    let step = |from: f32, to: f32| from + mth::wrap_degrees(to - from).clamp(-30.0, 30.0);
    e.pitch = step(e.pitch, tilt);
    e.yaw = step(e.yaw, turn);
    let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
    e.m().look.look_at_by(eye, 30.0, 30.0);
}

impl<P> Entity<P> {
    // Starts using the spear in the main hand, like startUsingItem.
    fn raise_spear(&mut self, fx: &mut Vec<Effect>) {
        let item = self.equipment(super::equip::MAINHAND).item;
        if !self.show_using(true) {
            return;
        }
        self.m().x.charge = Some(Box::new(Charge {
            item,
            ..Charge::default()
        }));
        self.game_event(GameEvent::ItemInteractStart, fx);
    }

    // Stops using the spear, like stopUsingItem.
    fn lower_spear(&mut self, fx: &mut Vec<Effect>) {
        if self.m().x.charge.take().is_some() && self.show_using(false) {
            self.game_event(GameEvent::ItemInteractFinish, fx);
        }
    }

    /// One tick of a raised spear, the game hits what it runs into, like updatingUsingItem.
    pub(crate) fn tick_spear(&mut self, fx: &mut Vec<Effect>) {
        if self.m().x.charge.is_none() {
            return;
        }
        let held = self.equipment(super::equip::MAINHAND).item;
        let alive = self.is_alive();
        let Some(c) = self.m().x.charge.as_deref_mut() else {
            return;
        };
        if !alive || c.item != held {
            self.lower_spear(fx);
            return;
        }
        let used = c.used;
        c.used += 1;
        fx.push(Effect::Game(GameOp::Charge { mob: self.id, used }));
    }
}

#[cfg(test)]
#[path = "spear_tests.rs"]
mod tests;
