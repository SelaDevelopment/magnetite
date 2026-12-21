// How far mobs reach with a blow.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_protocol::types::{AttackRange, TypedComponent};

#[derive(Default)]
struct World {
    near: Vec<NearEntity>,
    // A box that hides the lower part of a target.
    hitbox: Option<Aabb>,
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        TestWorld::default().block(x, y, z)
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
    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.near.iter().copied().find(|n| n.id == id)
    }
    fn hitbox(&self, id: i32) -> Option<Aabb> {
        self.hitbox.or_else(|| self.entity(id).map(|n| n.bbox()))
    }
}

fn near(name: &str, id: i32, x: f64) -> (NearEntity, NearPlayer) {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    let pos = Vec3::new(x, 0.0, 0.0);
    let size = crate::Size::of_id(kind.id);
    let it = NearEntity {
        id,
        kind: kind.id,
        size,
        pos,
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    };
    let seen = NearPlayer {
        id,
        pos,
        eye_height: f64::from(size.eye),
        attackable: true,
    };
    (it, seen)
}

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    spawned(crate::new_mob(1, kind, Vec3::ZERO, Rng::new(4)).expect("a mob"))
}

// The farthest distance to the middle of a target that a blow still covers.
fn reach(e: &Entity<()>, w: &mut World, target: &str) -> f64 {
    let mut last = 0.0;
    for i in 0..600 {
        let x = f64::from(i) * 0.01;
        let (n, t) = near(target, 9, x);
        w.near.retain(|n| n.id != 9);
        w.near.push(n);
        if within_reach(e, w, &t) {
            last = x;
        }
    }
    last
}

#[test]
fn a_blow_reaches_the_real_box_of_its_target() {
    let zombie = mob("zombie");
    let w = &mut World::default();
    let half = 0.3 + MELEE_REACH;
    assert!((reach(&zombie, w, "chicken") - (half + 0.2)).abs() < 0.02);
    assert!((reach(&zombie, w, "ravager") - (half + 0.975)).abs() < 0.02);
    let ravager = mob("ravager");
    let half = 0.975 - 0.05 + MELEE_REACH;
    assert!((reach(&ravager, w, "chicken") - (half + 0.2)).abs() < 0.02);
}

#[test]
fn a_mount_makes_the_reach_wider() {
    let mut zombie = mob("zombie");
    let mut w = World::default();
    let on_foot = reach(&zombie, &mut w, "chicken");
    zombie.vehicle = Some(5);
    w.near.push(near("horse", 5, 0.0).0);
    let riding = reach(&zombie, &mut w, "chicken");
    assert!(riding > on_foot + 0.3, "{riding} and {on_foot}");
}

#[test]
fn a_hidden_lower_half_is_out_of_reach() {
    let zombie = mob("zombie");
    let (n, t) = near("zombie", 9, 1.0);
    let mut w = World {
        near: vec![n],
        hitbox: None,
    };
    assert!(within_reach(&zombie, &w, &t));
    let mut high = n.bbox();
    high.min.y = 2.5;
    high.max.y = 3.0;
    w.hitbox = Some(high);
    assert!(!within_reach(&zombie, &w, &t));
}

#[test]
fn an_item_brings_its_own_reach() {
    let mut zombie = mob("zombie");
    let id = |found: Option<u32>| found.expect("an id") as i32;
    let mut stick = ItemStack::new(id(ITEM.id("stick")), 1);
    stick.components.added.push(TypedComponent {
        kind: id(DATA_COMPONENT_TYPE.id("attack_range")),
        value: ComponentValue::AttackRange(AttackRange {
            min_reach: 2.0,
            max_reach: 4.0,
            min_creative_reach: 0.0,
            max_creative_reach: 4.0,
            hitbox_margin: 0.0,
            mob_factor: 0.5,
        }),
    });
    zombie.set_equipment(0, stick);
    let w = &mut World::default();
    assert!((reach(&zombie, w, "chicken") - (0.3 + 2.0 + 0.2)).abs() < 0.02);
    let (n, t) = near("chicken", 9, 0.5);
    w.near = vec![n];
    assert!(!within_reach(&zombie, w, &t), "too close for the item");
}
