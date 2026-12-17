// Unit tests of swimming squids and their ink.

use super::*;
use crate::entity::DamageSource;
use crate::mob::meadow_tests::{Meadow, animal, live, near, sounds};

const FOE: i32 = 30;
const DEEP: Vec3 = Vec3::new(0.5, 9.0, 0.5);

fn swims(name: &str) -> Entity<()> {
    let mut e = animal(name, DEEP, 4);
    e.on_ground = false;
    e
}

fn ink(fx: &[Effect]) -> usize {
    let cloud = |f: &&Effect| matches!(f, Effect::Sound { packet, .. } if packet.len() > 40);
    fx.iter().filter(cloud).count()
}

fn hit(e: &mut Entity<()>, w: &Meadow) -> Vec<Effect> {
    let mut fx = Vec::new();
    let src = DamageSource::mob_attack(FOE, Vec3::new(2.5, 9.0, 0.5));
    assert!(e.hurt(&src, 1.0, w.now.get(), &mut fx));
    fx
}

#[test]
fn a_squid_moves_through_the_water() {
    let w = Meadow::sea();
    let mut e = swims("squid");
    live(&mut e, &w, 200);
    assert!(e.pos.distance_sqr(DEEP) > 0.5);
    assert!(e.in_water);
}

#[test]
fn a_hurt_squid_spits_ink_and_flees() {
    let mut w = Meadow::sea();
    w.crowd = vec![near(FOE, "zombie", Vec3::new(2.5, 9.0, 0.5))];
    let mut e = swims("squid");
    live(&mut e, &w, 2);
    let fx = hit(&mut e, &w);
    assert_eq!(sounds(&fx, "minecraft:entity.squid.squirt"), 1);
    assert_eq!(ink(&fx), 30);
    live(&mut e, &w, 60);
    assert!(e.pos.x < -1.0, "away from the zombie, {:?}", e.pos);
}

#[test]
fn a_hurt_glow_squid_goes_dark_for_a_while() {
    let at = glow_squid::DATA_DARK_TICKS_REMAINING.index;
    let mut w = Meadow::sea();
    w.crowd = vec![near(FOE, "zombie", Vec3::new(2.5, 9.0, 0.5))];
    let mut e = swims("glow_squid");
    live(&mut e, &w, 2);
    let fx = hit(&mut e, &w);
    assert_eq!(sounds(&fx, "minecraft:entity.glow_squid.squirt"), 1);
    assert_eq!(e.meta.get(at), Some(&MetaValue::Int(DARK)));
    live(&mut e, &w, 10);
    assert_eq!(e.meta.get(at), Some(&MetaValue::Int(DARK - 10)));
    live(&mut e, &w, 100);
    assert_eq!(e.meta.get(at), Some(&MetaValue::Int(0)));
}

#[test]
fn a_squid_on_land_only_falls() {
    let w = Meadow::default();
    let mut e = animal("squid", Vec3::new(0.5, 3.0, 0.5), 4);
    e.on_ground = false;
    live(&mut e, &w, 40);
    assert!(e.on_ground);
    assert!((e.pos.x - 0.5).abs() < 1.0e-6 && (e.pos.z - 0.5).abs() < 1.0e-6);
}
