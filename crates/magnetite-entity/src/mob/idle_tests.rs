// Unit tests of what mobs with a brain do when nothing else is on.

use super::*;
use crate::mob::goals::GoalSelector;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live, near, until};
use crate::plugin_hooks::{fake, ids};
use magnetite_data::entity_data::camel;
use magnetite_protocol::types::MetaValue;

const PLAYER: i32 = 40;

fn with_player(x: f64) -> Meadow {
    let mut w = Meadow::default().with(vec![near(PLAYER, "player", Vec3::new(x, 0.0, 0.5))]);
    w.player_at = Some(x * x);
    w
}

fn sized(seed: u64) -> u64 {
    seed * 104_729_000_003
}

#[test]
fn brain_mobs_keep_walking_without_a_player_near() {
    for kind in ["goat", "armadillo", "hoglin", "zoglin", "piglin", "camel"] {
        let w = Meadow::default();
        let mut e = animal(kind, HOME, sized(3));
        e.m().x.persistent = true;
        let mut walked = 0.0;
        for _ in 0..1200 {
            let at = e.pos;
            live(&mut e, &w, 1);
            walked += (e.pos - at).length();
        }
        assert!(walked > 4.0, "a {kind} walked {walked}");
    }
}

#[test]
fn a_goat_looks_at_a_player_for_a_while() {
    let w = with_player(4.5);
    let mut e = animal("goat", HOME, sized(3));
    let mut fx = Vec::new();
    let looks = until(&mut e, &w, 400, &mut fx, |e, _| {
        e.mob()
            .is_some_and(|m| m.look.interest == Some(Interest::Who(PLAYER)))
    });
    assert!(looks.is_some_and(|t| t >= 20), "{looks:?}");
    let ends = until(&mut e, &w, 120, &mut fx, |e, _| {
        e.mob().is_some_and(|m| m.look.interest.is_none())
    });
    assert!(ends.is_some_and(|t| (40..=95).contains(&t)), "{ends:?}");
}

#[test]
fn piglins_walk_up_to_each_other() {
    let w = Meadow::default().with(vec![near(9, "piglin", Vec3::new(6.5, 0.0, 0.5))]);
    let mut e = animal("piglin", HOME, sized(3));
    let next = e.pastime(&w, Meet(PIGLIN), &mut [0; 2]);
    let Some(Doing::Walking(to)) = next else {
        panic!("{next:?}")
    };
    assert_eq!((to.who, to.close), (Some(9), 2));
    assert_eq!(e.m().look.interest, Some(Interest::Who(9)));
    assert!(e.pastime(&w, Meet(BRUTE), &mut [0; 2]).is_none());
}

#[test]
fn a_brute_walks_home_at_most_every_four_seconds() {
    let w = Meadow::default();
    let mut e = animal("piglin_brute", HOME, sized(3));
    live(&mut e, &w, 20);
    assert_eq!(e.feud().expect("feuds").home, Some((e.dim, [0, 0, 0])));
    let mut times = [0; 2];
    e.pos = Vec3::new(30.5, 0.0, 0.5);
    assert!(e.pastime(&w, NearHome, &mut times).is_none());
    let home = e.pastime(&w, GoHome, &mut times);
    assert!(
        matches!(home, Some(Doing::Walking(w)) if w.to == HOME),
        "{home:?}"
    );
    let again = e.pastime(&w, GoHome, &mut times);
    assert!(matches!(again, Some(Doing::Nothing)), "{again:?}");
    e.pos = Vec3::new(130.5, 0.0, 0.5);
    assert!(e.pastime(&w, GoHome, &mut times).is_none());
}

fn sitting_camel() -> Entity<()> {
    let mut e = animal("camel", HOME, sized(3));
    e.on_ground = true;
    e.meta
        .set(camel::LAST_POSE_CHANGE_TICK.index, MetaValue::Long(-1));
    e
}

#[test]
fn a_camel_that_wants_to_walk_stands_up_first() {
    let w = Meadow::default();
    w.now.set(5000);
    let mut e = sitting_camel();
    live(&mut e, &w, 2);
    assert!(e.camel_sitting());
    let at = e.pos;
    e.m().goals = GoalSelector::default();
    nav::move_to(&mut e, &w, Vec3::new(8.5, 0.0, 0.5), 2.0);
    live(&mut e, &w, 3);
    assert!(!e.camel_sitting());
    assert!(e.pos.distance_sqr(at) < 0.01, "it stays while it gets up");
    live(&mut e, &w, 80);
    assert!(e.pos.x > 2.0, "{:?}", e.pos);
}

#[test]
fn camels_sit_down_and_stand_up() {
    let w = Meadow::default();
    w.now.set(5000);
    let mut e = animal("camel", HOME, sized(5));
    let mut changes = 0;
    let mut sat = e.camel_sitting();
    for _ in 0..12_000 {
        live(&mut e, &w, 1);
        if e.camel_sitting() != sat {
            sat = !sat;
            changes += 1;
        }
    }
    assert!(changes >= 3, "{changes}");
}

// A world with a goat in love some blocks away.
fn with_mate(id: i32, x: f64) -> Meadow {
    let mut mate = near(id, "goat", Vec3::new(x, 0.0, 0.5));
    mate.love = true;
    Meadow::default().with(vec![mate])
}

fn lover(seed: u64) -> Entity<()> {
    let mut e = animal("goat", HOME, sized(seed));
    e.m().x.love = 600;
    e
}

#[test]
fn two_in_love_walk_close_and_have_a_baby_after_a_while() {
    let mut times = Vec::new();
    for seed in 1..=8 {
        let w = with_mate(9, 6.5);
        let mut e = lover(seed);
        let mut fx = Vec::new();
        let born = until(&mut e, &w, 200, &mut fx, |_, fx| {
            fx.iter().any(|f| matches!(f, Effect::Breed { b: 9, .. }))
        });
        times.push(born.expect("a baby"));
        let gap = steps(&e, Vec3::new(6.5, 0.0, 0.5));
        assert!((1..=2).contains(&gap), "{gap} blocks apart");
    }
    assert!(times.iter().all(|t| (60..=114).contains(t)), "{times:?}");
    assert!(times.iter().any(|t| *t != times[0]), "{times:?}");
}

#[test]
fn only_one_of_the_two_has_the_baby() {
    let w = with_mate(1, 2.5);
    let fx = live(&mut lover(3), &w, 300);
    assert!(!fx.iter().any(|f| matches!(f, Effect::Breed { .. })));
}

#[test]
fn a_baby_follows_a_grown_one_that_is_far_enough_away() {
    for (x, follows) in [(4.5, false), (9.5, true), (20.5, false)] {
        let w = Meadow::default().with(vec![near(9, "goat", Vec3::new(x, 0.0, 0.5))]);
        let mut e = animal("goat", HOME, sized(3));
        e.apply_age(-24_000);
        let mut goal = IdleGoal::follow(1.25);
        assert_eq!(goal.can_use(&mut e, &w), follows, "{x}");
    }
}

#[test]
fn the_paths_of_a_brain_name_only_a_place() {
    let to = Vec3::new(7.5, 0.0, 0.5);
    for (kind, named) in [("cow", 9), ("goat", -1), ("hoglin", -1)] {
        fake::listen();
        fake::fired();
        let w = Meadow::default();
        nav::head_for(&mut animal(kind, HOME, sized(3)), &w, to, Some(9), 1.0);
        let all = fake::fired();
        let asked = all.iter().find(|(id, _)| *id == ids::PATHFIND);
        let payload = &asked.expect("a path event").1;
        let target = &payload[payload.len() - 4..];
        assert_eq!(target, i32::to_le_bytes(named), "{kind}");
    }
}
