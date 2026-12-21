// Unit tests of the drowned goals.

use super::super::{equip::MAINHAND, kinds::Behaviour, new_mob};
use super::{SWIMMING, ok_target};
use crate::entity::{Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_data::blocks;
use std::cell::Cell;

// Sea level of the test world.
const SEA: i32 = 11;
const PREY: i32 = 99;

struct Lake {
    blocks: TestWorld,
    now: Cell<u64>,
    day: bool,
    // The prey swims.
    wet: bool,
    prey: Vec3,
}

impl BlockView for Lake {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Lake {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == PREY).then_some(NearPlayer {
            id,
            pos: self.prey,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn is_day(&self) -> bool {
        self.day
    }
    fn monsters_burn(&self, _: Vec3) -> bool {
        false
    }
    fn in_water(&self, id: i32) -> bool {
        id == PREY && self.wet
    }
    fn sea_level(&self) -> i32 {
        SEA
    }
}

// A bowl of water nine deep in the middle whose shore climbs a block at a time to the land.
fn lake(day: bool) -> Lake {
    let mut blocks = TestWorld {
        floor: SEA,
        ..Default::default()
    };
    let water = blocks::default_state("water").unwrap();
    for x in -8i32..=8 {
        for z in -8i32..=8 {
            for y in x.abs().max(z.abs()) + 2..SEA {
                blocks.blocks.insert([x, y, z], water);
            }
        }
    }
    Lake {
        blocks,
        now: Cell::new(0),
        day,
        wet: false,
        prey: Vec3::new(0.5, 9.0, 6.5),
    }
}

fn drowned(pos: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("drowned").unwrap();
    let mut e = spawned(new_mob(7, kind, pos, Rng::new(seed)).unwrap());
    // Nobody is near.
    e.m().x.persistent = true;
    e
}

// Ticks until a check holds.
fn until(
    e: &mut Entity<()>,
    w: &Lake,
    ticks: u64,
    mut done: impl FnMut(&Entity<()>) -> bool,
) -> Option<u64> {
    let mut fx = Vec::new();
    for t in 1..=ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
        if done(e) {
            return Some(t);
        }
    }
    None
}

#[test]
fn a_drowned_has_the_vanilla_goals() {
    let e = drowned(Vec3::new(0.5, 11.0, 0.5), 1);
    let goals = e.mob().unwrap().goal_infos();
    for (key, priority) in [
        ("drowned_go_to_water", 1),
        ("drowned_trident_attack", 2),
        ("drowned_attack", 2),
        ("drowned_go_to_beach", 5),
        ("drowned_swim_up", 6),
        ("random_stroll", 7),
    ] {
        let found = goals.iter().find(|g| g.key == key);
        assert_eq!(found.map(|g| g.priority), Some(priority), "{key}");
    }
    assert!(!goals.iter().any(|g| g.key == "spear_use"));
}

#[test]
fn it_walks_into_water_by_day_only() {
    let w = lake(true);
    let mut e = drowned(Vec3::new(11.5, 11.0, 0.5), 3);
    e.on_ground = true;
    assert!(
        until(&mut e, &w, 600, |e| e.in_water).is_some(),
        "it stayed dry at {:?}",
        e.pos
    );
}

#[test]
fn it_swims_up_at_night_and_walks_ashore() {
    let mut w = lake(false);
    let mut e = drowned(Vec3::new(0.5, 2.0, 0.5), 5);
    let mut swam = false;
    let up = until(&mut e, &w, 2000, |e| {
        swam |= e.shared_flag(SWIMMING);
        e.pos.y >= f64::from(SEA - 3)
    });
    assert!(up.is_some(), "it never rose, now at {:?}", e.pos);
    assert!(swam, "it shows the swimming pose on the way");
    let ashore = until(&mut e, &w, 6000, |e| !e.in_water && e.on_ground);
    assert!(ashore.is_some(), "it never left the water at {:?}", e.pos);
    assert!(!e.searching_for_land());
    // By day it looks for no land and stays below.
    w.day = true;
    let mut deep = drowned(Vec3::new(0.5, 2.0, 0.5), 5);
    let rose = until(&mut deep, &w, 600, |e| e.searching_for_land());
    assert_eq!(rose, None);
}

#[test]
fn it_swims_at_prey_in_the_water() {
    let mut w = lake(true);
    w.wet = true;
    let mut e = drowned(Vec3::new(0.5, 3.0, 0.5), 9);
    e.mob_mut().unwrap().x.target = Some(PREY);
    assert!(e.drowned_wants_to_swim(&w));
    let start = e.pos.distance_sqr(w.prey);
    let near = until(&mut e, &w, 600, |e| {
        e.pos.distance_sqr(w.prey) < start / 4.0
    });
    assert!(near.is_some(), "it stayed at {:?}", e.pos);
    // Prey on dry land does not make it swim by itself.
    w.wet = false;
    assert!(!e.drowned_wants_to_swim(&w));
}

#[test]
fn daylight_spares_dry_prey() {
    let mut w = lake(true);
    assert!(!ok_target(0, &w, PREY));
    w.wet = true;
    assert!(ok_target(0, &w, PREY));
    w.wet = false;
    w.day = false;
    assert!(ok_target(0, &w, PREY));
}

#[test]
fn it_throws_only_a_trident_it_holds() {
    let w = lake(false);
    let item = |name: &str| {
        let id = magnetite_data::registries::ITEM.id(name).unwrap();
        magnetite_protocol::types::ItemStack::new(id as i32, 1)
    };
    for (held, throws) in [("trident", true), ("fishing_rod", false)] {
        let mut e = drowned(Vec3::new(0.5, 11.0, 12.5), 3);
        e.set_equipment(MAINHAND, item(held));
        e.mob_mut().unwrap().x.target = Some(PREY);
        let raised = until(&mut e, &w, 20, Entity::using_item);
        assert_eq!(raised.is_some(), throws, "{held}");
    }
}

#[test]
fn only_drowned_keep_the_swimming_state() {
    let e = drowned(Vec3::ZERO, 1);
    let state = e.mob().unwrap().x.behaviour.as_deref();
    assert!(matches!(
        state,
        Some(Behaviour::Drowned { searching: false })
    ));
}

#[test]
fn plugins_may_keep_it_from_swimming() {
    fake::listen();
    let mut w = lake(true);
    w.wet = true;
    let mut e = drowned(Vec3::new(0.5, 3.0, 0.5), 9);
    e.mob_mut().unwrap().x.target = Some(PREY);
    fake::answer(ids::POSE, vec![CANCELLED]);
    let swims = |e: &Entity<()>| e.shared_flag(SWIMMING);
    assert_eq!(until(&mut e, &w, 40, swims), None);
    assert!(fake::fired().iter().any(|f| f.0 == ids::POSE));
    fake::clear_answers();
    assert!(until(&mut e, &w, 40, swims).is_some());
}
