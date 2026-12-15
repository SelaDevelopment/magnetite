// Endermen that take offence at a stare.

use super::goals::{live_target, reduced};
use crate::attributes::{ADD_VALUE, Modifier};
use crate::entity::{Effect, Entity, Level, NearPlayer};
use crate::entity_events::reason;
use crate::math::{Aabb, Vec3, mth};
use crate::mob_hooks::{self, escape};
use magnetite_data::entity_data::enderman;
use magnetite_protocol::types::MetaValue;

const RAGE_SPEED: f64 = 0.15;
const RAGE_ID: &str = "minecraft:attacking";

/// What an enderman does about players who look at it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StareGoal {
    /// Stands still while its target looks at it.
    Freeze,
    /// Waits a moment and then goes for who stared.
    Find {
        pending: Option<i32>,
        wait: i32,
        far: i32,
    },
}

impl StareGoal {
    pub fn find() -> Self {
        Self::Find {
            pending: None,
            wait: 0,
            far: 0,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Freeze => "enderman_freeze_when_looked_at",
            Self::Find { .. } => "enderman_look_for_player",
        }
    }

    pub fn debug_name(&self) -> &'static str {
        match self {
            Self::Freeze => "EndermanFreezeWhenLookedAt",
            Self::Find { .. } => "EndermanLookForPlayerGoal",
        }
    }
}

impl<P> Entity<P> {
    // True when the crosshair of a player rests on the eyes of this mob.
    fn eyed_by(&self, level: &impl Level, p: &NearPlayer) -> bool {
        let Some((yaw, pitch)) = level.look_of(p.id) else {
            return false;
        };
        let look = mth::view_vector(yaw, pitch).normalize();
        let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
        let mine = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        let to = mine - eye;
        let dist = to.length();
        let dir = to.normalize();
        let dot = look.x * dir.x + look.y * dir.y + look.z * dir.z;
        dot > 1.0 - 0.025 / dist && self.clip(level, eye, mine).is_none()
    }

    // Plugins have the last word on whether the stare counts.
    fn stared_by(&self, level: &impl Level, p: &NearPlayer) -> bool {
        let stared = !level.disguised(p.id) && self.eyed_by(level, p);
        mob_hooks::enderman_attack(self, p.id, stared)
    }

    fn starer(&self, level: &impl Level, range: f64) -> Option<i32> {
        let mut near = Vec::new();
        let area = Aabb::new(self.pos, self.pos).inflate(range, range, range);
        level.entities_near(&area, &mut near);
        near.iter()
            .filter(|n| n.is_player && n.alive && n.attackable)
            .filter(|n| n.pos.distance_sqr(self.pos) <= range * range)
            .filter(|n| !self.passengers.contains(&n.id))
            .filter_map(|n| level.player(n.id))
            .filter(|p| self.stared_by(level, p))
            .min_by(|a, b| {
                let d = |p: &NearPlayer| p.pos.distance_sqr(self.pos);
                d(a).total_cmp(&d(b))
            })
            .map(|p| p.id)
    }

    /// Teleports an enderman unless a plugin stops it.
    pub(crate) fn enderman_flee(
        &mut self,
        level: &impl Level,
        why: &str,
        fx: &mut Vec<Effect>,
    ) -> bool {
        !mob_hooks::enderman_escape(self, why) && self.enderman_teleport(level, fx)
    }

    /// An enderman with a target opens its mouth and runs faster.
    pub(crate) fn enderman_rage(&mut self) {
        let on = self.m().x.target.is_some();
        let index = enderman::DATA_CREEPY.index;
        let was = matches!(self.meta.get(index), Some(MetaValue::Boolean(true)));
        if on == was {
            return;
        }
        self.meta.set(index, MetaValue::Boolean(on));
        self.m().x.provoked = if on { self.age } else { 0 };
        if on {
            let rage = Modifier {
                id: RAGE_ID.into(),
                amount: RAGE_SPEED,
                op: ADD_VALUE,
            };
            self.add_mob_modifier("movement_speed", rage);
        } else {
            self.meta
                .set(enderman::DATA_STARED_AT.index, MetaValue::Boolean(false));
            self.remove_mob_modifier("movement_speed", RAGE_ID);
        }
    }
}

pub(crate) fn can_use<P>(g: &mut StareGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        StareGoal::Freeze => live_target(e, level).is_some_and(|t| {
            level.player(t.id).is_some()
                && t.pos.distance_sqr(e.pos) <= 256.0
                && e.stared_by(level, &t)
        }),
        StareGoal::Find { pending, .. } => {
            let range = e.m().follow_range;
            *pending = e.starer(level, range);
            pending.is_some()
        }
    }
}

pub(crate) fn can_continue<P>(g: &mut StareGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    let StareGoal::Find { pending, .. } = g else {
        return can_use(g, e, level);
    };
    let Some(id) = *pending else {
        return live_target(e, level).is_some_and(|t| !e.passengers.contains(&t.id));
    };
    let Some(p) = level.player(id).filter(|p| p.attackable) else {
        return false;
    };
    if !e.stared_by(level, &p) {
        return false;
    }
    let d = p.pos - e.pos;
    let yaw = (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0;
    e.yaw = mth::rotate_if_necessary(e.yaw, yaw, 10.0);
    true
}

pub(crate) fn start<P>(g: &mut StareGoal, e: &mut Entity<P>) {
    match g {
        StareGoal::Freeze => e.m().nav.stop(),
        StareGoal::Find { wait, far, .. } => {
            *wait = reduced(5);
            *far = 0;
            e.meta
                .set(enderman::DATA_STARED_AT.index, MetaValue::Boolean(true));
        }
    }
}

pub(crate) fn stop<P>(g: &mut StareGoal, e: &mut Entity<P>, level: &impl Level) {
    if let StareGoal::Find { pending, .. } = g {
        *pending = None;
        e.set_target(level, None, reason::UNKNOWN);
    }
}

pub(crate) fn tick<P>(
    g: &mut StareGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        StareGoal::Freeze => {
            if let Some(t) = live_target(e, level) {
                let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
                e.m().look.set_look_at(eye);
            }
        }
        StareGoal::Find { pending, wait, far } => {
            if let Some(id) = *pending {
                *wait -= 1;
                if *wait <= 0 {
                    *pending = None;
                    e.set_target(level, Some(id), reason::CLOSEST_PLAYER);
                }
                return;
            }
            let Some(t) = live_target(e, level).filter(|_| e.vehicle.is_none()) else {
                return;
            };
            let d = t.pos.distance_sqr(e.pos);
            if e.stared_by(level, &t) {
                if d < 16.0 {
                    e.enderman_flee(level, escape::STARE, fx);
                }
                *far = 0;
            } else if d > 256.0 {
                *far += 1;
                if *far > reduced(30) && e.enderman_teleport_towards(level, t.pos, fx) {
                    *far = 0;
                }
            }
        }
    }
}
