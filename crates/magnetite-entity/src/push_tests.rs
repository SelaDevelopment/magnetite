// Unit tests of entities that push each other.

use super::*;
use crate::entity::{NearPlayer, entity_rng, spawned};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use std::convert::Infallible;

// A flat world with a few neighbours.
#[derive(Default)]
struct World {
    blocks: TestWorld,
    near: Vec<Touch>,
    apart: bool,
    most: Option<i32>,
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn touching(&self, area: &Aabb, me: i32, out: &mut Vec<Touch>) {
        let near = self.near.iter().filter(|n| n.id != me);
        out.extend(near.filter(|n| n.bbox().intersects(area)));
    }
    fn may_push(&self, _: i32, _: i32) -> bool {
        !self.apart
    }
    fn max_cramming(&self) -> i32 {
        self.most.unwrap_or(24)
    }
}

fn mob(id: i32, kind: &str, at: Vec3) -> Entity<Infallible> {
    let info = magnetite_data::entities::by_name(kind).unwrap();
    spawned(new_mob(id, info, at, entity_rng()).unwrap())
}

fn touch(e: &Entity<Infallible>) -> Touch {
    Touch {
        id: e.id,
        kind: e.kind.id,
        pos: e.pos,
        size: e.size(),
        contact: e.contact(),
    }
}

fn player(id: i32, at: Vec3) -> Touch {
    let kind = magnetite_data::entities::by_name("minecraft:player").unwrap();
    Touch {
        id,
        kind: kind.id,
        pos: at,
        size: Size::of_id(kind.id),
        contact: Contact {
            pushes: true,
            pushable: true,
            ..Contact::default()
        },
    }
}

fn at(x: f64) -> Vec3 {
    Vec3::new(x, 0.0, 0.5)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

#[test]
fn two_mobs_push_each_other_apart() {
    let mut cow = mob(1, "minecraft:cow", at(0.5));
    let pig = mob(2, "minecraft:pig", at(0.75));
    let mut w = World {
        near: vec![touch(&pig)],
        ..World::default()
    };
    cow.push_touching(&w, &mut Vec::new());
    // Both ticks of vanilla push the cow once.
    assert!(close(cow.vel.x, -0.05), "{:?}", cow.vel);
    assert_eq!((cow.vel.y, cow.vel.z), (0.0, 0.0));
    assert!(cow.needs_sync);

    // Teams may keep them apart.
    cow.vel = Vec3::ZERO;
    w.apart = true;
    cow.push_touching(&w, &mut Vec::new());
    assert_eq!(cow.vel, Vec3::ZERO);
    w.apart = false;

    // Riders of one vehicle do not push each other.
    cow.vehicle = Some(7);
    w.near[0].contact.vehicle = Some(7);
    cow.push_touching(&w, &mut Vec::new());
    assert_eq!(cow.vel, Vec3::ZERO);
}

#[test]
fn plugins_may_refuse_a_push() {
    fake::listen();
    let mut cow = mob(1, "minecraft:cow", at(0.5));
    let w = World {
        near: vec![player(3, at(0.75))],
        ..World::default()
    };
    fake::answer(ids::COLLIDE, vec![CANCELLED]);
    cow.push_touching(&w, &mut Vec::new());
    assert_eq!(cow.vel, Vec3::ZERO);
    let fired = fake::fired();
    assert_eq!(fired.iter().filter(|(k, _)| *k == ids::COLLIDE).count(), 1);
    fake::clear_answers();
    cow.push_touching(&w, &mut Vec::new());
    assert!(cow.vel.x < 0.0);
}

fn boat(id: i32, at: Vec3) -> Entity<Infallible> {
    spawned(crate::new_boat(
        id,
        "minecraft:oak_boat",
        at,
        0.0,
        entity_rng(),
    ))
}

// What a vehicle does to its neighbours in one tick.
fn met(e: &mut Entity<Infallible>, near: Vec<Touch>) -> Vec<Effect> {
    let w = World {
        near,
        ..World::default()
    };
    let mut fx = Vec::new();
    e.tick_thing(&w, &mut fx);
    fx
}

fn pushed(fx: &[Effect]) -> Vec<(i32, f64)> {
    let one = |f: &Effect| match f {
        Effect::Push { target, vel } => Some((*target, vel.x)),
        _ => None,
    };
    fx.iter().filter_map(one).collect()
}

#[test]
fn plugins_may_refuse_the_push_of_a_boat_or_cart() {
    fake::listen();
    fake::answer(ids::COLLIDE, vec![CANCELLED]);
    let w = World {
        near: vec![player(3, at(0.25))],
        ..World::default()
    };
    for (kind, cart) in [("minecraft:minecart", true), ("minecraft:oak_boat", false)] {
        let e = crate::nbt::entity_from_nbt(kind, at(0.5), &Default::default(), 1).unwrap();
        let mut e = spawned::<Infallible>(e);
        e.shoved_by_living(&w, cart);
        assert_eq!(e.vel, Vec3::ZERO, "{kind}");
    }
    let mut b = boat(1, at(0.5));
    assert!(pushed(&met(&mut b, vec![touch(&boat(2, at(1.5)))])).is_empty());
    fake::clear_answers();
}
