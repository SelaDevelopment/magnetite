use crate::combat::tests::{health, mob, world};
use crate::game::test_server::TestServer;
use magnetite_data::entity_data::living_entity;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{Pickup, Rng, Vec3, shoot_arrow, spawned};
use magnetite_protocol::types::{ItemStack, MetaValue};

// Shoots an arrow or trident down at the target.
fn shoot(s: &mut TestServer, name: &str, target: i32, weapon: &ItemStack, ammo: &ItemStack) -> i32 {
    let at = s.game.entities.get(target).expect("target").pos;
    let mut e = shoot_arrow(
        0,
        name,
        at + Vec3::new(0.0, 4.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        1.5,
        0.0,
        None,
        false,
        Pickup::Yes,
        false,
        Rng::new(4),
    );
    e.shot_from(weapon, Some(ammo).filter(|a| !a.is_empty()));
    let id = s.game.add_entity(spawned(e));
    crate::combat::shot(&mut s.game, id);
    id
}

fn plain() -> ItemStack {
    enchanted_stack("bow", &[])
}

#[test]
fn an_arrow_sticks_in_what_it_hurts() {
    let (mut s, _, y) = world("strike-stick", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let before = health(&mut s, cow);
    let arrow = shoot(
        &mut s,
        "minecraft:arrow",
        cow,
        &plain(),
        &ItemStack::empty(),
    );
    for _ in 0..4 {
        s.tick();
    }
    assert!(health(&mut s, cow) < before);
    assert!(s.game.entities.get(arrow).is_none(), "the arrow is used up");
    let e = s.game.entities.get(cow).expect("cow");
    let count = e.meta.get(living_entity::DATA_ARROW_COUNT_ID.index);
    assert_eq!(count, Some(&MetaValue::Int(1)));
}
