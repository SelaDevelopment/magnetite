// Young piglins that ride young hoglins.

use super::feud::{HOGLIN, PIGLIN, between};
use super::nav;
use crate::entity::{Effect, Entity, Level, kind_name};
use crate::math::Vec3;
use crate::ride::VehicleOp;

/// How fast a young piglin runs to its ride.
const HASTE: f64 = 0.8;
/// Distance at which it climbs on.
const REACH: f64 = 1.0;
/// Distance at which it gives up.
const TOO_FAR: f64 = 8.0;

/// The ride a young piglin wants or has.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Pony {
    // The hoglin and the ticks left.
    ride: Option<(i32, i32)>,
    // Ticks until the next idea.
    wait: i32,
}

impl<P> Entity<P> {
    /// One tick of the rides of young piglins and hoglins.
    pub(super) fn feud_ride(&mut self, struck: bool, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_young() {
            return;
        }
        let piglin = self.kind.name == PIGLIN;
        // Riders fall off one that was hit and one that lost its own ride.
        if struck || piglin && self.vehicle.is_none() {
            for &id in &self.passengers {
                if level.kind_of(id).map(kind_name) == Some(PIGLIN) {
                    fx.push(Effect::Vehicle(VehicleOp::Dismount { passenger: id }));
                }
            }
        }
        let Some(mut pony) = self.feud().map(|f| f.pony).filter(|_| piglin) else {
            return;
        };
        pony.ride = pony.ride.and_then(|(id, left)| {
            let near = level
                .place_of(id)
                .is_some_and(|(at, _)| at.distance_sqr(self.pos) < TOO_FAR * TOO_FAR);
            let lives = level.health_of(id).is_none_or(|h| h > 0.0);
            (left > 1 && near && lives && !struck).then_some((id, left - 1))
        });
        match (pony.ride, self.vehicle) {
            (None, Some(v)) => {
                let kind = level.kind_of(v).map(kind_name);
                if matches!(kind, Some(PIGLIN | HOGLIN)) {
                    let op = VehicleOp::Dismount { passenger: self.id };
                    fx.push(Effect::Vehicle(op));
                }
            }
            (None, None) => {
                let seen = self.feud().and_then(|f| f.seen.pony);
                if let Some(id) = seen.filter(|_| self.at_ease()) {
                    if pony.wait == 0 {
                        pony.wait = between(&mut self.rng, 200, 800) - 1;
                    } else {
                        pony.wait -= 1;
                        if pony.wait == 0 {
                            pony.ride = Some((id, between(&mut self.rng, 200, 600)));
                        }
                    }
                }
            }
            (Some((id, _)), None) if self.at_ease() => {
                let at = level.place_of(id).map(|(at, _)| at);
                if at.is_some_and(|at| at.distance_sqr(self.pos) < REACH * REACH) {
                    fx.push(Effect::Vehicle(VehicleOp::Mount {
                        passenger: self.id,
                        vehicle: id,
                        force: false,
                    }));
                }
            }
            _ => {}
        }
        if let Some(f) = self.feud_mut() {
            f.pony = pony;
        }
    }

    /// Where the ride a young piglin wants stands.
    pub(super) fn wanted_ride(&self, level: &impl Level) -> Option<Vec3> {
        let (id, _) = self.feud()?.pony.ride?;
        if self.vehicle.is_some() || !self.at_ease() {
            return None;
        }
        level.place_of(id).map(|(at, _)| at)
    }

    /// Runs to the wanted ride.
    pub(super) fn run_to_ride(&mut self, level: &impl Level) {
        if let Some(at) = self.wanted_ride(level) {
            nav::keep_moving_to(self, level, at, HASTE);
            self.m().look.set_look_at(at);
        }
    }
}
