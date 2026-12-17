// Mobs that hold a totem of undying.

use crate::entity::{DamageSource, Effect, Entity};
use crate::entity_events::{EffectCause, cause};
use crate::item_info;
use crate::plugin_hooks;
use crate::potion::EffectSpec;
use magnetite_data::registries::ITEM;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::{ConsumeEffect, ItemStack};
use std::sync::Arc;

/// Entity event of a totem going off.
const TOTEM_EVENT: i8 = 35;

// The effects a totem gives.
fn effects(totem: &ItemStack) -> Vec<EffectSpec> {
    let mut out = Vec::new();
    for effect in item_info::death_effects(totem).unwrap_or_default() {
        if let ConsumeEffect::ApplyEffects { effects, .. } = effect {
            let specs = effects
                .iter()
                .map(|s| EffectSpec::of_details(s.effect, &s.details));
            out.extend(specs);
        }
    }
    out
}

impl<P> Entity<P> {
    /// Saves a dying mob with a totem in its hands or because a plugin wants it.
    pub(super) fn totem_saves(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        if src.is("minecraft:bypasses_invulnerability") {
            return false;
        }
        let holds = |s: &ItemStack| item_info::death_effects(s).is_some();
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
                self.leave_equipment(h, left);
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
