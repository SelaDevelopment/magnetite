// What running effects change on a mob.

use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::potion::EffectSpec;

fn zombie(y: f64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:zombie").unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, y, 0.5), Rng::new(3)).unwrap());
    e.m().x.persistent = true;
    e
}

fn give(e: &mut Entity<()>, name: &str, amplifier: i32, duration: i32) {
    let spec = EffectSpec::named(name, amplifier, duration).unwrap();
    assert!(e.add_mob_effect(spec), "{name}");
}

fn run(e: &mut Entity<()>, ticks: u64) {
    (0..ticks).for_each(|t| e.tick_mob_effects(t, &mut Vec::new()));
}

#[test]
fn effects_change_attributes_until_they_end() {
    let mut e = zombie(0.0);
    let (attack, speed) = (e.m().x.attack, e.m().movement_speed());
    give(&mut e, "strength", 1, 5);
    assert_eq!(e.m().x.attack, attack + 6.0);
    give(&mut e, "slowness", 0, 5);
    assert!((e.m().movement_speed() - speed * 0.85).abs() < 1e-6);
    run(&mut e, 5);
    assert!(e.mob_effects.is_empty());
    assert_eq!(e.m().x.attack, attack);
    assert!((e.m().movement_speed() - speed).abs() < 1e-9);
}

#[test]
fn more_health_survives_a_save_and_leaves_with_its_effect() {
    let mut e = zombie(0.0);
    give(&mut e, "health_boost", 1, 500);
    assert_eq!(e.m().max_health, 28.0);
    e.m().health = 27.0;
    let tag = crate::nbt::entity_to_nbt(&e).unwrap();
    let mut back: Entity<()> =
        spawned(crate::nbt::entity_from_nbt(e.kind.name, e.pos, &tag, 2).unwrap());
    assert_eq!((back.m().health, back.m().max_health), (27.0, 28.0));
    assert!(back.remove_mob_effect("health_boost"));
    assert_eq!((back.m().health, back.m().max_health), (20.0, 20.0));
}
