// Air supply of mobs.

use crate::damage_source::hit_cause;
use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::math::mth;
use crate::physics::BlockView;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::entity as base;
use magnetite_protocol::types::MetaValue;

/// Air of a full breath.
const TOTAL_AIR: i32 = 300;

// How a mob type handles its air beyond the living rule.
#[derive(Clone, Copy, PartialEq)]
enum Breath {
    // Drowns under water unless it may breathe there.
    Lungs,
    // Fish, tadpoles and squids dry out of water.
    Gills,
    // Dries out away from water and rain unless it has no AI.
    Axolotl,
    // Dries out of water unless it has no AI.
    Nautilus,
    // Never loses air.
    Golem,
}

fn breath(name: &str) -> Breath {
    match name {
        "minecraft:cod"
        | "minecraft:salmon"
        | "minecraft:pufferfish"
        | "minecraft:tropical_fish"
        | "minecraft:tadpole"
        | "minecraft:squid"
        | "minecraft:glow_squid" => Breath::Gills,
        "minecraft:axolotl" => Breath::Axolotl,
        "minecraft:nautilus" => Breath::Nautilus,
        "minecraft:iron_golem" => Breath::Golem,
        _ => Breath::Lungs,
    }
}

impl<P> Entity<P> {
    /// Ticks of air left.
    pub fn air_supply(&self) -> i32 {
        match self.meta.get(base::DATA_AIR_SUPPLY_ID.index) {
            Some(MetaValue::Int(a)) => *a,
            _ => self.max_air_supply(),
        }
    }

    fn set_air_supply(&mut self, air: i32) {
        if air == self.air_supply() {
            return;
        }
        // Plugins hear each change and a cancel keeps the old supply.
        let air = if crate::life_events::listening_air() {
            match crate::life_events::air(crate::entity_events::Who::of(self), air) {
                Some(a) => a,
                None => return,
            }
        } else {
            air
        };
        self.meta
            .set(base::DATA_AIR_SUPPLY_ID.index, MetaValue::Int(air));
    }

    /// Gives an axolotl air for a while out of the water.
    pub fn rehydrate(&mut self) {
        const BREATH: i32 = 1800;
        if self.kind.name == "minecraft:axolotl" {
            self.set_air_supply((self.air_supply() + BREATH).min(self.max_air_supply()));
        }
    }

    /// Ticks of air a full breath gives.
    pub fn max_air_supply(&self) -> i32 {
        if let Some(air) = self.plugin_max_air() {
            return air;
        }
        match self.kind.name {
            "minecraft:dolphin" => 4800,
            "minecraft:axolotl" => 6000,
            _ => TOTAL_AIR,
        }
    }

    /// True when the eyes are in water.
    pub fn eyes_in_water(&self, view: &impl BlockView) -> bool {
        self.eyes_in(view, Fluid::Water)
    }

    /// True when the eyes are in a fluid.
    pub fn eyes_in(&self, view: &impl BlockView, fluid: Fluid) -> bool {
        let eye = self.pos.y + self.eye_height();
        let (x, z) = (mth::floor(self.pos.x), mth::floor(self.pos.z));
        let y = mth::floor(eye);
        // The eyes may sit on the top of a full block of water below.
        [y, y - 1].into_iter().any(|by| {
            let state = view.block(x, by, z);
            if blocks::fluid(state) != fluid {
                return false;
            }
            let above = view.block(x, by + 1, z);
            let full = blocks::fluid(above) == fluid
                || blocks::fluid_own_height(state) >= 8.0 / 9.0 && sturdy_bottom(above);
            let top = if full {
                1.0
            } else {
                f64::from(blocks::fluid_own_height(state))
            };
            eye >= f64::from(by) && eye <= f64::from(by) + top
        })
    }

    /// True when the eyes are in water outside a bubble column.
    pub fn under_water(&self, view: &impl BlockView) -> bool {
        if !self.in_water || !self.eyes_in_water(view) {
            return false;
        }
        let eye = mth::floor(self.pos.y + self.eye_height());
        let at = view.block(mth::floor(self.pos.x), eye, mth::floor(self.pos.z));
        blocks::block_of_state(at).is_none_or(|b| b.name != "minecraft:bubble_column")
    }

    // One less air or the same with respiration.
    fn decrease_air(&mut self, air: i32) -> i32 {
        let bonus = self.mob_attribute("oxygen_bonus").map_or(0.0, |(_, v)| v);
        if bonus > 0.0 && self.rng.next_double() >= 1.0 / (bonus + 1.0) {
            air
        } else {
            air - 1
        }
    }

    fn increase_air(&self, air: i32) -> i32 {
        if self.kind.name == "minecraft:dolphin" {
            return self.max_air_supply();
        }
        (air + 4).min(self.max_air_supply())
    }

    /// One tick of the air supply.
    pub(crate) fn tick_air(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let kind = breath(self.kind.name);
        let before = self.air_supply();
        let max = self.max_air_supply();
        if self.under_water(level) {
            let breathes = self.has_mob_effect("water_breathing")
                || self.has_mob_effect("conduit_power")
                || self.has_mob_effect("breath_of_the_nautilus")
                || crate::ext::in_entity_tag(self.kind.id, "minecraft:can_breathe_under_water");
            if !breathes {
                let air = if kind == Breath::Golem {
                    before
                } else {
                    self.decrease_air(before)
                };
                self.set_air_supply(air);
                if self.air_supply() <= -20 {
                    self.set_air_supply(0);
                    self.broadcast_event(67, fx);
                    let drown = DamageSource::plain("minecraft:drown");
                    self.hurt(&drown, 2.0, level.tick(), fx);
                }
            } else if before < max && self.effects_refill_air() {
                let air = self.increase_air(before);
                self.set_air_supply(air);
            }
        } else if before < max {
            let air = self.increase_air(before);
            self.set_air_supply(air);
        }
    }

    /// Dries out a swimmer on land. Takes the air it had when the tick began.
    pub(crate) fn tick_gills(&mut self, before: i32, level: &impl Level, fx: &mut Vec<Effect>) {
        let kind = breath(self.kind.name);
        let no_ai = self.mob().is_some_and(|m| m.x.no_ai);
        let dry = match kind {
            Breath::Gills => Some((!self.in_water, "minecraft:drown")),
            Breath::Axolotl if !no_ai => Some((!self.in_water_or_rain(level), "minecraft:dry_out")),
            Breath::Nautilus if !no_ai => Some((!self.in_water, "minecraft:dry_out")),
            _ => None,
        };
        let Some((out, damage)) = dry else {
            return;
        };
        if out && self.is_alive() {
            self.set_air_supply(before.saturating_sub(1));
            if self.air_supply() <= -20 {
                self.set_air_supply(0);
                let dry = DamageSource::plain(damage).with_cause(hit_cause::DRYOUT);
                self.hurt(&dry, 2.0, level.tick(), fx);
            }
        } else {
            let full = if kind == Breath::Axolotl {
                self.max_air_supply()
            } else {
                TOTAL_AIR
            };
            self.set_air_supply(full);
        }
    }

    // Effects that let air come back under water.
    fn effects_refill_air(&self) -> bool {
        !self.has_mob_effect("breath_of_the_nautilus")
            || self.has_mob_effect("water_breathing")
            || self.has_mob_effect("conduit_power")
    }
}

// A block whose bottom face is fully covered.
fn sturdy_bottom(state: u32) -> bool {
    blocks::collision_boxes(state)
        .iter()
        .any(|b| b[1] <= 0.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0)
}
