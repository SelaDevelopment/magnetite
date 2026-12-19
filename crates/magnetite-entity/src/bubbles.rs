// What bubble columns do to the entities in them.

use crate::entity::{Effect, Entity};
use crate::ext::Ext;
use crate::gameevent::GameEvent;
use crate::math::Vec3;

/// A block of a bubble column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    /// Where it is.
    pub at: [i32; 3],
    /// It drags down.
    pub down: bool,
    /// Air sits on top of it.
    pub open: bool,
}

impl<P> Entity<P> {
    /// Lifts this entity or drags it down.
    pub fn ride_bubbles(&mut self, column: Column, fx: &mut Vec<Effect>) {
        if column.open && matches!(self.ext(), Some(Ext::Boat(_))) {
            self.shake_boat(column.down, fx);
            return;
        }
        if self.stuck_arrow() {
            return;
        }
        self.float_along(column);
        if column.open {
            splash(self, column.at, fx);
        } else {
            self.fall_distance = 0.0;
        }
    }

    // Changes the speed on the side that moves the entity.
    fn float_along(&mut self, column: Column) {
        if self.is_player() || self.player_rider {
            return;
        }
        let step = match (column.open, column.down) {
            (_, true) => -0.03,
            (true, false) => 0.1,
            (false, false) => 0.06,
        };
        let y = self.vel.y + step;
        let name = self.kind.name;
        // Only projectiles get faster without a limit.
        let free = crate::projectile_hooks::is_projectile(name) && name != "minecraft:ender_pearl";
        self.vel.y = match (column.open, column.down) {
            _ if free => y,
            (true, true) => y.max(-0.9),
            (true, false) => y.min(1.8),
            (false, true) => y.max(-0.3),
            (false, false) => y.min(0.7),
        };
    }

    fn stuck_arrow(&self) -> bool {
        self.thing().is_some_and(|t| t.stuck_in_ground())
    }

    // A boat on a column sinks or jumps after a while.
    fn shake_boat(&mut self, down: bool, fx: &mut Vec<Effect>) {
        let Some(Ext::Boat(b)) = self.ext_mut() else {
            return;
        };
        b.above_bubble = true;
        b.bubble_down = down;
        if b.bubble_time == 0 {
            b.bubble_time = 60;
        }
        if !b.sunk() && self.rng.next_int(100) == 0 {
            self.game_event(GameEvent::Splash, fx);
        }
    }
}

// Drops and bubbles on top of a column.
fn splash<P>(e: &mut Entity<P>, at: [i32; 3], fx: &mut Vec<Effect>) {
    for _ in 0..2 {
        for (name, rise, speed) in [
            ("minecraft:splash", 0.0, 1.0),
            ("minecraft:bubble", 0.01, 0.2),
        ] {
            let x = f64::from(at[0]) + e.rng.next_double();
            let z = f64::from(at[2]) + e.rng.next_double();
            let spot = Vec3::new(x, f64::from(at[1] + 1), z);
            crate::missile::rising_particles(name, spot, rise, speed, fx);
        }
    }
}
