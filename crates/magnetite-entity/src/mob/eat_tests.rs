use crate::entity::{Effect, Entity, GameOp, spawned};
use crate::entity_events::{EffectCause, cause};
use crate::gameevent::GameEvent;
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::potion::EffectSpec;
use magnetite_data::registries::ITEM;
use magnetite_protocol::types::{ConsumeEffect, HolderIdSet, ItemStack};

fn fox() -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:fox").unwrap();
    spawned(new_mob(1, kind, Vec3::ZERO, Rng::new(5)).unwrap())
}

fn eat(e: &mut Entity<()>, name: &str, count: i32) -> (ItemStack, Vec<Effect>) {
    let mut fx = Vec::new();
    let food = ItemStack::new(ITEM.id(name).unwrap() as i32, count);
    (e.eat_one(food, &mut fx), fx)
}

#[test]
fn food_does_to_a_mob_what_it_does_to_a_player() {
    let mut e = fox();
    let (left, fx) = eat(&mut e, "golden_apple", 2);
    assert_eq!(left.count, 1);
    assert!(e.has_mob_effect("regeneration") && e.has_mob_effect("absorption"));
    let sounds = fx.iter().filter(|f| matches!(f, Effect::Sound { .. }));
    assert_eq!(sounds.count(), 2, "a bite and the end of the meal");
    let ate = |f: &Effect| matches!(f, Effect::GameEvent(g) if g.event == GameEvent::Eat);
    assert!(fx.iter().any(ate));
}

#[test]
fn chorus_fruit_sends_a_mob_away() {
    let (left, fx) = eat(&mut fox(), "chorus_fruit", 1);
    assert!(left.is_empty());
    let away = |f: &Effect| matches!(f, Effect::Game(GameOp::Stray { id: 1, diameter, directed: true }) if *diameter == 16.0);
    assert_eq!(fx.iter().filter(|f| away(f)).count(), 1);
}

#[test]
fn food_takes_only_the_effects_it_names() {
    let mut e = fox();
    let why = EffectCause::of(cause::FOOD);
    let [poison, speed] = ["poison", "speed"].map(|n| EffectSpec::named(n, 0, 200).unwrap());
    let cure = ConsumeEffect::RemoveEffects(HolderIdSet::Ids(vec![poison.effect]));
    e.add_mob_effect_by(poison, why);
    e.add_mob_effect_by(speed, why);
    e.take_in(&cure, why, &mut Vec::new());
    assert!(!e.has_mob_effect("poison") && e.has_mob_effect("speed"));
    e.take_in(&ConsumeEffect::ClearAllEffects, why, &mut Vec::new());
    assert!(!e.has_mob_effect("speed"));
}
