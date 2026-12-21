// Saddled and harnessed mounts a player steers.

use crate::entity::{Effect, Entity, GameOp, Level};
use crate::math::Vec3;
use magnetite_data::entity_data::abstract_horse;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use uuid::Uuid;

/// Horses and their kin that are tamed by riding.
pub const HORSES: [&str; 7] = [
    "horse",
    "donkey",
    "mule",
    "skeleton_horse",
    "zombie_horse",
    "llama",
    "trader_llama",
];
/// Tamed bit of the horse flags.
const FLAG_TAME: i8 = 2;
/// Rearing bit of the horse flags.
pub(super) const FLAG_STANDING: i8 = 32;
/// Grazing bit of the horse flags.
pub(super) const FLAG_EATING: i8 = 16;
/// Open mouth bit of the horse flags.
const FLAG_MOUTH: i8 = 64;
/// Ticks a chewing horse keeps its mouth open.
const CHEWS: i32 = 30;
/// One in this many ticks an untamed horse throws its rider.
const TAME_DELAY: i32 = 50;
/// How fast a horse runs wild.
const WILD_SPEED: f64 = 1.2;

/// Temper and owner of a horse.
#[derive(Debug, Clone, Default)]
pub struct HorseState {
    /// Patience gained from failed taming rides.
    pub temper: i32,
    /// Player that tamed it.
    pub owner: Option<Uuid>,
    /// Ticks the horse keeps rearing.
    pub standing: i32,
    /// Ticks the horse keeps its mouth open.
    pub chewing: i32,
    /// Ticks the horse has grazed.
    pub grazed: i32,
    /// A skeleton horse that springs a trap when a player comes near.
    pub trap: bool,
    /// Ticks the trap has waited.
    pub trap_time: i32,
    /// Ticks a trader llama stays. None before the first one.
    pub stay: Option<i32>,
}

/// Ticks a trader llama stays at first.
pub(crate) const LLAMA_STAY: i32 = 47_999;

/// An untamed horse that runs wild under its rider.
#[derive(Debug, Clone)]
pub(super) struct Wild {
    to: Vec3,
}

impl Default for Wild {
    fn default() -> Self {
        Self { to: Vec3::ZERO }
    }
}

impl Wild {
    pub(super) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if e.m().x.led || e.horse_tamed() || !e.is_vehicle() {
            return false;
        }
        let spot = super::nav::random_pos(e, level, 5, 4, false);
        self.to = spot.unwrap_or(self.to);
        spot.is_some()
    }

    pub(super) fn can_continue<P>(e: &mut Entity<P>) -> bool {
        !e.horse_tamed() && e.is_vehicle() && !e.m().nav.is_done()
    }

    pub(super) fn start<P>(&self, e: &mut Entity<P>, level: &impl Level) {
        super::nav::move_to(e, level, self.to, WILD_SPEED);
    }

    pub(super) fn tick<P>(e: &mut Entity<P>, fx: &mut Vec<Effect>) {
        e.test_rider(fx);
    }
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
    pub(super) fn horse(&mut self) -> &mut HorseState {
        self.m().x.horse.get_or_insert_with(Box::default)
    }

    pub(super) fn horse_flags(&self) -> i8 {
        match self.meta.get(abstract_horse::DATA_ID_FLAGS.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    pub(super) fn set_horse_flag(&mut self, bit: i8, on: bool) {
        let cur = self.horse_flags();
        let new = if on { cur | bit } else { cur & !bit };
        self.meta
            .set(abstract_horse::DATA_ID_FLAGS.index, MetaValue::Byte(new));
    }

    /// True for a tamed horse, donkey or mule.
    pub fn horse_tamed(&self) -> bool {
        self.is_camel() || self.horse_flags() & FLAG_TAME != 0
    }

    /// Owner of a tamed horse.
    pub fn horse_owner(&self) -> Option<Uuid> {
        self.mob()?.x.horse.as_ref()?.owner
    }

    /// Marks a horse tamed by a player.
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
        h.temper = temper;
        h.owner = owner;
    }

    /// Highest temper of a mount.
    pub fn max_temper(&self) -> i32 {
        let usual = if self.short_name().ends_with("llama") {
            30
        } else {
            100
        };
        // Plugins may change it.
        let chosen = self.kept("Bukkit.MaxDomestication").and_then(Tag::as_i64);
        chosen.map_or(usual, |n| (n as i32).max(1))
    }

    /// Changes the temper within its limits.
    pub fn add_temper(&mut self, by: i32) {
        let top = self.max_temper();
        let h = self.horse();
        h.temper = (h.temper + by).clamp(0, top);
    }

    /// A horse opens its mouth to chew.
    pub fn open_mouth(&mut self) {
        self.horse().chewing = CHEWS;
        self.set_horse_flag(FLAG_MOUTH, true);
    }

    fn saddled(&self) -> bool {
        !self.equipment(super::equip::SADDLE).is_empty()
    }

    /// True when the first passenger.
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
            // A ghast that holds still for boarding takes no steering.
            "happy_ghast" => {
                harness(&self.equipment(super::equip::BODY)) && !self.happy_ghast_still()
            }
            "camel" | "camel_husk" => self.saddled(),
            "nautilus" | "zombie_nautilus" => self.nautilus_saddled(),
            n if HORSES.contains(&n) => self.saddled(),
            _ => false,
        }
    }

    /// Starts a speed boost of a ridden pig or strider.
    pub fn steer_boost(&mut self) -> bool {
        if self.boost_slot().is_none() || self.mob().is_some_and(|m| m.x.boost.is_some()) {
            return false;
        }
        let total = self.rng.next_int(561) + 140;
        self.set_boost(Some((0, total)));
        true
    }

    // Where a mob that items steer keeps the length of its boost.
    fn boost_slot(&self) -> Option<u8> {
        match self.mob()?.x.name {
            "pig" => Some(magnetite_data::entity_data::pig::DATA_BOOST_TIME.index),
            "strider" => Some(magnetite_data::entity_data::strider::DATA_BOOST_TIME.index),
            _ => None,
        }
    }

    // Sets the ticks a boost has run and its length.
    fn set_boost(&mut self, boost: Option<(i32, i32)>) {
        if let Some(index) = self.boost_slot() {
            self.m().x.boost = boost;
            let total = boost.map_or(0, |b| b.1);
            self.meta.set(index, MetaValue::Int(total));
        }
    }

    /// Saves the boost of a mob that items steer.
    pub(super) fn save_boost(&self, tag: &mut Compound) {
        if self.boost_slot().is_none() {
            return;
        }
        let boost = self.mob().and_then(|m| m.x.boost);
        let (time, total) = boost.unwrap_or_default();
        let mut c = Compound::new();
        c.insert("boosting".into(), Tag::from(boost.is_some()));
        c.insert("boost_time".into(), Tag::Int(time));
        c.insert("boost_time_total".into(), Tag::Int(total));
        tag.insert("item_based_steering".into(), Tag::Compound(c));
    }

    /// Reads the boost of a mob that items steer.
    pub(super) fn load_boost(&mut self, tag: &Compound) {
        let Some(Tag::Compound(c)) = tag.get("item_based_steering") else {
            return;
        };
        let int = |key: &str| c.get(key).and_then(Tag::as_i64).unwrap_or(0) as i32;
        let on = int("boosting") != 0;
        self.set_boost(on.then(|| (int("boost_time"), int("boost_time_total"))));
    }

    // The boost runs out while the rider steers.
    pub(crate) fn tick_boost(&mut self, tick: u64) {
        if !self.driven(tick) {
            return;
        }
        if let Some((time, total)) = self.m().x.boost {
            self.set_boost((time <= total).then_some((time + 1, total)));
        }
    }

    /// Notes that the steering rider moved the mount this tick.
    pub fn mark_driven(&mut self, tick: u64) {
        if let Some(m) = self.mob_mut() {
            m.x.driven = tick;
        }
    }

    /// True while a rider's client moves the mob.
    pub fn driven(&self, tick: u64) -> bool {
        self.mob()
            .is_some_and(|m| m.x.driven > 0 && m.x.driven + 1 >= tick && self.player_rider)
    }

    /// What a right click with an item does to a mount.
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
            // A tamed nautilus carries one rider.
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

    /// Rears and neighs.
    pub fn make_horse_mad(&mut self, fx: &mut Vec<Effect>) {
        if self.horse_flags() & FLAG_STANDING != 0 {
            return;
        }
        let name = self.short_name();
        self.rear();
        if name != "skeleton_horse" {
            let kind = name.strip_prefix("trader_").unwrap_or(name);
            let sound = format!("minecraft:entity.{kind}.angry");
            let pitch = self.voice_pitch();
            self.play_sound(&sound, 0.8, pitch, fx);
        }
    }

    /// True when a player in the saddle steers the horse.
    pub fn horse_driven(&self) -> bool {
        self.mob().is_some_and(|m| HORSES.contains(&m.x.name))
            && self.player_rider
            && self.saddled()
    }

    /// The rider of a horse started a jump with a charge up to a hundred.
    pub fn horse_start_jump(&mut self, charge: i32, fx: &mut Vec<Effect>) {
        if charge <= 0 {
            return;
        }
        let power = if charge >= 90 {
            1.0
        } else {
            0.4 + 0.4 * charge as f32 / 90.0
        };
        if crate::mob_hooks::horse_jump(self, power) {
            return;
        }
        self.rear();
        let sound = match self.kind.name {
            "minecraft:donkey" => "minecraft:entity.donkey.jump",
            "minecraft:mule" => "minecraft:entity.mule.jump",
            "minecraft:skeleton_horse" if self.in_water => {
                "minecraft:entity.skeleton_horse.jump_water"
            }
            _ => "minecraft:entity.horse.jump",
        };
        self.play_sound(sound, 0.4, 1.0, fx);
    }

    /// Rearing countdown and taming rides of horses.
    pub(crate) fn tick_horse(&mut self, fx: &mut Vec<Effect>) {
        self.tick_horse_trap(fx);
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
        let chewing = self
            .mob()
            .and_then(|m| m.x.horse.as_ref())
            .map_or(0, |h| h.chewing);
        if chewing > 0 {
            self.horse().chewing = chewing - 1;
            if chewing == 1 {
                self.set_horse_flag(FLAG_MOUTH, false);
            }
        }
    }

    // Tames an untamed horse now and then or throws off who rides it.
    fn test_rider(&mut self, fx: &mut Vec<Effect>) {
        let Some(&rider) = self.passengers.first() else {
            return;
        };
        if self.horse_tamed() || self.rng.next_int(super::goals::reduced(TAME_DELAY)) != 0 {
            return;
        }
        if self.player_rider {
            let (temper, top) = (self.horse_temper(), self.max_temper());
            // A cancelled tame event makes the horse buck like a failed try.
            if self.rng.next_int(top) < temper
                && !(crate::life_events::listening_breed_tame()
                    && crate::life_events::tame(crate::entity_events::Who::of(self), rider))
            {
                fx.push(Effect::Game(GameOp::HorseTamed {
                    horse: self.id,
                    player: rider,
                }));
                return;
            }
            self.add_temper(5);
        }
        fx.push(Effect::Vehicle(crate::ride::VehicleOp::Eject {
            vehicle: self.id,
        }));
        self.make_horse_mad(fx);
        self.broadcast_event(6, fx);
    }
}

#[cfg(test)]
#[path = "mount_tests.rs"]
mod tests;
