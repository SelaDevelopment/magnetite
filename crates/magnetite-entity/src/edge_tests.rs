// The world border against everything that moves.

use super::*;
use crate::entity::{Effect, spawned};
use crate::item::new_item;
use crate::math::Rng;
use crate::physics::tests::TestWorld;
use crate::physics::{Shaper, move_box_for};
use crate::thing::{Pickup, Throwable, shoot_arrow, throw_item};
use magnetite_protocol::types::ItemStack;

const EAST: Vec3 = Vec3 {
    x: 1.0,
    y: 0.0,
    z: 0.0,
};

// A flat world whose border ends five blocks east of the middle.
fn fenced() -> TestWorld {
    TestWorld {
        border: Edges::around([0.0, 0.0], 10.0),
        ..TestWorld::default()
    }
}

#[test]
fn the_far_sides_are_outside() {
    let e = Edges::around([0.0, 0.0], 5.0).expect("a border");
    assert!(e.holds_block(-2, 2) && !e.holds_block(-3, 0) && !e.holds_block(0, 3));
    assert!(e.holds(-2.5, 0.0) && !e.holds(2.5, 0.0));
    assert!(Edges::around([0.0, 0.0], 0.0).is_none());
    let kept = e.clamp(Vec3::new(9.0, 7.0, -9.0));
    assert!(e.holds(kept.x, kept.z) && kept.y == 7.0 && kept.z == -2.5);
}

#[test]
fn only_entities_inside_are_held_back() {
    let w = fenced();
    let body = |x: f64| Aabb::of_entity(Vec3::new(x, 0.0, 0.5), 0.6, 1.8);
    let who = Shaper {
        entity: true,
        ..Shaper::NONE
    };
    let go = |x: f64, s: &Shaper| move_box_for(&w, body(x), EAST, true, 0.0, s).x;
    assert!((go(4.5, &who) - 0.2).abs() < 1.0e-6, "it stops at the side");
    assert_eq!(go(4.5, &Shaper::NONE), 1.0, "a bare box passes");
    assert_eq!(go(0.5, &who), 1.0, "far away nothing is in the way");
    assert_eq!(go(8.5, &who), 1.0, "outside nothing is in the way");
}

#[test]
fn items_slide_along_the_border() {
    let w = fenced();
    let vel = Some(Vec3::new(0.8, 0.2, 0.1));
    let at = Vec3::new(3.5, 0.0, 0.5);
    let mut e: Entity<()> = spawned(new_item(1, at, ItemStack::new(1, 1), vel, 10, Rng::new(3)));
    let mut fx = Vec::new();
    for _ in 0..40 {
        e.tick_item(&w, &mut fx);
    }
    assert!(e.pos.x <= 4.875 + 1.0e-6 && e.pos.x > 4.8, "{:?}", e.pos);
    assert!(e.pos.z > 0.6, "it still moves along the side");
}

#[test]
fn arrows_bounce_off_the_border() {
    let w = fenced();
    let mut a: Entity<()> = spawned(shoot_arrow(
        1,
        "minecraft:arrow",
        Vec3::new(0.5, 20.7, 0.5),
        EAST,
        3.0,
        0.0,
        None,
        false,
        Pickup::Yes,
        false,
        Rng::new(1),
    ));
    let mut fx = Vec::new();
    for _ in 0..4 {
        a.tick_thing(&w, &mut fx);
        assert!(a.pos.x < 5.0, "{:?}", a.pos);
    }
    assert!(!a.removed && a.vel.x < 0.0, "{:?}", a.vel);
    let hits = |f: &Effect| matches!(f, Effect::BlockHit { .. });
    assert!(!fx.iter().any(hits), "no block feels it");
}

#[test]
fn snowballs_break_at_the_border() {
    let w = fenced();
    let from = Vec3::new(0.5, 20.7, 0.5);
    let ball = throw_item(
        1,
        Throwable::Snowball,
        from,
        -90.0,
        0.0,
        1.5,
        None,
        false,
        Rng::new(1),
    );
    let mut a: Entity<()> = spawned(ball);
    let mut fx = Vec::new();
    for _ in 0..5 {
        if !a.removed {
            a.tick_thing(&w, &mut fx);
        }
    }
    assert!(a.removed && a.pos.x < 5.0 && a.pos.x > 4.9, "{:?}", a.pos);
}

#[test]
fn a_border_hit_names_the_cell_and_the_side() {
    let w = fenced();
    let from = Vec3::new(4.5, 20.5, 0.5);
    let stop = border_stop(&w, from, from + EAST).expect("the border");
    let (cell, side) = stop.border.expect("a side");
    assert_eq!((cell, side.x), ([4, 20, 0], 1.0));
    assert!(border_stop(&w, from, from - EAST).is_none());
    let out = Vec3::new(7.5, 20.5, 0.5);
    assert!(
        border_stop(&w, out, out + EAST).is_none(),
        "it starts outside"
    );
}
