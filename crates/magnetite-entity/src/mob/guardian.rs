// The laser, the spikes and the home of guardians.

use super::goals::{go, halt, line_of_sight, live_target};
use super::kinds::Behaviour;
use super::nav;
use super::random_pos::{
    Ground, HALF_PI, bottom_center, direction, direction_within, pick, walk_value,
};
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::entity_events::reason;
use crate::math::{Rng, Vec3};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::guardian::{DATA_ID_ATTACK_TARGET, DATA_ID_MOVING};
use magnetite_protocol::types::MetaValue;

/// Blocks an elder guardian keeps to.
const HOME_RADIUS: i32 = 16;
/// Ticks it aims before the beam starts.
const AIM: i32 = -10;
/// Squared distance at which the spikes do the work.
const CLOSE: f64 = 9.0;
/// Damage of the spikes.
const SPIKES: f32 = 2.0;
/// Event that starts the sound of the beam.
const BEAM: i8 = 21;

/// What a guardian remembers.
#[derive(Debug, Clone, Default)]
pub struct Lair {
    // It moves on without waiting.
    restless: bool,
}

/// What a guardian does.
#[derive(Debug)]
pub(crate) enum GuardianGoal {
    /// Charges its beam and hits.
    Laser { time: i32 },
    /// Swims back to its home.
    GoHome { to: Vec3 },
    /// Swims around.
    Roam { to: Vec3 },
}

impl GuardianGoal {
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Laser { .. } => "guardian_attack",
            Self::GoHome { .. } => "move_towards_restriction",
            Self::Roam { .. } => "random_stroll",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Laser { .. } => "GuardianAttackGoal",
            Self::GoHome { .. } => "MoveTowardsRestrictionGoal",
            Self::Roam { .. } => "RandomStrollGoal",
        }
    }

    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, Self::Laser { .. })
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Laser { .. } => live_target(e, level).is_some(),
            Self::GoHome { to } => {
                let Some((home, _)) = e.mob_home() else {
                    return false;
                };
                if e.within_home(e.my_block()) {
                    return false;
                }
                let way = bottom_center(home) - e.pos;
                let step = |r: &mut Rng| direction_within(r, (0.0, 16.0), 7, way, HALF_PI);
                let spot = if e.lair().is_some() {
                    water_spot(e, level, 16.0, step)
                } else {
                    pick(e, level, Ground::Solid, 16.0, step, |_| 0.0)
                };
                spot.inspect(|p| *to = *p).is_some()
            }
            Self::Roam { to } => {
                let pause = if e.is_elder() { 400 } else { 80 };
                let restless = e.lair().is_some_and(|l| l.restless);
                let rests = e.m().no_action_time >= 100
                    || e.rng.next_int(super::goals::reduced(pause)) != 0;
                if rests && !restless {
                    return false;
                }
                let spot = water_spot(e, level, 10.0, |r| Some(direction(r, 10, 7)));
                let Some(spot) = spot else {
                    return false;
                };
                *to = spot;
                if let Some(l) = e.lair() {
                    l.restless = false;
                }
                true
            }
        }
    }

    pub(crate) fn can_continue<P>(&self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Laser { .. } => live_target(e, level)
                .is_some_and(|t| e.is_elder() || t.pos.distance_sqr(e.pos) > CLOSE),
            Self::GoHome { .. } | Self::Roam { .. } => !e.m().nav.is_done(),
        }
    }

    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Laser { time } => {
                *time = AIM;
                halt(e);
                stare(e, level);
                e.needs_sync = true;
            }
            Self::GoHome { to } | Self::Roam { to } => go(e, level, *to, 1.0),
        }
    }

    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Laser { .. } => {
                e.beam_at(0);
                e.set_target(level, None, reason::FORGOT_TARGET);
                e.grow_restless();
            }
            Self::GoHome { .. } => {}
            Self::Roam { .. } => halt(e),
        }
    }

    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let Self::Laser { time } = self else {
            return;
        };
        let Some(t) = live_target(e, level) else {
            return;
        };
        halt(e);
        stare(e, level);
        if !line_of_sight(e, level, &t) {
            e.set_target(level, None, reason::FORGOT_TARGET);
            return;
        }
        *time += 1;
        let charge = if e.is_elder() { 60 } else { 80 };
        if *time == 0 {
            e.beam_at(t.id);
            if !e.is_silent() {
                e.broadcast_event(BEAM, fx);
            }
        } else if *time >= charge {
            let mut magic = 1.0;
            if level.difficulty() == 3 {
                magic += 2.0;
            }
            if e.is_elder() {
                magic += 2.0;
            }
            let src =
                DamageSource::projectile("minecraft:indirect_magic", Some(e.id), false, e.pos);
            fx.push(Effect::Hurt {
                target: t.id,
                src,
                amount: magic,
            });
            e.sync_gear();
            let damage = e.m().x.attack;
            fx.push(Effect::Game(GameOp::Melee {
                attacker: e.id,
                target: t.id,
                damage,
            }));
            e.set_target(level, None, reason::FORGOT_TARGET);
        }
    }
}

impl<P> Entity<P> {
    /// Ticks the beam of a guardian charges or a negative number while it aims.
    pub fn laser_ticks(&self) -> Option<i32> {
        self.mob()?.goals.laser_time()
    }

    /// Changes how long the beam of a guardian charges.
    pub fn set_laser_ticks(&mut self, ticks: i32) -> Option<()> {
        *self.mob_mut()?.goals.laser()? = ticks;
        Some(())
    }
}

// Turns the eye to the target at once.
fn stare<P>(e: &mut Entity<P>, level: &impl Level) {
    if let Some(t) = live_target(e, level) {
        let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
        e.m().look.look_at_by(eye, 90.0, 90.0);
    }
}

// The best of ten random places in the water inside the home.
fn water_spot<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    reach: f64,
    mut step: impl FnMut(&mut Rng) -> Option<[i32; 3]>,
) -> Option<Vec3> {
    let mut best: Option<([i32; 3], f64)> = None;
    for _ in 0..10 {
        let Some(d) = step(&mut e.rng) else {
            continue;
        };
        let p = e.step_to(reach, d);
        let state = level.block(p[0], p[1], p[2]);
        if blocks::fluid(state) != Fluid::Water || nav::blocked(state) {
            continue;
        }
        // Near its home it stays inside.
        if e.home_limits(reach) && !e.within_home(p) {
            continue;
        }
        let value = walk_value(e, level, p);
        if best.is_none_or(|(_, b)| value > b) {
            best = Some((p, value));
        }
    }
    best.map(|(p, _)| bottom_center(p))
}

impl<P> Entity<P> {
    fn lair(&mut self) -> Option<&mut Lair> {
        match self.mob_mut()?.x.behaviour.as_deref_mut()? {
            Behaviour::Guardian(l) => Some(l),
            _ => None,
        }
    }

    fn is_elder(&self) -> bool {
        self.kind.name == "minecraft:elder_guardian"
    }

    // Shows whom the beam hits.
    fn beam_at(&mut self, id: i32) {
        self.meta
            .set(DATA_ID_ATTACK_TARGET.index, MetaValue::Int(id));
    }

    /// Shows that a guardian swims on.
    pub(super) fn guardian_moves(&mut self, on: bool) {
        self.meta.set(DATA_ID_MOVING.index, MetaValue::Boolean(on));
    }

    /// True while a guardian swims on.
    pub(super) fn guardian_moving(&self) -> bool {
        self.meta.get(DATA_ID_MOVING.index) == Some(&MetaValue::Boolean(true))
    }

    // It swims off at the next chance.
    fn grow_restless(&mut self) {
        if let Some(l) = self.lair() {
            l.restless = true;
        }
    }

    /// The body of a guardian after its goals.
    pub(crate) fn guardian_tick(&mut self) {
        if self.lair().is_none() {
            return;
        }
        if self.is_elder() && self.mob_home().is_none() {
            self.set_mob_home(Some((self.my_block(), HOME_RADIUS)));
        }
        if !self.in_water && self.on_ground {
            // It flops about on land.
            let x = f64::from((self.rng.next_float() * 2.0 - 1.0) * 0.4);
            let z = f64::from((self.rng.next_float() * 2.0 - 1.0) * 0.4);
            self.vel = self.vel + Vec3::new(x, 0.5, z);
            self.yaw = self.rng.next_float() * 360.0;
            self.on_ground = false;
            self.needs_sync = true;
        }
        let beams = !matches!(
            self.meta.get(DATA_ID_ATTACK_TARGET.index),
            None | Some(MetaValue::Int(0))
        );
        if beams {
            self.yaw = self.head_yaw;
        }
    }

    /// The spikes prick whoever touches a guardian that holds still.
    pub(crate) fn guardian_hurt_note(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        let moving = self.guardian_moving();
        // Arrows and the like are not alive.
        let body = src.attacker.filter(|a| src.direct_entity() == Some(*a));
        if let Some(target) = body
            && !moving
            && !src.is("minecraft:avoids_guardian_thorns")
            && !src.by_thorns()
        {
            let spikes =
                DamageSource::projectile("minecraft:thorns", Some(self.id), false, self.pos);
            fx.push(Effect::Hurt {
                target,
                src: spikes,
                amount: SPIKES,
            });
        }
        self.grow_restless();
    }
}

#[cfg(test)]
#[path = "guardian_tests.rs"]
mod tests;
