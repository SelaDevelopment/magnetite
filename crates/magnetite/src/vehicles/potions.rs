// Splashing potions, area effect clouds and putting effects on entities.

use crate::game::{Game, GameEntity};
use crate::survival::consume::potion_effects;
use crate::survival::effects;
use crate::view::Outgoing;
use magnetite_data::registries::{MOB_EFFECT, PARTICLE_TYPE, POTION};
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::projectile_hooks::{self as hooks, Named};
use magnetite_entity::{
    Aabb, CloudData, DamageSource, Effect, EffectApply, EffectSpec, Ext, SplashHit, Vec3,
    effect_color, entity_rng, item_info, new_cloud, spawned,
};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelEvent;
use magnetite_protocol::types::{BlockPos, ComponentValue, ItemStack};
use std::sync::Arc;

const WATER_COLOR: i32 = 0xff38_5dc6_u32 as i32;

/// The effects a potion item carries.
pub(crate) fn effects_of(item: &ItemStack) -> Vec<EffectSpec> {
    let mut out = Vec::new();
    if let Some(ComponentValue::PotionContents(pc)) = item_info::patched(item, "potion_contents") {
        if let Some(p) = &pc.potion {
            let name = POTION.name(p.0 as u32).unwrap_or("");
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            for &(eff, amp, dur) in potion_effects(name) {
                if let Some(id) = MOB_EFFECT.id(eff) {
                    out.push(EffectSpec {
                        effect: id as i32,
                        amplifier: amp,
                        duration: dur,
                        ambient: false,
                        visible: true,
                        icon: true,
                        hidden: None,
                    });
                }
            }
        }
        for s in &pc.custom_effects {
            out.push(EffectSpec::of_details(s.effect, &s.details));
        }
    }
    out
}

pub(crate) fn color_of(item: &ItemStack, specs: &[EffectSpec]) -> i32 {
    if let Some(ComponentValue::PotionContents(pc)) = item_info::patched(item, "potion_contents")
        && let Some(c) = pc.custom_color
    {
        return c;
    }
    let (mut r, mut g, mut b, mut n) = (0i64, 0i64, 0i64, 0i64);
    for s in specs.iter().filter(|s| s.visible) {
        let name = MOB_EFFECT.name(s.effect as u32).unwrap_or("");
        let c = effect_color(name.strip_prefix("minecraft:").unwrap_or(name));
        let w = (s.amplifier + 1) as i64;
        r += w * ((c >> 16) & 255) as i64;
        g += w * ((c >> 8) & 255) as i64;
        b += w * (c & 255) as i64;
        n += w;
    }
    if n == 0 {
        return WATER_COLOR;
    }
    (0xff00_0000 | (r / n) << 16 | (g / n) << 8 | (b / n)) as i32
}

fn level_event(game: &mut Game, kind: i32, at: Vec3, data: i32) {
    let p = LevelEvent {
        kind,
        pos: BlockPos {
            x: at.x.floor() as i32,
            y: at.y.floor() as i32,
            z: at.z.floor() as i32,
        },
        data,
        global: false,
    };
    game.outbox
        .push(Outgoing::EventExcept(at, Arc::new(p.to_bytes()), 0));
}

fn is_instant(spec: &EffectSpec) -> Option<bool> {
    match MOB_EFFECT.name(spec.effect as u32)? {
        "minecraft:instant_health" => Some(true),
        "minecraft:instant_damage" => Some(false),
        _ => None,
    }
}

// The thrown potion of a splash.
fn has_effects(cloud: &Fresh) -> bool {
    matches!(cloud.ext(), Some(Ext::Cloud(c)) if !c.effects.is_empty())
}

pub(super) fn potion_named(hit: &SplashHit) -> Named<'static> {
    Named {
        id: if hit.potion > 0 { hit.potion } else { -1 },
        kind: if hit.lingering {
            "minecraft:lingering_potion"
        } else {
            "minecraft:splash_potion"
        },
        pos: hit.pos,
    }
}

// An entity the splash reaches.
pub(super) fn named_of(game: &Game, id: i32) -> Option<Named<'static>> {
    let s = game.entities.published(id)?.read();
    Some(Named {
        id,
        kind: magnetite_data::entities::by_id(s.kind)?.name,
        pos: Vec3::new(s.x, s.y, s.z),
    })
}

/// Handles a potion that broke.
pub(crate) fn splash(game: &mut Game, hit: SplashHit) {
    let specs = effects_of(&hit.item);
    let color = color_of(&hit.item, &specs);
    let instant = specs.iter().any(|s| is_instant(s).is_some());
    let potion = crate::plugin_things::potion_of(&hit.item);
    let mut scale_dur = 1.0f32;
    if hit.lingering {
        scale_dur = 0.25;
    }
    if let Some(ComponentValue::Float(f)) = item_info::patched(&hit.item, "potion_duration_scale") {
        scale_dur = *f;
    }
    let water = potion
        .as_deref()
        .is_some_and(|p| p.trim_start_matches("minecraft:") == "water");
    if water && specs.is_empty() {
        // A cancelled splash shows no particles.
        if !super::water::splash(game, &hit) {
            return;
        }
    } else if hit.lingering {
        // The cloud keeps the potion and scales durations as it applies them.
        let harmless = specs.is_empty();
        let base = potion
            .as_deref()
            .map_or(0, |p| crate::plugin_things::potion_table(p).len());
        let particle = PARTICLE_TYPE.id("entity_effect").unwrap_or(0) as i32;
        let data = CloudData {
            radius: 3.0,
            duration: 600,
            wait_time: 10,
            reapply_delay: 20,
            duration_on_use: 0,
            radius_on_use: -0.5,
            radius_per_tick: -3.0 / 600.0,
            effects: specs,
            potion,
            base,
            scale: scale_dur,
            color: color | 0xff00_0000u32 as i32,
            owner: hit.owner,
            victims: Vec::new(),
            particle,
        };
        let id = game.entities.reserve_id();
        let mut cloud = Some(new_cloud(id, hit.pos, data, entity_rng()));
        let mut keep = !harmless;
        if hooks::splash_listening()
            && let Some(e) = cloud.take()
        {
            let dim = Some(game.dims.active);
            let (mut left, asked) = fresh::show_all(dim, vec![e], |names| {
                hooks::lingering(potion_named(&hit), &hit.item, hit.hit, hit.block, names[0])
            });
            cloud = left.pop();
            match asked.flatten() {
                Some(empty) => keep |= empty || cloud.as_ref().is_some_and(has_effects),
                // A cancelled splash leaves no cloud and no particles.
                None => {
                    crate::fresh::forget(id);
                    return;
                }
            }
        }
        match cloud.filter(|_| keep) {
            Some(e) => {
                game.add_entity(spawned(e));
            }
            None => crate::fresh::forget(id),
        }
    } else if !specs.is_empty() || hooks::splash_listening() {
        let bottle = Aabb::new(hit.pos, hit.pos).inflate(0.125, 0.0, 0.125);
        let area = bottle.inflate(4.0, 2.0, 4.0);
        let mut targets = Vec::new();
        for id in game.entities.ids() {
            let Some(p) = game.entities.published(id) else {
                continue;
            };
            let s = p.read();
            let Some(info) = magnetite_data::entities::by_id(s.kind) else {
                continue;
            };
            if !info.is_living() || !s.alive {
                continue;
            }
            let b = s.bbox();
            if !b.intersects(&area) && !area.intersects(&b) {
                continue;
            }
            let d = box_distance_sqr(&bottle, &b);
            if d < 16.0 {
                targets.push((id, 1.0 - d.sqrt() / 4.0));
            }
        }
        // Listeners may cancel the splash, trim the list or change the intensities.
        if hooks::splash_listening() {
            let named: Vec<_> = targets
                .iter()
                .filter_map(|&(id, scale)| Some((named_of(game, id)?, scale)))
                .collect();
            let Some(kept) =
                hooks::splash(potion_named(&hit), &hit.item, hit.hit, hit.block, &named)
            else {
                return;
            };
            targets = kept;
        }
        for (id, scale) in targets {
            for spec in &specs {
                let mut spec = spec.clone();
                if is_instant(&spec).is_none() {
                    spec.duration = (scale * spec.duration as f64 * scale_dur as f64 + 0.5) as i32;
                    if spec.duration <= 20 {
                        continue;
                    }
                }
                apply_effect(
                    game,
                    EffectApply {
                        target: id,
                        spec,
                        scale,
                        source: hit.owner,
                        origin: Some(hit.potion),
                        cause: magnetite_entity::entity_events::cause::POTION_SPLASH,
                    },
                );
            }
        }
    }
    level_event(game, if instant { 2007 } else { 2002 }, hit.pos, color);
    level_event(game, if instant { 1054 } else { 1053 }, hit.pos, 0);
}

/// Sets an entity on fire.
pub(crate) fn ignite(game: &mut Game, target: i32, seconds: f32) {
    let Some(e) = game.entities.get_mut(target) else {
        return;
    };
    if e.is_player() {
        crate::survival::hazards::ignite_for_seconds(e, seconds);
    } else {
        // Bit zero of the shared flags is the burning flag.
        let cur = match e.meta.get(0) {
            Some(magnetite_protocol::types::MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        e.meta
            .set(0, magnetite_protocol::types::MetaValue::Byte(cur | 1));
    }
}

/// Puts an effect on an entity.
pub(crate) fn apply_effect(game: &mut Game, a: EffectApply) -> bool {
    use magnetite_entity::entity_events::cause;
    let tick = game.tick;
    let mut fx = Vec::new();
    let src = harm_source(game, &a);
    let Some(e) = game.entities.get_mut(a.target) else {
        return false;
    };
    let mut changed = true;
    // An instant effect a command or plugin gives acts on the next tick.
    let runs = matches!(a.cause, cause::PLUGIN | cause::COMMAND);
    if let Some(heal) = is_instant(&a.spec).filter(|_| !runs) {
        let name = if heal {
            "instant_health"
        } else {
            "instant_damage"
        };
        if magnetite_entity::body_hooks::effect(e, &format!("minecraft:{name}"), a.spec.amplifier) {
            return false;
        }
        // Undead swap healing and harming.
        let inverted = magnetite_block::items::stack::in_tag(
            "minecraft:entity_type",
            "minecraft:inverted_healing_and_harm",
            e.kind.id as i32,
        );
        let heal = heal != inverted;
        let base = if heal { 4i64 } else { 6 } << a.spec.amplifier.clamp(0, 30);
        let amount = (a.scale * base as f64 + 0.5) as i64 as f32;
        apply_instant(e, heal, amount, src, tick, &mut fx);
    } else if e.mob().is_some() {
        let why = magnetite_entity::entity_events::EffectCause::by(a.cause, a.source);
        let effect = a.spec.effect;
        let had = e.mob_effects.iter().any(|f| f.effect == effect);
        changed = e.add_mob_effect_by(a.spec, why);
        if changed && !had {
            e.play_effect_added(effect, &mut fx);
        }
    } else if e.is_player() {
        let why = magnetite_entity::entity_events::EffectCause::by(a.cause, a.source);
        changed = effects::add_effect(e, a.spec, why, tick, &mut fx);
    } else {
        changed = false;
    }
    game.apply_effects(fx);
    changed
}

// Damage of an instant harming effect.
fn harm_source(game: &mut Game, a: &EffectApply) -> DamageSource {
    let Some(origin) = a.origin else {
        return DamageSource::named("magic");
    };
    let mut src = DamageSource::named("indirect_magic").dealt_by(origin);
    src.source_pos = game.entities.get(origin).map(|e| e.pos);
    if let Some(owner) = a.source
        && let Some(by_player) = game.entities.get(owner).map(|e| e.is_player())
    {
        src.attacker = Some(owner);
        src.by_player = by_player;
    }
    src
}

fn apply_instant(
    e: &mut GameEntity,
    heal: bool,
    amount: f32,
    src: DamageSource,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    if e.is_player() {
        if heal {
            let magic = magnetite_entity::entity_events::regain::MAGIC;
            crate::survival::damage::heal(e, amount, magic, false);
        } else {
            // The commit phase checks pvp and teams against the thrower.
            fx.push(Effect::HurtPlayer {
                id: e.id,
                src,
                amount,
            });
        }
    } else if e.mob().is_some() {
        if heal {
            e.heal_mob(amount, magnetite_entity::entity_events::regain::MAGIC);
        } else {
            e.hurt(&src, amount, tick, fx);
        }
    }
}

// Squared gap between two boxes.
fn box_distance_sqr(a: &Aabb, b: &Aabb) -> f64 {
    let gap = |amin: f64, amax: f64, bmin: f64, bmax: f64| (bmin - amax).max(amin - bmax).max(0.0);
    let (x, y, z) = (
        gap(a.min.x, a.max.x, b.min.x, b.max.x),
        gap(a.min.y, a.max.y, b.min.y, b.max.y),
        gap(a.min.z, a.max.z, b.min.z, b.max.z),
    );
    x * x + y * y + z * z
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_inventory::stack;
    use magnetite_protocol::types::{EffectDetails, PotionContents, StatusEffectInstance};

    fn potion(color: Option<i32>, effects: &[(&str, i32, bool)]) -> ItemStack {
        let custom_effects = effects.iter().map(|&(name, amplifier, show)| {
            let details = EffectDetails {
                amplifier,
                duration: 200,
                ambient: false,
                show_particles: show,
                show_icon: show,
                hidden: None,
            };
            StatusEffectInstance {
                effect: MOB_EFFECT.id(name).expect("effect") as i32,
                details,
            }
        });
        let contents = PotionContents {
            custom_color: color,
            custom_effects: custom_effects.collect(),
            potion: None,
            custom_name: None,
        };
        let mut item = stack::make("minecraft:potion", 1);
        stack::set_component(
            &mut item,
            "potion_contents",
            ComponentValue::PotionContents(contents),
        );
        item
    }

    fn color(item: &ItemStack) -> u32 {
        color_of(item, &effects_of(item)) as u32
    }

    #[test]
    fn potion_colors_mix_what_shows() {
        assert_eq!(color(&potion(None, &[])), 0xff38_5dc6, "water");
        assert_eq!(color(&potion(Some(0x2a0a_141e), &[])), 0x2a0a_141e);
        let haste = ("haste", 0, true);
        assert_eq!(color(&potion(None, &[haste])), 0xffd9_c043);
        let hidden = ("wither", 3, false);
        assert_eq!(color(&potion(None, &[haste, hidden])), 0xffd9_c043);
        assert_eq!(color(&potion(None, &[hidden])), 0xff38_5dc6);
    }
}
