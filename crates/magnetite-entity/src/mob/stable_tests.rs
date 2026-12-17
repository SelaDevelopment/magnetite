// Horses that graze, heal and rear.

use super::*;
use crate::entity::DamageSource;
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use magnetite_data::blocks;

type Mob = Entity<std::convert::Infallible>;

fn mob(kind: &str) -> Mob {
    let kind = magnetite_data::entities::by_name(kind).unwrap();
    new_mob(4, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(21)).unwrap()
}

fn meadow() -> TestWorld {
    let mut world = TestWorld::default();
    let grass = blocks::default_state("grass_block").unwrap();
    world.blocks.insert([0, -1, 0], grass);
    world
}

#[test]
fn horses_graze_on_grass_and_llamas_do_not() {
    for (kind, world, grazes) in [
        ("horse", meadow(), true),
        ("camel", meadow(), true),
        ("llama", meadow(), false),
        ("horse", TestWorld::default(), false),
    ] {
        let mut e = mob(kind);
        let (mut seen, mut longest, mut run) = (false, 0, 0);
        for _ in 0..4000 {
            e.tick_stable(&world);
            run = if e.grazing() { run + 1 } else { 0 };
            longest = longest.max(run);
            seen |= e.grazing();
            assert!(!e.grazing() || e.immobile());
        }
        assert_eq!(seen, grazes, "{kind}");
        assert!(longest <= MEAL);
    }
    let mut e = mob("horse");
    e.passengers.push(9);
    for _ in 0..4000 {
        e.tick_stable(&meadow());
        assert!(!e.grazing());
    }
}

#[test]
fn a_hurt_horse_heals_slowly() {
    let mut e = mob("horse");
    fake::listen();
    for _ in 0..20000 {
        e.tick_stable(&TestWorld::default());
    }
    let heals = |fired: Vec<(u16, Vec<u8>)>| {
        fired
            .into_iter()
            .filter(|(id, p)| {
                *id == ids::REGAIN_HEALTH && String::from_utf8_lossy(p).contains("REGEN")
            })
            .count()
    };
    assert_eq!(heals(fake::fired()), 0, "a healthy horse asks nobody");
    let full = e.mob().unwrap().max_health;
    e.m().health = 1.0;
    for _ in 0..120_000 {
        e.tick_stable(&TestWorld::default());
    }
    assert_eq!(e.mob().unwrap().health, full);
    assert_eq!(heals(fake::fired()), (full - 1.0).ceil() as usize);
}

#[test]
fn horses_rear_when_hurt_or_bored() {
    let mut rears = 0;
    for seed in 0..60 {
        let mut e = mob("horse");
        e.rng = Rng::new(seed);
        let mut fx = Vec::new();
        e.hurt(&DamageSource::plain("minecraft:generic"), 1.0, 5, &mut fx);
        rears += usize::from(e.horse_flags() & FLAG_STANDING != 0);
    }
    assert!((8..=35).contains(&rears), "{rears} of 60");
    let mut e = mob("horse");
    let mut goal = RandomStand::default();
    let rest = e.ambient_interval();
    let first = (0..200_000).find(|_| goal.can_use(&mut e)).unwrap();
    assert!(first >= rest);
    let mut fx = Vec::new();
    RandomStand::start(&mut e, &TestWorld::default(), &mut fx);
    assert!(e.immobile() && !fx.is_empty());
    e.ready_for_rider();
    assert!(!e.immobile());
}
