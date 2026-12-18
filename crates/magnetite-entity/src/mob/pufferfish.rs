// Puffer fish blow up near danger and sting what they touch.

use super::kinds::Behaviour;
use crate::entity::{Effect, Entity, GameOp, Level, NearEntity, is_living_kind};
use crate::ext::in_entity_tag;
use crate::mob_hooks;
use magnetite_data::entity_data::pufferfish;
use magnetite_protocol::types::MetaValue;

/// How near danger makes a puffer fish blow up.
const SCARE_RANGE: f64 = 2.0;
/// Ticks of danger before it is blown up in full.
const FULL_AFTER: i32 = 40;
/// Calm ticks before it shrinks to half and to its small size.
const HALF_AFTER: i32 = 60;
const SMALL_AFTER: i32 = 100;

/// Counters of a puffer fish.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Puff {
    /// Ticks in danger. Zero while calm.
    pub danger: i32,
    /// Calm ticks.
    pub calm: i32,
}

// True for what scares a puffer fish.
fn scary(id: i32, n: &NearEntity) -> bool {
    n.id != id
        && n.alive
        && is_living_kind(n.kind)
        && (!n.is_player || n.attackable)
        && !in_entity_tag(n.kind, "minecraft:not_scary_for_pufferfish")
}

impl<P> Entity<P> {
    fn puff(&mut self) -> Option<&mut Puff> {
        match self.m().x.behaviour.as_deref_mut()? {
            Behaviour::PufferFish(p) => Some(p),
            _ => None,
        }
    }

    /// How blown up a puffer fish is from zero to two.
    pub fn puff_state(&self) -> i32 {
        match self.meta.get(pufferfish::PUFF_STATE.index) {
            Some(MetaValue::Int(v)) => *v,
            _ => 0,
        }
    }

    // Changes the size unless a plugin stops it.
    fn set_puff(&mut self, state: i32, sound: &str, fx: &mut Vec<Effect>) -> bool {
        if mob_hooks::puff(self, state) {
            return false;
        }
        let pitch = self.voice_pitch();
        self.play_sound(sound, 1.0, pitch, fx);
        self.meta
            .set(pufferfish::PUFF_STATE.index, MetaValue::Int(state));
        true
    }

    /// Blows a puffer fish up or lets it shrink.
    pub(crate) fn tick_puff(&mut self, fx: &mut Vec<Effect>) {
        const UP: &str = "minecraft:entity.puffer_fish.blow_up";
        const OUT: &str = "minecraft:entity.puffer_fish.blow_out";
        if !self.is_alive() || self.m().x.no_ai {
            return;
        }
        let state = self.puff_state();
        let Some(now) = self.puff().copied() else {
            return;
        };
        let changed = if now.danger > 0 {
            match state {
                0 => self.set_puff(1, UP, fx),
                1 if now.danger > FULL_AFTER => self.set_puff(2, UP, fx),
                _ => true,
            }
        } else {
            match state {
                0 => return,
                2 if now.calm > HALF_AFTER => self.set_puff(1, OUT, fx),
                1 if now.calm > SMALL_AFTER => self.set_puff(0, OUT, fx),
                _ => true,
            }
        };
        if let Some(p) = self.puff().filter(|_| changed) {
            if now.danger > 0 {
                p.danger += 1;
            } else {
                p.calm += 1;
            }
        }
    }

    /// True with someone near that a puffer fish fears.
    pub(super) fn puff_scared(&self, level: &impl Level) -> bool {
        let mut near = Vec::new();
        let area = self.bbox().inflate(SCARE_RANGE, SCARE_RANGE, SCARE_RANGE);
        level.entities_near(&area, &mut near);
        let id = self.id;
        near.iter()
            .any(|n| scary(id, n) && n.bbox().intersects(&area))
    }

    /// Starts or ends the fear of a puffer fish.
    pub(super) fn puff_fear(&mut self, scared: bool) {
        if let Some(p) = self.puff() {
            if scared {
                *p = Puff { danger: 1, calm: 0 };
            } else {
                p.danger = 0;
            }
        }
    }

    /// Stings what touches a puffed up fish.
    pub(crate) fn puff_touch(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let state = self.puff_state();
        if state <= 0 || !self.is_alive() {
            return;
        }
        let mine = self.bbox();
        let mut near = Vec::new();
        level.entities_near(&mine.inflate(1.0, 0.5, 1.0), &mut near);
        for n in near.iter().filter(|n| scary(self.id, n)) {
            let touches = if n.is_player {
                n.bbox().inflate(1.0, 0.5, 1.0).intersects(&mine)
            } else {
                n.bbox().intersects(&mine.inflate(0.3, 0.3, 0.3))
            };
            if touches && level.teams_allow(self.id, n.id) {
                fx.push(Effect::Game(GameOp::Sting {
                    fish: self.id,
                    target: n.id,
                    state,
                }));
            }
        }
    }
}
