// Unit tests of the mobs that vanish far from players.

use super::*;
use crate::mob::grief::set_carried_block;
use crate::mob::meadow_tests::{HOME, Meadow, animal};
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
