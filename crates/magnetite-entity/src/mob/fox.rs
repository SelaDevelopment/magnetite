// Foxes sit down to look around and sleep through the day.

use super::drowned::bright_outside;
use super::goals::reduced;
use crate::entity::{Effect, Entity, Level, NearEntity, is_living_kind, kind_name};
use crate::math::{Aabb, Vec3};
use magnetite_data::entity_data::fox;
use magnetite_protocol::types::MetaValue;

pub(super) const SITS: i8 = 1;
pub(super) const CROUCHES: i8 = 4;
pub(super) const INTERESTED: i8 = 8;
pub(super) const POUNCES: i8 = 16;
pub(super) const SLEEPS: i8 = 32;
pub(super) const FACEPLANTED: i8 = 64;
const DEFENDS: i8 = i8::MIN;
/// Longest wait before a fox sleeps.
const SLEEP_WAIT: i32 = 140;

/// A fox sits down and looks around.
#[derive(Debug, Clone, Copy, Default)]
pub struct Perch {
    at: [f64; 2],
    time: i32,
    looks: i32,
}

/// A fox sleeps by day under a roof.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sleep {
    // Nothing before the fox first thought of sleep.
    wait: Option<i32>,
}

// What a fox keeps an eye on.
fn alarms(level: &impl Level, n: &NearEntity) -> bool {
    let name = kind_name(n.kind);
    match name {
        _ if !n.alive || !is_living_kind(n.kind) => false,
        "minecraft:fox" | "minecraft:armor_stand" => false,
        "minecraft:chicken" | "minecraft:rabbit" => true,
        "minecraft:wolf" | "minecraft:cat" | "minecraft:parrot" => !level.tamed(n.id),
        _ if n.is_player => n.attackable && !level.quiet(n.id),
        _ => true,
    }
}

impl Perch {
    fn turn<P>(&mut self, e: &mut Entity<P>) {
        let a = std::f64::consts::TAU * e.rng.next_double();
        self.at = [a.cos(), a.sin()];
        self.time = reduced(80 + e.rng.next_int(20));
    }

    pub(crate) fn can_use<P>(&self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let calm = e.m().last_hurt_by.is_none() && e.rng.next_float() < 0.02;
        calm && !e.fox_flag(SLEEPS)
            && e.m().x.target.is_none()
            && e.m().nav.is_done()
            && !e.fox_flag(CROUCHES | POUNCES)
            && !e.fox_alert(level)
    }

    pub(crate) fn can_continue(&self) -> bool {
        self.looks > 0
    }

    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>) {
        self.turn(e);
        self.looks = 2 + e.rng.next_int(3);
        e.fox_sit(true);
        e.m().nav.stop();
    }

    pub(crate) fn stop<P>(&self, e: &mut Entity<P>) {
        e.fox_sit(false);
    }

    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>) {
        self.time -= 1;
        if self.time <= 0 {
            self.looks -= 1;
            self.turn(e);
        }
        let eye = e.pos.y + e.eye_height();
        let at = Vec3::new(e.pos.x + self.at[0], eye, e.pos.z + self.at[1]);
        e.m().look.set_look_at(at);
    }
}

impl Sleep {
    fn tired<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let wait = match self.wait {
            Some(w) => w,
            None => e.rng.next_int(reduced(SLEEP_WAIT)),
        };
        self.wait = Some((wait - 1).max(0));
        wait <= 0 && bright_outside(e.dim, level) && e.fox_roof(level) && !e.fox_alert(level)
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let m = e.m();
        let still = m.xxa == 0.0 && m.zza == 0.0;
        still && (self.tired(e, level) || e.fox_flag(SLEEPS))
    }

    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        self.tired(e, level)
    }

    pub(crate) fn start<P>(&self, e: &mut Entity<P>) {
        e.fox_sit(false);
        e.fox_mark(CROUCHES | INTERESTED, false);
        e.fox_mark(SLEEPS, true);
        let m = e.m();
        m.jumping = false;
        m.nav.stop();
    }

    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>) {
        self.wait = Some(e.rng.next_int(reduced(SLEEP_WAIT)));
        e.fox_clear();
    }
}

impl<P> Entity<P> {
    pub(super) fn fox_flags(&self) -> i8 {
        match self.meta.get(fox::DATA_FLAGS_ID.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    pub(super) fn fox_flag(&self, bit: i8) -> bool {
        self.fox_flags() & bit != 0
    }

    /// True while a fox defends someone it trusts.
    pub(super) fn fox_defends(&self) -> bool {
        self.fox_flag(DEFENDS)
    }

    /// True for a fox that does not bite now.
    pub(super) fn fox_rests(&self) -> bool {
        self.fox_flag(SITS | SLEEPS | CROUCHES | FACEPLANTED)
    }

    /// True for an entity a fox trusts.
    pub(super) fn fox_trusts(&self, who: uuid::Uuid) -> bool {
        [fox::DATA_TRUSTED_ID_0, fox::DATA_TRUSTED_ID_1]
            .iter()
            .any(|s| {
                let one = self.meta.get(s.index);
                matches!(one, Some(MetaValue::OptionalLivingEntity(Some(u))) if *u == who)
            })
    }

    pub(super) fn fox_mark(&mut self, bits: i8, on: bool) {
        let old = self.fox_flags();
        let new = if on { old | bits } else { old & !bits };
        if new != old {
            self.meta
                .set(fox::DATA_FLAGS_ID.index, MetaValue::Byte(new));
        }
    }

    // Sits a fox down or lets it stand unless plugins refuse.
    pub(super) fn fox_sit(&mut self, on: bool) {
        if self.fox_flag(SITS) != on && !crate::body_hooks::sit(self, on) {
            self.fox_mark(SITS, on);
        }
    }

    /// A fox stands up awake.
    pub(super) fn fox_clear(&mut self) {
        self.fox_sit(false);
        self.fox_mark(
            CROUCHES | INTERESTED | SLEEPS | FACEPLANTED | DEFENDS,
            false,
        );
    }

    fn fox_alert(&self, level: &impl Level) -> bool {
        let b = self.bbox();
        let wide = Vec3::new(12.0, 6.0, 12.0);
        let mut near = Vec::new();
        level.entities_near(&Aabb::new(b.min - wide, b.max + wide), &mut near);
        near.iter()
            .any(|n| n.id != self.id && n.pos.distance_sqr(self.pos) <= 144.0 && alarms(level, n))
    }

    fn fox_roof(&self, level: &impl Level) -> bool {
        let [x, _, z] = self.block_pos();
        let y = self.bbox().max.y.floor() as i32;
        let grass = kind_of_block(level.block(x, y - 1, z)) == "minecraft:grass_block";
        !level.sees_sky(x, y, z) && (grass || level.brightness(x, y, z) >= 0.5)
    }

    /// A fox stops defending anyone.
    pub(super) fn fox_calm(&mut self) {
        self.fox_mark(DEFENDS, false);
    }

    /// A fox rises to defend someone it trusts.
    pub(super) fn fox_defend(&mut self, fx: &mut Vec<Effect>) {
        self.play_sound("minecraft:entity.fox.aggro", 1.0, 1.0, fx);
        self.fox_mark(DEFENDS, true);
        self.fox_mark(SLEEPS, false);
    }

    /// Those a fox trusts.
    pub(super) fn fox_friends(&self) -> impl Iterator<Item = uuid::Uuid> + '_ {
        let slots = [fox::DATA_TRUSTED_ID_0, fox::DATA_TRUSTED_ID_1];
        slots
            .into_iter()
            .filter_map(|s| match self.meta.get(s.index) {
                Some(MetaValue::OptionalLivingEntity(id)) => *id,
                _ => None,
            })
    }

    /// Gives a loaded fox those it trusts.
    pub(super) fn load_fox_friends(&mut self, friends: impl Iterator<Item = uuid::Uuid>) {
        let slots = [fox::DATA_TRUSTED_ID_0, fox::DATA_TRUSTED_ID_1];
        for (slot, who) in slots.into_iter().zip(friends) {
            self.meta
                .init(slot.index, MetaValue::OptionalLivingEntity(Some(who)));
        }
    }

    /// True for a fox with white fur.
    pub(super) fn snow_fox(&self) -> bool {
        let kind = self.meta.get(fox::DATA_TYPE_ID.index);
        matches!(kind, Some(MetaValue::Int(1)))
    }

    /// Water, prey and thunder wake a fox.
    pub(super) fn fox_stir(&mut self, level: &impl Level) {
        if self.in_water || self.m().x.target.is_some() || level.thundering() {
            self.fox_mark(SLEEPS, false);
        }
        if self.in_water || self.fox_flag(SLEEPS) {
            self.fox_sit(false);
        }
    }
}

fn kind_of_block(state: u32) -> &'static str {
    magnetite_data::blocks::block_of_state(state).map_or("", |b| b.name)
}

#[cfg(test)]
#[path = "fox_tests.rs"]
mod tests;
