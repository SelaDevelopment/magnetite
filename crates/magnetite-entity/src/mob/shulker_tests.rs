// Shulkers that hold on, hide and open.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;
use std::convert::Infallible;

const STONE: &str = "minecraft:stone";

fn shulker(at: Vec3) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name("minecraft:shulker").expect("a type");
    let mut e = spawned(new_mob(7, kind, at, Rng::new(5)).expect("a mob"));
    e.m().x.persistent = true;
    e
}

// A world without ground and one wall east of the shulker.
fn wall() -> TestWorld {
    let mut w = TestWorld {
        floor: -60,
        ..TestWorld::default()
    };
    let stone = blocks::default_state(STONE).expect("stone");
    w.blocks.insert([1, 5, 0], stone);
    w
}

fn set(e: &mut Entity<Infallible>, peek: i8) {
    let peek = MetaValue::Byte(peek);
    e.meta.set(shulker::DATA_PEEK_ID.index, peek);
}

#[test]
fn shulkers_hold_on_to_a_wall() {
    let (w, at) = (wall(), Vec3::new(0.5, 5.0, 0.5));
    let mut e = shulker(Vec3::new(0.8, 5.2, 0.1));
    let mut fx = Vec::new();
    for _ in 0..60 {
        e.tick_mob(&w, &mut fx);
        assert_eq!(e.pos, at);
    }
    assert_eq!(e.attach_face(), 5);
    // Without the wall it looks for another place.
    let mut w = wall();
    w.blocks.clear();
    w.floor = 5;
    e.pos.y = 8.0;
    for _ in 0..200 {
        e.tick_mob(&w, &mut fx);
    }
    assert_eq!(e.pos.y, 5.0);
    assert_eq!(e.attach_face(), 0);
    let trail = |f: &Effect| matches!(f, Effect::Game(GameOp::LevelEvent { event: 2016, .. }));
    assert!(fx.iter().any(trail));
}

#[test]
fn a_closed_shell_is_armor() {
    let mut e = shulker(Vec3::new(0.5, 0.0, 0.5));
    let armor = |e: &Entity<Infallible>| e.mob_attribute("armor").map_or(0.0, |a| a.1);
    assert_eq!(armor(&e), 0.0);
    e.set_peek(0, &mut Vec::new());
    assert_eq!(armor(&e), 20.0);
    e.set_peek(100, &mut Vec::new());
    assert_eq!(armor(&e), 0.0);
}

#[test]
fn an_open_shell_reaches_out_and_pushes() {
    let w = wall();
    let mut e = shulker(Vec3::new(0.5, 5.0, 0.5));
    let mut fx = Vec::new();
    e.tick_mob(&w, &mut fx);
    e.m().x.no_ai = true;
    assert_eq!(e.bbox().min.x, 0.0);
    set(&mut e, 100);
    fx.clear();
    for _ in 0..20 {
        e.tick_mob(&w, &mut fx);
    }
    let b = e.bbox();
    assert!((b.min.x + 1.0).abs() < 1.0e-6, "{b:?}");
    assert_eq!((b.max.x, b.min.y, b.max.y), (1.0, 5.0, 6.0));
    let pushes: Vec<(Aabb, Vec3)> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Shove { by: 7, area, step }) => Some((*area, *step)),
            _ => None,
        })
        .collect();
    let far: f64 = pushes.iter().map(|(_, s)| s.x).sum();
    assert!((far + 1.0).abs() < 1.0e-6, "{far}");
    assert_eq!(pushes[0].0.max.x, 0.0);
    assert!(pushes.windows(2).all(|p| p[0].0.min.x > p[1].0.min.x));
    // Closing pushes nobody.
    set(&mut e, 0);
    fx.clear();
    for _ in 0..20 {
        e.tick_mob(&w, &mut fx);
    }
    assert_eq!(e.bbox().min.x, 0.0);
    let shove = |f: &Effect| matches!(f, Effect::Game(GameOp::Shove { .. }));
    assert!(!fx.iter().any(shove));
}

#[test]
fn a_moved_shulker_closes() {
    let mut w = wall();
    let stone = blocks::default_state(STONE).expect("stone");
    w.blocks.insert([1, 6, 0], stone);
    let mut e = shulker(Vec3::new(0.5, 5.0, 0.5));
    e.m().x.no_ai = true;
    let mut fx = Vec::new();
    e.tick_mob(&w, &mut fx);
    set(&mut e, 100);
    e.tick_mob(&w, &mut fx);
    assert_eq!(e.peek(), 100);
    e.pos.y += 1.0;
    e.tick_mob(&w, &mut fx);
    assert_eq!((e.peek(), e.pos.y), (0, 6.0));
}
