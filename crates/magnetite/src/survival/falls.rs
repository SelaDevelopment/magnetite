// Falls that riders share with what they ride.

use super::hazards;
use crate::game::Game;
use crate::settled::Settled;
use magnetite_entity::Fall;

impl Game {
    /// Hurts the riders of an entity that fell.
    pub(crate) fn riders_fall(&mut self, id: i32, fall: Fall) {
        let riders = self.ent(id).map(|e| e.passengers.clone());
        let tick = self.tick;
        for rider in riders.unwrap_or_default() {
            let view = Settled::new(&self.chunks, self.world_info(), tick);
            let mut fx = Vec::new();
            let Some(e) = self.entities.get_mut(rider) else {
                continue;
            };
            if e.is_player() {
                hazards::take_fall(e, &view, fall, tick, &mut fx);
            } else {
                e.take_fall(&view, fall, tick, &mut fx);
            }
            self.apply_effects(fx);
        }
    }
}

#[cfg(test)]
#[path = "fall_tests.rs"]
mod tests;
