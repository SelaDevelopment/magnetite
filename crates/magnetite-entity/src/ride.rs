// Riding rules, attachment points and the requests entities send to the commit phase.

use crate::entity::Entity;
use crate::ext::Ext;
use crate::math::Vec3;
use crate::thing::ThingKind;
use magnetite_data::entities::EntityTypeInfo;

/// Riding change applied in the commit phase, where every entity is reachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleOp {
    /// A passenger tries to board a vehicle.
    Mount {
        /// Entity that boards.
        passenger: i32,
        /// Vehicle to board.
        vehicle: i32,
        /// Skips the board checks.
        force: bool,
    },
    /// A passenger leaves its vehicle.
    Dismount {
        /// Entity that leaves.
        passenger: i32,
    },
    /// Two minecarts bump, the first is the one being pushed by the second.
    CartPush {
        /// Cart that is pushed.
        this: i32,
        /// Cart that pushes it.
        other: i32,
    },
    /// A knot that lost a mob checks whether it is still needed.
    KnotCheck {
        /// Knot id.
        knot: i32,
    },
    /// A command block minecart runs its command.
    Command {
        /// Cart id.
        cart: i32,
    },
    /// A spawner minecart with a player near runs its spawner.
    Spawner {
        /// Cart id.
        cart: i32,
    },
    /// A hopper minecart pulls in items.
    Suck {
        /// Cart id.
        cart: i32,
    },
    /// A vehicle drops all passengers.
    Eject {
        /// Vehicle id.
        vehicle: i32,
    },
}

const DEG: f32 = 0.017_453_292;

/// Rotates around the vertical axis like vanilla Vec3 yRot.
pub fn y_rot(v: Vec3, angle: f32) -> Vec3 {
    let (s, c) = (angle.sin() as f64, angle.cos() as f64);
    Vec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

// Passenger point above the feet for vehicle types that are not boats or minecarts.
fn passenger_point(kind: &EntityTypeInfo, index: usize) -> Vec3 {
    let n = kind.name.strip_prefix("minecraft:").unwrap_or(kind.name);
    let at = |y: f64| Vec3::new(0.0, y, 0.0);
    match n {
        "spider" => at(0.765),
        "chicken" => Vec3::new(0.0, 0.7, -0.1),
        "pig" => at(0.86875),
        "cow" | "mooshroom" => at(1.36875),
        "sheep" => at(1.2375),
        "horse" => at(1.44375),
        "skeleton_horse" | "zombie_horse" => at(1.31875),
        "donkey" => at(1.1125),
        "mule" => at(1.2125),
        "llama" | "trader_llama" => Vec3::new(0.0, 1.37, -0.3),
        "ravager" => Vec3::new(0.0, 2.2625, -0.0625),
        "goat" => at(1.1125),
        "cat" => at(0.5125),
        "ocelot" => at(0.6375),
        "frog" => Vec3::new(0.0, 0.375, -0.25),
        "turtle" => Vec3::new(0.0, 0.55625, -0.25),
        "hoglin" | "zoglin" => at(1.49375),
        "happy_ghast" => [
            Vec3::new(0.0, 4.0, 1.7),
            Vec3::new(-1.7, 4.0, 0.0),
            Vec3::new(0.0, 4.0, -1.7),
            Vec3::new(1.7, 4.0, 0.0),
        ][index.min(3)],
        _ => at(kind.height as f64),
    }
}

/// Offset below the seat where a rider's feet go, from its vehicle attachment.
pub fn vehicle_attachment(kind: &EntityTypeInfo) -> Vec3 {
    let n = kind.name.strip_prefix("minecraft:").unwrap_or(kind.name);
    let y = match n {
        "player" | "mannequin" => 0.6,
        "allay" | "vex" => -0.04,
        "ghast" | "happy_ghast" => -0.5,
        "phantom" => -0.125,
        "wither_skeleton" => 0.875,
        "evoker" | "illusioner" | "pillager" | "vindicator" => 0.6,
        "giant" => 3.75,
        "skeleton" | "bogged" | "stray" | "parched" | "zombie" | "husk" | "drowned"
        | "frostbite" | "piglin" | "piglin_brute" | "zombie_villager" | "zombified_piglin" => 0.7,
        _ => 0.0,
    };
    Vec3::new(0.0, y, 0.0)
}

impl<P> Entity<P> {
    /// True when something rides this entity.
    pub fn is_vehicle(&self) -> bool {
        !self.passengers.is_empty()
    }

    /// How many riders fit.
    pub fn max_passengers(&self) -> usize {
        if let Some(Ext::Boat(b)) = self.ext() {
            return if b.chest { 1 } else { 2 };
        }
        match self.kind.name {
            "minecraft:camel" | "minecraft:camel_husk" => 2,
            "minecraft:happy_ghast" => 4,
            _ => 1,
        }
    }

    /// True if this entity type may carry riders at all.
    pub fn can_carry(&self) -> bool {
        match &self.body {
            crate::Body::Mob(_) => true,
            crate::Body::Thing(t) => match &t.kind {
                ThingKind::Ext(x) => matches!(**x, Ext::Boat(_) | Ext::Cart(_)),
                _ => false,
            },
            _ => false,
        }
    }

    /// Where a passenger sits relative to this vehicle's feet, before the rider's own offset.
    pub fn passenger_attachment(&self, passenger: &EntityTypeInfo, index: usize) -> Vec3 {
        let animal = passenger.category == "creature";
        match self.ext() {
            Some(Ext::Boat(b)) => {
                let h = self.kind.height as f64;
                let ride = if b.raft { h * 0.888_888_9 } else { h / 3.0 };
                let mut off: f32 = if b.chest { 0.15 } else { 0.0 };
                if self.passengers.len() > 1 {
                    off = if index == 0 { 0.2 } else { -0.6 };
                    if animal {
                        off += 0.2;
                    }
                }
                y_rot(Vec3::new(0.0, ride, off as f64), -self.yaw * DEG)
            }
            Some(Ext::Cart(_)) => {
                let lowered = matches!(
                    passenger.name,
                    "minecraft:villager" | "minecraft:wandering_trader"
                );
                let y = if lowered { 0.0 } else { 0.1875 };
                y_rot(Vec3::new(0.0, y, 0.0), -self.yaw * DEG)
            }
            _ => y_rot(passenger_point(self.kind, index), -self.yaw * DEG),
        }
    }

    /// Feet position of a passenger at an index, like vanilla positionRider.
    pub fn rider_position(&self, passenger: &EntityTypeInfo, index: usize) -> Vec3 {
        let seat = self.pos + self.passenger_attachment(passenger, index);
        seat - vehicle_attachment(passenger)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rng, new_boat, spawned};

    #[test]
    fn rider_sits_inside_the_boat() {
        let boat: Entity<()> = spawned(new_boat(
            1,
            "minecraft:oak_boat",
            Vec3::ZERO,
            0.0,
            Rng::new(1),
        ));
        let player = crate::player_type();
        let p = boat.rider_position(player, 0);
        assert!((p.y - (0.5625 / 3.0 - 0.6)).abs() < 1.0e-6, "{p:?}");
    }
}
