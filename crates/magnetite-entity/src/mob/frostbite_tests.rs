// Unit tests of the frostbite, its ice ball throws, its gear and its chilling hits.

use super::equip::{CHEST, FEET, HEAD, LEGS, MAINHAND};
use super::frostbite::{FREEZING_ON_MELEE, melee_freeze, ranged_intervals, shot_uncertainty};
use super::*;
use crate::entity::{GameOp, NearPlayer, spawned};
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::ItemStack;
use std::cell::Cell;

struct Arena {
    world: TestWorld,
    now: Cell<u64>,
    player: NearPlayer,
}

impl crate::physics::BlockView for Arena {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        crate::physics::BlockView::block(&self.world, x, y, z)
    }
}

impl Level for Arena {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        (self.player.pos.distance_sqr(pos) <= range * range).then_some(self.player)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == self.player.id).then_some(self.player)
    }
}

fn arena(x: f64) -> Arena {
    Arena {
        world: TestWorld::default(),
        now: Cell::new(0),
        player: NearPlayer {
            id: 99,
            pos: Vec3::new(x, 0.0, 0.5),
            eye_height: 1.62,
            attackable: true,
        },
    }
}

fn frostbite(ice_ball: bool) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("frostbite").unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap());
    e.on_ground = true;
    if ice_ball {
        e.set_equipment(MAINHAND, item("ice_ball"));
    }
    e.mob_mut().unwrap().x.target = Some(99);
    e
}

fn item(name: &str) -> ItemStack {
    ItemStack::new(magnetite_data::registries::ITEM.id(name).unwrap() as i32, 1)
}

fn run(e: &mut Entity<()>, a: &Arena, ticks: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    for t in 1..=ticks {
        a.now.set(t);
        e.tick_mob(a, &mut fx);
    }
    fx
}

fn ice_balls(fx: &[Effect]) -> usize {
    fx.iter()
        .filter(|f| matches!(f, Effect::Spawn(e) if e.kind.name == "minecraft:ice_ball"))
        .count()
}

fn melee_hits(fx: &[Effect]) -> usize {
    fx.iter()
        .filter(|f| matches!(f, Effect::Game(GameOp::Melee { target: 99, .. })))
        .count()
}

#[test]
fn a_frostbite_with_an_ice_ball_throws_at_a_distant_target() {
    let a = arena(10.5);
    let mut f = frostbite(true);
    let fx = run(&mut f, &a, 120);
    assert!(ice_balls(&fx) >= 1, "no ice ball from the frostbite");
    let ball = fx.iter().find_map(|e| match e {
        Effect::Spawn(e) if e.kind.name == "minecraft:ice_ball" => Some(e),
        _ => None,
    });
    let ball = ball.unwrap();
    assert!(ball.vel.x > 1.0, "the ball flies at the target");
    assert_eq!(ball.thing().and_then(|t| t.owner), Some(1));
    // It keeps its ice ball, the throw uses a copy, like RangedZombie.
    assert!(f.holds_ice_ball());
}

#[test]
fn a_frostbite_without_an_ice_ball_closes_in_and_swings() {
    let a = arena(3.5);
    let mut f = frostbite(false);
    let fx = run(&mut f, &a, 200);
    assert_eq!(ice_balls(&fx), 0);
    let hits = melee_hits(&fx);
    assert!(hits >= 2, "the frostbite never swung");
    // The throw outranks the melee, then the stroll, leaving out the target goals.
    let mut goals: Vec<_> = f
        .mob()
        .unwrap()
        .goal_infos()
        .into_iter()
        .filter(|g| g.flags & 8 == 0)
        .map(|g| (g.priority, g.key))
        .collect();
    goals.sort_by_key(|g| g.0);
    assert_eq!(goals[0], (1, "ranged_zombie_ranged_attack"));
    assert_eq!(goals[1], (2, "ranged_zombie_melee_attack"));
    assert_eq!(goals[2].0, 3);
}

#[test]
fn a_close_frostbite_that_can_reach_its_target_swings_instead() {
    let a = arena(1.5);
    let mut f = frostbite(true);
    let fx = run(&mut f, &a, 100);
    assert_eq!(ice_balls(&fx), 0);
    assert!(melee_hits(&fx) >= 1);
    // Beyond sixteen blocks it neither throws nor counts the target as in range.
    let far = arena(20.5);
    let p = far.player;
    let mut f = frostbite(true);
    assert!(!f.should_throw_at(&p, &far, false));
    let mid = arena(8.5);
    let p = mid.player;
    assert!(f.should_throw_at(&p, &mid, false));
    let mut empty = frostbite(false);
    assert!(!empty.should_throw_at(&p, &mid, false));
}

#[test]
fn a_frostbite_spawns_with_an_ice_ball_a_quarter_of_the_time_and_no_armor() {
    let kind = magnetite_data::entities::by_name("frostbite").unwrap();
    let mut armed = 0;
    for seed in 0..400 {
        let mut f: Entity<()> =
            spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(seed)).unwrap());
        f.finalize_equipment(3);
        if f.holds_ice_ball() {
            armed += 1;
        }
        for slot in [HEAD, CHEST, LEGS, FEET] {
            assert!(f.equipment(slot).is_empty(), "armor on seed {seed}");
        }
    }
    assert!((60..140).contains(&armed), "{armed} of four hundred armed");
}

#[test]
fn frostbite_numbers_follow_the_difficulty() {
    assert_eq!(ranged_intervals(0), (20, 40));
    assert_eq!(ranged_intervals(1), (60, 60));
    assert_eq!(ranged_intervals(2), (20, 40));
    assert_eq!(ranged_intervals(3), (15, 30));
    assert_eq!(shot_uncertainty(3), 2.0);
    assert_eq!(shot_uncertainty(1), 10.0);
    let Some(Effect::MobEffect(a)) = melee_freeze(1, 99) else {
        panic!("no freezing");
    };
    assert_eq!(a.target, 99);
    assert_eq!(a.source, Some(1));
    assert_eq!(a.spec.duration, FREEZING_ON_MELEE);
    assert_eq!(
        magnetite_data::registries::MOB_EFFECT.name(a.spec.effect as u32),
        Some("minecraft:freezing")
    );
    let f = frostbite(false);
    let m = f.mob().unwrap();
    assert_eq!(m.species, Species::Melee);
    assert!(f.burns_in_daylight());
    assert!((m.max_health - 24.0).abs() < 1e-6);
}
