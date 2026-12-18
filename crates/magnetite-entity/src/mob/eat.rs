// What eaten food and used totems do to mobs.

use crate::entity::{Effect, Entity, GameOp};
use crate::entity_events::{EffectCause, cause};
use crate::gameevent::GameEvent;
use crate::item_info;
use crate::math::Vec3;
use crate::potion::{EffectSpec, drunk_effects};
use crate::sound::packet_of;
use magnetite_data::network;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_protocol::types::{
    ComponentValue, ConsumeEffect, HolderIdSet, ItemStack, SoundEvent,
};

/// Animation id of something drunk.
const DRINK: i32 = 2;

impl<P> Entity<P> {
    /// Eats one item of a stack and returns what is left of it.
    pub(super) fn eat_one(&mut self, held: ItemStack, fx: &mut Vec<Effect>) -> ItemStack {
        let Some(ComponentValue::Consumable(food)) = item_info::component(&held, "consumable")
        else {
            return held;
        };
        let drink = food.animation == DRINK;
        if let Some(sound) = &food.sound {
            let (volume, pitch) = if drink {
                (0.5, 0.9 + self.rng.next_float() * 0.1)
            } else {
                let volume = if self.rng.next_bool() { 0.5 } else { 1.0 };
                (volume, self.rng.triangle(1.0, 0.2) as f32)
            };
            self.play_sound_event(sound, volume, pitch, fx);
            if item_info::food(&held).is_some() {
                let pitch = self.rng.triangle(1.0, 0.4) as f32;
                self.play_sound_event(sound, 1.0, pitch, fx);
            }
        }
        for effect in drunk_effects(&held) {
            self.add_mob_effect_by(effect, EffectCause::of(cause::POTION_DRINK));
        }
        let why = EffectCause::of(cause::FOOD);
        if let Some(ComponentValue::StewEffects(list)) =
            item_info::patched(&held, "suspicious_stew_effects")
        {
            for s in list {
                self.add_mob_effect_by(EffectSpec::new(s.effect, 0, s.duration), why);
            }
        }
        for effect in &food.effects {
            self.take_in(effect, why, fx);
        }
        let event = if drink {
            GameEvent::Drink
        } else {
            GameEvent::Eat
        };
        self.game_event(event, fx);
        leftover(held)
    }

    /// Applies one effect of something eaten or of a totem.
    pub(super) fn take_in(
        &mut self,
        effect: &ConsumeEffect,
        why: EffectCause,
        fx: &mut Vec<Effect>,
    ) {
        match effect {
            ConsumeEffect::ApplyEffects {
                effects,
                probability,
            } => {
                if self.rng.next_float() < *probability {
                    for s in effects {
                        self.add_mob_effect_by(EffectSpec::of_details(s.effect, &s.details), why);
                    }
                }
            }
            ConsumeEffect::RemoveEffects(set) => {
                for id in effect_ids(set) {
                    if let Some(name) = MOB_EFFECT.name(id as u32) {
                        self.remove_mob_effect_by(name, why);
                    }
                }
            }
            ConsumeEffect::ClearAllEffects => {
                self.clear_mob_effects_by(why);
            }
            ConsumeEffect::TeleportRandomly {
                diameter,
                directional_particles,
            } => fx.push(Effect::Game(GameOp::Stray {
                id: self.id,
                diameter: *diameter,
                directed: *directional_particles,
            })),
            ConsumeEffect::PlaySound(sound) => {
                let [x, y, z] = self.pos.to_array().map(|v| v.floor() + 0.5);
                let at = Vec3::new(x, y, z);
                let seed = self.rng.next_long();
                let packet = packet_of(sound.clone(), self.sound_source(), at, 1.0, 1.0, seed);
                fx.push(Effect::Sound { pos: at, packet });
            }
        }
    }

    // Plays a sound that may be a custom one.
    fn play_sound_event(
        &mut self,
        sound: &SoundEvent,
        volume: f32,
        pitch: f32,
        fx: &mut Vec<Effect>,
    ) {
        if self.is_silent() {
            return;
        }
        let seed = self.rng.next_long();
        let source = self.sound_source();
        let packet = packet_of(sound.clone(), source, self.pos, volume, pitch, seed);
        fx.push(Effect::Sound {
            pos: self.pos,
            packet,
        });
    }
}

fn effect_ids(set: &HolderIdSet) -> Vec<i32> {
    match set {
        HolderIdSet::Ids(ids) => ids.clone(),
        HolderIdSet::Tag(tag) => network::tags()
            .get("minecraft:mob_effect")
            .and_then(|t| t.get(tag.trim_start_matches('#')))
            .cloned()
            .unwrap_or_default(),
    }
}

// What stays of a stack after one of it was eaten.
fn leftover(mut s: ItemStack) -> ItemStack {
    let rest = item_info::remainder(&s);
    s.count -= 1;
    if s.count > 0 {
        s
    } else {
        rest.unwrap_or_else(ItemStack::empty)
    }
}

#[cfg(test)]
#[path = "eat_tests.rs"]
mod eat_tests;
