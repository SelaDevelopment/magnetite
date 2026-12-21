// Unit tests of burning and blowing up minecarts.

use crate::entity::{DamageSource, Effect, Entity, Explosion, spawned};
use crate::ext::Ext;
use crate::math::{Rng, Vec3};
use crate::new_minecart;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use magnetite_data::blocks::default_state;
use magnetite_nbt::Tag;
use std::convert::Infallible;

const SHOOTER: i32 = 40;

fn cart(name: &str) -> Entity<Infallible> {
    let at = Vec3::new(0.5, 0.0, 0.5);
    spawned(new_minecart(7, name, at, 0.0, Rng::new(3)).expect("a cart"))
}

fn fuse(e: &Entity<Infallible>) -> i32 {
    match e.ext() {
        Some(Ext::Cart(c)) => c.fuse,
        _ => panic!("a cart"),
    }
}

fn blasts(fx: &[Effect]) -> Vec<&Explosion> {
    let mut all = Vec::new();
    for f in fx {
        if let Effect::Explode(blast) = f {
            all.push(blast);
        }
    }
    all
}

fn arrow(burning: bool, speed: f64) -> DamageSource {
    let motion = Vec3::new(speed, 0.0, 0.0);
    let from = Vec3::new(-5.0, 1.0, 0.5);
    let mut src = DamageSource::projectile("minecraft:arrow", Some(SHOOTER), true, from);
    src = src.dealt_by(41).flying(motion);
    src.note.burning = burning;
    src
}

#[test]
fn a_burning_arrow_blows_a_tnt_cart_up_for_its_shooter() {
    let mut e = cart("tnt_minecart");
    let mut fx = Vec::new();
    e.hurt_thing(&arrow(false, 3.0), 2.0, 0, &mut fx);
    assert!(blasts(&fx).is_empty() && !e.removed);
    e.hurt_thing(&arrow(true, 3.0), 2.0, 0, &mut fx);
    let blast = blasts(&fx);
    assert_eq!(blast.len(), 1);
    assert_eq!(blast[0].source, Some(SHOOTER));
    assert!(blast[0].power > 4.0, "the speed counts");
    assert!(e.removed);
}

#[test]
fn a_lit_tnt_cart_remembers_who_lit_it() {
    fake::listen();
    let mut e = cart("tnt_minecart");
    let w = TestWorld::default();
    let mut fx = Vec::new();
    let mut fire = arrow(false, 0.0);
    fire.kind = DamageSource::plain("minecraft:in_fire").kind;
    e.hurt_thing(&fire, 40.0, 0, &mut fx);
    let lit = fuse(&e);
    assert!((0..40).contains(&lit), "{lit}");
    let asked = fake::fired();
    assert_eq!(
        asked.iter().filter(|f| f.0 == ids::ENTITY_IGNITE).count(),
        1
    );
    (0..=lit).for_each(|_| e.tick_thing(&w, &mut fx));
    assert_eq!(blasts(&fx)[0].source, Some(SHOOTER));
}

#[test]
fn tnt_carts_stay_calm_when_tnt_may_not_explode() {
    crate::drop_rules::set_tnt_explodes(false);
    let mut e = cart("tnt_minecart");
    let mut fx = Vec::new();
    assert!(e.prime_minecart(&mut fx));
    assert_eq!((fuse(&e), fx.len()), (-1, 0));
    e.explode_minecart(9.0, &mut fx);
    assert!(!e.removed && fx.is_empty());
    crate::drop_rules::set_tnt_explodes(true);
    e.prime_minecart(&mut fx);
    assert_eq!(fuse(&e), 80);
    crate::drop_rules::set_tnt_explodes(false);
    fx.clear();
    e.explode_minecart(9.0, &mut fx);
    assert!(e.removed && blasts(&fx).is_empty(), "a lit one just goes");
    crate::drop_rules::set_tnt_explodes(true);
}

#[test]
fn lava_burns_carts_without_a_flame() {
    let mut w = TestWorld::default();
    let lava = default_state("minecraft:lava").expect("lava");
    for y in 0..3 {
        w.blocks.insert([0, y, 0], lava);
    }
    let mut e = cart("minecart");
    let mut fx = Vec::new();
    e.tick_thing(&w, &mut fx);
    assert!(e.burn >= 300 && !e.shared_flag(0));
    (0..20).for_each(|_| e.tick_thing(&w, &mut fx));
    assert!(e.removed, "the lava breaks it");
}

#[test]
fn waiting_loot_does_not_change_how_a_chest_cart_rolls() {
    let slowed = |loot: bool| {
        let mut e = cart("chest_minecart");
        if loot {
            let table = Tag::String("minecraft:chests/simple_dungeon".into());
            let mut rest = magnetite_nbt::Compound::new();
            rest.insert("LootTable".into(), table);
            e.nbt_rest = Some(Box::new(rest));
        }
        let mut w = TestWorld::default();
        for x in -1..6 {
            w.blocks
                .insert([x, -1, 0], default_state("minecraft:stone").expect("stone"));
            let rail = magnetite_data::blocks::by_name("minecraft:rail").expect("a rail");
            let flat = rail.state_with(&[("shape", "east_west"), ("waterlogged", "false")]);
            w.blocks.insert([x, 0, 0], flat.expect("a straight rail"));
        }
        e.vel = Vec3::new(0.2, 0.0, 0.0);
        e.tick_thing(&w, &mut Vec::new());
        e.vel.x
    };
    assert!(slowed(true) < slowed(false));
}
