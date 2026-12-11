// Rain and water on mobs, the drowning of water sensitive mobs and the wolf shake.

use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::gameevent::GameEvent;
use crate::math::mth;

/// Wet fur of a wolf, like the vanilla Wolf shake fields.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shake {
    /// Water or rain wet the fur.
    pub wet: bool,
    /// Shaking the water off.
    pub shaking: bool,
    /// Shake progress, done past two.
    pub anim: f32,
    /// Shake progress one tick ago.
    pub anim_o: f32,
}

impl Shake {
    fn stop(&mut self) {
        self.shaking = false;
        self.anim = 0.0;
        self.anim_o = 0.0;
    }
}

impl<P> Entity<P> {
    /// True when rain falls on the feet or the head block, like vanilla isInRain.
    pub fn in_rain(&self, level: &impl Level) -> bool {
        let x = mth::floor(self.pos.x);
        let z = mth::floor(self.pos.z);
        level.rain_at(x, mth::floor(self.pos.y), z)
            || level.rain_at(x, mth::floor(self.bbox().max.y), z)
    }

    /// True in water or rain, like vanilla isInWaterOrRain.
    pub fn in_water_or_rain(&self, level: &impl Level) -> bool {
        self.in_water || self.in_rain(level)
    }

    // Water and rain drown water sensitive mobs, like the end of vanilla aiStep.
    pub(crate) fn water_hurt(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.in_water_or_rain(level) {
            return;
        }
        let drown = DamageSource::plain("minecraft:drown");
        self.hurt(&drown, 1.0, level.tick(), fx);
        // The enderman blinks away at once, like the teleport inside vanilla hurtServer.
        self.owed_teleports(level, fx);
    }

    // A wet wolf standing still on the ground starts to shake, like the end of Wolf aiStep.
    pub(crate) fn wolf_start_shake(&mut self, fx: &mut Vec<Effect>) {
        let walking = !self.m().nav.is_done();
        let on_ground = self.on_ground;
        let Some(s) = self.shake_mut() else {
            return;
        };
        if s.wet && !s.shaking && !walking && on_ground {
            s.shaking = true;
            s.anim = 0.0;
            s.anim_o = 0.0;
            self.broadcast_event(8, fx);
        }
    }

    // Water wets the fur and stops a shake, else the shake runs on, like the end of Wolf tick.
    pub(crate) fn wolf_shake_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let wetting = self.in_water_or_rain(level);
        let Some(s) = self.shake_mut().copied() else {
            return;
        };
        if wetting {
            let cancel = s.shaking;
            if let Some(s) = self.shake_mut() {
                s.wet = true;
                if cancel {
                    s.stop();
                }
            }
            if cancel {
                self.broadcast_event(56, fx);
            }
            return;
        }
        if !s.shaking {
            return;
        }
        if s.anim == 0.0 {
            let pitch = self.voice_pitch();
            self.play_sound("minecraft:entity.wolf.shake", 0.4, pitch, fx);
            self.game_event(GameEvent::EntityAction, fx);
        }
        if let Some(s) = self.shake_mut() {
            s.anim_o = s.anim;
            s.anim += 0.05;
            if s.anim_o >= 2.0 {
                s.wet = false;
                s.stop();
            }
        }
    }
}
