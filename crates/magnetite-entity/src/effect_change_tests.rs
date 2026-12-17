// What running effects change on a mob.

use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;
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

fn value(e: &Entity<()>, name: &str) -> f64 {
    e.mob_attribute(name).unwrap().1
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
fn the_weaker_effect_takes_over_when_the_stronger_one_ends() {
    let mut e = zombie(0.0);
    let attack = e.m().x.attack;
    give(&mut e, "strength", 0, 50);
    give(&mut e, "strength", 1, 5);
    assert_eq!(e.m().x.attack, attack + 6.0);
    run(&mut e, 6);
    assert_eq!(e.m().x.attack, attack + 3.0);
    assert!(e.remove_mob_effect("strength"));
    assert_eq!(e.m().x.attack, attack);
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

#[test]
fn absorption_gives_hearts_and_ends_with_the_last_one() {
    let mut e = zombie(0.0);
    give(&mut e, "absorption", 1, 500);
    assert_eq!(e.absorption(), 8.0);
    assert_eq!(value(&e, "max_absorption"), 8.0);
    run(&mut e, 3);
    assert!(e.has_mob_effect("absorption"));
    e.set_absorption(0.0);
    run(&mut e, 1);
    assert!(!e.has_mob_effect("absorption"));
    assert_eq!(value(&e, "max_absorption"), 0.0);
}

#[test]
fn levitation_lifts_and_slow_falling_glides() {
    let w = TestWorld::default();
    let fall = |name: Option<&str>| {
        let mut e = zombie(40.0);
        if let Some(n) = name {
            give(&mut e, n, 1, 500);
        }
        for _ in 0..20 {
            e.tick_mob(&w, &mut Vec::new());
        }
        (e.pos.y - 40.0, e.fall_distance)
    };
    let (plain, distance) = fall(None);
    assert!(plain < -5.0 && distance > 5.0, "{plain} {distance}");
    let (glide, distance) = fall(Some("slow_falling"));
    assert!(glide < -0.5 && glide > -3.0, "{glide}");
    assert!(distance < 0.5, "{distance}");
    assert!(fall(Some("levitation")).0 > 0.8);
}

#[test]
fn jump_boost_raises_a_jump() {
    let w = TestWorld::default();
    let jump = |level: i32| {
        let mut e = zombie(0.0);
        e.on_ground = true;
        if level > 0 {
            give(&mut e, "jump_boost", level - 1, 500);
        }
        e.jump_from_ground(&w);
        e.vel.y
    };
    assert!((jump(2) - jump(0) - 0.2).abs() < 1e-6);
}
