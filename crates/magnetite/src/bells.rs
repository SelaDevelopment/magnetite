// Bells that resonate when raiders are near.

use crate::game::Game;
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::{Aabb, EffectSpec, Vec3, is_raider};

/// Ticks after the ring when a bell starts to resonate.
const STARTS: i64 = 5;
/// Ticks after the ring when the raiders glow.
const ENDS: i64 = 45;
/// Raiders this close make a bell resonate.
const HEARS: f64 = 32.0;
/// Raiders this close glow.
const REVEALS: f64 = 48.0;
/// Ticks a raider glows.
const GLOW: i32 = 60;

/// A bell that rang.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rung {
    dim: u8,
    pos: [i32; 3],
    at: i64,
    resonates: bool,
}

fn center(pos: [i32; 3]) -> Vec3 {
    Vec3::from_array(pos.map(|v| f64::from(v) + 0.5))
}

impl Game {
    /// Remembers a bell that rang in the active world.
    pub(crate) fn bell_rang(&mut self, pos: [i32; 3]) {
        let (dim, at) = (self.dims.active, self.world.game_time);
        self.bells.retain(|b| b.dim != dim || b.pos != pos);
        self.bells.push(Rung {
            dim,
            pos,
            at,
            resonates: false,
        });
    }

    // Ids of the living raiders around a bell.
    fn raiders_near(&self, pos: [i32; 3], range: f64) -> Vec<i32> {
        let c = center(pos);
        let area = Aabb::new(c, c).inflate(range, range, range);
        let mut ids = self.living_in(&area, is_raider);
        ids.retain(|&id| {
            let seen = self.entities.published(id).map(|p| p.read());
            seen.is_some_and(|s| Vec3::new(s.x, s.y, s.z).distance_sqr(c) < range * range)
        });
        ids
    }

    /// Lets the bells of the active world resonate and reveal raiders.
    pub(crate) fn bells_tick(&mut self) {
        if self.bells.is_empty() {
            return;
        }
        let (dim, now) = (self.dims.active, self.world.game_time);
        let mut bells = std::mem::take(&mut self.bells);
        bells.retain_mut(|b| {
            if b.dim != dim {
                return true;
            }
            let age = now - b.at;
            if !b.resonates && age >= STARTS {
                b.resonates = !self.raiders_near(b.pos, HEARS).is_empty();
                if !b.resonates {
                    return false;
                }
                let name = "minecraft:block.bell.resonate";
                crate::mob_gear::sound_at(self, name, 4, center(b.pos), 1.0, 1.0);
            }
            if age >= ENDS {
                self.reveal_raiders(b.pos);
            }
            (0..ENDS).contains(&age)
        });
        bells.append(&mut self.bells);
        self.bells = bells;
    }

    fn reveal_raiders(&mut self, pos: [i32; 3]) {
        let Some(glowing) = magnetite_data::registries::MOB_EFFECT.id("minecraft:glowing") else {
            return;
        };
        let raiders = self.raiders_near(pos, REVEALS);
        for id in magnetite_block::asks::bell_resonate(pos, raiders) {
            if let Some(e) = self.entities.get_mut(id) {
                let glow = EffectSpec {
                    effect: glowing as i32,
                    amplifier: 0,
                    duration: GLOW,
                    ambient: false,
                    visible: true,
                    icon: true,
                    hidden: None,
                };
                e.add_mob_effect_by(glow, EffectCause::of(cause::UNKNOWN));
            }
        }
    }
}

#[cfg(test)]
#[path = "bells_tests.rs"]
mod tests;
