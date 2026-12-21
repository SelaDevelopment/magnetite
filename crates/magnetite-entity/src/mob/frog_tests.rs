// Unit tests of frogs that carry spawn.

use crate::entity::{Effect, Entity, GameOp, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::meadow_tests::{HOME, Meadow, animal, live};
use crate::mob::new_mob;
use crate::nbt::{entity_from_nbt, entity_to_nbt};
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_data::blocks::default_state;
use std::convert::Infallible;

fn frog() -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name("minecraft:frog").unwrap();
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(1, kind, at, Rng::new(5)).unwrap());
    e.on_ground = true;
    e
}

// Stone ground with one block of water.
fn pond(x: i32) -> TestWorld {
    let mut w = TestWorld::default();
    let water = default_state("water").unwrap();
    w.blocks.insert([x, -1, 0], water);
    w
}

fn walk(e: &mut Entity<Infallible>, w: &TestWorld) {
    assert!(crate::mob::nav::move_to(
        e,
        w,
        Vec3::new(-6.5, 0.0, 0.5),
        1.0
    ));
}

fn laid(fx: &[Effect]) -> Vec<[i32; 3]> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::SetBlock { pos, to, .. }) => {
                assert_eq!(Some(*to), default_state("frogspawn"));
                Some(*pos)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn spawn_goes_on_the_water_beside_it() {
    let w = pond(1);
    let mut fx = Vec::new();
    let mut e = frog();
    e.lay_spawn(&w, &mut fx);
    assert!(fx.is_empty(), "only after breeding");
    e.set_pregnant(true);
    e.lay_spawn(&w, &mut fx);
    assert!(fx.is_empty(), "only on its way somewhere");
    walk(&mut e, &w);
    e.lay_spawn(&w, &mut fx);
    assert_eq!(laid(&fx), [[1, 0, 0]]);
    assert!(!e.pregnant());
}

#[test]
fn plugins_may_stop_the_spawn() {
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    let mut e = frog();
    e.set_pregnant(true);
    walk(&mut e, &pond(1));
    let mut fx = Vec::new();
    e.lay_spawn(&pond(1), &mut fx);
    assert!(laid(&fx).is_empty() && !e.pregnant());
}

#[test]
fn it_walks_to_water() {
    let mut w = Meadow {
        player_at: Some(9.0),
        ..Meadow::default()
    };
    w.put([6, -1, 0], "water");
    let mut e = animal("frog", HOME, 5);
    e.set_pregnant(true);
    let mut fx = live(&mut e, &w, 300);
    assert!(e.pos.x > 3.5, "comes close, {:?}", e.pos);
    for _ in 0..4000 {
        fx.extend(live(&mut e, &w, 1));
        if !e.pregnant() {
            break;
        }
    }
    assert_eq!(laid(&fx), [[6, 0, 0]], "{:?}", e.pos);
}

#[test]
fn a_save_keeps_the_spawn() {
    let mut e = frog();
    e.set_pregnant(true);
    let tag = entity_to_nbt(&e).unwrap();
    let back = entity_from_nbt("minecraft:frog", e.pos, &tag, 2).unwrap();
    assert!(back.mob().unwrap().x.pregnant);
    e.set_pregnant(false);
    let tag = entity_to_nbt(&e).unwrap();
    let back = entity_from_nbt("minecraft:frog", e.pos, &tag, 2).unwrap();
    assert!(!back.mob().unwrap().x.pregnant);
}
