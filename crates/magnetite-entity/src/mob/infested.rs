// Silverfish that burst out of hurt infested entities.

use super::new_mob;
use crate::birth::SpawnReason;
use crate::entity::{Effect, Entity, entity_rng};
use crate::math::{Vec3, mth};
use std::f32::consts::FRAC_PI_2;

const CHANCE: f32 = 0.1;

/// A hurt entity with the infested effect may let silverfish out.
pub fn infested_hurt<P>(e: &mut Entity<P>, fx: &mut Vec<Effect>) {
    if e.rng.next_float() > CHANCE {
        return;
    }
    let Some(kind) = magnetite_data::entities::by_name("minecraft:silverfish") else {
        return;
    };
    let b = e.bbox();
    let at = e.pos + Vec3::new(0.0, (b.max.y - b.min.y) / 2.0, 0.0);
    for _ in 0..1 + e.rng.next_int(2) {
        let Some(mut fish) = new_mob(0, kind, at, entity_rng()) else {
            return;
        };
        let turn = f64::from((e.rng.next_float() * 2.0 - 1.0) * FRAC_PI_2);
        let look = mth::view_vector(e.yaw, e.pitch).multiply(0.3, 0.45, 0.3);
        let (sin, cos) = turn.sin_cos();
        fish.vel = Vec3::new(
            look.x * cos + look.z * sin,
            look.y,
            look.z * cos - look.x * sin,
        );
        fish.sync_velocity = true;
        fish.yaw = fish.rng.next_float() * 360.0;
        fish.birth.reason = SpawnReason::PotionEffect;
        let mut cry = Vec::new();
        fish.play_sound("minecraft:entity.silverfish.hurt", 1.0, 1.0, &mut cry);
        fx.push(Effect::Spawn(Box::new(fish)));
        fx.append(&mut cry);
    }
}

#[cfg(test)]
#[path = "infested_tests.rs"]
mod tests;
