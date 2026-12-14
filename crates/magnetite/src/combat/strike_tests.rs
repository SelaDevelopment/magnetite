use crate::combat::tests::{health, mob, world};
use crate::game::test_server::TestServer;
use magnetite_data::entity_data::living_entity;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::item_info::{potion_contents, set_potion_contents};
use magnetite_entity::{Pickup, Rng, Vec3, shoot_arrow, spawned};
use magnetite_protocol::types::{ItemStack, MetaValue, VarInt};

// Shoots an arrow or trident down at the target, with the weapon and the item it came from.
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
    let t = e.thing_mut().expect("arrow");
    t.fire_from(weapon);
    if !ammo.is_empty() {
        t.shot_as(ammo);
    }
    s.game.add_entity(spawned(e))
}

fn plain() -> ItemStack {
    enchanted_stack("bow", &[])
}

fn effects(s: &mut TestServer, id: i32) -> Vec<(i32, i32)> {
    let e = s.game.entities.get(id).expect("mob");
    e.mob_effects
        .iter()
        .map(|f| (f.effect, f.duration))
        .collect()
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

#[test]
fn an_arrow_bounces_off_what_it_cannot_hurt() {
    let (mut s, _, y) = world("strike-bounce", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let e = s.game.entities.get_mut(cow).expect("cow");
    e.mob_mut().expect("mob").invulnerable = true;
    let before = health(&mut s, cow);
    let arrow = shoot(
        &mut s,
        "minecraft:arrow",
        cow,
        &plain(),
        &ItemStack::empty(),
    );
    let mut turned = false;
    for _ in 0..4 {
        s.tick();
        let a = s
            .game
            .entities
            .get(arrow)
            .expect("the arrow is still there");
        turned |= a.vel.y > -0.2 && a.pos.y > y + 1.0;
    }
    assert!(turned, "it lost its speed on the cow");
    assert_eq!(health(&mut s, cow), before);
}

#[test]
fn a_plain_trident_falls_off_its_target() {
    let (mut s, _, y) = world("strike-trident", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let before = health(&mut s, cow);
    let item = enchanted_stack("trident", &[]);
    let trident = shoot(&mut s, "minecraft:trident", cow, &item, &ItemStack::empty());
    for _ in 0..6 {
        s.tick();
    }
    assert_eq!(before - health(&mut s, cow), 8.0);
    assert!(
        s.game.entities.get(trident).is_some(),
        "it can be picked up"
    );
}

#[test]
fn a_tipped_arrow_gives_an_eighth_of_its_potion() {
    let (mut s, _, y) = world("strike-tipped", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let mut ammo = enchanted_stack("tipped_arrow", &[]);
    let mut pc = potion_contents(&ammo);
    let potion = magnetite_data::registries::POTION
        .id("slowness")
        .expect("potion");
    pc.potion = Some(VarInt(potion as i32));
    set_potion_contents(&mut ammo, pc);
    shoot(&mut s, "minecraft:arrow", cow, &plain(), &ammo);
    let slowness = MOB_EFFECT.id("slowness").expect("effect") as i32;
    let mut left = None;
    for _ in 0..4 {
        s.tick();
        left = left.or(effects(&mut s, cow).first().copied());
    }
    let (effect, ticks) = left.expect("an effect");
    assert_eq!(effect, slowness);
    assert!((220..=225).contains(&ticks), "{ticks}");
}

#[test]
fn a_flame_arrow_burns_its_target() {
    let (mut s, _, y) = world("strike-flame", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let bow = enchanted_stack("bow", &[("flame", 1)]);
    shoot(&mut s, "minecraft:arrow", cow, &bow, &ItemStack::empty());
    for _ in 0..4 {
        s.tick();
    }
    let e = s.game.entities.get(cow).expect("cow");
    assert!(e.mob().expect("mob").x.fire_ticks > 60);
}

#[test]
fn a_bee_poisons_what_it_stings() {
    let (mut s, _, y) = world("strike-sting", 1);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let bee = mob(&mut s, "minecraft:bee", Vec3::new(9.5, y + 1.0, 8.5));
    let before = health(&mut s, cow);
    s.game.world.difficulty = magnetite_command::server::Difficulty::Normal;
    crate::combat::mob_melee::melee(&mut s.game, bee, cow, 2.0);
    assert_eq!(before - health(&mut s, cow), 2.0);
    let poison = MOB_EFFECT.id("poison").expect("effect") as i32;
    assert!(effects(&mut s, cow).contains(&(poison, 200)));
    let e = s.game.entities.get(cow).expect("cow");
    let count = e.meta.get(living_entity::DATA_STINGER_COUNT_ID.index);
    assert_eq!(count, Some(&MetaValue::Int(1)));
}
