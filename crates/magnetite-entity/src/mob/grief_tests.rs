// Unit tests of the enderman, silverfish, rabbit and fox block goals and end crystal fire.

use super::*;
use crate::entity::{NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    griefing: bool,
}

impl World {
    fn new() -> Self {
        let blocks = TestWorld {
            floor: 1,
            ..Default::default()
        };
        Self {
            blocks,
            now: Cell::new(0),
            griefing: true,
        }
    }

    fn put(&mut self, p: [i32; 3], state: u32) {
        self.blocks.blocks.insert(p, state);
    }
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn mob_griefing(&self) -> bool {
        self.griefing
    }
}

fn state(name: &str) -> u32 {
    blocks::default_state(name).unwrap()
}

fn with(name: &str, props: &[(&str, &str)]) -> u32 {
    blocks::by_name(name).unwrap().state_with(props).unwrap()
}

fn mob(name: &str, pos: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(super::super::new_mob(7, kind, pos, Rng::new(seed)).unwrap());
    e.on_ground = true;
    e
}

fn griefs(fx: &[Effect]) -> Vec<Grief> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Grief(g)) => Some(*g),
            _ => None,
        })
        .collect()
}

// Farmland with ripe carrots and a rabbit standing in them.
fn garden() -> (World, Entity<()>, u32) {
    let mut w = World::new();
    w.put([0, 0, 0], state("farmland"));
    let ripe = with("carrots", &[("age", "7")]);
    w.put([0, 1, 0], ripe);
    let rabbit = mob("rabbit", Vec3::new(0.5, 0.9375, 0.5), 2);
    (w, rabbit, ripe)
}

fn raid() -> GriefGoal {
    GriefGoal::RaidGarden {
        walk: MoveTo::default(),
        wants: false,
        can_raid: false,
        more_carrots: 0,
        counted: 0,
    }
}

#[test]
fn a_cancelled_nibble_leaves_the_carrots_and_the_goal() {
    fake::listen();
    let (w, mut e, _) = garden();
    let mut g = raid();
    let mut fx = Vec::new();
    assert!(can_use(&mut g, &mut e, &w));
    start(&mut g, &mut e, &w, &mut fx);
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    tick(&mut g, &mut e, &w, &mut fx);
    fake::clear_answers();
    assert!(griefs(&fx).is_empty(), "no change after the cancel");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(7));
    assert_eq!(r.str().as_deref(), Some("minecraft:rabbit"));
    r.double();
    r.double();
    r.double();
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
    let younger = with("carrots", &[("age", "6")]);
    assert_eq!(
        r.int(),
        Some(younger as i32),
        "the event names the younger crop"
    );
    let GriefGoal::RaidGarden {
        can_raid,
        more_carrots,
        ..
    } = &g
    else {
        unreachable!()
    };
    assert!(*can_raid, "like Paper the goal keeps its find");
    assert_eq!(*more_carrots, 0);
}

#[test]
fn a_saved_rabbit_keeps_its_carrot_count() {
    let mut e = mob("rabbit", Vec3::new(0.5, 1.0, 0.5), 3);
    assert_eq!(e.more_carrot_ticks(), Some(0));
    assert!(e.set_more_carrot_ticks(40));
    // Five ticks later the count is down by up to two a tick.
    e.age += 5;
    let left = e.more_carrot_ticks().unwrap();
    assert!((30..=40).contains(&left), "{left}");
    assert_eq!(e.more_carrot_ticks(), Some(left));
    let saved = crate::nbt::entity_to_nbt(&e).unwrap();
    assert_eq!(saved.get("MoreCarrotTicks"), Some(&Tag::Int(left)));
    let back = crate::nbt::entity_from_nbt("minecraft:rabbit", Vec3::ZERO, &saved, 8).unwrap();
    assert_eq!(
        back.more_carrot_ticks(),
        Some(left),
        "it counts on from the save"
    );
    // The goal later counts down the same way the reading did.
    let (mut more, mut counted) = e
        .mob()
        .unwrap()
        .goals
        .griefs()
        .find_map(|g| match g {
            GriefGoal::RaidGarden {
                more_carrots,
                counted,
                ..
            } => Some((*more_carrots, *counted)),
            _ => None,
        })
        .unwrap();
    assert!(!wants_more_food(&mut e, &mut more, &mut counted));
    assert_eq!(more, left);
    assert_eq!(mob("pig", Vec3::ZERO, 1).more_carrot_ticks(), None);
    assert!(!mob("pig", Vec3::ZERO, 1).set_more_carrot_ticks(5));
}
