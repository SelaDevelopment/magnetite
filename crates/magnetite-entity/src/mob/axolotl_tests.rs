// Axolotls that play dead.

use crate::entity::{DamageSource, Entity};
use crate::math::Vec3;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live, near};
use magnetite_data::entity_data::axolotl::DATA_PLAYING_DEAD;
use magnetite_protocol::types::MetaValue;

const DEEP: Vec3 = Vec3::new(0.5, 8.0, 0.5);
const FOE: i32 = 50;

fn shown(e: &Entity<()>) -> bool {
    e.meta.get(DATA_PLAYING_DEAD.index) == Some(&MetaValue::Boolean(true))
}

// How many of many axolotls play dead after a hit.
fn plays(w: &Meadow, at: Vec3, src: DamageSource) -> usize {
    let mut count = 0;
    for seed in 0..60 {
        let mut e = animal("axolotl", at, seed);
        live(&mut e, w, 1);
        e.hurt(&src, 4.0, 40, &mut Vec::new());
        count += usize::from(e.m().x.play_dead > 0);
    }
    count
}

#[test]
fn it_plays_dead_after_hits_in_water_only() {
    let hit = DamageSource::mob_attack(FOE, DEEP);
    let wet = plays(&Meadow::sea(), DEEP, hit);
    assert!((8..=32).contains(&wet), "a third does, {wet} of 60");
    assert_eq!(plays(&Meadow::default(), HOME, hit), 0);
    let nobody = DamageSource::plain("minecraft:generic");
    assert_eq!(plays(&Meadow::sea(), DEEP, nobody), 0);
}

#[test]
fn it_lies_still_and_heals() {
    let w = Meadow::sea().with(vec![near(FOE, "drowned", DEEP + Vec3::new(3.0, 0.0, 0.0))]);
    let mut e = animal("axolotl", DEEP, 4);
    live(&mut e, &w, 1);
    e.m().x.target = Some(FOE);
    e.m().x.play_dead = 200;
    live(&mut e, &w, 1);
    assert!(shown(&e) && e.has_mob_effect("regeneration"));
    assert_eq!(e.m().x.target, None, "the fight ends");
    live(&mut e, &w, 60);
    assert_eq!(e.m().x.target, None, "it starts none");
    assert!(e.m().nav.is_done());
    live(&mut e, &w, 150);
    assert!(!shown(&e));
}
