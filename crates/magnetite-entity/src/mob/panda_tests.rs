// Unit tests of resting, sneezing and rolling pandas.

use super::*;
use crate::entity::DamageSource;
use crate::mob::meadow_tests::{
    HOME, ME, Meadow, animal, herd_ops, live, near, set, sounds, until,
};
use magnetite_data::entity_data::ageable_mob;

const OTHER: i32 = 30;
const LAZY: i8 = 1;
const WORRIED: i8 = 2;
const BROWN: i8 = 4;

fn with_genes(main: i8, hidden: i8, seed: u64) -> Entity<()> {
    let mut e = animal("panda", HOME, seed);
    set(&mut e, panda::MAIN_GENE_ID.index, MetaValue::Byte(main));
    set(&mut e, panda::HIDDEN_GENE_ID.index, MetaValue::Byte(hidden));
    e
}

fn flag(e: &Entity<()>, flag: i8) -> bool {
    e.panda_flags() & flag != 0
}

#[test]
fn only_lazy_pandas_lie_on_their_back() {
    let w = Meadow::default();
    for (gene, rests) in [(LAZY, true), (BROWN, false)] {
        let mut fx = Vec::new();
        let mut e = with_genes(gene, gene, 4);
        let lay = until(&mut e, &w, 6000, &mut fx, |e, _| flag(e, PANDA_LIES));
        assert_eq!(lay.is_some(), rests);
        if rests {
            // It stays where it lies.
            let at = e.pos;
            live(&mut e, &w, 40);
            assert!(e.pos.distance_sqr(at) < 0.01);
            assert!(until(&mut e, &w, 60_000, &mut fx, |e, _| !flag(e, PANDA_LIES)).is_some());
        }
    }
}

#[test]
fn a_weak_cub_sneezes_and_scares_grown_pandas() {
    let mut cub = near(OTHER + 1, "panda", Vec3::new(3.5, 0.0, 0.5));
    cub.adult = false;
    let w = Meadow::default().with(vec![
        near(OTHER, "panda", Vec3::new(4.5, 0.0, 0.5)),
        cub,
        near(OTHER + 2, "cow", Vec3::new(2.5, 0.0, 0.5)),
    ]);
    let mut e = with_genes(WEAK, WEAK, 2);
    e.apply_age(-24_000);
    let mut fx = Vec::new();
    let began = until(&mut e, &w, 20_000, &mut fx, |e, _| flag(e, SNEEZES));
    assert!(began.is_some());
    let out = live(&mut e, &w, 21);
    assert!(!flag(&e, SNEEZES));
    assert_eq!(sounds(&out, "minecraft:entity.panda.sneeze"), 1);
    assert_eq!(herd_ops(&out), [HerdOp::Startle(OTHER)]);
}

#[test]
fn a_scared_panda_jumps() {
    let w = Meadow::default();
    let mut e = with_genes(BROWN, BROWN, 3);
    live(&mut e, &w, 2);
    e.panda_startle();
    assert!(e.m().jump_requested);
    e.apply_age(-100);
    e.m().jump_requested = false;
    e.panda_startle();
    assert!(!e.m().jump_requested, "cubs stay calm");
}

#[test]
fn a_playful_panda_rolls_over_the_ground() {
    let w = Meadow::default();
    let mut e = with_genes(PLAYFUL, PLAYFUL, 6);
    let mut fx = Vec::new();
    let began = until(&mut e, &w, 4000, &mut fx, |e, _| flag(e, PANDA_ROLLS));
    assert!(began.is_some());
    let from = e.pos;
    let ticks = until(&mut e, &w, 60, &mut fx, |e, _| !flag(e, PANDA_ROLLS));
    assert!(ticks.is_some_and(|t| (31..=33).contains(&t)), "{ticks:?}");
    assert!(e.pos.distance_sqr(from) > 1.0);
}

#[test]
fn a_worried_panda_hides_from_a_storm() {
    let mut w = Meadow {
        storm: true,
        ..Meadow::default()
    };
    let mut e = with_genes(WORRIED, WORRIED, 5);
    live(&mut e, &w, 2);
    assert!(e.panda_sits());
    w.storm = false;
    live(&mut e, &w, 2);
    assert!(!e.panda_sits());
    let mut calm = with_genes(BROWN, BROWN, 5);
    w.storm = true;
    live(&mut calm, &w, 2);
    assert!(!calm.panda_sits());
}

#[test]
fn pandas_only_panic_when_the_world_hurts_them() {
    let w = Meadow::default();
    for (cause, runs) in [("minecraft:mob_attack", false), ("minecraft:cactus", true)] {
        let mut e = with_genes(BROWN, BROWN, 8);
        live(&mut e, &w, 2);
        let mut src = DamageSource::named(cause);
        src.attacker = (!runs).then_some(OTHER);
        e.hurt(&src, 1.0, w.now.get(), &mut Vec::new());
        live(&mut e, &w, 4);
        assert_eq!(e.m().goals.panicking(), runs, "{cause}");
    }
}

#[test]
fn the_panda_under_test_is_alone_in_its_sneeze() {
    // It never scares itself.
    let w = Meadow::default().with(vec![near(ME, "panda", HOME)]);
    let mut e = with_genes(WEAK, WEAK, 2);
    set(
        &mut e,
        ageable_mob::DATA_BABY_ID.index,
        MetaValue::Boolean(true),
    );
    e.panda_flag(SNEEZES, true);
    let out = live(&mut e, &w, 22);
    assert!(herd_ops(&out).is_empty());
}
