// Unit tests of hopping rabbits.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal, events, live, near, set, sounds};
use crate::mob::nav;
use magnetite_data::entity_data::rabbit;

const FOE: i32 = 30;

fn runs(e: &mut Entity<()>, w: &Meadow, speed: f64, ticks: u32) -> (Vec<Effect>, f64) {
    let to = Vec3::new(90.5, 0.0, 0.5);
    let (mut fx, mut high) = (Vec::new(), 0.0_f64);
    e.m().goals = Default::default();
    for _ in 0..ticks {
        if e.m().nav.is_done() && e.on_ground {
            assert!(nav::move_to(e, w, to, speed));
        }
        fx.extend(live(e, w, 1));
        high = high.max(e.pos.y);
    }
    (fx, high)
}

#[test]
fn a_rabbit_moves_in_hops() {
    let w = Meadow::default();
    let (mut slow, mut fast) = (animal("rabbit", HOME, 3), animal("rabbit", HOME, 3));
    let (calm, low) = runs(&mut slow, &w, STROLL, 100);
    let (scared, high) = runs(&mut fast, &w, PANIC, 100);
    assert!(slow.pos.x > 2.0 && fast.pos.x > slow.pos.x * 1.5);
    assert!(low > 0.05 && high > low, "{low} and {high}");
    // Each hop has a sound and an animation.
    let hops = |fx: &[Effect]| (sounds(fx, "minecraft:entity.rabbit.jump"), events(fx, 1));
    let (calm, scared) = (hops(&calm), hops(&scared));
    assert!(calm.0 >= 3 && calm.0.abs_diff(calm.1) <= 1, "{calm:?}");
    assert!(scared.0 > calm.0, "{scared:?}");
}

#[test]
fn a_rabbit_rests_between_hops() {
    let w = Meadow::default();
    let mut e = animal("rabbit", HOME, 3);
    runs(&mut e, &w, 1.0, 1);
    let mut still = 0;
    for _ in 0..60 {
        let at = e.pos;
        live(&mut e, &w, 1);
        still += i32::from(e.on_ground && e.pos.distance_sqr(at) < 1.0e-3);
    }
    assert!(still > 10, "{still}");
}

#[test]
fn a_rabbit_hops_up_a_block() {
    let mut w = Meadow::default();
    for z in -20..20 {
        for x in 3..60 {
            w.put([x, 0, z], "stone");
        }
    }
    let mut e = animal("rabbit", HOME, 3);
    e.m().goals = Default::default();
    assert!(nav::move_to(&mut e, &w, Vec3::new(8.5, 1.0, 0.5), 1.0));
    live(&mut e, &w, 200);
    assert!(e.pos.y >= 1.0 && e.pos.x > 3.0, "{:?}", e.pos);
}

#[test]
fn a_killer_rabbit_is_armed_and_hops_at_its_prey() {
    let w = Meadow::default().with(vec![near(FOE, "wolf", Vec3::new(3.0, 0.0, 0.5))]);
    let mut e = animal("rabbit", HOME, 3);
    live(&mut e, &w, 2);
    let at = entity::DATA_CUSTOM_NAME.index;
    let named =
        |e: &Entity<()>| matches!(e.meta.get(at), Some(MetaValue::OptionalComponent(Some(_))));
    assert!(!named(&e));
    set(&mut e, rabbit::DATA_TYPE_ID.index, MetaValue::Int(99));
    live(&mut e, &w, 1);
    assert_eq!(e.m().x.attack, 8.0);
    assert!(named(&e));
    e.m().x.target = Some(FOE);
    let fx = live(&mut e, &w, 40);
    assert!(sounds(&fx, "minecraft:entity.rabbit.jump") >= 2);
    assert!(e.pos.x > 1.0, "{:?}", e.pos);
}

#[test]
fn a_new_killer_rabbit_lists_its_goals_and_leaves_removed_ones_out() {
    let w = Meadow::default();
    let mut e = animal("rabbit", HOME, 3);
    let usual = e.list_goals().expect("a mob").len();
    e.meta.set(rabbit::DATA_TYPE_ID.index, MetaValue::Int(99));
    let fierce = |g: &&crate::mob::GoalInfo| {
        matches!(g.key, "melee_attack" | "hurt_by" | "nearest_attackable")
    };
    let goals = e.list_goals().expect("a mob");
    assert_eq!(goals.len(), usual + 4, "before its first tick");
    let gone: Vec<u32> = goals.iter().filter(fierce).map(|g| g.uid).collect();
    assert_eq!(gone.len(), 4);
    assert_eq!(e.m().remove_goals(&gone), 4);
    live(&mut e, &w, 3);
    let left = e.list_goals().expect("a mob");
    assert_eq!(left.iter().filter(fierce).count(), 0);
}
