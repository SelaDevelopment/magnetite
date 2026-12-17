// Small habits of single animals.

use super::control::Op;
use super::state::MobState;
use crate::entity::{Effect, Entity, Level, NearPlayer};
use crate::size::pose;
use magnetite_data::entity_data::polar_bear;
use magnetite_protocol::types::MetaValue;

/// Ticks between two roars of a polar bear.
const ROAR_PAUSE: u32 = 40;
/// Ticks before a strike at which a polar bear stands up.
const RISE: i32 = 10;
/// Reach beyond the width of a target from which a polar bear gets ready.
const CLOSE: f64 = 3.0;
/// Age at which an ocelot may vanish.
const GROWN_OLD: u32 = 2400;
/// Bit of the shared flags for a run.
const SPRINTS: u8 = 3;

impl MobState {
    /// True for a polar bear.
    pub(super) fn rises(&self) -> bool {
        self.name == "polar_bear"
    }
}

impl<P> Entity<P> {
    /// A polar bear stands up or comes down.
    pub(super) fn bear_stands(&mut self, on: bool) {
        let at = polar_bear::DATA_STANDING_ID.index;
        self.meta.set(at, MetaValue::Boolean(on));
    }

    /// A polar bear rises and roars before it strikes.
    pub(super) fn bear_warns(
        &mut self,
        level: &impl Level,
        target: &NearPlayer,
        wait: &mut i32,
        pause: i32,
        fx: &mut Vec<Effect>,
    ) {
        let width = level
            .entity(target.id)
            .map_or(0.6, |t| f64::from(t.size.width));
        let near = self.pos.distance_sqr(target.pos) < (width + CLOSE).powi(2);
        if !near || *wait <= 0 {
            *wait = pause;
            self.bear_stands(false);
        }
        if near && *wait <= RISE {
            self.bear_stands(true);
            if self.age >= self.m().x.roars_at {
                self.m().x.roars_at = self.age + ROAR_PAUSE;
                let pitch = self.voice_pitch();
                self.play_sound("minecraft:entity.polar_bear.warning", 1.0, pitch, fx);
            }
        }
    }

    /// An ocelot ducks when it sneaks and stretches when it runs.
    pub(super) fn ocelot_stance(&mut self) {
        let steer = &self.m().move_ctl;
        let speed = match steer.op {
            Op::MoveTo => steer.speed_mod,
            _ => 0.0,
        };
        self.take_pose(if speed == 0.6 {
            pose::CROUCHING
        } else {
            pose::STANDING
        });
        if self.shared_flag(SPRINTS) != (speed == 1.33) {
            self.set_shared_flag(SPRINTS, speed == 1.33);
        }
    }

    /// True for an old ocelot that trusts nobody.
    pub(super) fn strays(&self) -> bool {
        self.kind.name == "minecraft:ocelot"
            && !self.trusts_players()
            && self.age > GROWN_OLD
            && self.vehicle.is_none()
    }

    /// The sound of an animal that bit somebody.
    pub fn strike_sound(&mut self, fx: &mut Vec<Effect>) {
        let bite = match self.kind.name {
            "minecraft:panda" => Some("minecraft:entity.panda.bite"),
            "minecraft:axolotl" => Some("minecraft:entity.axolotl.attack"),
            "minecraft:dolphin" => Some("minecraft:entity.dolphin.attack"),
            _ => None,
        };
        if let Some(bite) = bite {
            self.play_sound(bite, 1.0, 1.0, fx);
        } else if self.killer_rabbit() {
            let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0;
            self.play_sound("minecraft:entity.rabbit.attack", 1.0, pitch, fx);
        }
    }
}

#[cfg(test)]
#[path = "habits_tests.rs"]
mod tests;
