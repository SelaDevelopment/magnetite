// Unit tests of the shade goals.

use super::super::{equip, nav, new_mob};
use crate::entity::{Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::ItemStack;
use std::cell::Cell;

// Everything west of this block lies under a roof.
const EDGE: i32 = 0;

struct Yard {
    ground: TestWorld,
    now: Cell<u64>,
    day: bool,
}

impl BlockView for Yard {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.ground.block(x, y, z)
    }
}

impl Level for Yard {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn is_day(&self) -> bool {
        self.day
    }
    fn monsters_burn(&self, _: Vec3) -> bool {
        false
    }
    fn light_at(&self, _: i32, _: i32, _: i32) -> i32 {
        15
    }
    fn sees_sky(&self, x: i32, _: i32, _: i32) -> bool {
        x >= EDGE
    }
}

fn yard(day: bool) -> Yard {
    Yard {
        ground: TestWorld {
            floor: 10,
            ..Default::default()
        },
        now: Cell::new(0),
        day,
    }
}

fn skeleton(x: f64, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("skeleton").unwrap();
    let at = Vec3::new(x, 10.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(seed)).unwrap());
    e.m().x.persistent = true;
    e.on_ground = true;
    e
}

fn helmet() -> ItemStack {
    let item = magnetite_data::registries::ITEM.id("iron_helmet");
    ItemStack::new(item.expect("a helmet") as i32, 1)
}

fn walk(e: &mut Entity<()>, w: &Yard, ticks: u64, mut each: impl FnMut(&mut Entity<()>)) {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        each(e);
        e.tick_mob(w, &mut fx);
    }
}

#[test]
fn a_burning_skeleton_runs_under_a_roof() {
    let w = yard(true);
    let mut e = skeleton(6.5, 1);
    let mut shaded = false;
    walk(&mut e, &w, 400, |e| {
        e.set_health(20.0);
        e.ignite(40);
        shaded |= e.pos.x < 0.0;
    });
    assert!(shaded, "it stayed in the sun at {:?}", e.pos);
}

#[test]
fn a_shaded_skeleton_does_not_walk_into_the_sun() {
    // Sends it to a place in the sun.
    let furthest = |day: bool, hat: bool| {
        let w = yard(day);
        let mut e = skeleton(-1.5, 1);
        if hat {
            e.set_equipment(equip::HEAD, helmet());
        }
        let mut far = f64::MIN;
        walk(&mut e, &w, 60, |_| {});
        for _ in 0..4 {
            nav::move_to(&mut e, &w, Vec3::new(6.5, 10.0, 0.5), 1.0);
            walk(&mut e, &w, 40, |e| far = far.max(e.pos.x));
        }
        far
    };
    assert!(furthest(true, false) < 1.0);
    assert!(furthest(true, true) > 2.0, "a helmet shades it");
    assert!(furthest(false, false) > 2.0, "nights are safe");
}
