// The frostbite, a zombie that throws ice balls and chills what it hits, like Frostbite and RangedZombie.

use crate::entity::{Effect, Entity, Level, NearPlayer};
use crate::math::{Vec3, mth};
use crate::potion::{EffectApply, EffectSpec};
use crate::thing::{Throwable, throw_item_along};

/// Farthest target a frostbite throws at, like getMaxRangedAttackDistance.
pub const MAX_RANGED_DISTANCE: f64 = 16.0;
// Squared distances where a thrower keeps throwing or switches over, like RangedZombie.
const MELEE_MODE_DISTANCE_SQR: f64 = 9.0;
const RANGED_MODE_DISTANCE_SQR: f64 = 25.0;
/// Ticks of freezing a frostbite hit gives, like FREEZING_TICKS_ON_MELEE.
pub const FREEZING_ON_MELEE: i32 = 60;
/// Ticks between two frostbite melee hits, like MELEE_ATTACK_TICKS.
pub const MELEE_INTERVAL: i32 = 30;
// Speed of a thrown ice ball, like the RangedZombie shot.
const THROW_POWER: f32 = 1.6;
// Gravity of a thrown item, the aim lifts by four times it per block.
const THROWN_GRAVITY: f64 = 0.03;

/// Shortest and longest ticks between throws by difficulty, like getRangedAttackIntervalMin and Max.
pub fn ranged_intervals(difficulty: u8) -> (i32, i32) {
    match difficulty {
        1 => (60, 60),
        3 => (15, 30),
        _ => (20, 40),
    }
}

/// Spread of a mob shot by difficulty, like RangedAttackMob rangedAttackUncertainty.
pub fn shot_uncertainty(difficulty: u8) -> f32 {
    (14 - i32::from(difficulty) * 4) as f32
}

/// The freezing a frostbite melee hit gives its target, like Frostbite doHurtTarget.
pub fn melee_freeze(attacker: i32, target: i32) -> Option<Effect> {
    let id = magnetite_data::registries::MOB_EFFECT.id("minecraft:freezing")?;
    Some(Effect::MobEffect(EffectApply {
        target,
        spec: EffectSpec {
            effect: id as i32,
            amplifier: 0,
            duration: FREEZING_ON_MELEE,
            ambient: false,
            visible: true,
            icon: true,
        },
        scale: 1.0,
        source: Some(attacker),
        origin: Some(attacker),
        cause: crate::entity_events::cause::ATTACK,
    }))
}

impl<P> Entity<P> {
    /// True when the main hand holds an ice ball, the weapon a frostbite throws.
    pub fn holds_ice_ball(&self) -> bool {
        crate::item_info::item_name(self.equipment(super::equip::MAINHAND).item) == "ice_ball"
    }

    /// True when a throw beats a swing at the target, like RangedZombie shouldDoRangedAttack.
    pub(crate) fn should_throw_at(
        &mut self,
        t: &NearPlayer,
        level: &impl Level,
        ranged: bool,
    ) -> bool {
        if !self.holds_ice_ball() {
            return false;
        }
        let d2 = self.pos.distance_sqr(t.pos);
        if d2 > MAX_RANGED_DISTANCE * MAX_RANGED_DISTANCE {
            return false;
        }
        let threshold = if ranged {
            MELEE_MODE_DISTANCE_SQR
        } else {
            RANGED_MODE_DISTANCE_SQR
        };
        if d2 >= threshold {
            return true;
        }
        if super::goals::within_reach(self, t) {
            return false;
        }
        // Close but out of reach, it throws only when no path gets there.
        let goal = [
            mth::floor(t.pos.x),
            mth::floor(t.pos.y),
            mth::floor(t.pos.z),
        ];
        super::nav::plan(self, level, t.pos).is_none_or(|path| path.last() != Some(&goal))
    }

    /// Throws an ice ball at a target and swings, like Frostbite performRangedAttack.
    pub(crate) fn throw_ice_ball_at(
        &mut self,
        t: &NearPlayer,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let height = level
            .kind_of(t.id)
            .and_then(magnetite_data::entities::by_id)
            .map_or(1.8, |k| f64::from(k.height));
        let from = Vec3::new(self.pos.x, self.pos.y + self.eye_height() - 0.1, self.pos.z);
        let dx = t.pos.x - self.pos.x;
        let dy = t.pos.y + height / 3.0 - from.y;
        let dz = t.pos.z - self.pos.z;
        let flat = (dx * dx + dz * dz).sqrt();
        let dir = Vec3::new(dx, dy + flat * THROWN_GRAVITY * 4.0, dz);
        let spread = shot_uncertainty(level.difficulty());
        let ball = throw_item_along(
            0,
            Throwable::IceBall,
            (from, dir),
            (THROW_POWER, spread),
            Some(self.id),
            false,
            crate::entity::entity_rng(),
        );
        fx.push(Effect::Spawn(Box::new(ball)));
        let pitch = 0.4 / (self.rng.next_float() * 0.4 + 0.8);
        self.play_sound("minecraft:entity.frostbite.throw", 1.0, pitch, fx);
        super::goals::swing_for_attack(self, fx);
    }
}
