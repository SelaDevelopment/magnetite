// Unit tests of homes and of mobs on a lead.

use crate::entity::{Entity, Level, NearPlayer, spawned};
use crate::leash::Holder;
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use std::cell::Cell;

// A flat world with a clock.
#[derive(Default)]
struct Plain {
    blocks: TestWorld,
    now: Cell<u64>,
}

impl BlockView for Plain {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Plain {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
}

fn mob(kind: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(kind).expect("a kind");
    spawned(new_mob(7, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(11)).expect("a mob"))
}

fn holder(x: f64) -> Holder {
    Holder {
        pos: Vec3::new(x, 0.0, 0.5),
        yaw: 0.0,
        width: 0.6,
        height: 1.8,
        knot: false,
        id: 60,
        quad: false,
        motion: Vec3::ZERO,
    }
}

#[test]
fn a_lead_tells_plugins_when_its_mob_is_gone() {
    fake::listen();
    let w = Plain::default();
    let mut e = mob("cow");
    let mut fx = Vec::new();
    e.leash_to(60, &mut fx);
    e.m().health = 0.0;
    fake::fired();
    e.tick_leash(Some(holder(1.0)), &w, &mut fx);
    assert!(e.leash.is_none());
    let fired = fake::fired().into_iter();
    let all: Vec<_> = fired.filter(|f| f.0 == ids::UNLEASH).collect();
    assert_eq!(all.len(), 1);
    let named = |why: &str| all[0].1.windows(why.len()).any(|w| w == why.as_bytes());
    assert!(named("LEASHED_GONE"));
}
