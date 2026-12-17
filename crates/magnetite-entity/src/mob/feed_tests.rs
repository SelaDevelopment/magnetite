// Food of animals and babies that grow early.

use super::{is_food, mount_meal};
use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;

#[test]
fn animals_eat_what_their_tags_say() {
    for (name, item, eats) in [
        ("wolf", "salmon", true),
        ("wolf", "bone", false),
        ("strider", "warped_fungus", true),
        ("hoglin", "crimson_fungus", true),
        ("bee", "wither_rose", true),
        ("axolotl", "tropical_fish_bucket", true),
        ("mule", "sugar", true),
        ("parrot", "wheat_seeds", false),
        ("polar_bear", "cod", false),
    ] {
        assert_eq!(is_food(name, item), eats, "{name} and {item}");
    }
    assert_eq!(mount_meal("horse", "hay_block").heal, 20.0);
    assert_eq!(mount_meal("llama", "hay_block").heal, 10.0);
}

#[test]
fn a_baby_fed_to_the_end_rests_before_it_breeds() {
    let kind = magnetite_data::entities::by_name("cow").unwrap();
    let mut cow: Entity<()> = spawned(new_mob(5, kind, Vec3::ZERO, Rng::new(3)).unwrap());
    cow.apply_age(-24000);
    assert_eq!(cow.bite_seconds(), 120);
    cow.age_up(120, true);
    assert_eq!(cow.m().x.age, -21600);
    assert!(cow.can_age_up());
    cow.age_up(5000, true);
    assert!(!cow.is_young());
    assert_eq!(cow.m().x.age, 24000);
    let mut fx = Vec::new();
    for _ in 0..40 {
        cow.tick_sparkles(&mut fx);
    }
    assert_eq!(fx.len(), 10);
}
