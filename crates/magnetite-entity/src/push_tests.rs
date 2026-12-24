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
fn some_mobs_never_get_pushed() {
    let pig = mob(2, "minecraft:pig", at(0.75));
    let w = World {
        near: vec![touch(&pig), player(3, at(0.75))],
        ..World::default()
    };
    for kind in ["minecraft:bat", "minecraft:shulker"] {
        let mut e = mob(1, kind, at(0.5));
        assert!(!e.contact().pushable, "{kind}");
        e.push_touching(&w, &mut Vec::new());
        assert_eq!(e.vel, Vec3::ZERO, "{kind}");
    }
    let mut horse = mob(1, "minecraft:horse", at(0.5));
    assert!(horse.contact().pushable);
    horse.passengers.push(9);
    assert!(!horse.contact().pushable);
    let mut cow = mob(1, "minecraft:cow", at(0.5));
    cow.plugin_state_mut().collidable = false;
    assert_eq!(cow.contact(), Contact::default());
}

#[test]
fn exemptions_turn_the_collision_around() {
    let mut cow = mob(1, "minecraft:cow", at(0.5));
    let mut friend = mob(2, "minecraft:cow", at(0.6));
    let mut other = mob(3, "minecraft:cow", at(0.7));
    (friend.uuid, other.uuid) = (Uuid::from_u128(2), Uuid::from_u128(3));
    cow.exempt(friend.uuid, true);
    assert!(any_exempt());
    assert!(!cow.collides_with(&friend) && cow.collides_with(&other));
    cow.plugin_state_mut().collidable = false;
    assert!(cow.collides_with(&friend) && !cow.collides_with(&other));
    assert!(cow.contact().pushes, "somebody may still touch it");
    cow.exempt(friend.uuid, false);
    assert!(!cow.collides_with(&friend) && !cow.contact().pushes);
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

#[test]
fn a_crowd_hurts() {
    let mut cow = mob(1, "minecraft:cow", at(0.5));
    let pig = mob(2, "minecraft:pig", at(0.5));
    let crowd = |n: usize| World {
        near: (0..n)
            .map(|i| Touch {
                id: 10 + i as i32,
                ..touch(&pig)
            })
            .collect(),
        most: Some(4),
        ..World::default()
    };
    let full = cow.mob().unwrap().health;
    for _ in 0..100 {
        cow.push_touching(&crowd(3), &mut Vec::new());
    }
    assert_eq!(cow.mob().unwrap().health, full);
    for _ in 0..100 {
        cow.push_touching(&crowd(4), &mut Vec::new());
    }
    assert!(cow.mob().unwrap().health < full);
}

#[test]
fn walking_into_a_boat_or_minecart_moves_it() {
    let w = World {
        near: vec![player(3, at(0.25))],
        ..World::default()
    };
    for (kind, cart) in [("minecraft:minecart", true), ("minecraft:oak_boat", false)] {
        let tag = Default::default();
        let e = crate::nbt::entity_from_nbt(kind, at(0.5), &tag, 1).unwrap();
        let mut e = spawned::<Infallible>(e);
        assert!(e.contact().pushable && !e.contact().pushes, "{kind}");
        e.shoved_by_living(&w, cart);
        assert!(e.vel.x > 0.01, "{kind} {:?}", e.vel);
        // Riders do not push their own vehicle.
        e.vel = Vec3::ZERO;
        e.passengers.push(3);
        let mut riding = player(3, at(0.25));
        riding.contact.vehicle = Some(1);
        let w = World {
            near: vec![riding],
            ..World::default()
        };
        e.shoved_by_living(&w, cart);
        assert_eq!(e.vel, Vec3::ZERO, "{kind}");
    }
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

fn boarded(fx: &[Effect]) -> Vec<i32> {
    let one = |f: &Effect| match f {
        Effect::Vehicle(crate::ride::VehicleOp::Mount { passenger, .. }) => Some(*passenger),
        _ => None,
    };
    fx.iter().filter_map(one).collect()
}

#[test]
fn boats_push_each_other_unless_somebody_sits_in_them() {
    let near = || vec![touch(&boat(2, at(1.5)))];
    let mut b = boat(1, at(0.5));
    assert!(close(pushed(&met(&mut b, near()))[0].1, 0.05));
    assert!(close(b.vel.x, -0.05));
    let mut b = boat(1, at(0.5));
    b.passengers.push(9);
    assert_eq!(pushed(&met(&mut b, near())).len(), 1);
    assert_eq!(b.vel.x, 0.0);
    let mut b = boat(1, at(0.5));
    let mut other = near();
    other[0].contact.carries = true;
    assert!(pushed(&met(&mut b, other)).is_empty());
    assert!(close(b.vel.x, -0.05));
}

#[test]
fn a_boat_takes_two_mobs_and_pushes_the_third() {
    let pigs = (2..5).map(|id| touch(&mob(id, "minecraft:pig", at(1.0))));
    let mut b = boat(1, at(0.5));
    let fx = met(&mut b, pigs.collect());
    assert_eq!(boarded(&fx), [2, 3]);
    assert_eq!(pushed(&fx).len(), 1);
}

// A minecart that rolls along the floor.
fn rolling(speed: f64) -> Entity<Infallible> {
    let cart = crate::new_minecart(1, "minecraft:minecart", at(0.5), 0.0, entity_rng());
    let mut cart = spawned(cart.unwrap());
    cart.vel.x = speed;
    cart
}

#[test]
fn a_fast_cart_takes_one_mob_and_pushes_the_next() {
    let near = || {
        let of = |id| touch(&mob(id, "minecraft:pig", at(1.2)));
        vec![of(2), of(3)]
    };
    let fx = met(&mut rolling(0.3), near());
    assert_eq!(boarded(&fx), [2]);
    assert!(pushed(&fx).iter().all(|p| p.0 == 3 && p.1 > 0.0));
    assert_eq!(pushed(&fx).len(), 1);
    let fx = met(&mut rolling(0.05), near());
    assert!(boarded(&fx).is_empty() && pushed(&fx).is_empty());
}

#[test]
fn a_fast_cart_takes_a_boat_but_no_golem() {
    let fx = met(&mut rolling(0.3), vec![touch(&boat(2, at(1.2)))]);
    assert_eq!(boarded(&fx), [2]);
    let golem = mob(2, "minecraft:iron_golem", at(1.2));
    let fx = met(&mut rolling(0.3), vec![touch(&golem)]);
    assert!(boarded(&fx).is_empty() && pushed(&fx).len() == 1);
}

#[test]
fn a_vehicle_pushes_only_some_of_a_big_heap() {
    let shoves = |fx: &[Effect]| {
        let one = |f: &&Effect| match f {
            Effect::Push { .. } => true,
            Effect::Vehicle(op) => matches!(op, crate::ride::VehicleOp::CartPush { .. }),
            _ => false,
        };
        fx.iter().filter(one).count()
    };
    let carts = |many: i32| {
        let one = |id: i32| {
            let mut t = touch(&rolling(0.0));
            (t.id, t.pos) = (id, at(1.2));
            t
        };
        (10..10 + many).map(one).collect::<Vec<_>>()
    };
    let boats = |many: i32| {
        let one = |id: i32| touch(&boat(id, at(1.5)));
        (10..10 + many).map(one).collect::<Vec<_>>()
    };
    for (many, most) in [(3, 3), (300, MAX_PUSHES)] {
        assert_eq!(shoves(&met(&mut rolling(0.0), carts(many))), most);
        assert_eq!(shoves(&met(&mut boat(1, at(0.5)), boats(many))), most);
    }
    // A mob behind the heap still gets in.
    let mut near = carts(50);
    near.push(touch(&mob(2, "minecraft:pig", at(1.2))));
    assert_eq!(boarded(&met(&mut rolling(0.3), near)), [2]);
}

#[test]
fn paddles_sound_while_a_player_uses_them() {
    let sounds = |rider: bool, left: bool| {
        let mut b = boat(1, at(0.5));
        b.set_paddles(left, false);
        b.player_rider = rider;
        let heard = (0..64).map(|_| {
            let fx = met(&mut b, Vec::new());
            let sounds = fx.iter().filter(|f| matches!(f, Effect::Sound { .. }));
            sounds.count()
        });
        heard.sum::<usize>()
    };
    assert!((4..=8).contains(&sounds(true, true)));
    assert_eq!((sounds(true, false), sounds(false, true)), (0, 0));
}

#[test]
fn a_crowd_troubles_a_player_without_its_riders() {
    let mut somebody = mob(1, "minecraft:zombie", at(0.5));
    let pig = mob(2, "minecraft:pig", at(0.5));
    let crowd = |change: fn(&mut Contact)| {
        let one = |i: i32| {
            let mut t = touch(&pig);
            t.id = 10 + i;
            change(&mut t.contact);
            t
        };
        World {
            near: (0..4).map(one).collect(),
            most: Some(4),
            ..World::default()
        }
    };
    let mut troubled = |w: &World| (0..100).any(|_| somebody.crowded(w));
    assert!(troubled(&crowd(|_| {})));
    assert!(!troubled(&crowd(|c| c.vehicle = Some(99))));
    assert!(!troubled(&crowd(|c| c.pushable = false)));
}

#[test]
fn nobody_pushes_what_holds_on_to_a_ladder() {
    let pushable = |kind: &str| {
        let mut e = mob(1, kind, at(0.5));
        e.climbs = true;
        e.contact().pushable
    };
    assert!(!pushable("minecraft:zombie"));
    assert!(pushable("minecraft:parrot"));
    assert!(pushable("minecraft:horse"));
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
