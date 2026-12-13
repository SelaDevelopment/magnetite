// The goal selector as the Paper MobGoals API sees it, with a plugin goal run from outside.

use super::super::new_mob;
use super::{ASKED_STAY, ASKED_USE, LOOK, MOVE, plugin_event};
use crate::entity::{Effect, Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::tests::TestWorld;
use std::cell::Cell;

struct Field {
    world: TestWorld,
    now: Cell<u64>,
}

impl crate::physics::BlockView for Field {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        crate::physics::BlockView::block(&self.world, x, y, z)
    }
}

impl Level for Field {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _id: i32) -> Option<NearPlayer> {
        None
    }
}

fn run(e: &mut Entity<()>, f: &Field, ticks: u64) {
    let mut fx: Vec<Effect> = Vec::new();
    for _ in 0..ticks {
        f.now.set(f.now.get() + 1);
        e.tick_mob(f, &mut fx);
    }
}

#[test]
fn plugin_goals_lock_flags_and_report_their_events() {
    let kind = magnetite_data::entities::by_name("zombie").unwrap();
    let mut z: Entity<()> =
        spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap());
    z.on_ground = true;
    let field = Field {
        world: TestWorld::default(),
        now: Cell::new(0),
    };
    let keys: Vec<&str> = z
        .mob()
        .unwrap()
        .goal_infos()
        .iter()
        .map(|g| g.key)
        .collect();
    for want in [
        "zombie_attack_turtle_egg",
        "zombie_attack",
        "hurt_by",
        "nearest_attackable",
        "random_look_around",
    ] {
        assert!(keys.contains(&want), "{want} missing from {keys:?}");
    }
    let m = z.mob_mut().unwrap();
    let uid = m.add_plugin_goal(7, 0, MOVE | LOOK);
    run(&mut z, &field, 4);
    let state = z.mob_mut().unwrap().drain_plugin_goals();
    assert_eq!(state.len(), 1);
    assert_eq!(state[0].id, 7);
    assert!(!state[0].running);
    assert!(
        state[0].asked & ASKED_USE != 0,
        "the selector asked to start it"
    );
    z.mob_mut().unwrap().answer_plugin_goal(7, Some(true), None);
    run(&mut z, &field, 4);
    let state = z.mob_mut().unwrap().drain_plugin_goals();
    assert!(state[0].running);
    assert_eq!(state[0].events.first(), Some(&plugin_event::START));
    assert!(state[0].events.contains(&plugin_event::TICK));
    // The plugin goal holds the move flag, so the vanilla strolls stay off.
    let infos = z.mob().unwrap().goal_infos();
    assert!(
        !infos
            .iter()
            .any(|g| g.running && g.plugin.is_none() && g.flags & MOVE != 0)
    );
    z.mob_mut()
        .unwrap()
        .answer_plugin_goal(7, None, Some(false));
    run(&mut z, &field, 4);
    let state = z.mob_mut().unwrap().drain_plugin_goals();
    assert!(!state[0].running);
    assert!(state[0].asked & ASKED_STAY != 0);
    assert!(state[0].events.contains(&plugin_event::STOP));
    // Removal by number drops the goal from listings at once.
    let eggs = infos
        .iter()
        .find(|g| g.key == "zombie_attack_turtle_egg")
        .unwrap()
        .uid;
    assert_eq!(z.mob_mut().unwrap().remove_goals(&[eggs, uid]), 2);
    assert!(!z.mob().unwrap().goal_infos().iter().any(|g| g.uid == eggs));
    run(&mut z, &field, 2);
    assert!(z.mob_mut().unwrap().drain_plugin_goals().is_empty());
}

#[test]
fn removed_vanilla_goals_come_back_with_a_new_priority() {
    let kind = magnetite_data::entities::by_name("cow").unwrap();
    let mut c: Entity<()> =
        spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(9)).unwrap());
    let field = Field {
        world: TestWorld::default(),
        now: Cell::new(0),
    };
    let float = c
        .mob()
        .unwrap()
        .goal_infos()
        .into_iter()
        .find(|g| g.key == "float")
        .unwrap();
    assert_eq!(c.mob_mut().unwrap().remove_goals(&[float.uid]), 1);
    run(&mut c, &field, 2);
    assert!(c.mob_mut().unwrap().restore_goal(float.uid, 9));
    let back = c
        .mob()
        .unwrap()
        .goal_infos()
        .into_iter()
        .find(|g| g.uid == float.uid)
        .unwrap();
    assert_eq!(back.priority, 9);
    // A goal that is still there is not added twice.
    assert!(!c.mob_mut().unwrap().restore_goal(float.uid, 1));
}
