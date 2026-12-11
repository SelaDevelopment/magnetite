// Saddled and harnessed mounts a player steers, and horses tamed by riding them, like vanilla.

use crate::entity::{Effect, Entity, GameOp, Level};
use crate::math::Vec3;
use magnetite_data::entity_data::abstract_horse;
use magnetite_protocol::types::{ItemStack, MetaValue};
use uuid::Uuid;

/// Horses and their kin that are tamed by riding.
pub const HORSES: [&str; 5] = ["horse", "donkey", "mule", "skeleton_horse", "zombie_horse"];
/// Tamed bit of the horse flags.
const FLAG_TAME: i8 = 2;
/// Rearing bit of the horse flags.
const FLAG_STANDING: i8 = 32;
/// Highest temper of a horse.
const MAX_TEMPER: i32 = 100;
/// Ticks between taming checks, the goal delay of fifty halved for goals that skip ticks.
const TAME_DELAY: i32 = 25;

/// Temper and owner of a horse.
#[derive(Debug, Clone, Default)]
pub struct HorseState {
    /// Patience gained from failed taming rides.
    pub temper: i32,
    /// Player that tamed it.
    pub owner: Option<Uuid>,
    /// Ticks the horse keeps rearing.
    pub standing: i32,
    /// A skeleton horse that springs a trap when a player comes near.
    pub trap: bool,
    /// Ticks the trap has waited.
    pub trap_time: i32,
}

/// What a player's right click does to a mount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountUse {
    /// The mount ignores the click.
    Pass,
    /// The player gets on.
    Ride,
    /// An untamed horse rears up instead.
    Mad,
}

/// True for mobs a player can ride.
pub fn is_mount(name: &str) -> bool {
    HORSES.contains(&name)
        || matches!(
            name,
            "camel"
                | "camel_husk"
                | "pig"
                | "strider"
                | "happy_ghast"
                | "nautilus"
                | "zombie_nautilus"
        )
}

fn harness(item: &ItemStack) -> bool {
    !item.is_empty()
        && magnetite_data::network::tags()
            .get("minecraft:item")
            .and_then(|t| t.get("minecraft:harnesses"))
            .is_some_and(|ids| ids.contains(&item.item))
}

fn item_is(item: &ItemStack, name: &str) -> bool {
    !item.is_empty() && magnetite_data::registries::ITEM.name(item.item as u32) == Some(name)
}

impl<P> Entity<P> {
    fn horse(&mut self) -> &mut HorseState {
        self.m().x.horse.get_or_insert_with(Box::default)
    }

    fn horse_flags(&self) -> i8 {
        match self.meta.get(abstract_horse::DATA_ID_FLAGS.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    fn set_horse_flag(&mut self, bit: i8, on: bool) {
        let cur = self.horse_flags();
        let new = if on { cur | bit } else { cur & !bit };
        self.meta
            .set(abstract_horse::DATA_ID_FLAGS.index, MetaValue::Byte(new));
    }

    /// True for a tamed horse, donkey or mule, camels always count as tamed like vanilla.
    pub fn horse_tamed(&self) -> bool {
        self.is_camel() || self.horse_flags() & FLAG_TAME != 0
    }

    /// Owner of a tamed horse.
    pub fn horse_owner(&self) -> Option<Uuid> {
        self.mob()?.x.horse.as_ref()?.owner
    }

    /// Marks a horse tamed by a player, like vanilla tameWithName.
    pub fn tame_horse(&mut self, owner: Uuid, fx: &mut Vec<Effect>) {
        self.horse().owner = Some(owner);
        self.set_horse_flag(FLAG_TAME, true);
        self.broadcast_event(7, fx);
    }

    /// Temper of a horse.
    pub fn horse_temper(&self) -> i32 {
        self.mob()
            .and_then(|m| m.x.horse.as_ref())
            .map_or(0, |h| h.temper)
    }

    /// Restores saved temper and owner.
    pub fn load_horse(&mut self, temper: i32, owner: Option<Uuid>) {
        let h = self.horse();
        h.temper = temper.clamp(0, MAX_TEMPER);
        h.owner = owner;
    }

    fn saddled(&self) -> bool {
        !self.equipment(super::equip::SADDLE).is_empty()
    }

    /// True when the first passenger, a player holding these items, steers the mount.
    pub fn steered_by_rider(&self, held: &[ItemStack]) -> bool {
        let Some(m) = self.mob() else {
            return false;
        };
        if !self.player_rider || self.passengers.is_empty() {
            return false;
        }
        let name = m.x.name;
        match name {
            "pig" => {
                self.saddled()
                    && held
                        .iter()
                        .any(|i| item_is(i, "minecraft:carrot_on_a_stick"))
            }
            "strider" => {
                self.saddled()
                    && held
                        .iter()
                        .any(|i| item_is(i, "minecraft:warped_fungus_on_a_stick"))
            }
            // A ghast that holds still for boarding takes no steering, like getControllingPassenger.
            "happy_ghast" => {
                harness(&self.equipment(super::equip::BODY)) && !self.happy_ghast_still()
            }
            "camel" | "camel_husk" => self.saddled(),
            "nautilus" | "zombie_nautilus" => self.nautilus_saddled(),
            n if HORSES.contains(&n) => self.saddled(),
            _ => false,
        }
    }

    /// Starts a speed boost of a ridden pig or strider, false while one runs, like vanilla boost.
    pub fn steer_boost(&mut self) -> bool {
        let index = match self.mob().map(|m| m.x.name) {
            Some("pig") => magnetite_data::entity_data::pig::DATA_BOOST_TIME.index,
            Some("strider") => magnetite_data::entity_data::strider::DATA_BOOST_TIME.index,
            _ => return false,
        };
        if self.mob().is_some_and(|m| m.x.boost.is_some()) {
            return false;
        }
        let total = self.rng.next_int(841) + 140;
        self.m().x.boost = Some((0, total));
        self.meta.set(index, MetaValue::Int(total));
        true
    }

    // The boost runs out while the rider steers, like vanilla tickBoost.
    pub(crate) fn tick_boost(&mut self, tick: u64) {
        if !self.driven(tick) {
            return;
        }
        let m = self.m();
        if let Some((time, total)) = m.x.boost {
            m.x.boost = if time > total {
                None
            } else {
                Some((time + 1, total))
            };
        }
    }

    /// Notes that the steering rider moved the mount this tick.
    pub fn mark_driven(&mut self, tick: u64) {
        if let Some(m) = self.mob_mut() {
            m.x.driven = tick;
        }
    }

    /// True while a rider's client moves the mob, so its own movement stops.
    pub(crate) fn driven(&self, tick: u64) -> bool {
        self.mob()
            .is_some_and(|m| m.x.driven > 0 && m.x.driven + 1 >= tick && self.player_rider)
    }

    /// What a right click with an item does to a mount, after equipping saddles and harnesses.
    pub fn mount_use(&mut self, item: &ItemStack, food: bool, sneaking: bool) -> MountUse {
        let Some(m) = self.mob() else {
            return MountUse::Pass;
        };
        let name = m.x.name;
        let baby = m.x.age < 0;
        let free = self.passengers.is_empty();
        match name {
            "pig" | "strider" => {
                if !food && self.saddled() && free && !sneaking {
                    MountUse::Ride
                } else {
                    MountUse::Pass
                }
            }
            "happy_ghast" => {
                if !baby && harness(&self.equipment(super::equip::BODY)) && !sneaking {
                    MountUse::Ride
                } else {
                    MountUse::Pass
                }
            }
            // A tamed nautilus carries one rider, like doPlayerRide and canAddPassenger.
            "nautilus" | "zombie_nautilus" => {
                if free && !baby && !food && !sneaking && self.nautilus_tame() {
                    MountUse::Ride
                } else {
                    MountUse::Pass
                }
            }
            "skeleton_horse" if !self.horse_tamed() => MountUse::Pass,
            n if HORSES.contains(&n) => {
                if !free || baby || food || self.horse_tamed() && sneaking {
                    return MountUse::Pass;
                }
                // Horses rear at anything held until they are tamed.
                if !item.is_empty() && !self.horse_tamed() && n != "skeleton_horse" {
                    return MountUse::Mad;
                }
                MountUse::Ride
            }
            _ => MountUse::Pass,
        }
    }

    /// Rears and neighs, like vanilla makeMad.
    pub fn make_horse_mad(&mut self, fx: &mut Vec<Effect>) {
        if self.horse_flags() & FLAG_STANDING != 0 {
            return;
        }
        self.horse().standing = 20;
        self.set_horse_flag(FLAG_STANDING, true);
        let name = self.m().x.name;
        if matches!(name, "horse" | "donkey" | "mule" | "zombie_horse") {
            let sound = format!("minecraft:entity.{name}.angry");
            let pitch = self.voice_pitch();
            self.play_sound(&sound, 0.8, pitch, fx);
        }
    }

    /// Rearing countdown and taming rides of horses, like vanilla RunAroundLikeCrazyGoal.
    pub(crate) fn tick_horse(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.tick_horse_trap(level, fx);
        if self.removed {
            return;
        }
        let standing = self
            .mob()
            .and_then(|m| m.x.horse.as_ref())
            .map_or(0, |h| h.standing);
        if standing > 0 {
            self.horse().standing = standing - 1;
            if standing == 1 {
                self.set_horse_flag(FLAG_STANDING, false);
            }
        }
        if self.horse_tamed() || self.passengers.is_empty() || !self.player_rider {
            return;
        }
        // The horse bolts around under an untamed rider.
        if self.m().nav.is_done() {
            let dx = self.rng.next_int(11) - 5;
            let dz = self.rng.next_int(11) - 5;
            let to = self.pos + Vec3::new(dx as f64, 0.0, dz as f64);
            super::nav::move_to(self, level, to, 1.2);
        }
        if self.rng.next_int(TAME_DELAY) != 0 {
            return;
        }
        let rider = self.passengers[0];
        let temper = self.horse_temper();
        // Like Paper, a cancelled tame event makes the horse buck like a failed try.
        if self.rng.next_int(MAX_TEMPER) < temper
            && !(crate::life_events::listening_breed_tame()
                && crate::life_events::tame(crate::entity_events::Who::of(self), rider))
        {
            fx.push(Effect::Game(GameOp::HorseTamed {
                horse: self.id,
                player: rider,
            }));
            return;
        }
        self.horse().temper = (temper + 5).clamp(0, MAX_TEMPER);
        fx.push(Effect::Vehicle(crate::ride::VehicleOp::Eject {
            vehicle: self.id,
        }));
        self.make_horse_mad(fx);
        self.broadcast_event(6, fx);
    }
}
