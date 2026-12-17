// How squids swim and spit ink.

use super::goals::reduced;
use crate::entity::{Effect, Entity, Level};
use crate::gameevent::containing;
use crate::math::{Vec3, mth};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::glow_squid;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::types::{MetaValue, Particle, ParticleOptions};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// Distance within which a squid flees from its attacker.
const FLEE_RANGE: f64 = 10.0;
/// How strong a squid flees.
const FLEE_SPEED: f64 = 3.0;
/// Distance from which it flees slower.
const FLEE_CLOSE: f64 = 5.0;
/// Ticks a squid remembers who hurt it.
const MEMORY: u64 = 100;
/// Drops of ink in one cloud.
const INK: i32 = 30;
/// Ticks a hurt glow squid stays dark.
const DARK: i32 = 100;
/// Radians as degrees.
const DEGREES: f32 = 57.295776;

/// Goals of a squid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SquidGoal {
    /// Swims to and fro.
    Drift,
    /// Swims away from its attacker.
    Flee,
}

/// How a squid pulls itself through the water.
#[derive(Debug, Clone, Copy)]
pub struct SquidState {
    // Speed of the next pull.
    push: Vec3,
    // Where the arms are in their stroke.
    beat: f32,
    // Stroke progress of one tick.
    pace: f32,
    // Tilt of the body in degrees.
    tilt: f32,
}

impl SquidGoal {
    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            SquidGoal::Drift => "squid_random_movement",
            SquidGoal::Flee => "squid_flee",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            SquidGoal::Drift => "SquidRandomMovementGoal",
            SquidGoal::Flee => "SquidFleeGoal",
        }
    }

    /// True for a goal that runs in every tick.
    pub(super) fn every_tick(&self) -> bool {
        matches!(self, SquidGoal::Flee)
    }

    /// True when the goal may start or go on.
    pub(crate) fn can_use<P>(&self, e: &Entity<P>, level: &impl Level) -> bool {
        match self {
            SquidGoal::Drift => true,
            SquidGoal::Flee => e.in_water && e.ink_enemy(level).is_some(),
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            SquidGoal::Drift => e.squid_drift(),
            SquidGoal::Flee => e.flee_in_ink(level),
        }
    }
}

impl<P> Entity<P> {
    fn squid(&mut self) -> &mut SquidState {
        let pace = || SquidState {
            push: Vec3::ZERO,
            beat: 0.0,
            pace: 0.2,
            tilt: 0.0,
        };
        self.m().x.squid.get_or_insert_with(|| Box::new(pace()))
    }

    fn squid_drift(&mut self) {
        if self.m().no_action_time > 100 {
            self.squid().push = Vec3::ZERO;
            return;
        }
        let still = self.squid().push.length_sqr() <= 9.999999747378752e-6;
        if self.rng.next_int(reduced(50)) == 0 || !self.in_water || still {
            let turn = f64::from(self.rng.next_float() * TAU);
            let up = -0.1 + self.rng.next_float() * 0.2;
            self.squid().push = Vec3::new(
                f64::from(mth::cos(turn) * 0.2),
                f64::from(up),
                f64::from(mth::sin(turn) * 0.2),
            );
        }
    }

    // Place of whoever hurt the squid lately.
    fn ink_enemy(&self, level: &impl Level) -> Option<Vec3> {
        let (by, at) = self.mob()?.last_hurt_by?;
        if level.tick().saturating_sub(at) > MEMORY {
            return None;
        }
        let enemy = level.entity(by)?;
        let near = enemy.pos.distance_sqr(self.pos) < FLEE_RANGE * FLEE_RANGE;
        (enemy.alive && near).then_some(enemy.pos)
    }

    fn flee_in_ink(&mut self, level: &impl Level) {
        let Some(enemy) = self.ink_enemy(level) else {
            return;
        };
        let mut away = self.pos - enemy;
        let to = containing((self.pos + away).to_array());
        let state = level.block(to[0], to[1], to[2]);
        let air = blocks::is_air_state(state);
        if !air && blocks::fluid(state) != Fluid::Water {
            return;
        }
        let far = away.length();
        let speed = FLEE_SPEED - (far - FLEE_CLOSE).max(0.0) / FLEE_CLOSE;
        if far > 0.0 && speed > 0.0 {
            away = away * speed;
        }
        if air {
            away.y = 0.0;
        }
        self.squid().push = away * 0.05;
    }

    /// One tick of a swimming or stranded squid.
    pub(super) fn squid_swim(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        self.update_fluids(level);
        self.living_move(level, tick, fx);
        if self.m().x.squid.is_none() {
            let pace = 1.0 / (self.rng.next_float() + 1.0) * 0.2;
            self.squid().pace = pace;
        }
        let mut s = *self.squid();
        s.beat += s.pace;
        if s.beat > TAU {
            s.beat -= TAU;
            if self.rng.next_int(10) == 0 {
                s.pace = 1.0 / (self.rng.next_float() + 1.0) * 0.2;
            }
            self.broadcast_event(19, fx);
        }
        if self.in_water {
            if s.beat >= PI {
                self.vel = self.vel * 0.9;
            } else if s.beat / PI > 0.75 {
                self.vel = s.push;
            }
            let v = self.vel;
            let turn = -(v.x.atan2(v.z) as f32) * DEGREES;
            self.body_yaw += (turn - self.body_yaw) * 0.1;
            self.yaw = self.body_yaw;
            let tilt = -(v.horizontal_distance_sqr().sqrt().atan2(v.y) as f32) * DEGREES;
            s.tilt += (tilt - s.tilt) * 0.1;
        } else {
            let lift = self.mob_effect_level("levitation");
            let y = if lift > 0 {
                0.05 * f64::from(lift)
            } else {
                self.vel.y - self.gravity()
            };
            self.vel = Vec3::new(0.0, y * 0.9800000190734863, 0.0);
            s.tilt += (-90.0 - s.tilt) * 0.02;
        }
        *self.squid() = s;
        self.needs_sync = true;
        self.squid_glow();
    }

    // A glow squid lights up again some time after it was hurt.
    fn squid_glow(&mut self) {
        let at = glow_squid::DATA_DARK_TICKS_REMAINING.index;
        if self.kind.name == "minecraft:glow_squid"
            && let Some(MetaValue::Int(left @ 1..)) = self.meta.get(at).cloned()
        {
            self.meta.set(at, MetaValue::Int(left - 1));
        }
    }

    /// A hurt squid spits ink at its attacker and a glow squid goes dark.
    pub(super) fn squid_hurt(&mut self, fx: &mut Vec<Effect>) {
        let glows = self.kind.name == "minecraft:glow_squid";
        if !glows && self.kind.name != "minecraft:squid" {
            return;
        }
        if glows {
            let at = glow_squid::DATA_DARK_TICKS_REMAINING.index;
            self.meta.set(at, MetaValue::Int(DARK));
        }
        if self.m().last_hurt_by.is_none() {
            return;
        }
        let (sound, ink) = if glows {
            ("minecraft:entity.glow_squid.squirt", "glow_squid_ink")
        } else {
            ("minecraft:entity.squid.squirt", "squid_ink")
        };
        self.speak(sound, fx);
        let tilt = self.squid().tilt;
        let turn = |v: Vec3, yaw: f32| {
            let a = f64::from(tilt * mth::DEG_TO_RAD);
            let (sin, cos) = (f64::from(mth::sin(a)), f64::from(mth::cos(a)));
            let (y, z) = (v.y * cos + v.z * sin, v.z * cos - v.y * sin);
            let b = f64::from(-yaw * mth::DEG_TO_RAD);
            let (sin, cos) = (f64::from(mth::sin(b)), f64::from(mth::cos(b)));
            Vec3::new(v.x * cos + z * sin, y, z * cos - v.x * sin)
        };
        let at =
            self.pos + turn(Vec3::new(0.0, -1.0, 0.0), self.body_yaw) + Vec3::new(0.0, 0.5, 0.0);
        let reach = if self.is_young() { 0.1 } else { 0.3 };
        for _ in 0..INK {
            let x = f64::from(self.rng.next_float()) * 0.6 - 0.3;
            let z = f64::from(self.rng.next_float()) * 0.6 - 0.3;
            let way = turn(Vec3::new(x, -1.0, z), self.body_yaw);
            let way = way * f64::from(reach + self.rng.next_float() * 2.0);
            let packet = LevelParticles {
                particle: Particle::named(ink, ParticleOptions::None),
                override_limiter: false,
                always_show: false,
                x: at.x,
                y: at.y,
                z: at.z,
                x_dist: way.x as f32,
                y_dist: way.y as f32,
                z_dist: way.z as f32,
                x_max_speed: 0.1,
                y_max_speed: 0.1,
                z_max_speed: 0.1,
                count: 0,
                randomization: 0,
            };
            fx.push(Effect::Sound {
                pos: at,
                packet: Arc::new(packet.to_bytes()),
            });
        }
    }
}

#[cfg(test)]
#[path = "squid_tests.rs"]
mod tests;
