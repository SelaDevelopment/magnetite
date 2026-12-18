// Eating and drinking, food values, consume effects, potions, milk, stew and chorus fruit.

use super::effects::{self, ActiveEffect};
use super::{food, state};
use crate::entities::LeaseView;
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_data::registries::POTION;
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::mob::teleport::{random_landing, trail};
use magnetite_entity::{
    Effect, GameOp, Level, PLAYERS, Vec3, item_info, mth, packet_of, sound_packet,
};
use magnetite_protocol::packets::play::{EntityEvent, PlayerPosition};
use magnetite_protocol::types::{
    ComponentValue, ConsumeEffect, HolderIdSet, ItemStack, PosMoveRot, SoundEvent,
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

/// Entity event of a random teleport.
const TELEPORTED: i8 = 46;
/// Level event of the particles a chorus fruit leaves.
const CHORUS_TRAIL: i32 = 2017;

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

/// Applies one effect of a totem. Teleports are skipped.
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
        // Clearing every effect has the milk cause.
        Fx::ClearAll => {
            effects::clear_effects(e, EffectCause::of(cause::MILK));
        }
        Fx::Sound(sound) => {
            let at = e.pos.to_array().map(|v| v.floor() + 0.5);
            let pos = Vec3::new(at[0], at[1], at[2]);
            let packet = packet_of(sound, PLAYERS, pos, 1.0, 1.0, tick as i64);
            fx.push(Effect::Sound { pos, packet });
        }
        // Teleports need the world and are handled by the caller.
        Fx::Teleport(..) => {}
    }
}

// Finds a spot.
fn find_teleport(level: &impl Level, e: &mut GameEntity, diameter: f32) -> Option<Vec3> {
    let ty = magnetite_data::dims::type_of(e.dim);
    let (low, top) = (ty.min_y, ty.min_y + ty.logical_height - 1);
    let avoid = "minecraft:consumable_does_not_teleport_to";
    let wide = f64::from(diameter);
    (0..16).find_map(|_| {
        let x = e.pos.x + (e.rng.next_double() - 0.5) * wide;
        let y = e.pos.y + (e.rng.next_double() - 0.5) * wide;
        let z = e.pos.z + (e.rng.next_double() - 0.5) * wide;
        let to = Vec3::new(x, y.clamp(f64::from(low), f64::from(top)), z);
        random_landing(level, e.size(), e.dim, to, avoid).map(|l| l.0)
    })
}

fn teleport_to(ctx: &mut PlayerCtx<'_, '_, '_>, to: Vec3) -> bool {
    let id = ctx.id;
    // PlayerTeleportEvent runs on the Server thread through lease lending.
    let dim = ctx.shared.world.dim;
    let (yaw, pitch) = (f64::from(ctx.player.yaw), f64::from(ctx.player.pitch));
    let at = ctx.player.pos;
    let to = match crate::plugin_events::teleport(
        id,
        crate::plugin_events::cause::CONSUMABLE_EFFECT,
        (dim, [at.x, at.y, at.z, yaw, pitch]),
        (dim, [to.x, to.y, to.z, yaw, pitch]),
    ) {
        Some((d, p)) if d == dim => Vec3::new(p[0], p[1], p[2]),
        _ => return false,
    };
    let target = magnetite_world::ChunkPos::of_block(to.x, to.z);
    let from = ctx.player.chunk;
    if target != from {
        match ctx.lease.chunk_pair_mut(from, target) {
            Ok(Some((a, b))) => {
                a.entities.retain(|&x| x != id);
                b.entities.push(id);
                ctx.player.chunk = target;
            }
            _ => return false,
        }
    }
    let (yaw, pitch) = (ctx.player.yaw, ctx.player.pitch);
    ctx.player.pos = to;
    ctx.player.start_way();
    ctx.player.fall_distance = 0.0;
    ctx.player.needs_sync = true;
    let Some(p) = ctx.player.player_mut() else {
        return true;
    };
    p.next_teleport += 1;
    p.awaiting_teleport = Some(p.next_teleport);
    p.link.send(&PlayerPosition {
        teleport_id: p.next_teleport,
        pos: PosMoveRot {
            x: to.x,
            y: to.y,
            z: to.z,
            yaw,
            pitch,
            ..Default::default()
        },
        relative: 0,
    });
    if let Some(st) = state(ctx.player) {
        st.put_at(to);
    }
    true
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
    for f in consume_effects(item) {
        if let Fx::Teleport(diameter, directed) = f {
            let dest = {
                let view = LeaseView::new(ctx.lease, ctx.shared);
                find_teleport(&view, ctx.player, diameter)
            };
            let from = ctx.player.pos.to_array();
            let source = crate::gameevents::source_of(ctx.player);
            if let Some(to) = dest
                && teleport_to(ctx, to)
            {
                ctx.out.effects.push(Effect::GameEvent(Box::new(
                    magnetite_entity::gameevent::Emission::new(
                        magnetite_entity::gameevent::GameEvent::Teleport,
                        from,
                    )
                    .by(Some(source)),
                )));
                let id = ctx.id;
                let event = EntityEvent {
                    entity_id: id,
                    event: TELEPORTED,
                };
                super::send_self(ctx.player, &event);
                let packet = super::encode(&event);
                ctx.out.effects.push(Effect::Tracking { id, packet });
                let here = from.map(mth::floor);
                if directed {
                    ctx.out.effects.push(Effect::Game(GameOp::LevelEvent {
                        event: CHORUS_TRAIL,
                        pos: here,
                        data: trail(here, to.to_array().map(mth::floor)),
                    }));
                }
            }
            if let Some(to) = dest
                && ctx.player.pos == to
                && let Some(packet) = sound_packet(
                    "minecraft:item.chorus_fruit.teleport",
                    magnetite_entity::PLAYERS,
                    to,
                    1.0,
                    1.0,
                    tick as i64,
                )
            {
                ctx.out.effects.push(Effect::Sound { pos: to, packet });
            }
        } else {
            let food = EffectCause::of(cause::FOOD);
            apply(ctx.player, f, food, tick, &mut ctx.out.effects);
        }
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
