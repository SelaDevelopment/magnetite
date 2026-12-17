// Unit tests of resting cats and of striders that look for lava.

use crate::entity::{Effect, Entity, Level, NearPlayer, Sleeper, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::blocks;
use magnetite_data::entity_data::cat::{IS_LYING, RELAX_STATE_ONE};
use std::cell::Cell;

const OWNER: i32 = 50;
const FLOOR: i32 = 10;

struct Room {
    blocks: TestWorld,
    now: Cell<u64>,
    sleeper: Sleeper,
    owner: Vec3,
    time: i64,
}

impl BlockView for Room {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Room {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == OWNER).then_some(NearPlayer {
            id,
            pos: self.owner,
            eye_height: 0.2,
            attackable: true,
        })
    }
    fn sleeper(&self, id: i32) -> Option<Sleeper> {
        (id == OWNER).then_some(self.sleeper)
    }
    fn day_time(&self) -> i64 {
        self.time
    }
}

fn room() -> Room {
    Room {
        blocks: TestWorld {
            floor: FLOOR,
            ..Default::default()
        },
        now: Cell::new(0),
        sleeper: Sleeper::default(),
        owner: Vec3::new(3.5, 10.0, 0.5),
        time: 18000,
    }
}

impl Room {
    fn put(&mut self, at: [i32; 3], state: u32) {
        self.blocks.blocks.insert(at, state);
    }

    // Runs a mob until a check holds.
    fn until(
        &self,
        e: &mut Entity<()>,
        ticks: u64,
        fx: &mut Vec<Effect>,
        done: impl Fn(&Entity<()>) -> bool,
    ) -> bool {
        (0..ticks).any(|_| {
            self.now.set(self.now.get() + 1);
            e.tick_mob(self, fx);
            done(e)
        })
    }
}

fn mob(kind: &str, at: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(kind).expect("a type");
    let mut e = spawned(new_mob(7, kind, at, Rng::new(seed)).expect("a mob"));
    e.m().x.persistent = true;
    e.on_ground = true;
    e
}

fn cat(tame: bool) -> Entity<()> {
    let mut e = mob("cat", Vec3::new(-1.5, 10.0, 0.5), 3);
    if tame {
        e.set_tame(true);
        e.m().x.owner = Some(OWNER);
    }
    e
}

fn lies(e: &Entity<()>) -> bool {
    e.cat_marked(IS_LYING.index)
}

fn state(name: &str) -> u32 {
    blocks::default_state(name).expect("a block")
}

#[test]
fn a_tame_cat_sits_on_a_chest() {
    let mut w = room();
    w.put([1, 10, 2], state("chest"));
    let mut fx = Vec::new();
    let mut e = cat(true);
    e.m().x.owner = None;
    assert!(
        !w.until(&mut e, 2000, &mut fx, |e| e.is_sitting()),
        "strays do not"
    );
    let mut e = cat(true);
    assert!(w.until(&mut e, 4000, &mut fx, |e| e.is_sitting()));
    assert!(!e.m().x.sitting, "nobody told it to");
    w.until(&mut e, 20, &mut fx, |_| false);
    assert!((e.pos.y - 10.875).abs() < 0.2, "{:?}", e.pos);
}

#[test]
fn a_tame_cat_lies_on_a_bed() {
    let mut w = room();
    // A cat looks for beds a few blocks below or above.
    for z in 0..3 {
        w.put([-2, 12, z], state("stone"));
    }
    w.put([1, 10, 1], state("white_bed"));
    let (mut e, mut fx) = (cat(true), Vec::new());
    e.pos.y = 13.0;
    assert!(w.until(&mut e, 4000, &mut fx, lies));
    w.blocks.blocks.clear();
    assert!(
        w.until(&mut e, 40, &mut fx, |e| !lies(e)),
        "the bed is gone"
    );
}

#[test]
fn a_cat_joins_its_sleeping_owner_and_leaves_a_gift() {
    let gifts = |ticks: i32, time: i64| {
        (0..8)
            .filter(|seed| {
                let mut w = room();
                w.put([3, 10, 0], state("white_bed"));
                w.put([3, 10, 1], state("white_bed"));
                w.sleeper.asleep = true;
                let (mut e, mut fx) = (cat(true), Vec::new());
                e.rng = Rng::new(*seed);
                let relaxed = |e: &Entity<()>| e.cat_marked(RELAX_STATE_ONE.index);
                assert!(w.until(&mut e, 400, &mut fx, relaxed));
                assert!(w.until(&mut e, 400, &mut fx, lies));
                fx.clear();
                (w.sleeper, w.time) = (
                    Sleeper {
                        asleep: false,
                        ticks,
                    },
                    time,
                );
                assert!(w.until(&mut e, 4, &mut fx, |e| !lies(e)));
                let item = |f: &Effect| matches!(f, Effect::Spawn(s) if s.item().is_some());
                fx.iter().any(item)
            })
            .count()
    };
    assert!(gifts(100, 0) > 0);
    assert_eq!(gifts(0, 0), 0, "a short nap is worth nothing");
    assert_eq!(gifts(100, 6000), 0, "gifts come in the morning");
}

#[test]
fn a_strider_walks_to_lava() {
    let mut w = room();
    for x in 4..7 {
        for z in -1..2 {
            w.put([x, 9, z], state("lava"));
        }
    }
    let mut e = mob("strider", Vec3::new(0.5, 10.0, 0.5), 5);
    let mut fx = Vec::new();
    assert!(
        w.until(&mut e, 3000, &mut fx, |e| e.pos.x > 3.5),
        "it stayed at {:?}",
        e.pos
    );
}
