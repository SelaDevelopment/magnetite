// Entities that slide down the side of a honey block.

use crate::entity::{Body, Effect, Entity};
use crate::math::Vec3;

// Share of the speed that air leaves each tick.
const DRAG: f64 = 0.98_f32 as f64;
const GRAVITY: f64 = 0.08;
// Speed of a slide.
const SLIDE: f64 = -0.05;

fn before(y: f64) -> f64 {
    y / DRAG + GRAVITY
}

fn after(y: f64) -> f64 {
    (y - GRAVITY) * DRAG
}

/// True when a body of some width hangs at the side of a honey block.
pub fn hangs_at(pos: Vec3, width: f32, block: [i32; 3]) -> bool {
    if pos.y > f64::from(block[1]) + 0.9375 - 1.0e-7 {
        return false;
    }
    let reach = 0.4375 + f64::from(width / 2.0);
    let off = |at: f64, b: i32| (f64::from(b) + 0.5 - at).abs() + 1.0e-7 > reach;
    off(pos.x, block[0]) || off(pos.z, block[2])
}

impl<P> Entity<P> {
    /// Slows an entity that falls along a honey block. True when it slides.
    pub fn slide_down(&mut self, block: [i32; 3]) -> bool {
        // Items and falling blocks already went through the air of this tick.
        let late = matches!(self.body, Body::Item(_) | Body::Falling(_))
            || self.kind.name == "minecraft:tnt";
        let air = if late { DRAG } else { 1.0 };
        let speed = before(self.vel.y / air);
        if self.on_ground || speed >= -0.08 || !hangs_at(self.pos, self.size().width, block) {
            return false;
        }
        let side = if speed < -0.13 { SLIDE / speed } else { 1.0 };
        self.vel = Vec3::new(self.vel.x * side, after(SLIDE) * air, self.vel.z * side);
        self.fall_distance = 0.0;
        self.needs_sync = true;
        true
    }

    /// Sound and particles of a slide that some kinds of entities make.
    pub fn slide_effects(&mut self, fx: &mut Vec<Effect>) {
        let name = self.kind.name;
        let makes = self.kind.is_living()
            || name == "minecraft:tnt"
            || ["minecart", "boat", "raft"]
                .iter()
                .any(|k| name.ends_with(k));
        if !makes {
            return;
        }
        if self.rng.next_int(5) == 0 {
            self.play_sound("minecraft:block.honey_block.slide", 1.0, 1.0, fx);
        }
        if self.rng.next_int(5) == 0 {
            self.broadcast_status(53, fx);
        }
    }
}

#[cfg(test)]
mod tests {}
