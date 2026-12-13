// Unit tests of zombies that walk through villages and break doors.

use super::super::new_mob;
use super::{DOOR_TICKS, Grief, VillageWalk};
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::blocks;
use std::cell::Cell;

struct Village {
    world: TestWorld,
    now: Cell<u64>,
    day: bool,
    hard: bool,
    // Claimed points of interest.
    points: Vec<[i32; 3]>,
}

impl BlockView for Village {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.world.block(x, y, z)
    }
}

impl Level for Village {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn is_day(&self) -> bool {
        self.day
    }
    fn monsters_burn(&self, _: Vec3) -> bool {
        false
    }
    fn difficulty(&self) -> u8 {
        if self.hard { 3 } else { 2 }
    }
    fn village_sections(&self, _: [i32; 3], _: i32, out: &mut Vec<[i32; 3]>) {
        out.extend(self.points.iter().map(|p| p.map(|v| v >> 4)));
    }
    fn village_points(&self, c: [i32; 3], radius: i32, out: &mut Vec<[i32; 3]>) {
        let near = |p: &&[i32; 3]| {
            let d: i32 = (0..3).map(|i| (p[i] - c[i]).pow(2)).sum();
            d <= radius * radius
        };
        out.extend(self.points.iter().filter(near));
    }
}

fn village(points: Vec<[i32; 3]>) -> Village {
    Village {
        world: TestWorld::default(),
        now: Cell::new(0),
        day: false,
        hard: true,
        points,
    }
}

fn zombie(seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("zombie").unwrap();
    let mut e = spawned(new_mob(7, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(seed)).unwrap());
    e.on_ground = true;
    e
}

#[test]
fn a_zombie_picks_a_village_point_at_night_only() {
    let mut v = village(vec![[12, 0, 4]]);
    let mut e = zombie(2);
    let mut walk = VillageWalk::default();
    assert!((0..50).any(|_| walk.can_use(&mut e, &v)));
    assert_eq!(walk.poi, [12, 0, 4]);
    walk.start(&mut e);
    assert!(!e.m().nav.is_done());
    assert!(walk.can_continue(&mut e));
    // Close to the point it is done and looks for another one.
    e.pos = Vec3::new(11.5, 0.0, 4.5);
    assert!(!walk.can_continue(&mut e));
    walk.stop(&mut e);
    assert_eq!(walk.visited, [[12, 0, 4]]);
    assert!((0..50).all(|_| !walk.can_use(&mut e, &v)));
    v.day = true;
    let mut walk = VillageWalk::default();
    assert!((0..50).all(|_| !walk.can_use(&mut e, &v)));
}

#[test]
fn without_a_village_it_rests_before_looking_again() {
    let mut v = village(Vec::new());
    let mut e = zombie(2);
    let mut walk = VillageWalk::default();
    assert!(!walk.can_use(&mut e, &v));
    v.points.push([12, 0, 4]);
    assert!((0..50).all(|_| !walk.can_use(&mut e, &v)), "still resting");
    v.now.set(20);
    assert!((0..50).any(|_| walk.can_use(&mut e, &v)));
}

#[test]
fn a_whole_tick_walks_to_the_village() {
    let v = village(vec![[12, 0, 0]]);
    let mut e = zombie(6);
    let mut fx = Vec::new();
    let mut near = false;
    for t in 1..=1200 {
        v.now.set(t);
        e.tick_mob(&v, &mut fx);
        near |= e.pos.distance_sqr(Vec3::new(12.5, 0.0, 0.5)) < 36.0;
    }
    assert!(near, "it stayed at {:?}", e.pos);
}

// A stone hut around the zombie with a closed door two blocks east of it.
fn walled() -> Village {
    let mut v = village(Vec::new());
    let stone = blocks::default_state("stone").unwrap();
    for x in -4..=2 {
        for z in -4..=4 {
            if x == -4 || x == 2 || z == -4 || z == 4 {
                for y in 0..4 {
                    v.world.blocks.insert([x, y, z], stone);
                }
            }
        }
    }
    let door = blocks::by_name("oak_door").unwrap();
    for (y, half) in [(0, "lower"), (1, "upper")] {
        let props = [("facing", "east"), ("half", half), ("open", "false")];
        let state = door.state_with(&props).unwrap();
        v.world.blocks.insert([2, y, 0], state);
    }
    v
}

fn bang(v: &Village, e: &mut Entity<()>, ticks: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    for t in 1..=ticks {
        v.now.set(t);
        // Keep it walking at a spot behind the door.
        super::nav::keep_moving_to(e, v, Vec3::new(6.5, 0.0, 0.5), 1.0);
        e.tick_mob(v, &mut fx);
    }
    fx
}

fn broken(fx: &[Effect]) -> Option<[i32; 3]> {
    fx.iter().find_map(|f| match f {
        Effect::Game(GameOp::Grief(Grief::BreakDoor { mob: 7, pos, .. })) => Some(*pos),
        _ => None,
    })
}

#[test]
fn a_door_falls_on_hard_when_the_zombie_may_break_it() {
    let mut v = walled();
    let mut e = zombie(8);
    e.set_breaks_doors(true);
    let ticks = DOOR_TICKS as u64 + 120;
    let fx = bang(&v, &mut e, ticks);
    assert_eq!(broken(&fx), Some([2, 1, 0]), "zombie at {:?}", e.pos);
    let bangs = fx
        .iter()
        .filter(|f| matches!(f, Effect::Game(GameOp::LevelEvent { event: 1019, .. })))
        .count();
    assert!(bangs > 0);
    let keys = e.mob().unwrap().goal_infos();
    assert!(
        keys.iter()
            .any(|g| g.key == "break_door" && g.priority == 1)
    );
    // A plugin that kept the door makes the zombie work on it from the start again.
    let mut e = zombie(8);
    e.set_breaks_doors(true);
    let falls = |fx: &[Effect]| {
        let door = |f: &&Effect| matches!(f, Effect::Game(GameOp::Grief(Grief::BreakDoor { .. })));
        fx.iter().filter(door).count()
    };
    let mut fx = Vec::new();
    let mut waited = 0;
    while falls(&fx) == 0 && waited < ticks {
        fx = bang(&v, &mut e, 1);
        waited += 1;
    }
    e.restart_break_door();
    assert_eq!(falls(&bang(&v, &mut e, DOOR_TICKS as u64 - 1)), 0);
    assert_eq!(falls(&bang(&v, &mut e, 1)), 1);
    // On normal it never starts.
    v.hard = false;
    let mut e = zombie(8);
    e.set_breaks_doors(true);
    assert_eq!(broken(&bang(&v, &mut e, ticks)), None);
    // Without the switch there is no such goal, and taking the switch away removes it.
    v.hard = true;
    let mut e = zombie(8);
    assert_eq!(broken(&bang(&v, &mut e, ticks)), None);
    e.set_breaks_doors(true);
    bang(&v, &mut e, 2);
    e.set_breaks_doors(false);
    bang(&v, &mut e, 4);
    let keys = e.mob().unwrap().goal_infos();
    assert!(!keys.iter().any(|g| g.key == "break_door"));
}

#[test]
fn drowned_never_break_doors() {
    let kind = magnetite_data::entities::by_name("drowned").unwrap();
    let mut e: Entity<()> = spawned(new_mob(7, kind, Vec3::ZERO, Rng::new(1)).unwrap());
    e.set_breaks_doors(true);
    assert!(!e.breaks_doors());
}
