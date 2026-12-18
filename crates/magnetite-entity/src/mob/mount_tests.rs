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
