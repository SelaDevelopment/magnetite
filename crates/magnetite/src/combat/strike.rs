// Arrows and tridents that meet an entity.

use super::attack;
use super::item_hit::{Sides, take};
use crate::game::{Game, GameEntity};
use crate::loot_world::GameWorld;
use crate::survival::{set_meta, state};
use crate::vehicles::potions::{color_of, effects_of};
use magnetite_data::entity_data::{arrow, living_entity};
use magnetite_entity::enchant_fx::modify_value;
use magnetite_entity::item_info::{default_component, patched};
use magnetite_entity::{EffectApply, EffectSpec, Rng, Strike, Vec3, entity_events};
use magnetite_protocol::packets::play::GameEvent;
use magnetite_protocol::types::{ComponentValue, MetaValue};

// Client event that rings when an arrow of the player hits another player.
const ARROW_HIT_PLAYER: u8 = 6;

/// Lets the target take the hit.
pub(crate) fn strike(game: &mut Game, s: Strike) {
    let (whole, part) = game.dragons.owner(s.target);
    let Some(t) = game.entities.get_mut(whole).filter(|t| !t.removed) else {
        return;
    };
    let mut rng = Rng::new(t.rng.next_long() as u64);
    let living = part.is_none() && attack::is_living(t);
    let enderman = t.kind.name == "minecraft:enderman";
    let fire = fire_ticks(t);
    let Some(mut sides) = Sides::of(game, whole, &s.src, s.arrow) else {
        return;
    };
    sides.lone = s.trident;
    let world = GameWorld(game, game.dims.active);
    let mut modified = |component: &str, value: f32| match s.weapon.as_deref() {
        Some(w) => modify_value(component, w, sides.context(&world), value, &mut rng),
        None => value,
    };
    let base = modified("damage", s.base as f32);
    let punch = modified("knockback", 0.0);
    let mut amount = if s.trident {
        base
    } else {
        (s.speed * f64::from(base))
            .clamp(0.0, f64::from(i32::MAX))
            .ceil() as f32
    };
    if s.crit {
        amount += rng.next_int(amount as i32 / 2 + 2) as f32;
    }
    if let Some(seconds) = s.ignite {
        super::ignite(game, s.target, seconds);
    }
    let hurt = take(game, s.target, s.src, amount);
    if hurt {
        if living {
            if !s.pierces && !s.trident {
                stick(game, s.target, living_entity::DATA_ARROW_COUNT_ID.index);
            }
            push(game, &s, punch);
        }
        if living || s.trident {
            sides.after(game, s.weapon.as_deref(), &mut rng);
        }
        if living {
            tip(game, &s);
            ring(game, &s);
        }
        game.apply_effects(s.then);
    } else if let (Some(ticks), Some(t)) = (fire, game.entities.get_mut(s.target)) {
        set_fire_ticks(t, ticks);
    }
    if enderman && !hurt {
        return;
    }
    let mut fx = Vec::new();
    if let Some(a) = game.entities.get_mut(s.arrow).filter(|a| !a.removed) {
        a.arrow_struck(s.target, hurt, &mut fx);
    }
    game.apply_effects(fx);
}

pub(super) fn fire_ticks(e: &mut GameEntity) -> Option<i32> {
    match e.mob() {
        Some(m) => Some(m.x.fire_ticks),
        None if e.is_player() => state(e).map(|s| s.fire_ticks),
        None => e.stand_fire(),
    }
}

pub(super) fn set_fire_ticks(e: &mut GameEntity, ticks: i32) {
    if let Some(m) = e.mob_mut() {
        m.x.fire_ticks = ticks;
    } else if let Some(s) = state(e) {
        s.fire_ticks = ticks;
    } else {
        e.set_stand_fire(ticks);
    }
    if ticks <= 0
        && let Some(MetaValue::Byte(b)) = e.meta.get(0).cloned()
    {
        set_meta(e, 0, MetaValue::Byte(b & !1));
    }
}

/// One more arrow or stinger sticks in the body.
pub(super) fn stick(game: &mut Game, target: i32, index: u8) {
    let Some(e) = game.entities.get_mut(target) else {
        return;
    };
    let had = match e.meta.get(index) {
        Some(MetaValue::Int(n)) => *n,
        _ => 0,
    };
    let now = if index == living_entity::DATA_ARROW_COUNT_ID.index {
        magnetite_entity::body_hooks::arrows(e, had, had + 1, false)
    } else {
        Some(had + 1)
    };
    if let Some(now) = now {
        set_meta(e, index, MetaValue::Int(now));
    }
}

// Pushes the target along the flight.
fn push(game: &mut Game, s: &Strike, punch: f32) {
    let Some(flight) = game.entities.get(s.arrow).map(|a| a.vel) else {
        return;
    };
    let flat = Vec3::new(flight.x, 0.0, flight.z);
    let Some(e) = game.entities.get_mut(s.target) else {
        return;
    };
    if punch <= 0.0 || flat.length_sqr() <= 0.0 {
        return;
    }
    let resist = match e.mob_attribute("knockback_resistance") {
        Some((_, v)) => v,
        None => state(e).map_or(0.0, |s| s.attrs.value("knockback_resistance")),
    };
    let v = flat.normalize() * (f64::from(punch) * 0.6 * (1.0 - resist).max(0.0));
    if v.length_sqr() <= 0.0 {
        return;
    }
    let v = Vec3::new(v.x, 0.1, v.z);
    if e.is_player() {
        e.vel = e.vel + v;
        e.needs_sync = true;
    } else {
        game.push_entity(s.target, v);
    }
}

// The effects of a tipped arrow.
fn tip(game: &mut Game, s: &Strike) {
    let Some(item) = game
        .entities
        .get(s.arrow)
        .filter(|a| a.kind.name == "minecraft:arrow")
        .and_then(|a| a.thing())
        .and_then(|t| t.api.item.clone())
    else {
        return;
    };
    let scale = match patched(&item, "potion_duration_scale") {
        Some(ComponentValue::Float(f)) => *f,
        _ => default_component(&item, "potion_duration_scale")
            .and_then(|v| v.as_f64())
            .map_or(1.0, |v| v as f32),
    };
    for e in effects_of(&item) {
        let duration = if e.duration < 0 {
            e.duration
        } else {
            ((e.duration as f32 * scale).floor() as i32).max(1)
        };
        let apply = EffectApply {
            target: s.target,
            spec: EffectSpec { duration, ..e },
            scale: 1.0,
            source: s.src.attacker,
            origin: Some(s.arrow),
            cause: entity_events::cause::ARROW,
        };
        crate::vehicles::potions::apply_effect(game, apply);
    }
}

// The shooter hears that its arrow hit another player.
fn ring(game: &mut Game, s: &Strike) {
    let victim = game.entities.get(s.target).is_some_and(|t| t.is_player());
    let Some(shooter) = s.src.attacker.filter(|&a| victim && a != s.target) else {
        return;
    };
    let silent = game.entities.get(s.arrow).is_some_and(|a| a.is_silent());
    if let Some(p) = game.entities.get(shooter).and_then(|e| e.player())
        && !silent
        && !s.trident
    {
        p.link.send(&GameEvent {
            event: ARROW_HIT_PLAYER,
            param: 0.0,
        });
    }
}

/// Colors an arrow that joins the world by its potion.
pub(crate) fn tint_arrow(e: &mut GameEntity) {
    if e.kind.name != "minecraft:arrow" {
        return;
    }
    let Some(item) = e.thing().and_then(|t| t.api.item.as_ref()) else {
        return;
    };
    if patched(item, "potion_contents").is_none() {
        return;
    }
    let color = color_of(item, &effects_of(item));
    e.meta
        .set(arrow::ID_EFFECT_COLOR.index, MetaValue::Int(color));
}

#[cfg(test)]
#[path = "strike_tests.rs"]
mod tests;
