// Hoglin and zoglin hits.

use crate::entity::{Effect, Entity, Level};
use crate::math::{Rng, Vec3, mth};
use magnetite_data::entity_data::zoglin::DATA_BABY_ID;
use magnetite_protocol::types::MetaValue;

/// Attack damage base of a baby hoglin or zoglin.
const BABY_ATTACK: f64 = 0.5;

/// Attack damage base of a grown hoglin.
const ADULT_ATTACK: f64 = 6.0;

/// Attack knockback of hoglins and zoglins.
const ATTACK_KNOCKBACK: f64 = 1.0;

impl<P> Entity<P> {
    fn hoglin_like(&self) -> bool {
        matches!(self.kind.name, "minecraft:hoglin" | "minecraft:zoglin")
    }

    /// True for a baby hoglin or zoglin.
    pub fn hoglin_baby(&self) -> bool {
        match self.kind.name {
            "minecraft:zoglin" => matches!(
                self.meta.get(DATA_BABY_ID.index),
                Some(MetaValue::Boolean(true))
            ),
            _ => self.mob().is_some_and(|m| m.x.age < 0),
        }
    }

    // Sets the attack damage base.
    fn set_attack_base(&mut self, v: f64) {
        if self.mob().is_some_and(|m| m.attrs.is_some()) {
            self.set_mob_attribute_base("attack_damage", v);
        } else if let Some(m) = self.mob_mut() {
            m.x.attack = v as f32;
        }
    }

    /// A hoglin turned baby or adult and takes the matching bite.
    pub(crate) fn hoglin_age_boundary(&mut self) {
        let base = if self.hoglin_baby() {
            BABY_ATTACK
        } else {
            ADULT_ATTACK
        };
        self.set_attack_base(base);
    }

    /// Turns a new zoglin into a baby.
    pub fn zoglin_born_young(&mut self) {
        self.meta.set(DATA_BABY_ID.index, MetaValue::Boolean(true));
        self.zoglin_loaded();
    }

    /// A loaded baby zoglin bites softly.
    pub(crate) fn zoglin_loaded(&mut self) {
        if self.kind.name == "minecraft:zoglin" && self.hoglin_baby() {
            self.set_attack_base(BABY_ATTACK);
        }
    }

    /// Ticks between two hits of a hoglin or zoglin.
    pub(crate) fn hoglin_pause(&self) -> Option<i32> {
        let pause = if self.hoglin_baby() { 15 } else { 40 };
        self.hoglin_like().then_some(pause)
    }

    /// Damage of a hoglin or zoglin hit.
    pub(crate) fn hoglin_damage(&mut self, attack: f32, level: &impl Level) -> f32 {
        let whole = attack as i32;
        if self.hoglin_baby() || whole <= 0 {
            attack
        } else {
            attack / 2.0 + self.level_draw(level, |r| r.next_int(whole)) as f32
        }
    }

    /// Push an adult hoglin or zoglin gives its target.
    pub fn hoglin_throw(&self, target: Vec3, resistance: f64, rng: &mut Rng) -> Option<Vec3> {
        if !self.hoglin_like() || self.hoglin_baby() {
            return None;
        }
        let power = ATTACK_KNOCKBACK - resistance;
        if power <= 0.0 {
            return None;
        }
        let (xd, zd) = (target.x - self.pos.x, target.z - self.pos.z);
        // Vanilla turns the push by this many radians.
        let angle = (rng.next_int(21) - 10) as f32;
        let scale = power * f64::from(rng.next_float() * 0.5 + 0.2);
        let h = Vec3::new(xd, 0.0, zd).normalize() * scale;
        let (cos, sin) = (
            f64::from(mth::cos(f64::from(angle))),
            f64::from(mth::sin(f64::from(angle))),
        );
        let up = power * f64::from(rng.next_float()) * 0.5;
        Some(Vec3::new(h.x * cos + h.z * sin, up, h.z * cos - h.x * sin))
    }

    /// A shield stopped this attacker. Returns the push for the defender.
    pub fn shield_blocked(
        &mut self,
        defender: Vec3,
        resistance: f64,
        level_rng: &mut Rng,
        fx: &mut Vec<Effect>,
    ) -> Option<Vec3> {
        match self.kind.name {
            "minecraft:ravager" => self.ravager_blocked(defender, fx),
            "minecraft:hoglin" | "minecraft:zoglin" => {
                self.hoglin_throw(defender, resistance, level_rng)
            }
            _ => None,
        }
    }
}
