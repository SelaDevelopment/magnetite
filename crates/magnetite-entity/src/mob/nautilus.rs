// Nautilus and zombie nautilus food.

use super::equip::SADDLE;
use super::sulfur::item_in_tag;
use crate::entity::{Effect, Entity, Level};
use crate::gameevent::GameEvent;
use crate::math::Vec3;
use crate::potion::{EffectApply, EffectSpec};
use magnetite_data::entity_data::{abstract_nautilus, tamable_animal};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Ticks between two dashes.
const DASH_COOLDOWN: i32 = 40;
/// The dash flag drops once the cooldown falls below this.
const DASH_SHOWN: i32 = 35;
/// Ticks of the breath effect a rider gets.
const BREATH_TICKS: i32 = 60;
/// Game ticks between two refreshes of the breath effect.
const BREATH_REFRESH: i64 = 40;

/// Radius of the home of a leashed mob.
const LEASH_HOME: i32 = 5;

/// Dash cooldown and home of a nautilus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NautilusState {
    /// Ticks until the nautilus may dash again.
    pub dash_cooldown: i32,
    /// Block and radius it stays within.
    pub home: Option<([i32; 3], i32)>,
    /// Ticks until it looks for other mobs to attack.
    pub peace: i32,
    /// Ticks until it may charge again.
    pub charge_rest: i32,
}

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| i64::from(a[i] - b[i]).pow(2)).sum()
}

/// True for the bucketed fish a nautilus eats out of the bucket.
pub fn nautilus_bucket_food(item: &ItemStack) -> bool {
    !item.is_empty() && item_in_tag("minecraft:nautilus_bucket_food", item.item)
}

impl<P> Entity<P> {
    /// True for nautiluses and zombie nautiluses.
    pub fn is_nautilus(&self) -> bool {
        matches!(
            self.kind.name,
            "minecraft:nautilus" | "minecraft:zombie_nautilus"
        )
    }

    fn nautilus(&mut self) -> &mut NautilusState {
        self.m().x.nautilus.get_or_insert_with(Box::default)
    }

    /// True when a nautilus has been tamed.
    pub fn nautilus_tame(&self) -> bool {
        matches!(
            self.meta.get(tamable_animal::DATA_FLAGS_ID.index),
            Some(MetaValue::Byte(b)) if b & 4 != 0
        )
    }

    fn nautilus_baby(&self) -> bool {
        self.mob().is_some_and(|m| m.x.age < 0)
    }

    /// True when an item feeds the nautilus.
    pub fn nautilus_food(&self, item: &ItemStack) -> bool {
        if item.is_empty() {
            return false;
        }
        let tag = if !self.nautilus_tame() && !self.nautilus_baby() {
            "minecraft:nautilus_taming_items"
        } else {
            "minecraft:nautilus_food"
        };
        item_in_tag(tag, item.item)
    }

    /// True when a nautilus wears a saddle.
    pub fn nautilus_saddled(&self) -> bool {
        let saddle = self.equipment(SADDLE);
        crate::item_info::equip_slot(&saddle) == Some("saddle")
    }

    /// True while the nautilus may wear a saddle and armor.
    pub fn nautilus_can_use_slot(&self) -> bool {
        self.is_alive() && !self.nautilus_baby() && self.nautilus_tame()
    }

    // Eyes below the water surface.
    fn nautilus_under_water(&self) -> bool {
        self.in_water && self.water_height > self.eye_height() - 0.11111111
    }

    /// Sound of a saddle put on.
    pub(crate) fn nautilus_saddle_sound(&self) -> &'static str {
        if self.nautilus_under_water() {
            "minecraft:item.nautilus_saddle_underwater_equip"
        } else {
            "minecraft:item.nautilus_saddle_equip"
        }
    }

    // Voice pitch with the higher baby voice.
    fn nautilus_pitch(&mut self) -> f32 {
        let base = if self.nautilus_baby() { 1.5 } else { 1.0 };
        (self.rng.next_float() - self.rng.next_float()) * 0.2 + base
    }

    // A dash sound.
    fn nautilus_sound(&mut self, what: &str, fx: &mut Vec<Effect>) {
        let land = if self.nautilus_under_water() {
            ""
        } else {
            "_land"
        };
        let name = format!(
            "{}.{what}{land}",
            self.kind.name.replacen(':', ":entity.", 1)
        );
        let pitch = self.nautilus_pitch();
        self.play_sound(&name, 1.0, pitch, fx);
    }

    /// Eating sound of a nautilus.
    pub fn nautilus_eat_sound(&mut self, fx: &mut Vec<Effect>) {
        let name = if self.kind.name == "minecraft:zombie_nautilus" {
            "minecraft:entity.zombie_nautilus.eat"
        } else if self.nautilus_baby() {
            "minecraft:entity.baby_nautilus.eat"
        } else {
            "minecraft:entity.nautilus.eat"
        };
        let pitch = self.nautilus_pitch();
        self.play_sound(name, 1.0, pitch, fx);
    }

    /// True while the dash flag is up.
    pub fn nautilus_dashing(&self) -> bool {
        matches!(
            self.meta.get(abstract_nautilus::DASH.index),
            Some(MetaValue::Boolean(true))
        )
    }

    // A change of the dash flag starts the cooldown.
    fn set_nautilus_dashing(&mut self, on: bool) {
        if self.nautilus_dashing() == on {
            return;
        }
        self.meta
            .set(abstract_nautilus::DASH.index, MetaValue::Boolean(on));
        let s = self.nautilus();
        if s.dash_cooldown == 0 {
            s.dash_cooldown = DASH_COOLDOWN;
        }
    }

    /// Ticks until the nautilus may dash again.
    pub fn nautilus_dash_cooldown(&self) -> i32 {
        self.mob()
            .and_then(|m| m.x.nautilus.as_ref())
            .map_or(0, |s| s.dash_cooldown)
    }

    /// Ticks until a nautilus may charge again.
    pub(super) fn charge_rest(&self) -> i32 {
        let state = self.mob().and_then(|m| m.x.nautilus.as_ref());
        state.map_or(0, |s| s.charge_rest)
    }

    /// Keeps a nautilus from charging for some ticks.
    pub(super) fn rest_from_charge(&mut self, ticks: i32) {
        self.nautilus().charge_rest = ticks;
    }

    /// Makes a nautilus leave other mobs alone for a while.
    pub fn calm_nautilus(&mut self) {
        self.nautilus().peace = 2400 + self.rng.next_int(1201);
    }

    /// True once in a while when a nautilus looks for other mobs to attack.
    pub(super) fn nautilus_hunts(&mut self) -> bool {
        let hunts = self.nautilus().peace <= 0;
        if hunts {
            self.calm_nautilus();
        }
        hunts
    }

    /// The rider started a jump.
    pub fn nautilus_start_dash(&mut self, data: i32, fx: &mut Vec<Effect>) -> bool {
        if !self.is_nautilus() || !self.nautilus_saddled() || data <= 0 {
            return false;
        }
        self.nautilus_sound("dash", fx);
        self.game_event(GameEvent::EntityAction, fx);
        self.set_nautilus_dashing(true);
        true
    }

    /// Home block and radius of a nautilus.
    pub fn nautilus_home(&self) -> Option<([i32; 3], i32)> {
        self.mob()?.x.nautilus.as_ref()?.home
    }

    /// Sets or clears the home of a nautilus.
    pub fn set_nautilus_home(&mut self, home: Option<([i32; 3], i32)>) {
        if home.is_none() && self.nautilus_home().is_none() {
            return;
        }
        self.nautilus().home = home;
    }

    /// True when a block lies inside the home radius or there is no home.
    pub fn nautilus_within_home(&self, p: [i32; 3]) -> bool {
        self.nautilus_home()
            .is_none_or(|(h, r)| dist_sqr(h, p) < i64::from(r) * i64::from(r))
    }

    /// True when the home is near enough to limit a random spot.
    pub fn nautilus_restricted(&self, horizontal: f64) -> bool {
        self.nautilus_home().is_some_and(|(h, r)| {
            let c = Vec3::new(h[0] as f64 + 0.5, h[1] as f64 + 0.5, h[2] as f64 + 0.5);
            let d = f64::from(r) + horizontal + 1.0;
            c.distance_sqr(self.pos) < d * d
        })
    }

    // Radius of the home a tamed nautilus keeps.
    fn nautilus_restriction_radius(&self) -> i32 {
        if !self.nautilus_baby() && !self.nautilus_saddled() {
            32
        } else {
            16
        }
    }

    /// A tamed nautilus that is free makes its spot home once it strays.
    pub(crate) fn nautilus_check_restriction(&mut self) {
        if self.leash.is_some() || !self.passengers.is_empty() || !self.nautilus_tame() {
            return;
        }
        let radius = self.nautilus_restriction_radius();
        let here = crate::gameevent::containing(self.pos.to_array());
        let near = |h: [i32; 3]| dist_sqr(h, here) < i64::from(radius + 8).pow(2);
        let keep = self
            .nautilus_home()
            .is_some_and(|(h, r)| near(h) && r == radius);
        if !keep {
            self.set_nautilus_home(Some((here, radius)));
        }
    }

    /// A leashed nautilus stays near the holder.
    pub(crate) fn nautilus_leashed_to(&mut self, holder: Vec3) {
        if self.is_nautilus() {
            let at = crate::gameevent::containing(holder.to_array());
            self.set_nautilus_home(Some((at, LEASH_HOME)));
        }
    }

    /// A nautilus let off the lead has no home until it settles again.
    pub(crate) fn nautilus_unleashed(&mut self) {
        if self.is_nautilus() {
            self.set_nautilus_home(None);
        }
    }

    /// The rider's breath, the dash flag and the dash cooldown.
    pub(crate) fn tick_nautilus(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        // The home check runs ahead of the brain.
        self.nautilus_check_restriction();
        let s = self.nautilus();
        s.peace = (s.peace - 1).max(0);
        s.charge_rest = (s.charge_rest - 1).max(0);
        if self.player_rider
            && let Some(&rider) = self.passengers.first()
        {
            let has = level.has_effect(rider, "breath_of_the_nautilus");
            if (!has || level.game_time() % BREATH_REFRESH == 0)
                && let Some(id) =
                    magnetite_data::registries::MOB_EFFECT.id("breath_of_the_nautilus")
            {
                fx.push(Effect::MobEffect(EffectApply {
                    target: rider,
                    spec: EffectSpec {
                        effect: id as i32,
                        amplifier: 0,
                        duration: BREATH_TICKS,
                        ambient: true,
                        visible: true,
                        icon: true,
                        hidden: None,
                    },
                    scale: 1.0,
                    source: Some(self.id),
                    origin: Some(self.id),
                    cause: crate::entity_events::cause::NAUTILUS,
                }));
            }
        }
        if self.nautilus_dashing() && self.nautilus_dash_cooldown() < DASH_SHOWN {
            self.set_nautilus_dashing(false);
        }
        let left = self.nautilus_dash_cooldown();
        if left > 0 {
            self.nautilus().dash_cooldown = left - 1;
            if left == 1 {
                self.nautilus_sound("dash_ready", fx);
            }
        }
    }
}

#[cfg(test)]
#[path = "nautilus_tests.rs"]
mod tests;
