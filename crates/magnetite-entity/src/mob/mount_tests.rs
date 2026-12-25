// Untamed horses under a rider.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;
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
