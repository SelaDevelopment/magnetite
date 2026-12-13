// Mobs that turn into other mobs like Mob convertTo. The game swaps them in the commit phase.

use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity};
use crate::entity_events::{EffectCause, cause};
use crate::math::{Vec3, mth};
use crate::potion::EffectSpec;
use magnetite_data::entity_data::{
    abstract_piglin, creeper, entity, hoglin, mob, mushroom_cow, skeleton, tadpole, villager,
    zombie, zombie_villager,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;
use std::sync::OnceLock;
use uuid::Uuid;

/// Ticks a zombie keeps its eyes under water before it starts drowning.
const DROWN_AFFLICTION: i32 = 600;
/// Ticks a drowning zombie shakes before it turns.
const DROWN_CONVERSION: i32 = 300;
/// Ticks a skeleton or zombie stays in powder snow before it starts freezing.
const FREEZE_AFFLICTION: i32 = 140;
/// Ticks a freezing skeleton or zombie shakes before it turns.
const FREEZE_CONVERSION: i32 = 300;
/// Ticks a piglin or hoglin lasts where piglins zombify.
const ZOMBIFY_TICKS: i32 = 300;
/// Age a tadpole becomes a frog at.
const FROG_AGE: i32 = 24000;
/// Ticks of nausea a zombified piglin or zoglin starts with.
const NAUSEA_TICKS: i32 = 200;

/// Why a mob changes, which decides what it turns into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Conversion {
    /// A zombie drowned or a husk or frostbite soaked, like the drowning tracker.
    Drowned,
    /// A skeleton, zombie, husk or drowned froze in powder snow, like the freezing tracker.
    Frozen,
    /// A piglin, piglin brute or hoglin stayed too long where piglins zombify.
    Zombified,
    /// A tadpole grew up.
    Metamorphosis,
    /// A zombie killed the villager.
    Infection { zombie: i32 },
    /// The mooshroom was sheared.
    Sheared,
    /// Lightning struck the mob.
    Lightning {
        bolt: i32,
        /// Uuid of the bolt, which a mooshroom remembers.
        uuid: Uuid,
        /// Where the bolt is.
        pos: Vec3,
    },
}

/// Conversion counters of the mobs that convert on their own.
#[derive(Debug, Clone, Default)]
pub struct ConvertState {
    /// Ticks in water, in powder snow or where piglins zombify, or the age of a tadpole.
    pub time: i32,
    /// Ticks left of a running conversion.
    pub conversion: i32,
    /// The mob was in water or powder snow on its last tick.
    pub afflicted: bool,
    /// The last bolt that struck a mooshroom.
    pub last_bolt: Option<Uuid>,
    /// Ticks a zombie spent in powder snow, for its second tracker.
    pub frost_time: i32,
    /// Ticks left of a running freezing conversion of a zombie.
    pub frost_conversion: i32,
    /// The zombie was in powder snow on its last tick.
    pub frost_afflicted: bool,
}

/// Conversion counters for a type, none for types that never convert on their own.
pub(crate) fn state_for(name: &str) -> Option<Box<ConvertState>> {
    matches!(
        name,
        "zombie"
            | "husk"
            | "drowned"
            | "frostbite"
            | "skeleton"
            | "piglin"
            | "piglin_brute"
            | "hoglin"
            | "tadpole"
            | "mooshroom"
    )
    .then(Box::default)
}

// The rules of one conversion tracker.
struct Tracker {
    affliction: i32,
    conversion: i32,
    slot: u8,
    how: Conversion,
    // The zombie freezing tracker keeps the second set of counters.
    frost: bool,
    affliction_tag: &'static str,
    conversion_tag: &'static str,
}

const DROWNING: Tracker = Tracker {
    affliction: DROWN_AFFLICTION,
    conversion: DROWN_CONVERSION,
    slot: zombie::DATA_DROWNED_CONVERSION_ID.index,
    how: Conversion::Drowned,
    frost: false,
    affliction_tag: "InWaterTime",
    conversion_tag: "DrownedConversionTime",
};

const FREEZING: Tracker = Tracker {
    affliction: FREEZE_AFFLICTION,
    conversion: FREEZE_CONVERSION,
    slot: skeleton::DATA_STRAY_CONVERSION_ID.index,
    how: Conversion::Frozen,
    frost: false,
    affliction_tag: "FreezingTime",
    conversion_tag: "StrayConversionTime",
};

const ZOMBIE_FREEZING: Tracker = Tracker {
    affliction: FREEZE_AFFLICTION,
    conversion: FREEZE_CONVERSION,
    slot: zombie::DATA_FROSTBITE_CONVERSION_ID.index,
    how: Conversion::Frozen,
    frost: true,
    affliction_tag: "FreezingTime",
    conversion_tag: "FrostbiteConversionTime",
};

// The drowning tracker of zombies that convert in water or the freezing tracker of skeletons.
fn tracker_of(name: &str) -> Option<&'static Tracker> {
    match name {
        "zombie" | "husk" | "frostbite" => Some(&DROWNING),
        "skeleton" => Some(&FREEZING),
        _ => None,
    }
}

// The freezing tracker of zombies that turn in powder snow, like convertsWhenFreezing.
fn frost_tracker_of(name: &str) -> Option<&'static Tracker> {
    matches!(name, "zombie" | "husk" | "drowned").then_some(&ZOMBIE_FREEZING)
}

impl ConvertState {
    // Affliction ticks, conversion ticks and afflicted flag of one tracker.
    fn counters(&mut self, frost: bool) -> (&mut i32, &mut i32, &mut bool) {
        if frost {
            (
                &mut self.frost_time,
                &mut self.frost_conversion,
                &mut self.frost_afflicted,
            )
        } else {
            (&mut self.time, &mut self.conversion, &mut self.afflicted)
        }
    }
}

// Block states of powder snow.
pub(crate) fn powder_snow() -> std::ops::Range<u32> {
    static R: OnceLock<std::ops::Range<u32>> = OnceLock::new();
    R.get_or_init(|| {
        magnetite_data::blocks::by_name("minecraft:powder_snow")
            .map_or(0..0, |b| b.first_state..b.first_state + b.state_count)
    })
    .clone()
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn byte(v: Option<&MetaValue>) -> i8 {
    match v {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

fn effect(name: &str, duration: i32) -> Option<EffectSpec> {
    Some(EffectSpec {
        effect: magnetite_data::registries::MOB_EFFECT.id(name)? as i32,
        amplifier: 0,
        duration,
        ambient: false,
        visible: true,
        icon: true,
    })
}

// True for types that may be babies, by their age or their baby flag.
fn babyable(name: &str) -> bool {
    let n = short(name);
    super::nbt::ZOMBIES.contains(&n) || matches!(n, "piglin" | "zoglin") || super::nbt::saves_age(n)
}

fn item(name: &str) -> ItemStack {
    magnetite_data::registries::ITEM
        .id(name)
        .map_or_else(ItemStack::empty, |id| ItemStack::new(id as i32, 1))
}

/// What a conversion turns a mob of a type into, none when it does not apply.
pub fn target_of(kind: &str, how: Conversion) -> Option<&'static str> {
    Some(match (how, short(kind)) {
        (Conversion::Drowned, "zombie") => "minecraft:drowned",
        (Conversion::Drowned, "husk" | "frostbite") => "minecraft:zombie",
        (Conversion::Frozen, "skeleton") => "minecraft:stray",
        (Conversion::Frozen, "zombie") => "minecraft:frostbite",
        (Conversion::Frozen, "husk" | "drowned") => "minecraft:zombie",
        (Conversion::Zombified, "piglin" | "piglin_brute") => "minecraft:zombified_piglin",
        (Conversion::Zombified, "hoglin") => "minecraft:zoglin",
        (Conversion::Metamorphosis, "tadpole") => "minecraft:frog",
        (Conversion::Infection { .. }, "villager") => "minecraft:zombie_villager",
        (Conversion::Sheared, "mooshroom") => "minecraft:cow",
        (Conversion::Lightning { .. }, "pig") => "minecraft:zombified_piglin",
        (Conversion::Lightning { .. }, "villager") => "minecraft:witch",
        _ => return None,
    })
}

/// Level event a finished conversion plays at the new mob unless it is silent.
pub fn level_event(kind: &str, how: Conversion) -> Option<i32> {
    match (how, short(kind)) {
        (Conversion::Drowned, "zombie") => Some(1040),
        (Conversion::Drowned, "husk") => Some(1041),
        (Conversion::Drowned, "frostbite") => Some(1057),
        (Conversion::Frozen, "zombie") => Some(1056),
        (Conversion::Frozen, "husk") => Some(1041),
        (Conversion::Frozen, "drowned") => Some(1058),
        (Conversion::Frozen, _) => Some(1048),
        _ => None,
    }
}

impl<P> Entity<P> {
    fn convert_state(&mut self) -> Option<&mut ConvertState> {
        self.mob_mut()?.x.convert.as_deref_mut()
    }

    fn meta_flag(&self, index: u8) -> bool {
        matches!(self.meta.get(index), Some(MetaValue::Boolean(true)))
    }

    /// True for a silent entity.
    pub fn is_silent(&self) -> bool {
        self.meta_flag(entity::DATA_SILENT.index)
    }

    /// Counts the conversions of a mob, like zombie trackers, zombification and tadpole growth.
    pub(crate) fn tick_conversion(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(name) = self
            .mob()
            .filter(|m| m.x.convert.is_some())
            .map(|m| m.x.name)
        else {
            return;
        };
        if !self.is_alive() {
            return;
        }
        match name {
            "zombie" | "husk" | "drowned" | "frostbite" => {
                // Like Zombie tick, the drowning tracker runs before the freezing one.
                let mut converts = false;
                if let Some(t) = tracker_of(name) {
                    let wet = self.in_water && self.eyes_in_water(level);
                    converts = self.tick_tracker(wet, t, fx);
                }
                if let Some(t) = frost_tracker_of(name).filter(|_| !converts) {
                    let cold = self.in_powder_snow(level) && !self.wears_freeze_immune();
                    self.tick_tracker(cold, t, fx);
                }
            }
            "skeleton" => {
                let cold = self.in_powder_snow(level) && !self.wears_freeze_immune();
                self.tick_tracker(cold, &FREEZING, fx);
            }
            "piglin" | "piglin_brute" | "hoglin" => self.tick_zombify(level, fx),
            "tadpole" if !self.meta_flag(tadpole::AGE_LOCKED.index) => {
                let age = self.tadpole_age().unwrap_or(0);
                self.set_tadpole_age(age.saturating_add(1), fx);
            }
            _ => {}
        }
    }

    // One tick of a conversion tracker, like ConversionTracker tick. True when it converts.
    fn tick_tracker(&mut self, afflicted: bool, t: &Tracker, fx: &mut Vec<Effect>) -> bool {
        if self.mob().is_none_or(|m| m.x.no_ai) {
            return false;
        }
        let converting = self.meta_flag(t.slot);
        let id = self.id;
        let Some(s) = self.convert_state() else {
            return false;
        };
        let (time, conversion, was) = s.counters(t.frost);
        *was = afflicted;
        let mut converts = false;
        let flag = if !afflicted {
            *time = -1;
            Some(false)
        } else if converting {
            *conversion -= 1;
            if *conversion < 0 {
                converts = true;
                fx.push(Effect::Game(GameOp::Convert {
                    mob: id,
                    how: t.how,
                }));
            }
            None
        } else {
            *time = time.saturating_add(1);
            (*time >= t.affliction).then(|| {
                *conversion = t.conversion;
                true
            })
        };
        if let Some(on) = flag.filter(|&on| on != converting) {
            self.meta.set(t.slot, MetaValue::Boolean(on));
        }
        converts
    }

    /// True when armor in the freeze immune wearables tag is worn, like isWearingFreezeImmuneWearables.
    pub fn wears_freeze_immune(&self) -> bool {
        [
            super::equip::FEET,
            super::equip::LEGS,
            super::equip::CHEST,
            super::equip::HEAD,
        ]
        .into_iter()
        .map(|slot| self.equipment(slot))
        .any(|s| {
            !s.is_empty() && super::sulfur::item_in_tag("minecraft:freeze_immune_wearables", s.item)
        })
    }

    /// True when the feet stand in powder snow, the only block of a living mob that sets isInPowderSnow.
    pub(crate) fn in_powder_snow(&self, level: &impl Level) -> bool {
        let x = mth::floor(self.pos.x);
        let y = mth::floor(self.pos.y);
        let z = mth::floor(self.pos.z);
        powder_snow().contains(&level.block(x, y, z))
    }

    // Piglins and hoglins zombify where the dimension lets them, like customServerAiStep.
    fn tick_zombify(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(m) = self.mob() else {
            return;
        };
        if m.x.no_ai {
            return;
        }
        let name = m.x.name;
        let slot = if name == "hoglin" {
            hoglin::DATA_IMMUNE_TO_ZOMBIFICATION.index
        } else {
            abstract_piglin::DATA_IMMUNE_TO_ZOMBIFICATION.index
        };
        let converting = !self.meta_flag(slot)
            && magnetite_data::dims::type_of(self.dim)
                .attribute_flag("minecraft:gameplay/piglins_zombify", true);
        let id = self.id;
        let Some(s) = self.convert_state() else {
            return;
        };
        s.time = if converting { s.time + 1 } else { 0 };
        if s.time <= ZOMBIFY_TICKS {
            return;
        }
        // Piglins keep quiet in peaceful, hoglins never do.
        if name == "hoglin" || level.difficulty() != 0 {
            let sound = format!("minecraft:entity.{name}.converted_to_zombified");
            let pitch = self.voice_pitch();
            self.play_sound(&sound, 1.0, pitch, fx);
        }
        fx.push(Effect::Game(GameOp::Convert {
            mob: id,
            how: Conversion::Zombified,
        }));
    }

    /// Ticks left of the drowning or freezing conversion, minus one if not converting.
    pub fn tracker_conversion(&self) -> Option<i32> {
        self.conversion_left(tracker_of(self.mob()?.x.name)?)
    }

    /// Ticks left of the zombie freezing conversion into a frostbite or zombie, minus one if not.
    pub fn frost_conversion(&self) -> Option<i32> {
        self.conversion_left(frost_tracker_of(self.mob()?.x.name)?)
    }

    fn conversion_left(&self, t: &Tracker) -> Option<i32> {
        let s = self.mob()?.x.convert.as_deref()?;
        let left = if t.frost {
            s.frost_conversion
        } else {
            s.conversion
        };
        Some(if self.meta_flag(t.slot) { left } else { -1 })
    }

    /// Starts the drowning or freezing conversion, a negative time stopping it.
    pub fn start_tracker_conversion(&mut self, ticks: i32) -> bool {
        let Some(t) = self.mob().and_then(|m| tracker_of(m.x.name)) else {
            return false;
        };
        self.start_conversion(t, ticks)
    }

    /// Starts the zombie freezing conversion, a negative time stopping it.
    pub fn start_frost_conversion(&mut self, ticks: i32) -> bool {
        let Some(t) = self.mob().and_then(|m| frost_tracker_of(m.x.name)) else {
            return false;
        };
        self.start_conversion(t, ticks)
    }

    fn start_conversion(&mut self, t: &Tracker, ticks: i32) -> bool {
        let Some(s) = self.convert_state() else {
            return false;
        };
        *s.counters(t.frost).1 = ticks.max(-1);
        self.meta.set(t.slot, MetaValue::Boolean(ticks >= 0));
        true
    }

    /// Ticks in water, powder snow or zombifying places, none for mobs that do not count them.
    pub fn affliction_time(&self) -> Option<i32> {
        let m = self.mob()?;
        let counts = tracker_of(m.x.name).is_some()
            || matches!(m.x.name, "piglin" | "piglin_brute" | "hoglin");
        counts.then_some(m.x.convert.as_deref()?.time)
    }

    /// Sets the time affliction_time reads, like setInWaterTime. False for other mobs.
    pub fn set_affliction_time(&mut self, ticks: i32) -> bool {
        if self.affliction_time().is_none() {
            return false;
        }
        self.convert_state().map(|s| s.time = ticks).is_some()
    }

    /// Ticks a zombie spent in powder snow, none for mobs without the freezing tracker.
    pub fn frost_time(&self) -> Option<i32> {
        let m = self.mob()?;
        frost_tracker_of(m.x.name)?;
        Some(m.x.convert.as_deref()?.frost_time)
    }

    /// Sets the time frost_time reads. False for mobs without the freezing tracker.
    pub fn set_frost_time(&mut self, ticks: i32) -> bool {
        if self.frost_time().is_none() {
            return false;
        }
        self.convert_state().map(|s| s.frost_time = ticks).is_some()
    }

    /// Age of a tadpole in ticks, none for other mobs.
    pub fn tadpole_age(&self) -> Option<i32> {
        let m = self.mob()?;
        (m.x.name == "tadpole").then(|| m.x.convert.as_ref().map_or(0, |s| s.time))
    }

    /// Sets the age of a tadpole, which grows into a frog once old enough, like Tadpole setAge.
    pub fn set_tadpole_age(&mut self, age: i32, fx: &mut Vec<Effect>) {
        if self.kind.name != "minecraft:tadpole" {
            return;
        }
        let id = self.id;
        let Some(s) = self.convert_state() else {
            return;
        };
        s.time = age;
        if age >= FROG_AGE {
            fx.push(Effect::Game(GameOp::Convert {
                mob: id,
                how: Conversion::Metamorphosis,
            }));
        }
    }

    /// A player feeds a tadpole frog food, true when it eats, like Tadpole mobInteract.
    pub fn feed_tadpole(&mut self, food: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        let frog_food = magnetite_data::network::tags()
            .get("minecraft:item")
            .and_then(|t| t.get("minecraft:frog_food"))
            .is_some_and(|ids| ids.contains(&food.item));
        if !frog_food || food.is_empty() || self.meta_flag(tadpole::AGE_LOCKED.index) {
            return false;
        }
        let Some(age) = self.tadpole_age() else {
            return false;
        };
        // Like getSpeedUpSecondsWhenFeeding, a tenth of the time left in whole seconds.
        let left = (FROG_AGE - age).max(0);
        let seconds = ((left / 20) as f32 * 0.1) as i32;
        self.set_tadpole_age(age.saturating_add(seconds * 20), fx);
        true
    }

    /// A villager a zombie killed may turn into a zombie villager like Zombie killedEntity.
    pub(super) fn zombie_kill(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        if self.kind.name != "minecraft:villager" {
            return false;
        }
        let Some(zombie) = src.attacker.filter(|&a| a != self.id) else {
            return false;
        };
        let by_zombie = crate::loot::killer_gear(zombie)
            .is_some_and(|g| super::nbt::ZOMBIES.contains(&short(&g.entity.kind)));
        if !by_zombie {
            return false;
        }
        fx.push(Effect::Game(GameOp::Convert {
            mob: self.id,
            how: Conversion::Infection { zombie },
        }));
        true
    }

    /// A villager the zombie did not infect after all drops its loot, like a plain death.
    pub fn uninfected(&mut self, fx: &mut Vec<Effect>) {
        if let Some((src, _)) = self.mob().and_then(|m| m.last_damage) {
            self.drop_loot(&src, fx);
        }
    }

    /// A new mob of another type in place of this one. The game moves riders, vehicle and team.
    pub fn converted(
        &self,
        into: &str,
        keep_equipment: bool,
        keep_pickup: bool,
    ) -> Option<Entity<Infallible>> {
        let from = self.mob()?;
        let kind = magnetite_data::entities::by_name(into)?;
        let mut to = super::new_mob(0, kind, self.pos, crate::entity::entity_rng())?;
        to.dim = self.dim;
        to.old_pos = self.old_pos;
        to.yaw = self.yaw;
        to.pitch = self.pitch;
        to.head_yaw = self.head_yaw;
        to.body_yaw = self.body_yaw;
        to.vel = self.vel;
        to.on_ground = self.on_ground;
        to.fall_distance = self.fall_distance;
        to.no_gravity = self.no_gravity;
        to.leash = self.leash;
        to.leash_save = self.leash_save;
        // Custom name, its visibility, silence and no gravity carry over.
        for index in [
            entity::DATA_CUSTOM_NAME.index,
            entity::DATA_CUSTOM_NAME_VISIBLE.index,
            entity::DATA_SILENT.index,
            entity::DATA_NO_GRAVITY.index,
        ] {
            if let Some(v) = self.meta.get(index).cloned() {
                to.meta.set(index, v);
            }
        }
        // The burning and gliding flags, then no AI and the left hand.
        let shared = entity::DATA_SHARED_FLAGS_ID.index;
        let flags = byte(self.meta.get(shared)) & (1 | -128);
        if flags != 0 {
            let cur = byte(to.meta.get(shared));
            to.meta.set(shared, MetaValue::Byte(cur | flags));
        }
        let mob_flags = mob::DATA_MOB_FLAGS_ID.index;
        let hands = byte(self.meta.get(mob_flags)) & 3;
        let cur = byte(to.meta.get(mob_flags));
        if cur & 3 != hands {
            to.meta.set(mob_flags, MetaValue::Byte((cur & !3) | hands));
        }
        if let Some(data) = self.kept("data").cloned() {
            to.set_kept("data", Some(data));
        }
        if self.breaks_doors() {
            to.set_breaks_doors(true);
        }
        let young = self.is_young();
        let age = from.x.age;
        {
            let t = to.mob_mut()?;
            t.hurt_time = from.hurt_time;
            t.hurt_by_player_time = from.hurt_by_player_time;
            t.invulnerable = from.invulnerable;
            t.invulnerable_time = from.invulnerable_time;
            t.damage_cooldown = from.damage_cooldown;
            t.x.no_ai = from.x.no_ai;
            t.x.persistent |= from.x.persistent;
            // A converted mob gets no spawn gear.
            t.x.equip.done = true;
            if keep_pickup {
                t.x.equip.pickup = from.x.equip.pickup;
            }
        }
        if keep_equipment {
            for slot in 0..6 {
                let stack = &from.x.equip.slots[slot];
                if !stack.is_empty() {
                    to.set_equipment(slot, stack.clone());
                    if let Some(t) = to.mob_mut() {
                        t.x.equip.drop[slot] = from.x.equip.drop[slot];
                    }
                }
            }
            for slot in [super::equip::BODY, super::equip::SADDLE] {
                let stack = self.equipment(slot);
                if !stack.is_empty() {
                    to.set_equipment(slot, stack);
                }
            }
        }
        to.set_absorption(self.absorption());
        for e in &self.mob_effects {
            to.add_mob_effect(e.clone());
        }
        if young && babyable(into) {
            to.apply_age(super::state::BABY_AGE);
        }
        if super::nbt::saves_age(self.kind.name) && super::nbt::saves_age(into) {
            to.apply_age(age);
        }
        to.zoglin_loaded();
        Some(to)
    }

    /// The mob a conversion turns this one into, none if it does not apply.
    pub fn conversion_of(&self, how: Conversion, difficulty: u8) -> Option<Entity<Infallible>> {
        let into = target_of(self.kind.name, how)?;
        let name = short(self.kind.name);
        let (keep_equipment, keep_pickup) = match (how, name) {
            (Conversion::Zombified, "hoglin") => (true, false),
            (Conversion::Drowned | Conversion::Frozen | Conversion::Zombified, _) => (true, true),
            (Conversion::Infection { .. }, _) => (true, true),
            (Conversion::Lightning { .. }, "pig") => (false, true),
            _ => (false, false),
        };
        let mut to = self.converted(into, keep_equipment, keep_pickup)?;
        match (how, short(into)) {
            (Conversion::Drowned, "drowned") => {
                let trident =
                    crate::item_info::item_name(to.equipment(super::equip::MAINHAND).item)
                        == "trident";
                if let Some(t) = to.mob_mut()
                    && trident
                    && !t.x.trident
                {
                    t.x.trident = true;
                    t.goals.add_trident();
                }
            }
            (Conversion::Zombified, _) => {
                if let Some(n) = effect("minecraft:nausea", NAUSEA_TICKS) {
                    to.add_mob_effect(n);
                }
            }
            (Conversion::Metamorphosis, _) => {
                to.m().x.persistent = true;
                reroll_hand(&mut to);
            }
            (Conversion::Infection { .. }, _) => self.infect_into(&mut to, difficulty),
            (Conversion::Lightning { .. }, "zombified_piglin") => {
                // Like populateDefaultEquipmentSlots of the zombified piglin.
                let weapon = if to.rng.next_int(20) == 0 {
                    "golden_spear"
                } else {
                    "golden_sword"
                };
                to.set_equipment(super::equip::MAINHAND, item(weapon));
                to.m().x.persistent = true;
            }
            (Conversion::Lightning { .. }, _) => {
                to.m().x.persistent = true;
                reroll_hand(&mut to);
            }
            _ => {}
        }
        Some(to)
    }

    // The villager life a zombie villager keeps, like convertVillagerToZombieVillager.
    fn infect_into(&self, to: &mut Entity<Infallible>, difficulty: u8) {
        let finalized = self.meta_flag(villager::DATA_VILLAGER_DATA_FINALIZED.index);
        if let Some(d) = self.meta.get(villager::DATA_VILLAGER_DATA.index).cloned() {
            to.meta.set(zombie_villager::DATA_VILLAGER_DATA.index, d);
        }
        if finalized {
            to.meta.set(
                zombie_villager::DATA_VILLAGER_DATA_FINALIZED.index,
                MetaValue::Boolean(true),
            );
        }
        let trading = self.mob().and_then(|m| m.x.trading.as_deref());
        if let Some(z) = to.zv_mut() {
            z.finalized = finalized;
            if let Some(t) = trading {
                z.gossips = t.gossips.clone();
                z.offers = Some(t.offers.clone());
                z.xp = t.xp;
            }
        }
        // Zombie finalizeSpawn picks up loot by difficulty and rolls the hand again.
        let special = match difficulty {
            0 | 1 => 0.0,
            2 => 0.5,
            _ => 1.0,
        };
        let pickup = to.rng.next_float() < 0.55 * special;
        if let Some(t) = to.mob_mut() {
            t.x.equip.pickup = pickup;
        }
        reroll_hand(to);
    }

    /// A plugin stopped a conversion, which starts over like the Paper fixes against repeats.
    pub fn conversion_cancelled(&mut self, how: Conversion) {
        match how {
            Conversion::Drowned | Conversion::Frozen => {
                let name = self.mob().map_or("", |m| m.x.name);
                let t = match how {
                    Conversion::Drowned => &DROWNING,
                    _ => frost_tracker_of(name).unwrap_or(&FREEZING),
                };
                if let Some(s) = self.convert_state() {
                    *s.counters(t.frost).1 = -1;
                }
                self.meta.set(t.slot, MetaValue::Boolean(false));
            }
            Conversion::Zombified | Conversion::Metamorphosis => {
                if let Some(s) = self.convert_state() {
                    s.time = 0;
                }
            }
            _ => {}
        }
    }

    /// Sounds the old mob makes once its conversion went through.
    pub fn conversion_sound(&mut self, how: Conversion, fx: &mut Vec<Effect>) {
        if how == Conversion::Metamorphosis {
            self.play_sound("minecraft:entity.tadpole.grow_up", 0.15, 1.0, fx);
        }
    }

    /// A piglin about to zombify stops admiring and drops the gold it took, like cancelAdmiring.
    pub fn stop_admiring(&mut self) -> Option<ItemStack> {
        let m = self.mob_mut()?;
        m.x.barter.take()?;
        Some(item("gold_ingot"))
    }

    /// A villager struck into a witch gives up its points of interest, like releaseAllPois.
    pub fn release_pois(&mut self, fx: &mut Vec<Effect>) {
        self.villager_died(fx);
    }

    /// A zombie villager whose cure a plugin stopped no longer cures, like Paper time of minus one.
    pub fn stop_curing(&mut self) {
        if let Some(z) = self.zv_mut() {
            z.conversion = -1;
            z.starter = None;
        }
        self.meta.set(
            zombie_villager::DATA_CONVERTING_ID.index,
            MetaValue::Boolean(false),
        );
        self.remove_mob_effect_by("minecraft:strength", EffectCause::of(cause::CONVERSION));
    }

    /// True when lightning acts on the entity itself instead of the usual burn and hurt.
    pub(crate) fn lightning_reacts(
        &self,
        n: &NearEntity,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let (reacts, replaces) = match crate::entity::kind_name(n.kind) {
            "minecraft:pig" | "minecraft:villager" => {
                let on = level.difficulty() != 0;
                (on, on)
            }
            "minecraft:mooshroom" => (true, true),
            "minecraft:creeper" => (true, false),
            _ => (false, false),
        };
        if reacts {
            fx.push(Effect::Game(GameOp::Convert {
                mob: n.id,
                how: Conversion::Lightning {
                    bolt: self.id,
                    uuid: self.uuid,
                    pos: self.pos,
                },
            }));
        }
        replaces
    }

    /// Lightning struck a mooshroom, which changes color once per bolt, like its thunderHit.
    pub fn mooshroom_struck(&mut self, bolt: Uuid, fx: &mut Vec<Effect>) {
        let Some(s) = self.convert_state() else {
            return;
        };
        if s.last_bolt == Some(bolt) {
            return;
        }
        s.last_bolt = Some(bolt);
        let index = mushroom_cow::DATA_TYPE.index;
        let brown = matches!(self.meta.get(index), Some(MetaValue::Int(1)));
        self.meta
            .set(index, MetaValue::Int(if brown { 0 } else { 1 }));
        self.play_sound("minecraft:entity.mooshroom.convert", 2.0, 1.0, fx);
    }

    /// Lightning charges a creeper, like its thunderHit.
    pub fn charge_creeper(&mut self) {
        let Some(m) = self.mob_mut() else {
            return;
        };
        m.x.powered = true;
        self.meta
            .set(creeper::DATA_IS_POWERED.index, MetaValue::Boolean(true));
    }

    /// Writes the conversion counters, like the vanilla addAdditionalSaveData of each type.
    pub(crate) fn save_conversion(&self, tag: &mut Compound) {
        let Some(m) = self.mob() else {
            return;
        };
        let s = m.x.convert.as_deref();
        let time = s.map_or(0, |s| s.time);
        let name = m.x.name;
        // Like ConversionTracker addAdditionalSaveData of each tracker the type runs.
        for t in [tracker_of(name), frost_tracker_of(name)]
            .into_iter()
            .flatten()
        {
            let (afflicted, ticks, left) = match s {
                Some(s) if t.frost => (s.frost_afflicted, s.frost_time, s.frost_conversion),
                Some(s) => (s.afflicted, s.time, s.conversion),
                None => (!t.frost && self.in_water, 0, -1),
            };
            let left = if self.meta_flag(t.slot) { left } else { -1 };
            tag.insert(t.conversion_tag.into(), Tag::Int(left));
            tag.insert(
                t.affliction_tag.into(),
                Tag::Int(if afflicted { ticks } else { -1 }),
            );
        }
        match name {
            "piglin" | "piglin_brute" | "hoglin" => {
                tag.insert("TimeInOverworld".into(), Tag::Int(time));
            }
            "tadpole" => {
                tag.insert("Age".into(), Tag::Int(time));
                tag.insert(
                    "AgeLocked".into(),
                    Tag::from(self.meta_flag(tadpole::AGE_LOCKED.index)),
                );
            }
            _ => {}
        }
    }

    /// Reads what save_conversion wrote, like the vanilla readAdditionalSaveData of each type.
    pub(crate) fn load_conversion(&mut self, tag: &Compound) {
        let Some(name) = self
            .mob()
            .filter(|m| m.x.convert.is_some())
            .map(|m| m.x.name)
        else {
            return;
        };
        let int = |k: &str| tag.get(k).and_then(Tag::as_i64).map(|v| v as i32);
        let trackers = [tracker_of(name), frost_tracker_of(name)];
        if trackers.iter().any(Option::is_some) {
            for t in trackers.into_iter().flatten() {
                let ticks = int(t.affliction_tag).unwrap_or(0);
                let left = int(t.conversion_tag).unwrap_or(-1);
                if let Some(s) = self.convert_state() {
                    let (time, conversion, _) = s.counters(t.frost);
                    *time = ticks;
                    *conversion = left;
                }
                self.meta.set(t.slot, MetaValue::Boolean(left != -1));
            }
            return;
        }
        match name {
            "piglin" | "piglin_brute" | "hoglin" => {
                let time = int("TimeInOverworld").unwrap_or(0);
                if let Some(s) = self.convert_state() {
                    s.time = time;
                }
            }
            "tadpole" => {
                let locked = tag
                    .get("AgeLocked")
                    .and_then(Tag::as_i64)
                    .is_some_and(|v| v != 0);
                self.meta
                    .set(tadpole::AGE_LOCKED.index, MetaValue::Boolean(locked));
                let age = int("Age").unwrap_or(0);
                if let Some(s) = self.convert_state() {
                    s.time = age;
                }
            }
            _ => {}
        }
    }
}

// Mob finalizeSpawn rolls the left hand again.
fn reroll_hand(e: &mut Entity<Infallible>) {
    let left = e.rng.next_float() < 0.05;
    let index = mob::DATA_MOB_FLAGS_ID.index;
    let cur = byte(e.meta.get(index));
    let new = if left { cur | 2 } else { cur & !2 };
    if new != cur {
        e.meta.set(index, MetaValue::Byte(new));
    }
}

#[cfg(test)]
#[path = "convert_tests.rs"]
mod tests;
