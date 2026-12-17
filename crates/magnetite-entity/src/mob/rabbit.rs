// How rabbits hop.

use super::control::{Op, walk_tick};
use super::goals::live_target;
use super::living::input_vector;
use crate::attributes::{ADD_VALUE, Modifier};
use crate::entity::{Effect, Entity, Level};
use crate::item_nbt::text_from_tag;
use crate::math::Vec3;
use magnetite_data::entity_data::entity;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;

/// Speed of a rabbit in a panic.
pub(super) const PANIC: f64 = 2.2;
/// Speed of a rabbit that strolls.
const STROLL: f64 = 0.6;
/// Speed of a rabbit in water.
const WET: f64 = 1.5;
/// Ticks between two hops.
const REST: i32 = 10;
/// Ticks between two hops of a rabbit in a panic.
const SHORT_REST: i32 = 3;
/// Ticks of a hop.
const HOP: i32 = 16;
/// Squared distance from which a killer rabbit hops at its target.
const POUNCE: f64 = 16.0;

/// The hops of a rabbit.
#[derive(Debug, Clone, Default)]
pub struct Hops {
    // Ticks until the next one.
    rest: i32,
    // Ticks left of this one.
    left: i32,
    // Stood on the ground a tick ago.
    landed: bool,
    // Speed of the next one.
    speed: f64,
}

impl<P> Entity<P> {
    fn hops_of(&mut self) -> &mut Hops {
        self.m().x.hops.get_or_insert_with(Default::default)
    }

    // Starts a hop.
    fn hop(&mut self, fx: &mut Vec<Effect>) {
        self.hops_of().left = HOP;
        let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0;
        self.play_sound("minecraft:entity.rabbit.jump", 1.0, pitch * 0.8, fx);
    }

    fn pace(&mut self, speed: f64) {
        let speed = if self.in_water { WET } else { speed };
        let m = self.m();
        m.nav.set_speed(speed);
        let wanted = m.move_ctl.wanted;
        m.move_ctl.set_wanted(wanted, speed);
    }

    fn face(&mut self, to: Vec3) {
        let turn = (to.z - self.pos.z).atan2(to.x - self.pos.x);
        self.yaw = (turn * 57.2957763671875) as f32 - 90.0;
    }

    // Where the path goes next.
    fn next_stop(&self) -> Option<Vec3> {
        let (path, index) = self.mob()?.nav.debug_path();
        let n = path.get(index)?;
        let half = f64::from((self.size().width + 1.0) as i32) * 0.5;
        let at = |i: usize| f64::from(n[i]);
        Some(Vec3::new(at(0) + half, at(1), at(2) + half))
    }

    /// A rabbit walks in hops with a rest after each.
    pub(super) fn rabbit_steer(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let floats = self.m().jump_requested;
        let steer = self.m().move_ctl.clone();
        let moves = steer.op == Op::MoveTo;
        let (ground, wet) = (self.on_ground, self.in_water);
        let h = self.hops_of();
        h.left = (h.left - 1).max(0);
        h.rest = (h.rest - 1).max(0);
        if moves && steer.speed_mod > 0.0 {
            h.speed = if wet { WET } else { steer.speed_mod };
        }
        if ground {
            if !h.landed {
                h.left = 0;
                h.rest = if steer.speed_mod < PANIC {
                    REST
                } else {
                    SHORT_REST
                };
            }
            let ready = h.rest == 0;
            let prey = self.pounces_at(level).filter(|_| ready);
            if let Some(to) = prey {
                self.face(to);
                let speed = self.m().move_ctl.speed_mod;
                self.m().move_ctl.set_wanted(to, speed);
                self.hop(fx);
            } else if ready && moves && !floats {
                let to = self.next_stop().unwrap_or(steer.wanted);
                self.face(to);
                self.hop(fx);
            }
        }
        let h = self.hops_of();
        h.landed = ground;
        let (left, speed) = (h.left, h.speed);
        if ground && left == 0 && !floats {
            self.pace(0.0);
        } else if self.m().move_ctl.op != Op::Wait {
            self.pace(speed);
        }
        walk_tick(self, level);
        if self.m().jump_requested {
            self.hop(fx);
        }
        self.m().jump_requested = self.hops_of().left > 0;
    }

    // The target a killer rabbit hops at.
    fn pounces_at(&mut self, level: &impl Level) -> Option<Vec3> {
        if !self.killer_rabbit() {
            return None;
        }
        let t = live_target(self, level)?;
        (t.pos.distance_sqr(self.pos) < POUNCE).then_some(t.pos)
    }

    /// Share of a whole jump that a rabbit needs now.
    pub(super) fn hop_power(&self) -> f32 {
        let Some(m) = self.mob() else {
            return 1.0;
        };
        let step = self.pos.y + 0.5;
        let up = self.next_stop().is_some_and(|n| n.y > step)
            || self.horizontal_collision
            || m.jump_requested_now() && m.move_ctl.wanted.y > step;
        let power = if up {
            0.5
        } else if m.move_ctl.speed_mod <= STROLL {
            0.2
        } else {
            0.3
        };
        power / 0.42
    }

    /// A rabbit that stands still gets a push from its hop.
    pub(super) fn hop_push(&mut self) {
        if self.m().move_ctl.speed_mod <= 0.0 || self.vel.horizontal_distance_sqr() >= 0.01 {
            return;
        }
        let high = if self.is_young() { 0.5 } else { 1.5 };
        self.vel = self.vel + input_vector(Vec3::new(0.0, high, 1.0), 0.1, self.yaw);
    }

    /// A killer rabbit gets its armor, its teeth and its name.
    pub(super) fn turn_fierce(&mut self) {
        self.set_mob_attribute_base("armor", 8.0);
        let teeth = Modifier {
            id: "minecraft:evil".into(),
            amount: 5.0,
            op: ADD_VALUE,
        };
        self.add_mob_modifier("attack_damage", teeth);
        let at = entity::DATA_CUSTOM_NAME.index;
        if !matches!(
            self.meta.get(at),
            Some(MetaValue::OptionalComponent(Some(_)))
        ) {
            let mut name = Compound::new();
            let key = "entity.minecraft.killer_bunny";
            name.insert("translate".into(), Tag::String(key.into()));
            let name = text_from_tag(&Tag::Compound(name));
            self.meta.set(at, MetaValue::OptionalComponent(Some(name)));
        }
    }
}

#[cfg(test)]
#[path = "rabbit_tests.rs"]
mod tests;
