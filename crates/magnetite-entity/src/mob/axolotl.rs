// How axolotls play dead and pace themselves.

use crate::entity::{DamageSource, Entity, Level};
use crate::entity_events::{EffectCause, cause, reason};
use crate::potion::EffectSpec;
use magnetite_data::entity_data::axolotl::DATA_PLAYING_DEAD;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_protocol::types::MetaValue;

/// Ticks an axolotl plays dead.
const PLAY_DEAD: i32 = 200;
/// Ticks without a hunt after a fight.
pub(super) const HUNT_REST: i32 = 2400;
/// Share of its speed an axolotl has on land.
const CRAWL: f64 = 0.15;

impl<P> Entity<P> {
    /// The share of its speed a mob uses in water. An axolotl crawls on land.
    pub(super) fn wet_pace(&self, speed: f64) -> f64 {
        if self.kind.name == "minecraft:axolotl" && !self.in_water {
            CRAWL
        } else {
            speed
        }
    }

    /// An axolotl may play dead when something hurts it in water.
    pub(super) fn may_play_dead(&mut self, src: &DamageSource, damage: f32) {
        if self.kind.name != "minecraft:axolotl" || self.mob().is_none_or(|m| m.x.no_ai) {
            return;
        }
        if self.rng.next_int(3) != 0 {
            return;
        }
        let m = self.m();
        let (health, weak) = (m.health, m.health / m.max_health < 0.5);
        let playing = m.x.play_dead > 0;
        let plays = (self.rng.next_int(3) as f32) < damage || weak;
        let somebody = src.attacker.is_some() || src.direct_entity().is_some();
        if plays && damage < health && self.in_water && somebody && !playing {
            self.m().x.play_dead = PLAY_DEAD;
        }
    }

    /// Runs the timers of an axolotl. True while it lies still.
    pub(super) fn plays_dead(&mut self, level: &impl Level) -> bool {
        let x = &mut self.m().x;
        x.hunt_rest = (x.hunt_rest - 1).max(0);
        let left = x.play_dead;
        let lies = left > 0;
        let index = DATA_PLAYING_DEAD.index;
        self.meta.set(index, MetaValue::Boolean(lies));
        if !lies {
            return false;
        }
        if left == PLAY_DEAD && self.in_water {
            self.heal_in_hiding();
        }
        if self.m().x.target.is_some() {
            self.set_target(level, None, reason::FORGOT_TARGET);
            self.m().x.hunt_rest = HUNT_REST;
        }
        let m = self.m();
        m.x.play_dead = left - 1;
        m.nav.stop();
        m.zza *= 0.98;
        m.jumping = false;
        true
    }

    fn heal_in_hiding(&mut self) {
        let Some(id) = MOB_EFFECT.id("regeneration") else {
            return;
        };
        let spec = EffectSpec {
            effect: id as i32,
            amplifier: 0,
            duration: PLAY_DEAD,
            ambient: false,
            visible: true,
            icon: true,
            hidden: None,
        };
        self.add_mob_effect_by(spec, EffectCause::of(cause::UNKNOWN));
    }
}

#[cfg(test)]
#[path = "axolotl_tests.rs"]
mod tests;
