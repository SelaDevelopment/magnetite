// Unit tests of calm bees.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal};
use crate::plugin_hooks::{CANCELLED, fake, ids};

fn bee() -> Entity<()> {
    animal("bee", HOME, 3)
}

fn crop(name: &str, age: &str) -> u32 {
    let state = blocks::default_state(name).expect("a crop");
    with_prop(state, "age", age)
}

fn tended(fx: &[Effect]) -> Vec<(u32, u32)> {
    let op = |f: &Effect| match f {
        Effect::Game(GameOp::Grief(Grief::Tend { from, to, .. })) => Some((*from, *to)),
        _ => None,
    };
    fx.iter().filter_map(op).collect()
}

#[test]
fn plugins_keep_bees_from_growing_crops() {
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    let mut w = Meadow::default();
    w.blocks.blocks.insert([0, 1, 0], crop("wheat", "0"));
    let mut e = bee();
    e.pos = Vec3::new(0.5, 2.5, 0.5);
    let mut fx = Vec::new();
    grow_crops(&mut e, &w, &mut fx);
    fake::clear_answers();
    let asked = fake::fired()
        .iter()
        .any(|f| f.0 == ids::ENTITY_CHANGE_BLOCK);
    assert!(asked && tended(&fx).is_empty());
    assert_eq!(e.bee_state().crops(), 0);
}

#[test]
fn a_bee_saves_its_crops() {
    let mut e = bee();
    e.bee_state().set_crops(4);
    let tag = crate::nbt::entity_to_nbt(&e).expect("saved");
    let back = crate::nbt::entity_from_tag(&tag, 2).expect("loaded");
    let mut back: Entity<()> = crate::spawned(back);
    assert_eq!(back.bee_state().crops(), 4);
}
