// Unit tests of mob freezing, the freezing effect, freeze damage and effect immunity.

use super::frost::{FROST_SPEED_ID, TICKS_TO_FREEZE, freeze_damage_scale, frost_slowdown};
use crate::entity::{DamageSource, Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::tests::TestWorld;
use crate::potion::EffectSpec;

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let pos = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(super::new_mob(1, kind, pos, Rng::new(3)).unwrap());
    e.on_ground = true;
    e
}

fn snow() -> TestWorld {
    let mut w = TestWorld::default();
    let s = magnetite_data::blocks::default_state("powder_snow").unwrap();
    w.blocks.insert([0, 0, 0], s);
    w.blocks.insert([0, 1, 0], s);
    w
}

fn effect(name: &str, duration: i32) -> EffectSpec {
    EffectSpec {
        effect: magnetite_data::registries::MOB_EFFECT.id(name).unwrap() as i32,
        amplifier: 0,
        duration,
        ambient: false,
        visible: true,
        icon: true,
    }
}

fn run(e: &mut Entity<()>, w: &TestWorld, ticks: u32) {
    for _ in 0..ticks {
        e.age += 1;
        e.tick_freezing(w, u64::from(e.age), &mut Vec::new());
    }
}

fn frost_modifier(e: &Entity<()>) -> Option<f64> {
    let (a, _) = e.mob_attribute("movement_speed")?;
    a.modifiers
        .iter()
        .find(|m| m.id == FROST_SPEED_ID)
        .map(|m| m.amount)
}

#[test]
fn powder_snow_freezes_a_mob_and_warmth_thaws_it_twice_as_fast() {
    let w = snow();
    let mut cow = mob("cow");
    run(&mut cow, &w, 30);
    assert_eq!(cow.ticks_frozen(), 30);
    run(&mut cow, &w, 200);
    assert_eq!(cow.ticks_frozen(), TICKS_TO_FREEZE);
    let warm = TestWorld::default();
    run(&mut cow, &warm, 10);
    assert_eq!(cow.ticks_frozen(), TICKS_TO_FREEZE - 20);
    run(&mut cow, &warm, 100);
    assert_eq!(cow.ticks_frozen(), 0);
}

#[test]
fn the_freezing_effect_chills_a_mob_away_from_snow() {
    let warm = TestWorld::default();
    let mut cow = mob("cow");
    cow.add_mob_effect(effect("freezing", 600));
    run(&mut cow, &warm, 50);
    assert_eq!(cow.ticks_frozen(), 50);
    // Undead, snow golems and burning mobs never freeze, like canFreeze.
    let mut z = mob("zombie");
    run(&mut z, &snow(), 50);
    assert_eq!(z.ticks_frozen(), 0);
    let mut golem = mob("snow_golem");
    run(&mut golem, &snow(), 50);
    assert_eq!(golem.ticks_frozen(), 0);
    let mut burning = mob("cow");
    burning.m().x.fire_ticks = 100;
    run(&mut burning, &snow(), 50);
    assert_eq!(burning.ticks_frozen(), 0);
}

#[test]
fn a_full_freeze_hurts_every_forty_ticks_and_harder_under_the_effect() {
    let w = snow();
    let mut cow = mob("cow");
    run(&mut cow, &w, 140);
    let before = cow.mob().unwrap().health;
    // The age reaches a multiple of forty at tick one hundred sixty.
    run(&mut cow, &w, 20);
    let after = cow.mob().unwrap().health;
    assert!((before - after - 1.0).abs() < 1e-4, "{before} {after}");
    let mut chilled = mob("cow");
    chilled.add_mob_effect(effect("freezing", 6000));
    run(&mut chilled, &w, 70);
    let before = chilled.mob().unwrap().health;
    chilled.m().invulnerable_time = 0;
    run(&mut chilled, &w, 10);
    let after = chilled.mob().unwrap().health;
    assert!((before - after - 1.5).abs() < 1e-4, "{before} {after}");
}

#[test]
fn freezing_slows_a_mob_by_its_share_of_a_full_freeze() {
    assert!((frost_slowdown(70) + 0.025).abs() < 1e-6);
    assert!((frost_slowdown(400) + 0.05).abs() < 1e-6);
    let w = snow();
    let mut cow = mob("cow");
    assert_eq!(frost_modifier(&cow), None);
    run(&mut cow, &w, 70);
    let amount = frost_modifier(&cow).unwrap();
    assert!((amount + 0.025).abs() < 1e-6, "{amount}");
    run(&mut cow, &TestWorld::default(), 40);
    assert_eq!(frost_modifier(&cow), None);
}

#[test]
fn the_cold_hurts_blazes_five_times_over() {
    let freeze = DamageSource::named("freeze");
    let blaze = magnetite_data::entities::by_name("blaze").unwrap().id;
    let cow = magnetite_data::entities::by_name("cow").unwrap().id;
    assert_eq!(freeze_damage_scale(blaze, &freeze), 5.0);
    assert_eq!(freeze_damage_scale(cow, &freeze), 1.0);
    assert_eq!(
        freeze_damage_scale(blaze, &DamageSource::named("magic")),
        1.0
    );
}

#[test]
fn immune_types_shrug_off_their_effects() {
    let mut skeleton = mob("skeleton");
    skeleton.add_mob_effect(effect("poison", 100));
    skeleton.add_mob_effect(effect("regeneration", 100));
    skeleton.add_mob_effect(effect("freezing", 100));
    assert!(skeleton.mob_effects.is_empty());
    skeleton.add_mob_effect(effect("speed", 100));
    assert_eq!(skeleton.mob_effects.len(), 1);
    let mut spider = mob("spider");
    spider.add_mob_effect(effect("poison", 100));
    assert!(spider.mob_effects.is_empty());
    let mut silverfish = mob("silverfish");
    silverfish.add_mob_effect(effect("infested", 100));
    assert!(silverfish.mob_effects.is_empty());
    let mut cow = mob("cow");
    cow.add_mob_effect(effect("poison", 100));
    cow.add_mob_effect(effect("freezing", 100));
    assert_eq!(cow.mob_effects.len(), 2);
}
