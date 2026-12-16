// Unit tests of entities in and behind blocks.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::physics::tests::TestWorld;

fn stone() -> u32 {
    blocks::default_state("stone").unwrap()
}

// A floor with one wall of stone two blocks to the east.
fn walled() -> TestWorld {
    let mut world = TestWorld::default();
    for y in 0..4 {
        for z in -2..=2 {
            world.blocks.insert([2, y, z], stone());
        }
    }
    world
}

fn mob(kind: &str, pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(kind).unwrap();
    spawned(crate::mob::new_mob(1, kind, pos, Rng::new(5)).unwrap())
}

#[test]
fn a_wall_stops_a_mob_unless_it_has_no_physics() {
    let world = walled();
    let start = Vec3::new(0.5, 0.0, 0.5);
    let push = Vec3::new(3.0, 0.0, 0.0);
    let mut pig = mob("pig", start);
    pig.move_self(&world, push, 0.0, true);
    assert!(pig.horizontal_collision && pig.pos.x < 2.0);
    pig.pos = start;
    pig.plugin_state_mut().no_physics = Some(true);
    let (moved, _) = pig.move_self(&world, push, 0.0, true);
    assert_eq!((pig.pos, moved.movement), (start + push, push));
    assert!(!pig.horizontal_collision);
}

#[test]
fn a_vex_flies_through_walls() {
    let world = walled();
    let mut vex = mob("vex", Vec3::new(0.5, 1.0, 0.5));
    vex.move_self(&world, Vec3::new(3.0, 0.0, 0.0), 0.0, true);
    assert_eq!(vex.pos.x, 3.5);
    assert!(!vex.no_physics(), "others still bump into it");
}

#[test]
fn eyes_in_stone_choke() {
    let mut world = TestWorld::default();
    let cow = mob("cow", Vec3::new(0.5, 0.0, 0.5));
    let solid = |s| blocks::is_solid(s);
    assert!(!cow.in_wall(&world, solid));
    world.blocks.insert([0, 0, 0], stone());
    assert!(!cow.in_wall(&world, solid), "only the eyes count");
    world.blocks.insert([0, 1, 0], stone());
    assert!(cow.in_wall(&world, solid));
    assert!(!cow.in_wall(&world, |_| false), "the block lets it breathe");
}

#[test]
fn a_mob_in_stone_gets_hurt() {
    let mut world = TestWorld::default();
    for y in 0..3 {
        world.blocks.insert([0, y, 0], stone());
    }
    let mut cow = mob("cow", Vec3::new(0.5, 0.0, 0.5));
    let full = cow.mob().unwrap().health;
    cow.tick_mob(&world, &mut Vec::new());
    assert_eq!(cow.mob().unwrap().health, full - 1.0);
    let mut ghost = mob("cow", Vec3::new(0.5, 0.0, 0.5));
    ghost.plugin_state_mut().no_physics = Some(true);
    ghost.tick_mob(&world, &mut Vec::new());
    assert_eq!(ghost.mob().unwrap().health, full);
}
