// Unit tests of the drowned goals.

use super::super::new_mob;
use super::SWIMMING;
use crate::entity::{Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_data::blocks;
use std::cell::Cell;

// Sea level of the test world.
const SEA: i32 = 11;
const PREY: i32 = 99;

struct Lake {
    blocks: TestWorld,
    now: Cell<u64>,
    day: bool,
    // The prey swims.
    wet: bool,
    prey: Vec3,
}

impl BlockView for Lake {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Lake {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == PREY).then_some(NearPlayer {
            id,
            pos: self.prey,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn is_day(&self) -> bool {
        self.day
    }
    fn monsters_burn(&self, _: Vec3) -> bool {
        false
    }
    fn in_water(&self, id: i32) -> bool {
        id == PREY && self.wet
    }
    fn sea_level(&self) -> i32 {
        SEA
    }
}

// A bowl of water nine deep in the middle whose shore climbs a block at a time to the land.
fn lake(day: bool) -> Lake {
    let mut blocks = TestWorld {
        floor: SEA,
        ..Default::default()
    };
    let water = blocks::default_state("water").unwrap();
    for x in -8i32..=8 {
        for z in -8i32..=8 {
            for y in x.abs().max(z.abs()) + 2..SEA {
                blocks.blocks.insert([x, y, z], water);
            }
        }
    }
    Lake {
        blocks,
        now: Cell::new(0),
        day,
        wet: false,
        prey: Vec3::new(0.5, 9.0, 6.5),
    }
}

fn drowned(pos: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("drowned").unwrap();
    let mut e = spawned(new_mob(7, kind, pos, Rng::new(seed)).unwrap());
    // Nobody is near.
    e.m().x.persistent = true;
    e
}

// Ticks until a check holds.
fn until(
    e: &mut Entity<()>,
    w: &Lake,
    ticks: u64,
    mut done: impl FnMut(&Entity<()>) -> bool,
) -> Option<u64> {
    let mut fx = Vec::new();
    for t in 1..=ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
        if done(e) {
            return Some(t);
        }
    }
    None
}

#[test]
fn plugins_may_keep_it_from_swimming() {
    fake::listen();
    let mut w = lake(true);
    w.wet = true;
    let mut e = drowned(Vec3::new(0.5, 3.0, 0.5), 9);
    e.mob_mut().unwrap().x.target = Some(PREY);
    fake::answer(ids::POSE, vec![CANCELLED]);
    let swims = |e: &Entity<()>| e.shared_flag(SWIMMING);
    assert_eq!(until(&mut e, &w, 40, swims), None);
    assert!(fake::fired().iter().any(|f| f.0 == ids::POSE));
    fake::clear_answers();
    assert!(until(&mut e, &w, 40, swims).is_some());
}
