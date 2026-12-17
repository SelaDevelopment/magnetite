// Particles shown around living entities with mob effects.

use crate::attributes::{ADD_MULTIPLIED_TOTAL, ADD_VALUE, Modifier};
use crate::entity::Entity;
use crate::potion::EffectSpec;
use magnetite_data::entity_data::living_entity as le;
use magnetite_data::registries::{MOB_EFFECT, PARTICLE_TYPE};
use magnetite_protocol::types::{MetaValue, Particle, ParticleOptions};

/// Alpha of the particles of an ambient effect such as a beacon effect.
const AMBIENT_ALPHA: u32 = 38;

const WATER_COLOR: i32 = 0xff38_5dc6_u32 as i32;

/// The color of a potion with these effects.
pub fn mix_effects(specs: &[EffectSpec]) -> i32 {
    let (mut r, mut g, mut b, mut n) = (0i64, 0i64, 0i64, 0i64);
    for s in specs.iter().filter(|s| s.visible) {
        let name = MOB_EFFECT.name(s.effect as u32).unwrap_or("");
        let c = effect_color(name.strip_prefix("minecraft:").unwrap_or(name));
        let w = i64::from(s.amplifier + 1);
        r += w * i64::from((c >> 16) & 255);
        g += w * i64::from((c >> 8) & 255);
        b += w * i64::from(c & 255);
        n += w;
    }
    if n == 0 {
        return WATER_COLOR;
    }
    (0xff00_0000 | (r / n) << 16 | (g / n) << 8 | (b / n)) as i32
}

/// Effect color as vanilla MobEffect defines it.
pub fn effect_color(name: &str) -> i32 {
    match name {
        "speed" => 3402751,
        "slowness" => 9154528,
        "haste" => 14270531,
        "mining_fatigue" => 4866583,
        "strength" => 16762624,
        "instant_health" => 16262179,
        "instant_damage" => 11101546,
        "jump_boost" => 16646020,
        "nausea" => 5578058,
        "regeneration" => 13458603,
        "resistance" => 9520880,
        "fire_resistance" => 16750848,
        "water_breathing" => 10017472,
        "invisibility" => 16185078,
        "blindness" => 2039587,
        "night_vision" => 12779366,
        "hunger" => 5797459,
        "weakness" => 4738376,
        "poison" => 8889187,
        "wither" => 7561558,
        "health_boost" => 16284963,
        "absorption" => 2445989,
        "saturation" => 16262179,
        "glowing" => 9740385,
        "levitation" => 13565951,
        "luck" => 5882118,
        "unluck" => 12624973,
        "slow_falling" => 15978425,
        "conduit_power" => 1950417,
        "dolphins_grace" => 8954814,
        "bad_omen" => 745784,
        "hero_of_the_village" => 4521796,
        "darkness" => 2696993,
        "trial_omen" => 1484454,
        "raid_omen" => 14565464,
        "wind_charged" => 12438015,
        "weaving" => 7891290,
        "oozing" => 10092451,
        "infested" => 9214860,
        "breath_of_the_nautilus" => 65518,
        "freezing" => 10415854,
        _ => 0,
    }
}

/// Particle of one running effect.
pub fn effect_particle(effect: i32, ambient: bool) -> Option<Particle> {
    let name = MOB_EFFECT.name(effect as u32)?;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    // The omens and freezing show their own particle.
    if matches!(short, "trial_omen" | "raid_omen" | "freezing") {
        return Some(Particle {
            kind: PARTICLE_TYPE.id(name)? as i32,
            options: ParticleOptions::None,
        });
    }
    let alpha = if ambient { AMBIENT_ALPHA } else { 255 };
    let argb = (alpha << 24 | (effect_color(short) as u32 & 0xff_ffff)) as i32;
    Some(Particle {
        kind: PARTICLE_TYPE.id("minecraft:entity_effect")? as i32,
        options: ParticleOptions::Color(argb),
    })
}

/// Sound an effect plays where it lands.
pub fn added_sound(name: &str) -> Option<String> {
    matches!(name, "bad_omen" | "trial_omen" | "raid_omen" | "freezing")
        .then(|| format!("minecraft:event.mob_effect.{name}"))
}

/// Particle list and ambience flag of a set of effects given as id, ambient and visible.
pub fn effect_particles(effects: impl Iterator<Item = (i32, bool, bool)>) -> (Vec<Particle>, bool) {
    let mut list = Vec::new();
    let mut all_ambient = true;
    for (id, ambient, visible) in effects {
        if !visible {
            continue;
        }
        all_ambient &= ambient;
        list.extend(effect_particle(id, ambient));
    }
    (list, all_ambient)
}

/// Attribute changes of an effect per level.
pub fn effect_modifiers(name: &str) -> &'static [(&'static str, f64, u8)] {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "speed" => &[("movement_speed", 0.2f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "slowness" => &[("movement_speed", -0.15f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "haste" => &[("attack_speed", 0.1f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "mining_fatigue" => &[("attack_speed", -0.1f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "strength" => &[("attack_damage", 3.0, ADD_VALUE)],
        "weakness" => &[("attack_damage", -4.0, ADD_VALUE)],
        "jump_boost" => &[("safe_fall_distance", 1.0, ADD_VALUE)],
        "health_boost" => &[("max_health", 4.0, ADD_VALUE)],
        "absorption" => &[("max_absorption", 4.0, ADD_VALUE)],
        "invisibility" => &[("waypoint_transmit_range", -1.0, ADD_MULTIPLIED_TOTAL)],
        "luck" => &[("luck", 1.0, ADD_VALUE)],
        "unluck" => &[("luck", -1.0, ADD_VALUE)],
        _ => &[],
    }
}

/// Id of the modifier an effect puts on an attribute.
pub fn effect_modifier_id(name: &str) -> String {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "invisibility" => "minecraft:effect.waypoint_transmit_range_hide".into(),
        short => format!("minecraft:effect.{short}"),
    }
}

impl<P> Entity<P> {
    /// Puts the attribute changes of a running effect on a mob.
    pub(crate) fn apply_effect_modifiers(&mut self, effect: i32) {
        let Some(f) = self.mob_effects.iter().find(|f| f.effect == effect) else {
            return;
        };
        let (name, level) = (f.name(), f64::from(f.amplifier + 1));
        for &(attr, amount, op) in effect_modifiers(name) {
            if self.mob_attribute(attr).is_some() {
                let m = Modifier {
                    id: effect_modifier_id(name),
                    amount: amount * level,
                    op,
                };
                self.add_mob_permanent_modifier(attr, m);
            }
        }
    }

    /// Takes the attribute changes of an effect off a mob.
    pub(crate) fn drop_effect_modifiers(&mut self, effect: i32) {
        let name = MOB_EFFECT.name(effect as u32).unwrap_or("");
        for &(attr, _, _) in effect_modifiers(name) {
            self.remove_mob_modifier(attr, &effect_modifier_id(name));
            if attr == "max_absorption" {
                self.set_absorption(self.absorption());
            }
        }
    }

    /// Refreshes the effect particles, ambience and invisibility of a mob after its effects change.
    pub fn sync_mob_effects(&mut self) {
        if self.mob().is_none() {
            return;
        }
        let invisible = MOB_EFFECT
            .id("minecraft:invisibility")
            .is_some_and(|i| self.mob_effects.iter().any(|f| f.effect == i as i32));
        // The saved Glowing tag keeps the outline on.
        let tagged = matches!(
            self.nbt_rest.as_ref().and_then(|r| r.get("Glowing")),
            Some(magnetite_nbt::Tag::Byte(1))
        );
        let glowing = tagged
            || MOB_EFFECT
                .id("minecraft:glowing")
                .is_some_and(|i| self.mob_effects.iter().any(|f| f.effect == i as i32));
        let (list, ambient) = effect_particles(
            self.mob_effects
                .iter()
                .map(|f| (f.effect, f.ambient, f.visible)),
        );
        self.meta
            .set(le::DATA_EFFECT_PARTICLES.index, MetaValue::Particles(list));
        self.meta.set(
            le::DATA_EFFECT_AMBIENCE_ID.index,
            MetaValue::Boolean(ambient),
        );
        let kept = self.plugin.as_ref().is_some_and(|p| p.invisible);
        self.set_shared_flag(5, invisible || kept);
        self.set_shared_flag(6, glowing);
    }

    /// Plays the sound of an effect that just landed on a mob unless it is silent.
    pub fn play_effect_added(&mut self, effect: i32, fx: &mut Vec<crate::entity::Effect>) {
        let Some(name) = MOB_EFFECT.name(effect as u32) else {
            return;
        };
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        if let Some(sound) = added_sound(short)
            && !self.is_silent()
        {
            self.play_sound(&sound, 1.0, 1.0, fx);
        }
    }

    /// True if a mob has a running effect by name such as minecraft:weakness.
    pub fn has_mob_effect(&self, name: &str) -> bool {
        if self.mob_effects.is_empty() {
            return false;
        }
        MOB_EFFECT
            .id(name)
            .is_some_and(|i| self.mob_effects.iter().any(|f| f.effect == i as i32))
    }

    /// Level of a running effect of a mob.
    pub fn mob_effect_level(&self, name: &str) -> i32 {
        if self.mob_effects.is_empty() {
            return 0;
        }
        let Some(id) = MOB_EFFECT.id(name) else {
            return 0;
        };
        let running = self.mob_effects.iter().find(|f| f.effect == id as i32);
        running.map_or(0, |f| f.amplifier + 1)
    }

    /// Removes a running mob effect by name.
    pub fn remove_mob_effect(&mut self, name: &str) -> bool {
        let Some(id) = MOB_EFFECT.id(name) else {
            return false;
        };
        let before = self.mob_effects.len();
        self.mob_effects.retain(|f| f.effect != id as i32);
        let removed = self.mob_effects.len() != before;
        if removed {
            self.drop_effect_modifiers(id as i32);
            self.sync_mob_effects();
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_effects_use_faint_particles() {
        let speed = MOB_EFFECT.id("minecraft:speed").unwrap() as i32;
        let trial = MOB_EFFECT.id("minecraft:trial_omen").unwrap() as i32;
        let (list, ambient) = effect_particles([(speed, true, true)].into_iter());
        assert!(ambient);
        assert_eq!(
            list[0].options,
            ParticleOptions::Color((38u32 << 24 | 3402751) as i32)
        );
        let (list, ambient) =
            effect_particles([(speed, false, true), (trial, false, true)].into_iter());
        assert!(!ambient && list.len() == 2);
        assert_eq!(list[1].options, ParticleOptions::None);
        let (list, ambient) = effect_particles([(speed, false, false)].into_iter());
        assert!(list.is_empty() && ambient);
    }
}

#[cfg(test)]
#[path = "effect_change_tests.rs"]
mod change_tests;
