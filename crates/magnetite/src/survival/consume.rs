// Eating and drinking, food values, consume effects, potions, milk, stew and chorus fruit.

use super::effects::{self, ActiveEffect};
use super::{food, state};
use crate::entities::LeaseView;
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_data::blocks;
use magnetite_data::registries::{MOB_EFFECT, POTION};
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::{BlockView, Effect, Vec3, item_info, mth, sound_packet};
use magnetite_protocol::packets::play::PlayerPosition;
use magnetite_protocol::types::{
    ComponentValue, ConsumeEffect, HolderIdSet, ItemStack, PosMoveRot,
};
use serde_json::Value;

/// Effects of a vanilla potion by name, as name, amplifier and ticks.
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

/// Normalized consume effect from the stack or the item defaults.
enum Fx {
    Apply(Vec<ActiveEffect>, f32),
    Remove(Vec<i32>, Option<String>),
    ClearAll,
    Teleport(f32),
}

fn effect_json(v: &Value) -> Option<ActiveEffect> {
    let id = MOB_EFFECT.id(v.get("id")?.as_str()?)? as i32;
    Some(ActiveEffect {
        id,
        amplifier: v.get("amplifier").and_then(Value::as_i64).unwrap_or(0) as i32,
        duration: v.get("duration").and_then(Value::as_i64).unwrap_or(600) as i32,
        ambient: v.get("ambient").and_then(Value::as_bool).unwrap_or(false),
        visible: v
            .get("show_particles")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        icon: v.get("show_icon").and_then(Value::as_bool).unwrap_or(true),
    })
}

fn from_json(v: &Value) -> Option<Fx> {
    match v.get("type")?.as_str()? {
        "minecraft:apply_effects" => Some(Fx::Apply(
            v.get("effects")?
                .as_array()?
                .iter()
                .filter_map(effect_json)
                .collect(),
            v.get("probability").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        )),
        "minecraft:remove_effects" => {
            let set = v.get("effects")?;
            let mut ids = Vec::new();
            let mut tag = None;
            let mut add = |s: &str| {
                if let Some(t) = s.strip_prefix('#') {
                    tag = Some(t.to_owned());
                } else if let Some(i) = MOB_EFFECT.id(s) {
                    ids.push(i as i32);
                }
            };
            match set {
                Value::String(s) => add(s),
                Value::Array(a) => a.iter().filter_map(Value::as_str).for_each(&mut add),
                _ => {}
            }
            Some(Fx::Remove(ids, tag))
        }
        "minecraft:clear_all_effects" => Some(Fx::ClearAll),
        "minecraft:teleport_randomly" => Some(Fx::Teleport(
            v.get("diameter").and_then(Value::as_f64).unwrap_or(16.0) as f32,
        )),
        _ => None,
    }
}

fn from_typed(c: &ConsumeEffect) -> Option<Fx> {
    match c {
        ConsumeEffect::ApplyEffects {
            effects,
            probability,
        } => Some(Fx::Apply(
            effects
                .iter()
                .map(|s| ActiveEffect {
                    id: s.effect,
                    amplifier: s.details.amplifier,
                    duration: s.details.duration,
                    ambient: s.details.ambient,
                    visible: s.details.show_particles,
                    icon: s.details.show_icon,
                })
                .collect(),
            *probability,
        )),
        ConsumeEffect::RemoveEffects(HolderIdSet::Ids(ids)) => Some(Fx::Remove(ids.clone(), None)),
        ConsumeEffect::RemoveEffects(HolderIdSet::Tag(t)) => {
            Some(Fx::Remove(Vec::new(), Some(t.clone())))
        }
        ConsumeEffect::ClearAllEffects => Some(Fx::ClearAll),
        ConsumeEffect::TeleportRandomly { diameter, .. } => Some(Fx::Teleport(*diameter)),
        ConsumeEffect::PlaySound(_) => None,
    }
}

fn consume_effects(item: &ItemStack) -> Vec<Fx> {
    if let Some(ComponentValue::Consumable(c)) = item_info::patched(item, "consumable") {
        return c.effects.iter().filter_map(from_typed).collect();
    }
    item_info::default_component(item, "consumable")
        .and_then(|c| c.get("on_consume_effects"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(from_json).collect())
        .unwrap_or_default()
}

/// Applies one JSON consume effect such as a totem effect. Teleports are skipped.
pub(crate) fn apply_consume_effect(
    e: &mut GameEntity,
    v: &Value,
    why: EffectCause,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    if let Some(f) = from_json(v) {
        apply(e, f, why, tick, fx);
    }
}

fn apply(e: &mut GameEntity, f: Fx, why: EffectCause, tick: u64, fx: &mut Vec<Effect>) {
    match f {
        Fx::Apply(list, probability) => {
            if probability >= 1.0 || e.rng.next_float() < probability {
                for a in list {
                    effects::add_effect(e, a, why, tick, fx);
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
        // Like Paper, clearing every effect has the milk cause.
        Fx::ClearAll => {
            effects::clear_effects(e, EffectCause::of(cause::MILK));
        }
        // Teleports need the world and are handled by the caller.
        Fx::Teleport(_) => {}
    }
}

fn solid(view: &impl BlockView, x: i32, y: i32, z: i32) -> bool {
    blocks::is_solid(view.block(x, y, z))
}

fn passable(view: &impl BlockView, x: i32, y: i32, z: i32) -> bool {
    let s = view.block(x, y, z);
    !blocks::is_solid(s) && blocks::fluid(s) == blocks::Fluid::None
}

// Finds a spot like vanilla randomTeleport, dropping to the ground below the random height.
fn find_teleport(view: &impl BlockView, e: &mut GameEntity, diameter: f32) -> Option<Vec3> {
    let ty = magnetite_data::dims::type_of(e.dim);
    let (min_y, top) = (ty.min_y, ty.min_y + ty.logical_height - 1);
    for _ in 0..16 {
        let x = e.pos.x + (e.rng.next_double() - 0.5) * diameter as f64;
        let z = e.pos.z + (e.rng.next_double() - 0.5) * diameter as f64;
        let d = (diameter as i32).max(1);
        let y = (e.pos.y + (e.rng.next_int(d) - d / 2) as f64).clamp(min_y as f64, top as f64);
        let (bx, bz) = (mth::floor(x), mth::floor(z));
        let mut by = mth::floor(y);
        while by > min_y && !solid(view, bx, by - 1, bz) {
            by -= 1;
        }
        if by <= min_y {
            continue;
        }
        if passable(view, bx, by, bz) && passable(view, bx, by + 1, bz) {
            return Some(Vec3::new(x, by as f64, z));
        }
    }
    None
}

fn teleport_to(ctx: &mut PlayerCtx<'_, '_, '_>, to: Vec3) -> bool {
    let id = ctx.id;
    // PlayerTeleportEvent runs on the Server thread through lease lending, like Paper.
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
        st.last_pos = Some(to);
    }
    true
}

/// Applies a finished food or drink, its nutrition and effects.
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
        if let Fx::Teleport(diameter) = f {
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
    if item_info::item_name(item.item) == "ominous_bottle" {
        let amp = match item_info::patched(item, "ominous_bottle_amplifier") {
            Some(ComponentValue::VarInt(v)) => *v,
            _ => 0,
        };
        if let Some(mut a) = ActiveEffect::named("bad_omen", amp, 120_000) {
            a.visible = false;
            let food = EffectCause::of(cause::FOOD);
            effects::add_effect(ctx.player, a, food, tick, &mut ctx.out.effects);
        }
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
                    effects::add_effect(e, a, drink, tick, fx);
                }
            }
        }
        for s in &pc.custom_effects {
            let a = ActiveEffect {
                id: s.effect,
                amplifier: s.details.amplifier,
                duration: s.details.duration,
                ambient: s.details.ambient,
                visible: s.details.show_particles,
                icon: s.details.show_icon,
            };
            effects::add_effect(e, a, drink, tick, fx);
        }
    }
    if let Some(ComponentValue::StewEffects(list)) =
        item_info::patched(item, "suspicious_stew_effects")
    {
        for s in list {
            let a = ActiveEffect {
                id: s.effect,
                amplifier: 0,
                duration: s.duration,
                ambient: false,
                visible: true,
                icon: true,
            };
            effects::add_effect(e, a, EffectCause::of(cause::FOOD), tick, fx);
        }
    }
}
