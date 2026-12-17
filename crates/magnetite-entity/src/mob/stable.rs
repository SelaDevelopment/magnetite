// What horses and camels do on their own.

use super::mount::{FLAG_EATING, FLAG_STANDING, HORSES};
use crate::entity::{Effect, Entity, Level};
use crate::entity_events::regain;
use magnetite_data::blocks;

/// One chance in this many ticks to heal.
const HEALS: i32 = 900;
/// One chance in this many ticks to start grazing.
const GRAZES: i32 = 300;
/// Ticks a horse grazes.
const MEAL: i32 = 50;
/// Ticks a horse rears.
const REARS: i32 = 20;

/// A horse that rears now and then.
#[derive(Debug, Clone, Default)]
pub(crate) struct RandomStand {
    // Grows until the horse rears.
    next: Option<i32>,
}

impl RandomStand {
    /// True when the horse rears now.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>) -> bool {
        let rest = -e.ambient_interval();
        let next = self.next.unwrap_or(rest) + 1;
        let due = next > 0 && e.rng.next_int(1000) < next;
        self.next = Some(if due { rest } else { next });
        due && !e.immobile() && e.rng.next_int(10) == 0
    }

    /// Rears and neighs.
    pub(crate) fn start<P>(e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        e.rear();
        if let Some(sound) = e.ambient_voice(level) {
            e.speak(&sound, fx);
        }
    }
}

impl<P> Entity<P> {
    fn grazes(&self) -> bool {
        let name = self.short_name();
        (HORSES.contains(&name) || self.is_camel()) && !name.ends_with("llama")
    }

    /// True for a horse with its head in the grass.
    pub(crate) fn grazing(&self) -> bool {
        (HORSES.contains(&self.short_name()) || self.is_camel())
            && self.horse_flags() & FLAG_EATING != 0
    }

    /// Lifts the head of a grazing horse.
    pub(crate) fn stop_grazing(&mut self) {
        if self.grazing() {
            self.set_horse_flag(FLAG_EATING, false);
        }
    }

    /// Stands a horse on its hind legs.
    pub(crate) fn rear(&mut self) {
        let name = self.short_name();
        // Llamas never rear.
        if !HORSES.contains(&name) || name.ends_with("llama") {
            return;
        }
        self.set_horse_flag(FLAG_EATING, false);
        self.set_horse_flag(FLAG_STANDING, true);
        self.horse().standing = REARS;
    }

    /// Gets a horse ready for a rider.
    pub fn ready_for_rider(&mut self) {
        self.stop_grazing();
        if HORSES.contains(&self.short_name()) {
            self.set_horse_flag(FLAG_STANDING, false);
            self.horse().standing = 0;
        }
    }

    /// Slow healing and grazing.
    pub(crate) fn tick_stable(&mut self, level: &impl Level) {
        if self.rng.next_int(HEALS) == 0 {
            self.heal_naturally(1.0, regain::REGEN);
        }
        if !self.grazes() {
            return;
        }
        let hungry = !self.grazing() && self.passengers.is_empty();
        if hungry && self.rng.next_int(GRAZES) == 0 {
            let [x, y, z] = self.block_pos();
            let below = level.block(x, y - 1, z);
            if blocks::block_of_state(below).is_some_and(|b| b.name == "minecraft:grass_block") {
                self.set_horse_flag(FLAG_EATING, true);
            }
        }
        if self.grazing() {
            let h = self.horse();
            h.grazed += 1;
            if h.grazed > MEAL {
                h.grazed = 0;
                self.set_horse_flag(FLAG_EATING, false);
            }
        }
    }
}

#[cfg(test)]
#[path = "stable_tests.rs"]
mod tests;
