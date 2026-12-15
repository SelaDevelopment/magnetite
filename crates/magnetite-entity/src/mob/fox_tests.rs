// Unit tests of sitting and sleeping foxes and of animals that stand up.

use crate::entity::{DamageSource, Effect, Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_protocol::types::MetaValue;
use std::convert::Infallible;

struct Den {
    world: TestWorld,
    day: bool,
    roof: bool,
}

impl BlockView for Den {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.world.block(x, y, z)
    }
}

impl Level for Den {
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _id: i32) -> Option<NearPlayer> {
        None
    }
    fn is_day(&self) -> bool {
        self.day
    }
    fn sees_sky(&self, _x: i32, _y: i32, _z: i32) -> bool {
        !self.roof
    }
}

fn den(day: bool, roof: bool) -> Den {
    Den {
        world: TestWorld::default(),
        day,
        roof,
    }
}

fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).expect("kind");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(5)).expect("mob"));
    e.on_ground = true;
    e
}

fn flags(e: &Entity<Infallible>) -> i8 {
    match e
        .meta
        .get(magnetite_data::entity_data::fox::DATA_FLAGS_ID.index)
    {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

// Runs a fox until a flag shows. Returns the ticks it took.
fn until(e: &mut Entity<Infallible>, w: &Den, bit: i8, most: usize) -> Option<usize> {
    let mut fx = Vec::new();
    (0..most).find(|_| {
        e.tick_mob(w, &mut fx);
        flags(e) & bit != 0
    })
}

fn sits() -> Vec<i32> {
    let fired = fake::fired();
    let of = fired.iter().filter(|f| f.0 == ids::SIT);
    of.map(|f| {
        let mut r = fake::read(&f.1);
        assert_eq!(r.int(), Some(7));
        assert!(r.str().is_some());
        (0..3).for_each(|_| assert!(r.double().is_some()));
        r.int().expect("sits")
    })
    .collect()
}

#[test]
fn a_fox_sits_down_to_look_around() {
    fake::listen();
    fake::fired();
    let mut f = mob("minecraft:fox");
    assert!(until(&mut f, &den(false, false), 1, 4000).is_some());
    assert_eq!(sits(), [1]);
    // It stands up again after a few looks.
    let (w, mut fx) = (den(false, false), Vec::new());
    let stands = (0..2000).any(|_| {
        f.tick_mob(&w, &mut fx);
        flags(&f) & 1 == 0
    });
    assert!(stands && sits() == [0]);
    let mut g = mob("minecraft:fox");
    fake::answer(ids::SIT, vec![CANCELLED]);
    assert!(until(&mut g, &den(false, false), 1, 1500).is_none());
    fake::clear_answers();
}

#[test]
fn a_fox_sleeps_by_day_under_a_roof() {
    let (day, night) = (den(true, true), den(false, true));
    let mut f = mob("minecraft:fox");
    assert!(until(&mut f, &day, 32, 4000).is_some());
    assert_eq!(flags(&f), 32);
    assert_eq!(f.m().sounds.ambient, "minecraft:entity.fox.ambient");
    let mut fx: Vec<Effect> = Vec::new();
    f.tick_mob(&day, &mut fx);
    assert_eq!(f.m().sounds.ambient, "minecraft:entity.fox.sleep");
    // Night wakes it.
    (0..4).for_each(|_| f.tick_mob(&night, &mut fx));
    assert_eq!(flags(&f) & 32, 0);
    assert!(until(&mut mob("minecraft:fox"), &den(true, false), 32, 1500).is_none());
}

#[test]
fn hurt_animals_stand_up() {
    let hit = DamageSource::named("minecraft:generic");
    for (name, stands) in [("wolf", true), ("parrot", true), ("cat", false)] {
        let mut e = mob(&format!("minecraft:{name}"));
        e.sit(true);
        e.hurt(&hit, 1.0, 5, &mut Vec::new());
        assert_eq!(e.m().x.sitting, !stands, "{name}");
    }
}
