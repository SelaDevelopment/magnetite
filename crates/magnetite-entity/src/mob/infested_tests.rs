// What effects do to hurt mobs, creepers and traders.

use super::*;
use crate::entity::DamageSource;
use crate::entity_events::{EffectCause, cause};
use crate::ext::Ext;
use crate::math::Rng;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use crate::potion::EffectSpec;

type Mob = Entity<std::convert::Infallible>;

fn mob(kind: &str, effect: &str) -> Mob {
    let kind = magnetite_data::entities::by_name(kind).unwrap();
    let mut e = new_mob(3, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(9)).unwrap();
    if let Some(spec) = EffectSpec::named(effect, 1, 600) {
        assert!(e.add_mob_effect_by(spec, EffectCause::of("COMMAND")));
    }
    e
}

fn born(fx: &[Effect], kind: &str) -> usize {
    fx.iter()
        .filter(|f| matches!(f, Effect::Spawn(e) if e.kind.name == kind))
        .count()
}

#[test]
fn hurt_infested_mobs_let_silverfish_out() {
    let hits = |effect: &str| {
        let (mut fx, mut bursts) = (Vec::new(), 0);
        for _ in 0..600 {
            let mut e = mob("cow", effect);
            e.rng = entity_rng();
            let before = born(&fx, "minecraft:silverfish");
            e.hurt(&DamageSource::plain("minecraft:generic"), 1.0, 5, &mut fx);
            let more = born(&fx, "minecraft:silverfish") - before;
            assert!(more <= 2);
            bursts += usize::from(more > 0);
        }
        (bursts, fx)
    };
    let (bursts, fx) = hits("infested");
    assert!((30..=95).contains(&bursts), "{bursts} bursts");
    for f in &fx {
        if let Effect::Spawn(e) = f {
            assert_eq!(e.birth.reason, SpawnReason::PotionEffect);
            assert!(e.pos.y > 0.5 && e.vel.length() > 0.1);
        }
    }
    assert_eq!(hits("speed").0, 0);
}

#[test]
fn a_creeper_leaves_its_effects_in_a_cloud() {
    for (effect, clouds) in [("speed", 1), ("none", 0)] {
        let mut e = mob("creeper", effect);
        let mut fx = Vec::new();
        e.creeper_explode(&mut fx);
        assert_eq!(born(&fx, "minecraft:area_effect_cloud"), clouds);
        for f in &fx {
            let Effect::Spawn(c) = f else { continue };
            assert_eq!(c.birth.reason, SpawnReason::Explosion);
            let Some(Ext::Cloud(d)) = c.ext() else {
                panic!("no cloud")
            };
            assert_eq!((d.radius, d.duration, d.effects.len()), (2.5, 300, 1));
        }
    }
}

#[test]
fn a_villager_heals_when_a_trade_lifts_its_level() {
    let mut e = mob("villager", "none");
    let m = e.mob_mut().unwrap();
    m.x.trading = Some(Box::new(crate::mob::villager::Trading {
        profession: "farmer".into(),
        level: 1,
        ..Default::default()
    }));
    let world = TestWorld::default();
    assert_eq!(crate::entity::Level::tick(&world), 0);
    fake::listen();
    e.use_offer(0);
    e.reward_trade(5, 1);
    assert!(!e.has_mob_effect("regeneration"));
    e.use_offer(0);
    e.reward_trade(5, 1);
    assert!(e.has_mob_effect("regeneration"));
    let told = fake::fired().into_iter().any(|(id, p)| {
        id == ids::POTION_EFFECT && String::from_utf8_lossy(&p).contains(cause::VILLAGER_TRADE)
    });
    assert!(told);
}
