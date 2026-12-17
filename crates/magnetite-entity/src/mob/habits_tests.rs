// Unit tests of the habits of polar bears, ocelots and turtles.

use super::*;
use crate::entity::DamageSource;
use crate::math::Vec3;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live, near, set, sounds};
use crate::mob::nav;
use crate::{GameOp, Gone};
use magnetite_data::entity_data::rabbit;

const FOE: i32 = 30;

fn stands(e: &Entity<()>) -> bool {
    e.meta.get(polar_bear::DATA_STANDING_ID.index) == Some(&MetaValue::Boolean(true))
}

#[test]
fn a_polar_bear_stands_up_before_it_strikes() {
    let w = Meadow::default().with(vec![near(FOE, "fox", Vec3::new(1.5, 0.0, 0.5))]);
    let mut e = animal("polar_bear", HOME, 3);
    e.m().x.target = Some(FOE);
    let mut strikes = Vec::new();
    let mut rose = Vec::new();
    let mut roars = 0;
    for t in 0..120 {
        let was = stands(&e);
        let fx = live(&mut e, &w, 1);
        roars += sounds(&fx, "minecraft:entity.polar_bear.warning");
        let hit = |f: &Effect| matches!(f, Effect::Game(GameOp::Melee { target: FOE, .. }));
        if fx.iter().any(hit) {
            assert!(!stands(&e), "it comes down to strike");
            strikes.push(t);
        }
        if stands(&e) && !was {
            rose.push(t);
        }
    }
    assert!(
        strikes.len() >= 3 && rose.len() >= 2,
        "{strikes:?} {rose:?}"
    );
    assert!(strikes.windows(2).all(|s| s[1] - s[0] == 20), "{strikes:?}");
    assert!((2..=3).contains(&roars), "{roars}");
    e.m().x.target = None;
    live(&mut e, &w, 4);
    assert!(!stands(&e));
}

#[test]
fn a_polar_bear_glides_through_water() {
    let mut w = Meadow::sea();
    w.sea = 6;
    let drifts = |name: &str| {
        let mut e = animal(name, Vec3::new(0.5, 3.0, 0.5), 3);
        e.m().goals = Default::default();
        live(&mut e, &w, 1);
        e.vel.x = 0.5;
        live(&mut e, &w, 10);
        e.pos.x - 0.5
    };
    assert!(drifts("polar_bear") > drifts("cow") * 1.5);
}

#[test]
fn a_polar_bear_far_from_its_prey_stays_down() {
    let w = Meadow::default().with(vec![near(FOE, "fox", Vec3::new(9.5, 0.0, 0.5))]);
    let mut e = animal("polar_bear", HOME, 3);
    let far = NearPlayer {
        id: FOE,
        pos: w.crowd[0].pos,
        eye_height: 0.4,
        attackable: true,
    };
    let mut wait = 4;
    e.bear_warns(&w, &far, &mut wait, 20, &mut Vec::new());
    assert!(!stands(&e));
    assert_eq!(wait, 20);
}

#[test]
fn an_ocelot_ducks_and_sprints() {
    let w = Meadow::default();
    for (speed, ducks, runs) in [(0.6, true, false), (1.33, false, true), (0.8, false, false)] {
        let mut e = animal("ocelot", HOME, 3);
        e.m().goals = Default::default();
        assert!(nav::move_to(&mut e, &w, Vec3::new(20.5, 0.0, 0.5), speed));
        live(&mut e, &w, 5);
        assert_eq!(e.pose() == pose::CROUCHING, ducks, "{speed}");
        assert_eq!(e.shared_flag(SPRINTS), runs, "{speed}");
    }
}

#[test]
fn only_a_wild_old_ocelot_vanishes() {
    let w = Meadow {
        player_at: Some(60.0 * 60.0),
        ..Meadow::default()
    };
    let gone = |trusts: bool, age: u32| {
        let mut e = animal("ocelot", HOME, 3);
        e.m().x.persistent = false;
        e.set_trusting(trusts);
        e.age = age;
        (0..12_000).any(|_| {
            let fx = live(&mut e, &w, 1);
            e.age = age;
            fx.iter()
                .any(|f| matches!(f, Effect::Remove(_, Gone::Despawn)))
        })
    };
    assert!(gone(false, 3000));
    assert!(!gone(false, 100));
    assert!(!gone(true, 3000));
}

#[test]
fn a_hurt_turtle_runs_to_the_water() {
    let mut w = Meadow::default();
    for z in -1..2 {
        w.put([-6, -1, z], "water");
        w.put([-7, -1, z], "water");
    }
    let mut e = animal("turtle", HOME, 3);
    live(&mut e, &w, 2);
    let src = DamageSource::mob_attack(FOE, Vec3::new(1.5, 0.0, 0.5));
    e.hurt(&src, 1.0, w.now.get(), &mut Vec::new());
    let from = e.pos.x;
    live(&mut e, &w, 60);
    assert!(e.pos.x < from - 1.0, "{:?}", e.pos);
}

#[test]
fn some_animals_strike_loudly() {
    let mut fx = Vec::new();
    for (name, sound) in [
        ("panda", "minecraft:entity.panda.bite"),
        ("axolotl", "minecraft:entity.axolotl.attack"),
        ("dolphin", "minecraft:entity.dolphin.attack"),
    ] {
        animal(name, HOME, 1).strike_sound(&mut fx);
        assert_eq!(sounds(&fx, sound), 1);
    }
    let mut e = animal("rabbit", HOME, 1);
    e.strike_sound(&mut fx);
    assert_eq!(fx.len(), 3);
    set(&mut e, rabbit::DATA_TYPE_ID.index, MetaValue::Int(99));
    e.strike_sound(&mut fx);
    assert_eq!(sounds(&fx, "minecraft:entity.rabbit.attack"), 1);
}
