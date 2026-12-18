// Unit tests of goats that ram and leap.

use super::*;
use crate::entity::DamageSource;
use crate::mob::leap::{CROUCH, LEAP_TRIES};
use crate::mob::meadow_tests::{
    HOME, ME, Meadow, animal, events, herd_ops, live, near, set, sounds, until,
};
use crate::size::pose;

const SHEEP: i32 = 30;

fn ready(seed: u64) -> Entity<()> {
    let mut e = animal("goat", HOME, seed);
    e.m().goals.ready_goat();
    e
}

fn rams(fx: &[Effect]) -> Vec<HerdOp> {
    let mut ops = herd_ops(fx);
    ops.retain(|op| matches!(op, HerdOp::Ram { .. }));
    ops
}

#[test]
fn a_goat_lowers_its_head_and_rams() {
    let mut w = Meadow::default().with(vec![near(SHEEP, "sheep", Vec3::new(9.5, 0.0, 0.5))]);
    // Other ways to the sheep are blocked.
    w.put([9, 0, 1], "stone");
    w.put([9, 0, -1], "stone");
    w.put([10, 0, 0], "stone");
    let mut e = ready(3);
    let mut fx = Vec::new();
    let hit = until(&mut e, &w, 400, &mut fx, |_, fx| !rams(fx).is_empty());
    assert!(hit.is_some());
    assert_eq!(events(&fx, 58), 1);
    assert_eq!(sounds(&fx, "minecraft:entity.goat.prepare_ram"), 1);
    assert_eq!(sounds(&fx, "minecraft:entity.goat.ram_impact"), 1);
    let HerdOp::Ram {
        goat,
        victim,
        damage,
        power,
        yaw,
    } = rams(&fx)[0]
    else {
        panic!("no ram");
    };
    assert_eq!((goat, victim, damage), (ME, SHEEP, 2.0));
    assert!((0.5..=7.5).contains(&power), "{power}");
    // East is a yaw of minus ninety degrees.
    assert!((yaw + 90.0).abs() < 10.0, "{yaw}");

    // It rests before the next one.
    fx.clear();
    assert!(until(&mut e, &w, 500, &mut fx, |_, fx| !rams(fx).is_empty()).is_none());
}

#[test]
fn a_goat_leaves_other_goats_and_close_mobs_alone() {
    for crowd in [
        near(SHEEP, "goat", Vec3::new(9.5, 0.0, 0.5)),
        near(SHEEP, "item", Vec3::new(9.5, 0.0, 0.5)),
    ] {
        let w = Meadow::default().with(vec![crowd]);
        let mut e = ready(3);
        let mut fx = live(&mut e, &w, 300);
        fx.retain(|f| matches!(f, Effect::Game(_)));
        assert!(rams(&fx).is_empty());
    }
}

#[test]
fn a_plugin_sends_a_goat_at_once() {
    let w = Meadow::default().with(vec![near(SHEEP, "sheep", Vec3::new(5.5, 0.0, 0.5))]);
    let mut e = animal("goat", HOME, 3);
    assert!(e.mob_mut().expect("a mob").ram(SHEEP));
    let mut fx = Vec::new();
    let hit = until(&mut e, &w, 60, &mut fx, |_, fx| !rams(fx).is_empty());
    assert!(hit.is_some_and(|t| t < 40), "{hit:?}");
    assert_eq!(events(&fx, 58), 0, "no run up");
}

#[test]
fn a_horn_breaks_on_stone() {
    let mut w = Meadow::default().with(vec![near(SHEEP, "sheep", Vec3::new(7.5, 0.0, 0.5))]);
    for z in -1..=1 {
        for y in 0..2 {
            w.put([5, y, z], "stone");
        }
    }
    let mut e = animal("goat", HOME, 3);
    let mut r = Ram::default();
    r.rush(&mut e, &w, Vec3::new(7.5, 0.0, 0.5));
    let mut fx = Vec::new();
    e.pos = Vec3::new(4.2, 0.0, 0.5);
    e.vel = Vec3::new(0.4, 0.0, 0.0);
    r.charge(&mut e, &w, &mut fx);
    assert!(r.end.is_none());
    assert_eq!(sounds(&fx, "minecraft:entity.goat.horn_break"), 1);
    let horns = fx.iter().filter_map(|f| match f {
        Effect::Spawn(s) => s.item(),
        _ => None,
    });
    let horn = magnetite_data::registries::ITEM.id("goat_horn");
    let items: Vec<_> = horns.map(|i| Some(i.stack.item as u32)).collect();
    assert_eq!(items, [horn]);
    let left = [
        goat::DATA_HAS_LEFT_HORN.index,
        goat::DATA_HAS_RIGHT_HORN.index,
    ]
    .map(|at| e.meta.get(at) == Some(&MetaValue::Boolean(false)));
    assert_eq!(left.iter().filter(|l| **l).count(), 1);
    assert!(e.drop_horn(&mut fx));
    assert!(!e.drop_horn(&mut fx), "both are gone");
}

#[test]
fn every_goat_keeps_its_tune() {
    let mut e = animal("goat", HOME, 3);
    let mut seen = Vec::new();
    for id in 0..40u128 {
        e.uuid = uuid::Uuid::from_u128((id << 70) | (id * 7919));
        let horn = e.horn();
        assert_eq!(format!("{horn:?}"), format!("{:?}", e.horn()));
        seen.push(format!("{horn:?}"));
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 4);
    let at = goat::DATA_IS_SCREAMING_GOAT.index;
    set(&mut e, at, MetaValue::Boolean(true));
    assert!(!seen.contains(&format!("{:?}", e.horn())));
}

#[test]
fn the_first_draw_follows_the_known_generator() {
    // The first numbers of the seeds 42 and 0 are known.
    assert_eq!(first_draw(42, 10), 0);
    assert_eq!(first_draw(0, 10), 0);
    assert_eq!(first_draw(42, 4), 2);
}

#[test]
fn kids_hit_softer() {
    let mut e = animal("goat", HOME, 3);
    e.apply_age(-100);
    assert_eq!(e.m().x.attack, 1.0);
    e.apply_age(0);
    assert_eq!(e.m().x.attack, 2.0);
}

#[test]
fn a_goat_leaps_onto_a_rock() {
    let mut w = Meadow::default();
    for x in -1..=1 {
        for z in 3..=5 {
            for y in 0..3 {
                w.put([x, y, z], "stone");
            }
        }
    }
    let up = (0..8).any(|seed| {
        let mut e = animal("goat", HOME, seed);
        let mut goal = Leap::goat();
        goal.start(&mut e);
        let mut fx = Vec::new();
        for _ in 0..LEAP_TRIES {
            goal.tick(&mut e, &w, &mut fx);
        }
        let Some((speed, to)) = goal.jump else {
            return false;
        };
        assert!(to.y > 2.0, "{to:?}");
        assert!(speed.y > 0.0);
        e.age += CROUCH;
        goal.tick(&mut e, &w, &mut fx);
        assert_eq!(e.pose(), pose::LONG_JUMPING);
        assert_eq!(sounds(&fx, "minecraft:entity.goat.long_jump"), 1);
        e.on_ground = false;
        for _ in 0..60 {
            e.travel(&w, Vec3::ZERO, 0, &mut fx);
            if e.on_ground {
                break;
            }
        }
        goal.stop(&mut e, &mut fx);
        assert_eq!(e.pose(), pose::STANDING);
        e.pos.y > 2.5
    });
    assert!(up);
}

#[test]
fn goats_shrug_off_a_fall() {
    let w = Meadow::default();
    let lost = |name: &str| {
        let mut e = animal(name, Vec3::new(0.5, 11.0, 0.5), 3);
        e.on_ground = false;
        let full = e.m().health;
        live(&mut e, &w, 80);
        full - e.m().health
    };
    assert_eq!(lost("goat"), 0.0);
    assert!(lost("cow") > 0.0);
    let src = DamageSource::named("minecraft:fall");
    assert!(animal("goat", HOME, 1).hurt(&src, 1.0, 5, &mut Vec::new()));
}
