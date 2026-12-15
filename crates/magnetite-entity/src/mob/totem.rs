// Mobs that hold a totem of undying, or that a plugin saves from death.

use crate::entity::{DamageSource, Effect, Entity};
use crate::entity_events::{EffectCause, cause};
use crate::item_info;
use crate::plugin_hooks;
use crate::potion::EffectSpec;
use magnetite_data::registries::{ITEM, MOB_EFFECT};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::ItemStack;
use serde_json::Value;
use std::sync::Arc;

/// Entity event of a totem going off.
const TOTEM_EVENT: i8 = 35;

// Reads one effect of the death protection component.
fn spec(v: &Value) -> Option<EffectSpec> {
    let int = |key: &str, or: i64| v.get(key).and_then(Value::as_i64).unwrap_or(or) as i32;
    let flag = |key: &str, or: bool| v.get(key).and_then(Value::as_bool).unwrap_or(or);
    let visible = flag("show_particles", true);
    Some(EffectSpec {
        effect: MOB_EFFECT.id(v.get("id")?.as_str()?)? as i32,
        amplifier: int("amplifier", 0),
        duration: int("duration", 0),
        ambient: flag("ambient", false),
        visible,
        icon: flag("show_icon", visible),
    })
}

// The effects a totem gives, in order.
fn effects(totem: &ItemStack) -> Vec<EffectSpec> {
    let Some(c) = item_info::default_component(totem, "death_protection") else {
        return Vec::new();
    };
    let all = c.get("death_effects").and_then(Value::as_array);
    all.into_iter()
        .flatten()
        .filter(|e| e["type"] == "minecraft:apply_effects")
        .filter_map(|e| e["effects"].as_array())
        .flatten()
        .filter_map(spec)
        .collect()
}

impl<P> Entity<P> {
    /// Saves a dying mob with a totem in its hands or because a plugin wants it.
    pub(super) fn totem_saves(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        if src.is("minecraft:bypasses_invulnerability") {
            return false;
        }
        let holds = |s: &ItemStack| {
            !s.is_empty() && item_info::default_component(s, "death_protection").is_some()
        };
        let hand = (0..2usize).find(|&h| holds(&self.equipment(h)));
        let at = self.pos.to_array();
        if !plugin_hooks::resurrects(self.id, self.kind.name, at, hand.map(|h| h as u8)) {
            return false;
        }
        let totem = match hand {
            Some(h) => {
                let held = self.equipment(h);
                let mut left = held.clone();
                left.count -= 1;
                let left = if left.count > 0 {
                    left
                } else {
                    ItemStack::empty()
                };
                self.set_equipment(h, left);
                held
            }
            None => ItemStack::new(ITEM.id("totem_of_undying").map_or(0, |i| i as i32), 1),
        };
        let why = EffectCause::of(cause::TOTEM);
        self.m().health = 1.0;
        self.clear_mob_effects_by(why);
        for e in effects(&totem) {
            self.add_mob_effect_by(e, why);
        }
        fx.push(Effect::Tracking {
            id: self.id,
            packet: Arc::new(
                EntityEvent {
                    entity_id: self.id,
                    event: TOTEM_EVENT,
                }
                .to_bytes(),
            ),
        });
        true
    }
}

#[cfg(test)]
#[path = "totem_tests.rs"]
mod totem_tests;
