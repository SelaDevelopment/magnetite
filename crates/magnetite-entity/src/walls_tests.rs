// Unit tests of entities in and behind blocks.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::physics::tests::TestWorld;

fn stone() -> u32 {
    blocks::default_state("stone").unwrap()
}

fn mob(kind: &str, pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(kind).unwrap();
    spawned(crate::mob::new_mob(1, kind, pos, Rng::new(5)).unwrap())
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
