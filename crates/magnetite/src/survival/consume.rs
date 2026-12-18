// Eating and drinking, food values, consume effects, potions, milk, stew and chorus fruit.

use super::effects::{self, ActiveEffect};
use super::food;
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_data::registries::POTION;
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::{Effect, GameOp, PLAYERS, Vec3, item_info, packet_of};
use magnetite_protocol::types::{
    ComponentValue, ConsumeEffect, HolderIdSet, ItemStack, SoundEvent,
};

/// Effects of a vanilla potion by name.
pub(crate) fn potion_effects(name: &str) -> &'static [(&'static str, i32, i32)] {
    match name {
        "night_vision" => &[("night_vision", 0, 3600)],
        "long_night_vision" => &[("night_vision", 0, 9600)],
        "invisibility" => &[("invisibility", 0, 3600)],
        "long_invisibility" => &[("invisibility", 0, 9600)],
        "leaping" => &[("jump_boost", 0, 3600)],
        "long_leaping" => &[("jump_boost", 0, 9600)],
        "strong_leaping" => &[("jump_boost", 1, 1800)],
        "fire_resistance" => &[("fire_resistance", 0, 3600)],
        "long_fire_resistance" => &[("fire_resistance", 0, 9600)],
        "swiftness" => &[("speed", 0, 3600)],
        "long_swiftness" => &[("speed", 0, 9600)],
        "strong_swiftness" => &[("speed", 1, 1800)],
        "slowness" => &[("slowness", 0, 1800)],
        "long_slowness" => &[("slowness", 0, 4800)],
        "strong_slowness" => &[("slowness", 3, 400)],
        "turtle_master" => &[("slowness", 3, 400), ("resistance", 2, 400)],
        "long_turtle_master" => &[("slowness", 3, 800), ("resistance", 2, 800)],
        "strong_turtle_master" => &[("slowness", 5, 400), ("resistance", 3, 400)],
        "water_breathing" => &[("water_breathing", 0, 3600)],
        "long_water_breathing" => &[("water_breathing", 0, 9600)],
        "healing" => &[("instant_health", 0, 1)],
        "strong_healing" => &[("instant_health", 1, 1)],
        "harming" => &[("instant_damage", 0, 1)],
        "strong_harming" => &[("instant_damage", 1, 1)],
        "poison" => &[("poison", 0, 900)],
        "long_poison" => &[("poison", 0, 1800)],
        "strong_poison" => &[("poison", 1, 432)],
        "regeneration" => &[("regeneration", 0, 900)],
        "long_regeneration" => &[("regeneration", 0, 1800)],
        "strong_regeneration" => &[("regeneration", 1, 450)],
        "strength" => &[("strength", 0, 3600)],
        "long_strength" => &[("strength", 0, 9600)],
        "strong_strength" => &[("strength", 1, 1800)],
        "weakness" => &[("weakness", 0, 1800)],
        "long_weakness" => &[("weakness", 0, 4800)],
        "luck" => &[("luck", 0, 6000)],
        "slow_falling" => &[("slow_falling", 0, 1800)],
        "long_slow_falling" => &[("slow_falling", 0, 4800)],
        "wind_charged" => &[("wind_charged", 0, 3600)],
        "weaving" => &[("weaving", 0, 3600)],
        "oozing" => &[("oozing", 0, 3600)],
        "infested" => &[("infested", 0, 3600)],
        "freezing" => &[("freezing", 0, 900)],
        "long_freezing" => &[("freezing", 0, 1800)],
        _ => &[],
    }
}

/// One effect of something eaten or of a totem.
enum Fx {
    Apply(Vec<ActiveEffect>, f32),
    Remove(Vec<i32>, Option<String>),
    ClearAll,
    Teleport(f32, bool),
    Sound(SoundEvent),
}

fn effect_of(c: &ConsumeEffect) -> Fx {
    match c {
        ConsumeEffect::ApplyEffects {
            effects,
            probability,
        } => Fx::Apply(
            effects
                .iter()
                .map(|s| ActiveEffect::of_details(s.effect, &s.details))
                .collect(),
            *probability,
        ),
        ConsumeEffect::RemoveEffects(HolderIdSet::Ids(ids)) => Fx::Remove(ids.clone(), None),
        ConsumeEffect::RemoveEffects(HolderIdSet::Tag(t)) => {
            Fx::Remove(Vec::new(), Some(t.trim_start_matches('#').to_owned()))
        }
        ConsumeEffect::ClearAllEffects => Fx::ClearAll,
        ConsumeEffect::TeleportRandomly {
            diameter,
            directional_particles,
        } => Fx::Teleport(*diameter, *directional_particles),
        ConsumeEffect::PlaySound(sound) => Fx::Sound(sound.clone()),
    }
}

fn consume_effects(item: &ItemStack) -> Vec<Fx> {
    match item_info::component(item, "consumable") {
        Some(ComponentValue::Consumable(c)) => c.effects.iter().map(effect_of).collect(),
        _ => Vec::new(),
    }
}

/// Applies one effect of a totem.
pub(crate) fn apply_consume_effect(
    e: &mut GameEntity,
    effect: &ConsumeEffect,
    why: EffectCause,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    apply(e, effect_of(effect), why, tick, fx);
}

fn apply(e: &mut GameEntity, f: Fx, why: EffectCause, tick: u64, fx: &mut Vec<Effect>) {
    match f {
        Fx::Apply(list, probability) => {
            if probability >= 1.0 || e.rng.next_float() < probability {
                for a in list {
                    effects::consume_effect(e, a, why, tick, fx);
                }
            }
        }
        Fx::Remove(ids, tag) => {
            for id in ids {
                effects::remove_by_id(e, id, why);
            }
            if let Some(t) = tag {
                let tag_ids: Vec<i32> = magnetite_data::network::tags()
                    .get("minecraft:mob_effect")
                    .and_then(|m| m.get(&t))
                    .cloned()
                    .unwrap_or_default();
                for id in tag_ids {
                    effects::remove_by_id(e, id, why);
                }
            }
        }
        Fx::ClearAll => {
            effects::clear_effects(e, why);
        }
        Fx::Sound(sound) => {
            let at = e.pos.to_array().map(|v| v.floor() + 0.5);
            let pos = Vec3::new(at[0], at[1], at[2]);
            let packet = packet_of(sound, PLAYERS, pos, 1.0, 1.0, tick as i64);
            fx.push(Effect::Sound { pos, packet });
        }
        Fx::Teleport(diameter, directed) => fx.push(Effect::Game(GameOp::Stray {
            id: e.id,
            diameter,
            directed,
        })),
    }
}

/// Applies a finished food or drink.
pub(crate) fn consume(ctx: &mut PlayerCtx<'_, '_, '_>, item: &ItemStack) {
    let tick = ctx.shared.tick;
    crate::advancements::fire(ctx.player, "minecraft:consume_item", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(item)),
        )]
    });
    if let Some(f) = item_info::food(item) {
        food::add(ctx.player, f.nutrition, f.saturation);
    }
    let milk = item_info::item_name(item.item) == "milk_bucket";
    let why = EffectCause::of(if milk { cause::MILK } else { cause::FOOD });
    for f in consume_effects(item) {
        apply(ctx.player, f, why, tick, &mut ctx.out.effects);
    }
    potion_and_stew(ctx.player, item, tick, &mut ctx.out.effects);
    if let Some(ComponentValue::VarInt(level)) =
        item_info::component(item, "ominous_bottle_amplifier")
        && let Some(mut a) = ActiveEffect::named("bad_omen", *level, 120_000)
    {
        a.visible = false;
        let food = EffectCause::of(cause::FOOD);
        effects::consume_effect(ctx.player, a, food, tick, &mut ctx.out.effects);
    }
}

fn potion_and_stew(e: &mut GameEntity, item: &ItemStack, tick: u64, fx: &mut Vec<Effect>) {
    let drink = EffectCause::of(cause::POTION_DRINK);
    if let Some(ComponentValue::PotionContents(pc)) = item_info::patched(item, "potion_contents") {
        if let Some(p) = &pc.potion {
            let name = POTION.name(p.0 as u32).unwrap_or("");
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            for &(eff, amp, dur) in potion_effects(name) {
                if let Some(a) = ActiveEffect::named(eff, amp, dur) {
                    effects::consume_effect(e, a, drink, tick, fx);
                }
            }
        }
        for s in &pc.custom_effects {
            let a = ActiveEffect::of_details(s.effect, &s.details);
            effects::consume_effect(e, a, drink, tick, fx);
        }
    }
    if let Some(ComponentValue::StewEffects(list)) =
        item_info::patched(item, "suspicious_stew_effects")
    {
        for s in list {
            let a = ActiveEffect {
                effect: s.effect,
                amplifier: 0,
                duration: s.duration,
                ambient: false,
                visible: true,
                icon: true,
                hidden: None,
            };
            effects::consume_effect(e, a, EffectCause::of(cause::FOOD), tick, fx);
        }
    }
}
