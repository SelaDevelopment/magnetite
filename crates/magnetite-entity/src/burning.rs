// Fire and damage of entities that are no mobs, players or armor stands.

use crate::Body;
use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::entity_events::{Burner, Who, combust, listening_combust};
use crate::ext::Ext;
use crate::item_info;
use crate::math::mth;
use crate::missile::Missile;
use crate::thing::ThingKind;
use magnetite_nbt::Tag;

// Save field of the ticks an entity stays safe.
const SHIELD: &str = "invulnerable_time";

impl<P> Entity<P> {
    /// True when fire does nothing to this entity.
    pub fn fireproof(&self) -> bool {
        self.kind.fire_immune
            || self.kind.name == "minecraft:creaking" && self.creaking_home().is_some()
            || self
                .item()
                .is_some_and(|i| item_info::resists(&i.stack, &DamageSource::named("in_fire")))
    }

    /// Sets an entity that is no mob on fire through the combust event.
    pub fn combust_thing(&mut self, ticks: i32, by: Burner<'_>, lava: bool) {
        let Some(left) = self.burn_ticks() else {
            return;
        };
        if self.fireproof() {
            return;
        }
        // Lava asks only when nothing burns yet.
        let asks = listening_combust() && !(lava && left > 0);
        let ticks = if asks {
            match combust(Who::of(self), ticks as f32 / 20.0, by) {
                Some(s) => mth::floor(f64::from(s * 20.0)),
                None => return,
            }
        } else {
            ticks
        };
        if ticks > left {
            self.set_burn(ticks);
        }
    }

    /// Adds the one tick of fire a lightning strike gives.
    pub fn singe(&mut self) {
        if let Some(m) = self.mob_mut() {
            m.x.fire_ticks += 1;
        } else if let Some(left) = self.burn_ticks() {
            self.set_burn(left + 1);
        }
    }

    /// Plays the hiss of a fire that water or rain put out. It rests for a second.
    pub fn hiss_out(&mut self, fx: &mut Vec<Effect>) {
        if self.age < self.hiss_from {
            return;
        }
        self.hiss_from = self.age.saturating_add(20);
        let pitch = 1.6 + (self.rng.next_float() - self.rng.next_float()) * 0.4;
        self.play_sound("minecraft:entity.generic.extinguish_fire", 0.7, pitch, fx);
    }

    /// Burns one tick down and hurts once every second.
    pub(crate) fn tick_burn(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.shield(self.shield_left() - 1);
        if self.burn <= 0 {
            return;
        }
        let fireproof = self.fireproof();
        if fireproof || self.wet(level) {
            self.set_burn(0);
            if !fireproof {
                self.hiss_out(fx);
            }
            return;
        }
        if self.burn % 20 == 0 && !self.in_lava {
            let src = DamageSource::plain("minecraft:on_fire");
            self.hurt(&src, 1.0, level.tick(), fx);
        }
        self.set_burn(self.burn - 1);
    }

    /// True in water or rain.
    pub(crate) fn wet(&self, level: &impl Level) -> bool {
        let (x, z) = (mth::floor(self.pos.x), mth::floor(self.pos.z));
        let top = mth::floor(self.pos.y + f64::from(self.kind.height));
        self.in_water || level.rain_at(x, mth::floor(self.pos.y), z) || level.rain_at(x, top, z)
    }

    // Ticks an entity that is no mob stays safe.
    fn shield_left(&self) -> i32 {
        let left = self.kept(SHIELD).and_then(Tag::as_i64);
        left.map_or(0, |t| t as i32)
    }

    /// Keeps an item or thing safe for some ticks.
    pub(crate) fn shield(&mut self, ticks: i32) {
        if ticks > 0 {
            self.set_kept(SHIELD, Some(Tag::Int(ticks)));
        } else if self.kept(SHIELD).is_some() {
            self.set_kept(SHIELD, None);
        }
    }

    /// Plays the sound of a hit by a lava block.
    pub fn lava_hiss(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        if src.note.block.is_none() || src.kind != DamageSource::kind_of("minecraft:lava") {
            return;
        }
        // An item that lasts hisses only now and then.
        if self.item().is_some_and(|i| i.health > 0) && !self.age.is_multiple_of(10) {
            return;
        }
        let pitch = 2.0 + self.rng.next_float() * 0.4;
        self.play_sound("minecraft:entity.generic.burn", 0.4, pitch, fx);
    }

    /// True when the kind of entity takes no harm from a kind of damage.
    pub fn unharmed_by(&self, src: &DamageSource) -> bool {
        src.is("minecraft:is_fire") && self.fireproof()
            || src.is("minecraft:is_fall")
                && crate::ext::in_entity_tag(self.kind.id, "minecraft:fall_damage_immune")
    }

    /// True for an entity marked as invulnerable that is no mob.
    pub(crate) fn marked_invulnerable(&self) -> bool {
        let marks = self.nbt_rest.as_ref();
        marks
            .and_then(|r| r.get("Invulnerable"))
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0)
    }

    /// True when a hit passes an item, orb or thing by.
    pub(crate) fn shrugs_off(&self, src: &DamageSource) -> bool {
        match &self.body {
            Body::Item(i)
                if self.removed || Self::spared(src) || item_info::resists(&i.stack, src) =>
            {
                return true;
            }
            Body::Item(_) | Body::Orb(_) => {}
            Body::Thing(_) if self.stand().is_none() => {}
            _ => return false,
        }
        let reaches = src.creative || src.is("minecraft:bypasses_invulnerability");
        (self.marked_invulnerable() || self.shield_left() > 0) && !reaches || self.unharmed_by(src)
    }

    /// True when plugins hear about a hit on an item or thing before it counts.
    pub(crate) fn asks_damage(&self, src: &DamageSource) -> bool {
        if self.removed {
            return false;
        }
        let kind = match &self.body {
            Body::Item(_) => return true,
            Body::Thing(t) => &t.kind,
            _ => return false,
        };
        match (kind, self.ext()) {
            (ThingKind::Crystal, _) => true,
            (_, Some(Ext::Stand(_))) => !self.stand_ignores(src),
            (_, Some(Ext::Frame(f))) => {
                !f.fixed && !f.item.is_empty() && !src.is("minecraft:is_explosion")
            }
            (_, Some(Ext::Missile(m))) => matches!(**m, Missile::Bullet(_)),
            _ => false,
        }
    }

    /// True when the blocks around this entity act on it.
    pub fn feels_blocks(&self) -> bool {
        !STILL.contains(&self.kind.name) && !self.passes_blocks()
    }
}

// Entities that never look at the blocks they are in.
const STILL: [&str; 15] = [
    "minecraft:area_effect_cloud",
    "minecraft:block_display",
    "minecraft:cushion",
    "minecraft:evoker_fangs",
    "minecraft:eye_of_ender",
    "minecraft:glow_item_frame",
    "minecraft:interaction",
    "minecraft:item_display",
    "minecraft:item_frame",
    "minecraft:leash_knot",
    "minecraft:lightning_bolt",
    "minecraft:marker",
    "minecraft:ominous_item_spawner",
    "minecraft:painting",
    "minecraft:text_display",
];

#[cfg(test)]
#[path = "burning_tests.rs"]
mod tests;
