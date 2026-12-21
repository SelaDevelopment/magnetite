// Unit tests of the hunt and the croaks and the leaps of frogs.

use super::*;
use crate::mob::leap::{CROUCH, LEAP_TRIES, Leap};
use crate::mob::meadow_tests::{HOME, Meadow, animal, live, near, sounds, until};

const SLIME: i32 = 9;

fn frog(seed: u64) -> Entity<()> {
    animal("frog", HOME, seed * 104_729_000_003)
}

fn slime(x: f64) -> Meadow {
    let mut w = Meadow::default().with(vec![near(SLIME, "slime", Vec3::new(x, 0.0, 0.5))]);
    w.player_at = Some(9.0);
    w
}

fn tongues(fx: &[Effect]) -> Vec<(i32, Option<f32>)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Tongue { prey, bite, .. }) => Some((*prey, *bite)),
            _ => None,
        })
        .collect()
}

fn tongue_target(e: &Entity<()>) -> Option<i32> {
    match e.meta.get(frog::DATA_TONGUE_TARGET_ID.index) {
        Some(MetaValue::OptionalUnsignedInt(to)) => *to,
        _ => None,
    }
}

#[test]
fn a_frog_eats_a_small_slime() {
    let w = slime(4.5);
    let mut e = frog(3);
    let mut fx = Vec::new();
    let caught = until(&mut e, &w, 300, &mut fx, |e, _| {
        e.pose() == pose::USING_TONGUE
    });
    assert!(caught.is_some(), "it reaches the slime");
    assert_eq!(tongue_target(&e), Some(SLIME));
    assert_eq!(tongues(&fx), [(SLIME, None)], "the slime comes closer");
    assert_eq!(sounds(&fx, "minecraft:entity.frog.tongue"), 1);
    let after = live(&mut e, &w, 8);
    assert_eq!(tongues(&after), [(SLIME, Some(10.0))]);
    assert_eq!(sounds(&after, "minecraft:entity.frog.eat"), 1);
    live(&mut e, &w, 6);
    assert_eq!(e.pose(), pose::STANDING);
    assert_eq!(tongue_target(&e), None);
}

#[test]
fn a_frog_leaves_big_slimes_alone() {
    let mut w = slime(4.5);
    w.sizes.insert(SLIME, 2);
    let mut e = frog(3);
    assert_eq!(e.frog_prey(&w), None);
    w.sizes.insert(SLIME, 1);
    assert_eq!(e.frog_prey(&w), Some(SLIME));
}

#[test]
fn prey_up_in_the_air_is_forgotten_for_a_while() {
    let up = Vec3::new(4.5, 4.0, 0.5);
    let w = Meadow::default().with(vec![near(SLIME, "slime", up)]);
    let mut e = frog(3);
    e.set_target(&w, Some(SLIME), reason::CLOSEST_ENTITY);
    assert!(!FrogGoal::tongue().can_use(&mut e, &w));
    assert_eq!(e.m().x.target, None);
    assert_eq!(e.frog_prey(&w), None);
    w.now.set(w.now.get() + LOST_TIME);
    assert_eq!(e.frog_prey(&w), Some(SLIME));
}

#[test]
fn a_frog_croaks_now_and_then() {
    let w = Meadow {
        player_at: Some(9.0),
        ..Meadow::default()
    };
    let mut e = frog(3);
    let mut fx = Vec::new();
    let croaks = |e: &Entity<()>, _: &[Effect]| e.pose() == pose::CROAKING;
    assert!(until(&mut e, &w, 6000, &mut fx, croaks).is_some());
    let at = e.pos;
    live(&mut e, &w, 50);
    assert_eq!(e.pose(), pose::CROAKING);
    assert!(e.pos.distance_sqr(at) < 0.01, "it sits still");
    let quiet = |e: &Entity<()>, _: &[Effect]| e.pose() != pose::CROAKING;
    let left = until(&mut e, &w, 20, &mut fx, quiet);
    assert!(left.is_some_and(|t| t <= 14), "{left:?}");
}

#[test]
fn a_frog_in_water_heads_for_land() {
    let mut w = Meadow::default();
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        let kind = if x < 5 { "water" } else { "stone" };
        w.put([x, -1, z], kind);
    }
    let mut e = frog(3);
    e.pos = Vec3::new(0.5, -0.8, 0.5);
    e.in_water = true;
    let mut goal = FrogGoal::land();
    assert!(goal.can_use(&mut e, &w));
    let FrogGoal::Land { to, speed, .. } = &goal else {
        unreachable!()
    };
    assert_eq!((to.x, to.y, *speed), (5.5, 0.0, 1.5));
    assert!(!goal.can_use(&mut e, &w), "it looks again later");
    w.now.set(w.now.get() + LAND_PAUSE);
    assert!(goal.can_use(&mut e, &w));
}

#[test]
fn a_frog_leaps_to_lily_pads() {
    let mut w = Meadow::default();
    for (x, z) in (-5..=5).flat_map(|x| (-5..=5).map(move |z| (x, z))) {
        if (x, z) != (0, 0) {
            w.put([x, -1, z], "water");
        }
    }
    w.put([3, -1, 0], "big_dripleaf");
    let leaped = (1..30).find_map(|seed| {
        let mut e = frog(seed);
        let mut goal = Leap::frog();
        goal.start(&mut e);
        let mut fx = Vec::new();
        for _ in 0..LEAP_TRIES {
            goal.tick(&mut e, &w, &mut fx);
        }
        let (_, to) = goal.jump?;
        assert_eq!((to.x, to.z), (3.5, 0.5));
        e.age += CROUCH;
        goal.tick(&mut e, &w, &mut fx);
        assert_eq!(sounds(&fx, "minecraft:entity.frog.long_jump"), 1);
        Some(e.pose())
    });
    assert_eq!(leaped, Some(pose::LONG_JUMPING));
}

#[test]
fn a_busy_frog_does_not_leap() {
    let w = Meadow::default();
    let ready = |change: fn(&mut Entity<()>)| {
        let mut e = frog(3);
        change(&mut e);
        let mut goal = Leap::frog();
        goal.ready = Some(0);
        goal.can_use(&mut e, &w)
    };
    assert!(ready(|_| {}));
    assert!(!ready(|e| e.set_pregnant(true)));
    assert!(!ready(|e| e.in_water = true));
    assert!(!ready(|e| e.m().x.target = Some(SLIME)));
}
