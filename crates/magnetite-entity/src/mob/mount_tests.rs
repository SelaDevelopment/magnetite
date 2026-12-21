// Untamed horses under a rider.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;
use crate::ride::VehicleOp;
use std::convert::Infallible;

fn ridden(kind: &str, seed: u64) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(kind).expect("a type");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(seed)).expect("a mob"));
    e.on_ground = true;
    e.m().x.persistent = true;
    e.passengers = vec![9];
    e.player_rider = true;
    e
}

#[test]
fn untamed_horses_throw_their_rider_off_after_a_while() {
    let w = TestWorld::default();
    for kind in [
        "minecraft:horse",
        "minecraft:llama",
        "minecraft:skeleton_horse",
    ] {
        let mut all = 0;
        for seed in 0..60 {
            let mut e = ridden(kind, seed * 7919 + 3);
            let mut fx = Vec::new();
            let thrown = (1..2000).find(|_| {
                fx.clear();
                e.tick_mob(&w, &mut fx);
                let off =
                    |f: &Effect| matches!(f, Effect::Vehicle(VehicleOp::Eject { vehicle: 7 }));
                fx.iter().any(off)
            });
            all += thrown.expect("it throws the rider off");
            assert_eq!(e.horse_temper(), 5);
        }
        let mean = all / 60;
        assert!((35..=80).contains(&mean), "{kind} needs {mean} ticks");
    }
}

#[test]
fn tamed_horses_and_horses_led_by_a_mob_stay_calm() {
    let w = TestWorld::default();
    let wild = |e: &Entity<Infallible>| {
        let goals = e.mob().expect("a mob").goal_infos();
        goals
            .iter()
            .any(|g| g.running && g.key == "horse_run_around_like_crazy")
    };
    let runs = |e: &mut Entity<Infallible>| {
        (0..100).any(|_| {
            e.tick_mob(&w, &mut Vec::new());
            wild(e)
        })
    };
    assert!(runs(&mut ridden("minecraft:horse", 5)));
    let mut tame = ridden("minecraft:horse", 5);
    tame.set_horse_flag(FLAG_TAME, true);
    assert!(!runs(&mut tame));
    let mut led = ridden("minecraft:horse", 5);
    led.m().x.led = true;
    assert!(!runs(&mut led));
}

#[test]
fn boosts_run_out_and_are_saved() {
    use magnetite_data::entity_data::pig::DATA_BOOST_TIME;
    let shown = |e: &Entity<Infallible>| match e.meta.get(DATA_BOOST_TIME.index) {
        Some(MetaValue::Int(n)) => *n,
        _ => -1,
    };
    let mut e = ridden("minecraft:pig", 3);
    assert!(e.steer_boost() && !e.steer_boost());
    let total = e.m().x.boost.expect("a boost").1;
    assert!((140..=700).contains(&total), "{total}");
    e.mark_driven(1);
    e.tick_boost(1);
    let tag = crate::nbt::entity_to_nbt(&e).expect("saved");
    let back = crate::nbt::entity_from_nbt("minecraft:pig", e.pos, &tag, 2).expect("loaded");
    assert_eq!(back.mob().expect("a mob").x.boost, Some((1, total)));
    assert_eq!(shown(&back), total);
    for tick in 2..=total as u64 + 2 {
        e.mark_driven(tick);
        e.tick_boost(tick);
    }
    assert_eq!((e.m().x.boost, shown(&e)), (None, 0));
}

#[test]
fn camel_husks_never_fall_in_love() {
    for (kind, loves) in [("minecraft:camel", true), ("minecraft:camel_husk", false)] {
        assert_eq!(ridden(kind, 3).can_fall_in_love(), loves, "{kind}");
    }
}
