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
fn mobs_stand_on_and_stop_at_solid_entities() {
    let boat = Aabb::new(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.4, 0.5625, 1.4));
    let world = TestWorld {
        solids: vec![boat],
        ..TestWorld::default()
    };
    let start = Vec3::new(0.5, 0.0, 0.5);
    let push = Vec3::new(2.0, 0.0, 0.0);
    let mut pig = mob("pig", start);
    pig.on_ground = true;
    pig.move_self(&world, push, 0.0, true);
    assert!(pig.horizontal_collision && pig.pos.x < 2.0);
    // A step up is enough for a boat.
    (pig.pos, pig.on_ground) = (start, true);
    pig.move_self(&world, push, 0.6, true);
    assert_eq!((pig.pos.x, pig.pos.y), (2.5, 0.5625));
    pig.move_self(&world, Vec3::new(0.0, -0.1, 0.0), 0.6, true);
    assert!(pig.on_ground);
    assert_eq!(pig.pos.y, 0.5625);
}

// Counts the blocks somebody looks at.
struct Counted {
    world: TestWorld,
    seen: std::cell::Cell<usize>,
}

impl BlockView for Counted {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.seen.set(self.seen.get() + 1);
        self.world.block(x, y, z)
    }
}

#[test]
fn a_move_of_any_speed_looks_at_a_limited_number_of_blocks() {
    let mut view = Counted {
        world: TestWorld::default(),
        seen: std::cell::Cell::new(0),
    };
    let start = Vec3::new(0.5, 64.0, 0.5);
    for [x, y, z] in [
        [40.0, 40.0, -40.0],
        [150.0, 150.0, -150.0],
        [60.0, 10.0, 90.0],
    ] {
        view.seen.set(0);
        let mut pig = mob("pig", start);
        pig.move_self(&view, Vec3::new(x, y, z), 0.0, true);
        let way = pig.pos - start;
        assert!(way.x > 16.0 && !pig.horizontal_collision);
        let part = way.x / x;
        assert!((way.y - y * part).abs() < 1.0e-6 && (way.z - z * part).abs() < 1.0e-6);
        assert!(view.seen.get() < 100_000, "{}", view.seen.get());
    }
    // A way without an end leads nowhere.
    for way in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut pig = mob("pig", start);
        pig.move_self(&view, Vec3::new(1.0, way, 1.0), 0.0, true);
        assert_eq!(pig.pos, start);
    }
    // A long way along one axis is short work.
    view.seen.set(0);
    let mut pig = mob("pig", start);
    pig.move_self(&view, Vec3::new(300.0, 4.0, 2.0), 0.0, true);
    assert_eq!(pig.pos.x, 300.5);
    assert!(view.seen.get() < 100_000, "{}", view.seen.get());
    // A wall on the way still stops it.
    for y in 63..68 {
        view.world.blocks.insert([20, y, 0], stone());
    }
    let mut pig = mob("pig", start);
    pig.move_self(&view, Vec3::new(1.0e9, 0.0, 0.0), 0.0, true);
    assert!(pig.horizontal_collision && (pig.pos.x - 19.55).abs() < 1.0e-6);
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
fn sleepers_do_not_choke() {
    use magnetite_protocol::types::{BlockPos, MetaValue};
    let mut world = TestWorld::default();
    world.blocks.insert([0, 1, 0], stone());
    let mut cow = mob("cow", Vec3::new(0.5, 0.0, 0.5));
    let solid = |s| blocks::is_solid(s);
    assert!(cow.in_wall(&world, solid));
    let bed = magnetite_data::entity_data::living_entity::SLEEPING_POS_ID.index;
    let at = BlockPos { x: 0, y: 0, z: 0 };
    cow.meta.set(bed, MetaValue::OptionalBlockPos(Some(at)));
    assert!(!cow.in_wall(&world, solid));
    cow.meta.set(bed, MetaValue::OptionalBlockPos(None));
    assert!(cow.in_wall(&world, solid));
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
    let mut vex = mob("vex", Vec3::new(0.5, 0.5, 0.5));
    let full = vex.mob().unwrap().health;
    vex.tick_mob(&world, &mut Vec::new());
    assert_eq!(
        vex.mob().unwrap().health,
        full,
        "a vex flies through blocks"
    );
}
