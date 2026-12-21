// Riding rules.

use crate::entity::Entity;
use crate::ext::Ext;
use crate::math::{Vec3, mth};
use crate::physics::BlockView;
use crate::size::{age_scale, baby_size, short};
use magnetite_data::blocks::Fluid;
use magnetite_data::entities::EntityTypeInfo;

/// Riding change applied in the commit phase.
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
    /// A passenger that only now enters the world sits on its mount.
    Seat {
        /// Entity that sits.
        passenger: i32,
        /// Mount below it.
        vehicle: i32,
    },
    /// A baby zombie that only now enters the world sits down on a chicken it found.
    Jockey {
        /// The zombie.
        passenger: i32,
        /// The chicken.
        chicken: i32,
    },
    /// A passenger leaves its vehicle.
    Dismount {
        /// Entity that leaves.
        passenger: i32,
    },
    /// Two minecarts bump.
    CartPush {
        /// Cart that is pushed.
        this: i32,
        /// Cart that pushes it.
        other: i32,
    },
    /// A saved lead ties an entity to its fence.
    KnotTie {
        /// Entity with a saved lead.
        led: i32,
        /// Block of the fence.
        fence: [i32; 3],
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

/// Rotates around the vertical axis.
pub fn y_rot(v: Vec3, angle: f32) -> Vec3 {
    let (s, c) = (angle.sin() as f64, angle.cos() as f64);
    Vec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

// Where riders sit on a grown mob of a type.
fn grown_seat(kind: &EntityTypeInfo, index: usize) -> Vec3 {
    let at = |y: f64| Vec3::new(0.0, y, 0.0);
    match short(kind) {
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
        "drowned" | "frostbite" | "piglin" | "piglin_brute" | "zombie" => at(2.0125),
        "evoker" | "illusioner" | "pillager" | "vindicator" | "zombified_piglin" => at(2.0),
        "husk" => at(2.075),
        "zombie_villager" => at(2.125),
        "elder_guardian" => at(2.350625),
        "guardian" => at(0.975),
        "enderman" => at(2.80625),
        "endermite" | "silverfish" => at(0.2375),
        "ender_dragon" => at(3.0),
        "fox" => Vec3::new(0.0, 0.6375, -0.25),
        "ghast" => at(4.0625),
        "nautilus" | "zombie_nautilus" => at(1.1375),
        "parrot" => at(0.4625),
        "phantom" => at(0.3375),
        "sniffer" => at(2.09375),
        "vex" => at(0.7375),
        "warden" => at(3.15),
        "witch" => at(2.2625),
        "wolf" => Vec3::new(0.0, 0.81875, -0.0625),
        "happy_ghast" => [
            Vec3::new(0.0, 4.0, 1.7),
            Vec3::new(-1.7, 4.0, 0.0),
            Vec3::new(0.0, 4.0, -1.7),
            Vec3::new(1.7, 4.0, 0.0),
        ][index.min(3)],
        _ => at(kind.height as f64),
    }
}

// Where riders sit on a baby of a type.
fn baby_seat(kind: &EntityTypeInfo, index: usize) -> Vec3 {
    let at = |y: f64| Vec3::new(0.0, y, 0.0);
    let height = f64::from(kind.height);
    match short(kind) {
        "axolotl" => at(0.1875),
        "chicken" | "fox" => at(0.375),
        "cow" | "mooshroom" => at(0.75),
        "cat" | "dolphin" | "ocelot" => at(0.3125),
        "horse" => at((height - 0.125) * 0.7),
        "skeleton_horse" | "zombie_horse" => at((height - 0.25) * 0.7),
        "donkey" | "mule" => Vec3::new(0.0, (height + 0.03125) * 0.5, -0.15625),
        "llama" | "trader_llama" => Vec3::new(0.0, (height - 0.25) * 0.5, -0.15),
        "goat" => at(0.53125),
        "nautilus" | "pig" => at(0.5),
        "panda" | "sheep" => at(0.5625),
        "polar_bear" => at(0.625),
        "turtle" => Vec3::new(0.0, height * 0.3, -0.075),
        "wolf" => at(0.4375),
        "strider" => at(0.65625),
        "hoglin" | "zoglin" => at(0.875),
        "drowned" | "frostbite" | "glow_squid" | "husk" | "piglin" | "rabbit" | "squid"
        | "villager" | "zombie" | "zombie_villager" | "zombified_piglin" => {
            at(f64::from(baby_size(kind).height))
        }
        _ => grown_seat(kind, index) * f64::from(age_scale(kind)),
    }
}

// How far above the feet of a grown rider its seat touches it.
fn grown_hold(kind: &EntityTypeInfo) -> f64 {
    match short(kind) {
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
    }
}

fn baby_hold(kind: &EntityTypeInfo) -> f64 {
    match short(kind) {
        "drowned" | "frostbite" | "husk" | "piglin" | "zombie" | "zombified_piglin" => 0.1875,
        "zombie_villager" => 0.125,
        _ => grown_hold(kind) * f64::from(age_scale(kind)),
    }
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

    /// True when one more rider may get on.
    pub fn takes_rider(&self, view: &impl BlockView) -> bool {
        let on = self.passengers.len();
        match short(self.kind) {
            "marker" => false,
            "camel" | "camel_husk" => on <= 2,
            "strider" => on == 0 && !self.eyes_in(view, Fluid::Lava),
            _ if matches!(self.ext(), Some(Ext::Boat(_))) => {
                on < self.max_passengers() && !self.eyes_in(view, Fluid::Water)
            }
            _ => on < self.max_passengers(),
        }
    }

    /// True for bosses and wardens that only ride when forced.
    pub fn rides_only_forced(&self) -> bool {
        matches!(short(self.kind), "ender_dragon" | "wither" | "warden")
    }

    /// Turns a rider with the boat it sits in.
    pub fn turn_in_boat(&mut self, boat_yaw: f32, full: bool) {
        if crate::ext::in_entity_tag(self.kind.id, "minecraft:can_turn_in_boats") {
            return;
        }
        // Animals in a full boat face sideways.
        let side = match self.id % 2 {
            _ if !full || !crate::mob::nbt::is_animal(self.kind.name) => 0.0,
            0 => 90.0,
            _ => 270.0,
        };
        self.body_yaw = boat_yaw + side;
        if self.mob().is_some() {
            self.yaw = self.body_yaw;
            self.head_follows_body();
        } else {
            self.yaw = mth::rotate_if_necessary(self.yaw, self.body_yaw, 105.0);
        }
    }

    /// True for the horse family.
    pub fn is_horse(&self) -> bool {
        matches!(
            short(self.kind),
            "horse"
                | "donkey"
                | "mule"
                | "skeleton_horse"
                | "zombie_horse"
                | "llama"
                | "trader_llama"
                | "camel"
                | "camel_husk"
        )
    }

    /// Faces the way of the horse it got on.
    pub fn face_with(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw;
        self.pitch = pitch;
    }

    /// True if this entity type may carry riders at all.
    pub fn can_carry(&self) -> bool {
        !matches!(short(self.kind), "marker" | "ominous_item_spawner")
    }

    /// True if entities ride this one only when forced.
    pub fn carries_only_forced(&self) -> bool {
        matches!(
            short(self.kind),
            "leash_knot" | "lightning_bolt" | "player" | "fishing_bobber"
        )
    }

    /// Where a passenger sits relative to this vehicle's feet.
    fn passenger_attachment(&self, passenger: &EntityTypeInfo, index: usize) -> Vec3 {
        let animal = crate::mob::nbt::is_animal(passenger.name);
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
            _ => {
                let mut seat = self.seat(index);
                if self.is_camel() {
                    seat.z = f64::from(self.camel_seat_offset(index, animal));
                }
                y_rot(seat, -self.yaw * DEG)
            }
        }
    }

    // How far in front of its middle a camel carries a rider.
    fn camel_seat_offset(&self, index: usize, animal: bool) -> f32 {
        let mut off: f32 = if index > 0 { -0.7 } else { 0.5 };
        if self.passengers.len() > 1 && animal {
            off += 0.2;
        }
        let age = if self.is_young() {
            age_scale(self.kind)
        } else {
            1.0
        };
        off * age * self.scale
    }

    /// Where riders sit above the feet of a mob that looks south.
    pub fn seat(&self, index: usize) -> Vec3 {
        let young = self.is_young();
        let height = f64::from(self.size().height);
        if self.mob().is_none() {
            return Vec3::new(0.0, height, 0.0);
        }
        let cube = self.mob().map_or(0, |m| m.x.size);
        if self.is_camel() {
            let age = if young { age_scale(self.kind) } else { 1.0 };
            let low = if young { 0.09375 } else { 0.375 };
            let sits = if self.camel_sitting() {
                0.2 * f64::from(age * self.scale)
            } else {
                0.0
            };
            return Vec3::new(0.0, height - low + sits, 0.0);
        }
        if cube > 0 && matches!(short(self.kind), "slime" | "magma_cube" | "sulfur_cube") {
            let dent = 0.015625 * f64::from(cube) * f64::from(self.scale);
            return Vec3::new(0.0, height - dent, 0.0);
        }
        let seat = if young {
            baby_seat(self.kind, index)
        } else {
            grown_seat(self.kind, index)
        };
        seat * f64::from(self.scale)
    }

    // How far above its feet the seat of a vehicle touches this rider.
    fn hold_height<Q>(&self, vehicle: &Entity<Q>) -> f64 {
        let fits = vehicle.size().width <= self.size().width;
        let hold = match short(self.kind) {
            "spider" if fits => 0.3125,
            "cave_spider" if fits => 0.21875,
            _ if self.is_young() => baby_hold(self.kind),
            _ => grown_hold(self.kind),
        };
        hold * f64::from(self.scale)
    }

    /// Height at which the seat of a rider lies.
    pub fn seat_height(&self, rider: &Entity<P>) -> f64 {
        let index = self.passengers.iter().position(|&p| p == rider.id);
        self.pos.y + self.passenger_attachment(rider.kind, index.unwrap_or(0)).y
    }

    /// Feet position of a passenger at an index.
    pub fn rider_position(&self, rider: &Entity<P>, index: usize) -> Vec3 {
        let seat = self.pos + self.passenger_attachment(rider.kind, index);
        seat - Vec3::new(0.0, rider.hold_height(self), 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rng, new_boat, spawned};

    #[test]
    fn entities_carry_riders_unless_their_type_refuses() {
        let carries = |name: &str| {
            let kind = magnetite_data::entities::by_name(name).expect("a known type");
            let e: Entity<()> =
                Entity::new(kind, 1, Vec3::ZERO, Rng::new(1), crate::Body::Player(()));
            (e.can_carry(), e.carries_only_forced())
        };
        for name in [
            "armor_stand",
            "interaction",
            "item_display",
            "item",
            "arrow",
        ] {
            assert_eq!(
                carries(&format!("minecraft:{name}")),
                (true, false),
                "{name}"
            );
        }
        assert_eq!(carries("minecraft:player"), (true, true));
        assert!(!carries("minecraft:marker").0);
    }

    #[test]
    fn rider_sits_inside_the_boat() {
        let boat: Entity<()> = spawned(new_boat(
            1,
            "minecraft:oak_boat",
            Vec3::ZERO,
            0.0,
            Rng::new(1),
        ));
        let player = Entity::new(
            crate::player_type(),
            2,
            Vec3::ZERO,
            Rng::new(2),
            crate::Body::Player(()),
        );
        let p = boat.rider_position(&player, 0);
        assert!((p.y - (0.5625 / 3.0 - 0.6)).abs() < 1.0e-6, "{p:?}");
    }
}
