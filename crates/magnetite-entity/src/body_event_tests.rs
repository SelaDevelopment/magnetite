// Unit tests of the events of landing, moving, wearing, freezing, breaking and bumping bodies.

use super::*;
use crate::entity::{DamageSource, Level, NearPlayer, spawned};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::{TestWorld, item};
use crate::plugin_hooks::{Answer, CANCELLED, fake};
use crate::{EffectSpec, Rng, new_boat, new_bobber, new_cushion, new_minecart};
use magnetite_data::blocks::default_state;
use std::convert::Infallible;

fn at(x: f64, y: f64) -> Vec3 {
    Vec3::new(x, y, 0.5)
}

fn mob(name: &str, pos: Vec3) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).expect("kind");
    let mut e = spawned(new_mob(7, kind, pos, Rng::new(5)).expect("mob"));
    e.on_ground = pos.y == 0.0;
    e
}

// The payloads of one event after the entity.
fn heard(kind: u16) -> Vec<Answer> {
    let fired = fake::fired().into_iter().filter(|f| f.0 == kind);
    fired
        .map(|f| {
            let mut r = fake::read(&f.1);
            assert_eq!(r.int(), Some(7));
            assert!(r.str().is_some());
            (0..3).for_each(|_| assert!(r.double().is_some()));
            r
        })
        .collect()
}

fn start() {
    fake::listen();
    fake::fired();
    fake::clear_answers();
}

#[test]
fn landing_names_the_block_and_plugins_soften_it() {
    start();
    let w = TestWorld::default();
    let fall = || {
        let mut cow = mob("cow", at(0.5, 8.0));
        let mut fx = Vec::new();
        (0..60).for_each(|_| cow.tick_mob(&w, &mut fx));
        cow.mob().expect("mob").health
    };
    let hurt = fall();
    let mut all = heard(ids::LAND);
    assert_eq!(all.len(), 1);
    assert_eq!(block(&mut all[0]), [0, -1, 0]);
    assert!(all[0].double().is_some_and(|f| f > 7.0));
    fake::answer(ids::LAND, vec![CANCELLED]);
    assert!(fall() > hurt);
    fake::clear_answers();
}

#[test]
fn primed_tnt_lands_once() {
    start();
    let w = TestWorld::default();
    let mut tnt: Entity<Infallible> = crate::new_tnt(7, at(0.5, 0.0), 80, None, false, Rng::new(5));
    let mut fx = Vec::new();
    (0..40).for_each(|_| tnt.tick_thing(&w, &mut fx));
    assert!(tnt.on_ground && tnt.pos.y == 0.0);
    assert_eq!(heard(ids::LAND).len(), 1);
}

fn block(r: &mut Answer) -> [i32; 3] {
    [(); 3].map(|()| r.int().expect("a block"))
}

#[test]
fn plugins_hold_and_send_moving_mobs() {
    start();
    let w = TestWorld::default();
    let mut fx = Vec::new();
    let mut cow = mob("cow", at(0.5, 4.0));
    cow.tick_mob(&w, &mut fx);
    cow.tick_mob(&w, &mut fx);
    assert!(cow.pos.y < 4.0 && !heard(ids::ENTITY_MOVE).is_empty());
    let y = cow.pos.y;
    fake::answer(ids::ENTITY_MOVE, vec![CANCELLED]);
    cow.tick_mob(&w, &mut fx);
    assert_eq!(cow.pos.y, y);
    fake::answer_with(ids::ENTITY_MOVE, 0, |p| {
        p.int(1).vec([3.5, 9.0, 1.5]).double(90.0).double(10.0);
    });
    cow.tick_mob(&w, &mut fx);
    assert_eq!((cow.pos, cow.yaw), (Vec3::new(3.5, 9.0, 1.5), 90.0));
    fake::clear_answers();
}

#[test]
fn plugins_spare_the_gear_of_mobs() {
    start();
    let zombie = mob("zombie", at(0.5, 0.0));
    let wear = |rng: &mut Rng| {
        let mut sword = item("iron_sword");
        let broke = crate::enchant_fx::wear_of(&zombie, &mut sword, 2, rng);
        assert!(!broke);
        crate::item_info::damage(&sword)
    };
    let mut rng = Rng::new(3);
    assert_eq!(wear(&mut rng), 2);
    let mut all = heard(ids::ITEM_DAMAGE);
    assert_eq!(all[0].item().map(|i| i.item), Some(item("iron_sword").item));
    assert_eq!(all[0].int(), Some(2));
    fake::answer(ids::ITEM_DAMAGE, vec![CANCELLED]);
    assert_eq!(wear(&mut rng), 0);
    fake::answer_with(ids::ITEM_DAMAGE, 0, |p| {
        p.int(9);
    });
    assert_eq!(wear(&mut rng), 9);
    fake::clear_answers();
}

#[test]
fn plugins_stop_the_tick_of_an_effect() {
    start();
    let poisoned = || {
        let mut cow = mob("cow", at(0.5, 0.0));
        cow.m().health = 9.0;
        let spec = EffectSpec {
            effect: magnetite_data::registries::MOB_EFFECT
                .id("poison")
                .expect("effect") as i32,
            amplifier: 1,
            duration: 200,
            ambient: false,
            visible: true,
            icon: true,
            hidden: None,
        };
        cow.add_mob_effect(spec);
        for t in 0..80 {
            cow.tick_mob_effects(t, &mut Vec::new());
        }
        cow.mob().expect("mob").health
    };
    let left = poisoned();
    let mut all = heard(ids::EFFECT_TICK);
    assert_eq!(all[0].str().as_deref(), Some("minecraft:poison"));
    assert_eq!(all[0].int(), Some(1));
    fake::answer(ids::EFFECT_TICK, vec![CANCELLED]);
    assert!(poisoned() > left);
    fake::clear_answers();
}

#[test]
fn carts_and_boats_tell_their_ticks_and_bumps() {
    start();
    let mut w = TestWorld::default();
    let wall = [1, 0, 0];
    w.blocks
        .insert(wall, default_state("stone").expect("stone"));
    let cart = new_minecart(7, "minecraft:minecart", at(0.4, 0.0), 0.0, Rng::new(2));
    let boat = new_boat(7, "minecraft:oak_boat", at(0.2, 0.0), 0.0, Rng::new(2));
    for mut e in [cart.expect("cart"), boat] {
        e.vel = Vec3::new(0.3, 0.0, 0.0);
        (0..3).for_each(|_| e.tick_ext(&w, &mut Vec::new()));
        let fired = fake::fired();
        let count = |kind: u16| fired.iter().filter(|f| f.0 == kind).count();
        assert_eq!(count(ids::VEHICLE_UPDATE), 3, "{}", e.kind.name);
        assert!(count(ids::VEHICLE_BLOCK) > 0, "{}", e.kind.name);
        let hit = fired.iter().find(|f| f.0 == ids::VEHICLE_BLOCK);
        let mut r = fake::read(&hit.expect("a bump").1);
        assert_eq!(r.int(), Some(7));
        assert!(r.str().is_some());
        (0..3).for_each(|_| assert!(r.double().is_some()));
        assert_eq!(block(&mut r), wall);
        assert!(r.double().is_some_and(|x| x > 0.0));
    }
}

// A world with the angler next to the water.
struct Pond(TestWorld);

impl BlockView for Pond {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block(x, y, z)
    }
}

impl Level for Pond {
    fn holds(&self, _id: i32, _test: &dyn Fn(i32) -> bool) -> bool {
        true
    }
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        Some(NearPlayer {
            id,
            pos: at(4.5, 1.0),
            eye_height: 1.62,
            attackable: true,
        })
    }
}

#[test]
fn a_bobber_tells_when_it_floats() {
    start();
    let mut w = TestWorld::default();
    let water = default_state("water").expect("water");
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        w.blocks.insert([x, 0, z], water);
    }
    let mut b = new_bobber(7, 9, at(0.5, 1.5), 0.0, 90.0, 0, 0);
    b.pos = at(0.5, 0.5);
    b.vel = Vec3::ZERO;
    let pond = Pond(w);
    (0..4).for_each(|_| b.tick_thing(&pond, &mut Vec::new()));
    let mut all = heard(ids::BOBBER_STATE);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].str().as_deref(), Some("BOBBING"));
}

#[test]
fn plugins_keep_a_cushion_whole() {
    start();
    let mut c = new_cushion(7, at(0.5, 0.0), 0.0, 3, Rng::new(4));
    let hit = DamageSource::named("minecraft:generic").caused_by(12, at(1.0, 0.0), true);
    fake::answer(ids::ENTITY_BREAK, vec![CANCELLED]);
    c.hurt(&hit, 1.0, 5, &mut Vec::new());
    assert!(!c.removed);
    let mut all = heard(ids::ENTITY_BREAK);
    assert_eq!(all[0].str().as_deref(), Some("ENTITY"));
    assert_eq!(all[0].int(), Some(12));
    fake::clear_answers();
    c.hurt(&hit, 1.0, 5, &mut Vec::new());
    assert!(c.removed);
}
