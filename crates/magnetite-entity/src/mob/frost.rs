// Freezing of mobs in powder snow or under the freezing effect.

use crate::attributes::{ADD_VALUE, Modifier};
use crate::entity::{DamageSource, Effect, Entity, Level};
use magnetite_data::entity_data::entity;
use magnetite_protocol::types::MetaValue;

/// Ticks of cold until a mob is fully frozen.
pub const TICKS_TO_FREEZE: i32 = 140;
/// Id of the slowness frost puts on the movement speed.
pub const FROST_SPEED_ID: &str = "minecraft:powder_snow";
const FREEZING: &str = "minecraft:freezing";
// Damage of a full freeze.
const FREEZE_DAMAGE: f32 = 1.0;
const EFFECT_FREEZE_DAMAGE: f32 = 1.5;

impl<P> Entity<P> {
    /// Ticks the mob has been freezing.
    pub fn ticks_frozen(&self) -> i32 {
        match self.meta.get(entity::DATA_TICKS_FROZEN.index) {
            Some(MetaValue::Int(t)) => *t,
            _ => 0,
        }
    }

    fn set_ticks_frozen(&mut self, ticks: i32) {
        if ticks != self.ticks_frozen() {
            self.meta
                .set(entity::DATA_TICKS_FROZEN.index, MetaValue::Int(ticks));
        }
    }

    /// True when cold can freeze this mob.
    pub fn can_freeze(&self) -> bool {
        let burning = self.mob().is_some_and(|m| m.x.fire_ticks > 0) && !self.fireproof();
        !burning
            && !crate::ext::in_entity_tag(self.kind.id, "minecraft:immune_to_freezing")
            && !self.wears_freeze_immune()
    }

    // Plugins may hold the frozen ticks where they are.
    fn cold_held(&self) -> bool {
        self.plugin_state().is_some_and(|p| p.freeze_locked)
    }

    /// Adds frozen ticks up to a full freeze.
    pub fn freeze_for_ticks(&mut self, ticks: i32) {
        if !self.cold_held() && self.can_freeze() {
            let t = (self.ticks_frozen() + ticks).min(TICKS_TO_FREEZE);
            self.set_ticks_frozen(t);
        }
    }

    /// Takes all cold away.
    pub(crate) fn thaw(&mut self) {
        if !self.cold_held() {
            self.set_ticks_frozen(0);
        }
    }

    // Plugins may stop the freezing effect for a tick.
    fn frost_refused(&self) -> bool {
        let power = self
            .mob_effects
            .iter()
            .find(|f| {
                magnetite_data::registries::MOB_EFFECT.name(f.effect as u32) == Some(FREEZING)
            })
            .map_or(0, |f| f.amplifier);
        crate::body_hooks::effect(self, FREEZING, power)
    }

    /// One tick of freezing in powder snow or under the freezing effect.
    pub(crate) fn tick_freezing(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let effect = self.has_mob_effect(FREEZING);
        let snow = self.in_powder_snow(level);
        if !effect && !snow && self.ticks_frozen() == 0 {
            self.remove_mob_modifier("movement_speed", FROST_SPEED_ID);
            return;
        }
        // The effect tick runs first.
        if effect && !self.frost_refused() {
            self.freeze_for_ticks(1);
        }
        if snow {
            self.freeze_for_ticks(1);
        }
        let can = self.can_freeze();
        if (!can || !snow && !effect) && !self.cold_held() {
            let t = (self.ticks_frozen() - 2).max(0);
            self.set_ticks_frozen(t);
        }
        self.frost_speed_penalty();
        if self.age.is_multiple_of(40) && self.ticks_frozen() >= TICKS_TO_FREEZE && can {
            let damage = if effect {
                EFFECT_FREEZE_DAMAGE
            } else {
                FREEZE_DAMAGE
            };
            self.hurt(&DamageSource::named("freeze"), damage, tick, fx);
        }
    }

    // Slows a freezing mob by its share of a full freeze.
    fn frost_speed_penalty(&mut self) {
        let ticks = self.ticks_frozen();
        if ticks <= 0 {
            self.remove_mob_modifier("movement_speed", FROST_SPEED_ID);
            return;
        }
        let amount = f64::from(frost_slowdown(ticks));
        let current = self.mob_attribute("movement_speed").and_then(|(a, _)| {
            a.modifiers
                .iter()
                .find(|m| m.id == FROST_SPEED_ID)
                .map(|m| m.amount)
        });
        if current != Some(amount) {
            self.add_mob_modifier(
                "movement_speed",
                Modifier {
                    id: FROST_SPEED_ID.into(),
                    amount,
                    op: ADD_VALUE,
                },
            );
        }
    }
}

/// The speed a freeze takes away.
pub fn frost_slowdown(ticks: i32) -> f32 {
    let percent = ticks.min(TICKS_TO_FREEZE) as f32 / TICKS_TO_FREEZE as f32;
    -0.05 * percent
}

/// Freeze damage times five for the types the cold hurts more.
pub(crate) fn freeze_damage_scale(kind: u32, src: &DamageSource) -> f32 {
    if src.is("minecraft:is_freezing")
        && crate::ext::in_entity_tag(kind, "minecraft:freeze_hurts_extra_types")
    {
        5.0
    } else {
        1.0
    }
}
