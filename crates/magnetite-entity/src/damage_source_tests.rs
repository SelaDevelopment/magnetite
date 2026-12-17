// Unit tests of the direction a hit pushes.

use super::*;
use crate::entity::{Entity, spawned};
use crate::math::Rng;

fn pushed(src: &DamageSource) -> Vec3 {
    let kind = magnetite_data::entities::by_name("zombie").expect("a type");
    let cow = crate::mob::new_mob(3, kind, Vec3::ZERO, Rng::new(1));
    let mut e: Entity<()> = spawned(cow.expect("a mob"));
    assert!(e.hurt(src, 1.0, 10, &mut Vec::new()));
    e.vel
}

#[test]
fn projectiles_push_along_their_flight() {
    let at = Vec3::new(0.3, 1.0, 0.3);
    let arrow = DamageSource::projectile("minecraft:arrow", None, false, at);
    let v = pushed(&arrow);
    assert!(v.x < 0.0 && v.z < 0.0, "away from a point {v:?}");
    let v = pushed(&arrow.flying(Vec3::new(2.0, -0.5, 0.0)));
    assert!(v.x > 0.3 && v.z.abs() < 1e-9, "along the flight {v:?}");
}
