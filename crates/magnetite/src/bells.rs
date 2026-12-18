// Bells that resonate when raiders are near.

use crate::game::Game;
use crate::villager_life::{is_bell, is_villager};
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::mob::brain::Note;
use magnetite_entity::{Aabb, EffectSpec, Vec3, is_raider};

/// Ticks a bell swings before it can resonate.
const STARTS: i32 = 5;
/// Ticks a bell swings.
const SWINGS: i32 = 50;
/// Ticks a bell resonates before the raiders glow.
const RESONATES: i32 = 40;
/// Ticks a bell keeps in mind who is around.
const REMEMBERS: i64 = 60;
/// Raiders and villagers this close hear a bell.
const HEARS: f64 = 32.0;
/// Raiders this close glow.
const REVEALS: f64 = 48.0;
/// Ticks a raider glows.
const GLOW: i32 = 60;

/// A bell that rang.
#[derive(Debug)]
pub(crate) struct Rung {
    dim: u8,
    pos: [i32; 3],
    // Ticks it swings. None once it hangs still.
    swings: Option<i32>,
    resonates: bool,
    resonated: i32,
    // Raiders and villagers around it and when it looked for them.
    near: Vec<i32>,
    looked: i64,
}

fn center(pos: [i32; 3]) -> Vec3 {
    Vec3::from_array(pos.map(|v| f64::from(v) + 0.5))
}

impl Game {
    /// Remembers a bell that rang in the active world and tells the villagers.
    pub(crate) fn bell_rang(&mut self, pos: [i32; 3]) {
        let (dim, now) = (self.dims.active, self.world.game_time);
        let old = self.bells.iter().position(|b| b.dim == dim && b.pos == pos);
        let mut bell = match old {
            Some(i) if now <= self.bells[i].looked + REMEMBERS => self.bells.swap_remove(i),
            old => {
                // A bell that still resonates goes on with it.
                let old = old.map(|i| self.bells.swap_remove(i));
                let area = Aabb::new(center(pos), center(pos)).inflate(48.5, 48.5, 48.5);
                let near = self.living_in(&area, |kind| is_raider(kind) || is_villager(kind));
                Rung {
                    dim,
                    pos,
                    swings: None,
                    resonates: old.is_some_and(|b| b.resonates),
                    resonated: 0,
                    near,
                    looked: now,
                }
            }
        };
        (bell.swings, bell.resonated) = (Some(0), 0);
        for id in self.around(&bell, HEARS, is_villager) {
            if let Some(v) = self.entities.get_mut(id) {
                v.villager_note(Note::Bell(now));
            }
        }
        self.bells.push(bell);
    }

    // The living of some types a bell knows of within a distance.
    fn around(&self, bell: &Rung, range: f64, wanted: impl Fn(u32) -> bool) -> Vec<i32> {
        let c = center(bell.pos);
        let close = |id: &i32| {
            let seen = self.entities.published(*id).map(|p| p.read());
            seen.is_some_and(|s| {
                let at = Vec3::new(s.x, s.y, s.z);
                s.alive && wanted(s.kind) && at.distance_sqr(c) < range * range
            })
        };
        bell.near.iter().copied().filter(close).collect()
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
            if !is_bell(magnetite_block::state::block_id(self.bs(b.pos))) {
                return false;
            }
            b.swings = b.swings.map(|t| t + 1).filter(|t| *t < SWINGS);
            if b.swings.is_some_and(|t| t >= STARTS)
                && b.resonated == 0
                && !self.around(b, HEARS, is_raider).is_empty()
            {
                b.resonates = true;
                let name = "minecraft:block.bell.resonate";
                crate::mob_gear::sound_at(self, name, 4, center(b.pos), 1.0, 1.0);
            }
            if b.resonates && b.resonated < RESONATES {
                b.resonated += 1;
            } else if b.resonates {
                b.resonates = false;
                let raiders = self.around(b, REVEALS, is_raider);
                self.reveal_raiders(b.pos, raiders);
            }
            b.swings.is_some() || b.resonates || now <= b.looked + REMEMBERS
        });
        bells.append(&mut self.bells);
        self.bells = bells;
    }

    fn reveal_raiders(&mut self, pos: [i32; 3], raiders: Vec<i32>) {
        let Some(glowing) = magnetite_data::registries::MOB_EFFECT.id("minecraft:glowing") else {
            return;
        };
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
