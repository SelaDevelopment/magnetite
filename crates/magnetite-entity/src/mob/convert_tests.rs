// Unit tests of the conversion counters.

use super::Conversion;
use crate::entity::{Effect, Entity, GameOp, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_nbt::Tag;

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let pos = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(super::super::new_mob(1, kind, pos, Rng::new(3)).unwrap());
    e.on_ground = true;
    e
}

fn asked(fx: &[Effect]) -> Option<Conversion> {
    fx.iter().find_map(|f| match f {
        Effect::Game(GameOp::Convert { how, .. }) => Some(*how),
        _ => None,
    })
}

// Ticks the counters until the mob asks to convert.
fn ticks_to_convert(e: &mut Entity<()>, w: &TestWorld, max: u32) -> Option<u32> {
    let snow = super::powder_snow().contains(&w.block(0, 0, 0));
    (1..=max).find(|_| {
        let mut fx = Vec::new();
        e.m().x.in_snow[0] = snow;
        e.tick_conversion(w, &mut fx);
        asked(&fx).is_some()
    })
}

// A column of a block at the origin.
fn column(name: &str, height: i32) -> TestWorld {
    let mut w = TestWorld::default();
    let s = magnetite_data::blocks::default_state(name).unwrap();
    for y in 0..height {
        w.blocks.insert([0, y, 0], s);
    }
    w
}

#[test]
fn each_zombie_saves_only_the_trackers_it_runs() {
    let snow = column("powder_snow", 2);
    let mut z = mob("zombie");
    assert_eq!(ticks_to_convert(&mut z, &snow, 200), None);
    let tag = crate::nbt::entity_to_nbt(&z).unwrap();
    assert_eq!(tag.get("FreezingTime").and_then(Tag::as_i64), Some(140));
    assert_eq!(
        tag.get("FrostbiteConversionTime").and_then(Tag::as_i64),
        Some(240)
    );
    assert_eq!(tag.get("InWaterTime").and_then(Tag::as_i64), Some(-1));
    let mut back: Entity<()> = spawned(
        crate::nbt::entity_from_nbt("minecraft:zombie", Vec3::new(0.5, 0.0, 0.5), &tag, 2).unwrap(),
    );
    assert_eq!(back.frost_conversion(), Some(240));
    assert_eq!(ticks_to_convert(&mut back, &snow, 400), Some(241));
    let drowned = crate::nbt::entity_to_nbt(&mob("drowned")).unwrap();
    assert!(drowned.get("InWaterTime").is_none());
    assert!(drowned.get("FreezingTime").is_some());
    let frostbite = crate::nbt::entity_to_nbt(&mob("frostbite")).unwrap();
    assert!(frostbite.get("InWaterTime").is_some());
    assert!(frostbite.get("FrostbiteConversionTime").is_none());
    let villager = crate::nbt::entity_to_nbt(&mob("zombie_villager")).unwrap();
    assert!(villager.get("InWaterTime").is_none() && villager.get("FreezingTime").is_none());
    // The plugin setters start and stop the zombie freezing conversion.
    let mut z = mob("zombie");
    assert!(z.start_frost_conversion(90));
    assert_eq!(z.frost_conversion(), Some(90));
    assert!(z.start_frost_conversion(-1));
    assert_eq!(z.frost_conversion(), Some(-1));
    assert!(!mob("frostbite").start_frost_conversion(5));
}

#[test]
fn the_counters_survive_a_save() {
    let w = column("water", 3);
    let mut z = mob("zombie");
    z.in_water = true;
    assert_eq!(ticks_to_convert(&mut z, &w, 650), None);
    let tag = crate::nbt::entity_to_nbt(&z).unwrap();
    assert_eq!(tag.get("InWaterTime").and_then(Tag::as_i64), Some(600));
    assert_eq!(
        tag.get("DrownedConversionTime").and_then(Tag::as_i64),
        Some(250)
    );
    let mut back: Entity<()> = spawned(
        crate::nbt::entity_from_nbt("minecraft:zombie", Vec3::new(0.5, 0.0, 0.5), &tag, 2).unwrap(),
    );
    back.in_water = true;
    assert_eq!(ticks_to_convert(&mut back, &w, 400), Some(251));
    let mut p = mob("piglin");
    assert_eq!(ticks_to_convert(&mut p, &TestWorld::default(), 100), None);
    let tag = crate::nbt::entity_to_nbt(&p).unwrap();
    assert_eq!(tag.get("TimeInOverworld").and_then(Tag::as_i64), Some(100));
}
