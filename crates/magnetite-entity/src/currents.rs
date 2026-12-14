// Flowing water and lava and the entities they push.

use crate::entity::{Entity, Level};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::blocks::{self, Fluid};

/// Speed below which a weak current still gets an entity going.
const REST: f64 = 0.003;
/// Least push of a current on an entity at rest.
const NUDGE: f64 = 0.0045000000000000005;

/// True for the types of boats and rafts, with or without a chest.
pub(crate) fn is_boat(name: &str) -> bool {
    name.ends_with("_boat") || name.ends_with("_raft")
}

impl<P> Entity<P> {
    /// Refreshes fluid contact and adds the push of currents.
    pub(crate) fn base_fluids(&mut self, level: &impl Level) {
        self.update_fluids(level);
        self.keep_dry_in_a_boat(level);
        if (self.in_water || self.in_lava) && self.pushed_by_fluid() {
            self.fluid_currents(level);
        }
    }

    // A rider inside a floating boat touches no water.
    fn keep_dry_in_a_boat(&mut self, level: &impl Level) {
        if !self.in_water && !self.in_lava {
            return;
        }
        let Some((pos, kind)) = self.vehicle.and_then(|v| level.place_of(v)) else {
            return;
        };
        let Some(info) = magnetite_data::entities::by_id(kind).filter(|k| is_boat(k.name)) else {
            return;
        };
        let hull = Aabb::of_entity(pos, info.width, info.height);
        if crate::boat::submerged(level, &hull).is_some() {
            return;
        }
        let mut dry = self.bbox().deflate(0.001);
        if hull.max.y >= dry.max.y {
            self.in_water = false;
            self.in_lava = false;
            self.water_height = 0.0;
            self.lava_height = 0.0;
            return;
        }
        dry.min.y = dry.min.y.max(hull.max.y);
        self.read_fluids(level, &dry);
    }

    // Fish, frogs, turtles and swimming drowned hold against a current.
    fn pushed_by_fluid(&self) -> bool {
        match self.kind.name {
            "minecraft:axolotl"
            | "minecraft:frog"
            | "minecraft:turtle"
            | "minecraft:nautilus"
            | "minecraft:zombie_nautilus"
            | "minecraft:cod"
            | "minecraft:salmon"
            | "minecraft:pufferfish"
            | "minecraft:tropical_fish"
            | "minecraft:tadpole"
            | "minecraft:squid"
            | "minecraft:glow_squid"
            | "minecraft:dolphin" => false,
            "minecraft:drowned" => !self.drowned_swimming(),
            _ => self.thing().is_none_or(|t| !t.stuck_in_ground()),
        }
    }

    // Adds the push of flowing water and lava.
    fn fluid_currents(&mut self, level: &impl Level) {
        let lava_scale = if level.fast_lava() {
            0.007
        } else {
            0.0023333333333333335
        };
        let b = self.bbox();
        let mut push = Vec3::ZERO;
        for (kind, scale) in [(Fluid::Water, 0.014), (Fluid::Lava, lava_scale)] {
            if let Some(current) = current_of(level, &b, kind) {
                push = push + current * scale;
            }
        }
        let old = self.vel;
        let strength = push.length();
        if old.x * old.x + old.z * old.z < REST * REST
            && strength > 9.999999747378752E-6
            && strength < NUDGE
        {
            push = push * (NUDGE / strength);
        }
        self.vel = old + push;
    }
}

// The summed flow of one fluid in a box made a unit push.
fn current_of(level: &impl Level, b: &Aabb, kind: Fluid) -> Option<Vec3> {
    let area = b.deflate(0.001);
    let (x0, x1) = (mth::floor(area.min.x), area.max.x.ceil() as i32 - 1);
    let (y0, y1) = (mth::floor(area.min.y), area.max.y.ceil() as i32 - 1);
    let (z0, z1) = (mth::floor(area.min.z), area.max.z.ceil() as i32 - 1);
    let (mut height, mut sum, mut count) = (0.0f64, Vec3::ZERO, 0);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let state = level.block(x, y, z);
                if blocks::fluid(state) != kind {
                    continue;
                }
                let own = if blocks::fluid(level.block(x, y + 1, z)) == kind {
                    1.0
                } else {
                    f64::from(blocks::fluid_own_height(state))
                };
                let top = f64::from(y) + own;
                if top < area.min.y {
                    continue;
                }
                height = height.max(top - b.min.y);
                let mut flow = level.fluid_flow(x, y, z);
                if height < 0.4 {
                    flow = flow * height;
                }
                sum = sum + flow;
                count += 1;
            }
        }
    }
    (count != 0 && sum.length_sqr() >= 9.999999747378752E-6).then(|| sum.normalize())
}

#[cfg(test)]
#[path = "currents_tests.rs"]
mod tests;
