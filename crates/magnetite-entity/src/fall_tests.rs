// Unit tests of where falls end and what they do.

use crate::entity::{Effect, Entity, GameOp, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::new_minecart;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use magnetite_data::blocks::default_state;
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::{Decode, Packet, read_varint};
use std::convert::Infallible;

fn mob(name: &str, high: f64) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).expect("kind");
    let pos = Vec3::new(0.5, high, 0.5);
    let mut e = spawned(new_mob(7, kind, pos, Rng::new(5)).expect("mob"));
    e.support = Some([0, -1, 0]);
    e
}

// What a fall of some blocks on the floor does.
fn fallen(e: &mut Entity<Infallible>, w: &TestWorld, far: f64) -> Vec<Effect> {
    let mut fx = Vec::new();
    e.end_fall(w, far, 100, &mut fx);
    fx
}

fn on(block: &str) -> TestWorld {
    let mut w = TestWorld::default();
    w.blocks
        .insert([0, -1, 0], default_state(block).expect("a block"));
    w
}

fn cart(name: &str, high: f64) -> Entity<Infallible> {
    let at = Vec3::new(0.5, high, 0.5);
    spawned(new_minecart(7, name, at, 0.0, Rng::new(3)).expect("a cart"))
}

fn health(e: &Entity<Infallible>) -> f32 {
    e.mob().expect("a mob").health
}

fn dust(fx: &[Effect]) -> Vec<LevelParticles> {
    let read = |f: &Effect| {
        let Effect::Sound { packet, .. } = f else {
            return None;
        };
        let mut r = &packet[..];
        (read_varint(&mut r).ok()? == LevelParticles::ID)
            .then(|| LevelParticles::decode(&mut r).ok())?
    };
    fx.iter().filter_map(read).collect()
}

fn sounds(fx: &[Effect], name: &str) -> usize {
    let id = crate::sound::sound_id(name).expect("a sound") + 1;
    let heard = |f: &&Effect| {
        let Effect::Sound { packet, .. } = f else {
            return false;
        };
        let mut r = &packet[..];
        let _ = read_varint(&mut r);
        read_varint(&mut r).is_ok_and(|n| n == id) && dust(std::slice::from_ref(*f)).is_empty()
    };
    fx.iter().filter(heard).count()
}

// The fall the riders take.
fn shared(fx: &[Effect]) -> Option<f64> {
    fx.iter().find_map(|f| match f {
        Effect::Game(GameOp::RidersFall { id: 7, fall }) => Some(fall.landing.distance),
        _ => None,
    })
}

#[test]
fn a_hard_landing_kicks_up_more_dust_the_longer_the_fall() {
    let w = TestWorld::default();
    let count = |far| {
        let fx = fallen(&mut mob("cow", 0.0), &w, far);
        dust(&fx).first().map(|p| p.count)
    };
    assert_eq!(count(3.9), None);
    assert_eq!(count(4.0), Some(40));
    assert_eq!(count(13.0), Some(130));
    assert_eq!(count(100.0), Some(375));
}

#[test]
fn dust_rises_at_the_edge_of_the_block_below() {
    let w = TestWorld::default();
    let mut cow = mob("cow", 0.0);
    cow.pos = Vec3::new(1.2, 0.0, 0.6);
    let fx = fallen(&mut cow, &w, 10.0);
    let p = dust(&fx).remove(0);
    assert_eq!(p.x, 1.0);
    assert!((p.z - 0.5714).abs() < 0.001);
}

#[test]
fn riders_take_the_fall_of_their_mount() {
    let w = TestWorld::default();
    let mut pig = mob("pig", 0.0);
    assert_eq!(shared(&fallen(&mut pig, &w, 5.0)), None);
    pig.passengers.push(9);
    assert_eq!(shared(&fallen(&mut pig, &w, 5.0)), Some(5.0));
    // Even a fall too short to hurt goes on.
    assert_eq!(shared(&fallen(&mut pig, &w, 1.0)), Some(1.0));
}

#[test]
fn a_mount_that_never_falls_hard_spares_its_riders() {
    let w = TestWorld::default();
    let mut blaze = mob("blaze", 0.0);
    blaze.passengers.push(9);
    assert_eq!(shared(&fallen(&mut blaze, &w, 20.0)), None);
    assert_eq!(health(&blaze), 20.0);
}

#[test]
fn horses_share_a_fall_that_hurts_them() {
    let w = TestWorld::default();
    let mut horse = mob("horse", 0.0);
    horse.passengers.push(9);
    let full = health(&horse);
    let fx = fallen(&mut horse, &w, 4.0);
    assert_eq!((shared(&fx), health(&horse)), (None, full));
    assert_eq!(sounds(&fx, "minecraft:entity.horse.land"), 1);
    let fx = fallen(&mut horse, &w, 12.0);
    assert_eq!(shared(&fx), Some(12.0));
    assert!(health(&horse) < full);
    assert_eq!(sounds(&fx, "minecraft:entity.horse.land"), 1);
}

#[test]
fn llamas_feel_falls_from_six_blocks_on() {
    let w = TestWorld::default();
    for (far, feels) in [(5.9, false), (9.0, true)] {
        let mut llama = mob("llama", 0.0);
        llama.passengers.push(9);
        let full = health(&llama);
        let fx = fallen(&mut llama, &w, far);
        assert_eq!(shared(&fx).is_some(), feels);
        assert_eq!(health(&llama) < full, feels);
    }
}

#[test]
fn a_creeper_that_falls_blows_up_sooner() {
    let w = TestWorld::default();
    let mut creeper = mob("creeper", 0.0);
    fallen(&mut creeper, &w, 4.0);
    assert_eq!(creeper.mob().expect("a mob").x.swell, 6);
    fallen(&mut creeper, &w, 20.0);
    assert_eq!(creeper.mob().expect("a mob").x.swell, 25);
}

#[test]
fn blocks_below_change_what_a_landing_does() {
    let full = health(&mob("cow", 0.0));
    let mut cow = mob("cow", 0.0);
    cow.passengers.push(9);
    let fx = fallen(&mut cow, &on("minecraft:powder_snow"), 9.0);
    assert_eq!((health(&cow), shared(&fx)), (full, None));
    assert_eq!(sounds(&fx, "minecraft:entity.generic.big_fall"), 1);
    let fx = fallen(&mut cow, &on("minecraft:slime_block"), 9.0);
    assert_eq!((health(&cow), shared(&fx)), (full, Some(9.0)));
    let fx = fallen(&mut cow, &on("minecraft:honey_block"), 9.0);
    assert_eq!(health(&cow), full - 1.0);
    assert_eq!(sounds(&fx, "minecraft:block.honey_block.slide"), 1);
    assert_eq!(sounds(&fx, "minecraft:block.honey_block.fall"), 2);
}

#[test]
fn a_cart_ends_the_fall_before_a_move_and_then_the_fall_of_the_move() {
    fake::listen();
    fake::fired();
    fake::clear_answers();
    let w = TestWorld::default();
    let mut cart = cart("hopper_minecart", 0.05);
    let mut fx = Vec::new();
    (0..5).for_each(|_| cart.tick_thing(&w, &mut fx));
    let fell = |f: &(u16, Vec<u8>)| {
        let mut r = fake::read(&f.1);
        assert_eq!(r.int(), Some(7));
        assert!(r.str().is_some());
        (0..3).for_each(|_| assert!(r.double().is_some()));
        (0..3).for_each(|_| assert!(r.int().is_some()));
        r.double().expect("a fall")
    };
    let all: Vec<f64> = fake::fired()
        .iter()
        .filter(|f| f.0 == ids::LAND)
        .map(fell)
        .collect();
    assert_eq!(all.len(), 2);
    assert!(
        (all[0] - 0.04).abs() < 1.0e-9 && (all[1] - 0.01).abs() < 1.0e-9,
        "{all:?}"
    );
}

#[test]
fn a_tnt_cart_blows_up_where_a_long_fall_ends() {
    let w = TestWorld::default();
    let blasts = |high: f64| {
        let mut cart = cart("tnt_minecart", high);
        let mut fx = Vec::new();
        (0..40).for_each(|_| cart.tick_thing(&w, &mut fx));
        fx.iter().any(|f| matches!(f, Effect::Explode(_)))
    };
    assert!(!blasts(2.5));
    assert!(blasts(5.0));
}
