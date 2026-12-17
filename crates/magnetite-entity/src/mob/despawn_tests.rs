// Unit tests of the mobs that vanish far from players.

use super::*;
use crate::mob::grief::set_carried_block;
use crate::mob::meadow_tests::{HOME, Meadow, animal, set};
use crate::mob::raider::InRaid;
use magnetite_data::blocks;
use magnetite_protocol::types::ItemStack;

// A world with one player this far from the mob.
fn world(distance: f64) -> Meadow {
    Meadow {
        player_at: Some(distance * distance),
        ..Meadow::default()
    }
}

fn loose(name: &str) -> Entity<()> {
    let mut e = animal(name, HOME, 3);
    e.m().x.persistent = false;
    e
}

fn vanishes(e: &mut Entity<()>, distance: f64, ticks: u32) -> bool {
    let w = world(distance);
    let mut fx = Vec::new();
    (0..ticks).any(|_| {
        e.check_despawn(&w, &mut fx);
        e.removed
    })
}

#[test]
fn wild_mobs_vanish_beyond_128_blocks() {
    for name in [
        "zombie",
        "skeleton",
        "spider",
        "creeper",
        "enderman",
        "guardian",
        "slime",
        "ghast",
        "phantom",
        "witch",
        "pillager",
        "blaze",
        "vex",
        "hoglin",
        "squid",
        "bat",
        "silverfish",
        "zombie_horse",
    ] {
        assert!(!vanishes(&mut loose(name), 127.0, 1), "{name}");
        assert!(vanishes(&mut loose(name), 129.0, 1), "{name}");
    }
    for name in [
        "cow",
        "wolf",
        "villager",
        "iron_golem",
        "shulker",
        "warden",
        "allay",
    ] {
        assert!(!vanishes(&mut loose(name), 500.0, 5000), "{name}");
    }
    let mut kept = loose("zombie");
    kept.m().x.persistent = true;
    assert!(!vanishes(&mut kept, 500.0, 5000));
    let mut alone = loose("zombie");
    let mut fx = Vec::new();
    alone.check_despawn(&Meadow::default(), &mut fx);
    assert!(!alone.removed, "a world without players keeps its mobs");
}

#[test]
fn idle_mobs_vanish_between_32_and_128_blocks() {
    let mut e = loose("bat");
    assert!(!vanishes(&mut e, 60.0, 5000), "a bat that moves stays");
    e.m().no_action_time = 601;
    assert!(vanishes(&mut e, 60.0, 20_000));
    let mut e = loose("bat");
    e.m().no_action_time = 601;
    assert!(!vanishes(&mut e, 31.0, 1));
    assert_eq!(e.m().no_action_time, 0);
    // Light makes monsters idle on their own.
    let mut e = loose("zombie");
    assert!(!vanishes(&mut e, 60.0, 300));
    assert_eq!(e.m().no_action_time, 600);
    assert!(vanishes(&mut e, 60.0, 20_000));
}

#[test]
fn small_fish_vanish_sooner_and_bucket_fish_stay() {
    assert!(!vanishes(&mut loose("cod"), 63.0, 1));
    assert!(vanishes(&mut loose("cod"), 65.0, 1));
    assert!(vanishes(&mut loose("axolotl"), 129.0, 1));
    for (name, at) in [
        ("cod", abstract_fish::FROM_BUCKET.index),
        ("axolotl", axolotl::FROM_BUCKET.index),
        ("sulfur_cube", sulfur_cube::FROM_BUCKET.index),
    ] {
        let mut e = loose(name);
        set(&mut e, at, MetaValue::Boolean(true));
        assert!(!vanishes(&mut e, 200.0, 5), "{name}");
    }
}

#[test]
fn mobs_tied_to_something_stay() {
    let mut e = loose("enderman");
    let state = blocks::default_state("dirt").expect("dirt");
    set_carried_block(&mut e, state);
    assert!(!vanishes(&mut e, 200.0, 5));
    set_carried_block(&mut e, 0);
    assert!(vanishes(&mut e, 200.0, 5));
    let mut e = loose("zombie");
    e.vehicle = Some(5);
    assert!(!vanishes(&mut e, 200.0, 5));
    let mut e = loose("zombie");
    e.leash = Some(5);
    assert!(!vanishes(&mut e, 200.0, 5));
    let mut e = loose("pillager");
    e.m().x.raid = Some(InRaid::default());
    assert!(!vanishes(&mut e, 200.0, 5));
    let mut e = loose("sulfur_cube");
    let id = magnetite_data::registries::ITEM.id("stone").expect("stone");
    e.set_equipment(BODY, ItemStack::new(id as i32, 1));
    assert!(!vanishes(&mut e, 200.0, 5));
}

#[test]
fn patrols_cats_and_cured_zombies_have_their_own_rules() {
    let mut e = loose("pillager");
    e.set_kept("Patrolling", Some(Tag::Byte(1)));
    e.m().no_action_time = 601;
    assert!(!vanishes(&mut e, 100.0, 20_000));
    assert!(vanishes(&mut e, 129.0, 1));
    let mut e = loose("cat");
    assert!(!vanishes(&mut e, 200.0, 5));
    e.age = 2401;
    assert!(vanishes(&mut e, 200.0, 5));
    let mut e = loose("chicken");
    assert!(!vanishes(&mut e, 200.0, 5));
    e.set_kept("IsChickenJockey", Some(Tag::Byte(1)));
    assert!(vanishes(&mut e, 200.0, 5));
    let mut e = loose("wither");
    e.m().no_action_time = 601;
    assert!(!vanishes(&mut e, 500.0, 5));
    assert_eq!(e.m().no_action_time, 0);
    let kind = magnetite_data::entities::by_name("elder_guardian").expect("a type");
    let e = crate::mob::new_mob(1, kind, HOME, crate::Rng::new(1));
    assert!(e.expect("a mob").mob().expect("mob").x.persistent);
}
