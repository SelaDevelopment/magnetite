// Ice, frosted ice and brittle ice, the melting and cracking ice blocks.

use super::{block_light, evaporates, remove_block};
use crate::behaviour::Behaviour;
use crate::level::{Dir, EntityRef, Level, Pos, center, flags, offset};
use crate::state::{int, with_int};
use crate::ticking::fluid::is_liquid_block;
use crate::ticking::util::{below, bid, in_tag, set};
use crate::update::set_block;
use magnetite_data::light;
use magnetite_protocol::types::ItemStack;

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    match short {
        "ice" => Some(&ICE),
        "frosted_ice" => Some(&FROSTED),
        _ => None,
    }
}

struct Ice;
static ICE: Ice = Ice;

// Melts an ice block into water, like IceBlock.melt which emits the game event first.
fn melt(level: &mut dyn Level, state: u32, pos: Pos) {
    let gone = evaporates(level);
    let water = crate::dflt!("minecraft:water");
    let into = if gone { 0 } else { water };
    // Like Paper, the block fade event may keep the ice.
    if crate::plugin::change(crate::plugin::kinds::BLOCK_FADE, pos, into).is_none() {
        return;
    }
    crate::game_event(
        level,
        crate::GameEvent::BlockDestroy,
        pos,
        None,
        Some(state),
    );
    if gone {
        remove_block(level, pos);
    } else {
        set(level, pos, water);
        crate::update::neighbor_changed(level, pos, bid(water));
    }
}

impl Behaviour for Ice {
    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if block_light(level, pos, 5) > 11 - light::dampening(state) as i32 {
            melt(level, state, pos);
        }
    }
}

// True when an enchantment of the tool is in the prevents_ice_melting tag.
fn keeps_ice_solid(tool: &ItemStack) -> bool {
    let Some(reg) = magnetite_data::network::registry("minecraft:enchantment") else {
        return false;
    };
    magnetite_entity::item_info::enchantments(tool)
        .iter()
        .filter_map(|(name, _)| reg.id_of(&format!("minecraft:{name}")))
        .any(|id| {
            crate::items::stack::in_tag(
                "minecraft:enchantment",
                "minecraft:prevents_ice_melting",
                id as i32,
            )
        })
}

// Block an ice block leaves when it melts away, like meltsInto where brittle ice leaves air.
fn melts_into(state: u32) -> u32 {
    if bid(state) == crate::bkid!("minecraft:brittle_ice") {
        0
    } else {
        crate::dflt!("minecraft:water")
    }
}

/// Ice mined over a solid block or a liquid melts, like IceBlock.playerDestroy after the drops.
pub fn ice_player_destroy(level: &mut dyn Level, state: u32, pos: Pos, tool: &ItemStack) {
    if !magnetite_data::block_data::is_a(state, "IceBlock") || keeps_ice_solid(tool) {
        return;
    }
    if evaporates(level) {
        remove_block(level, pos);
        return;
    }
    let under = level.block(below(pos));
    if in_tag(under, "minecraft:ice_melts_when_destroyed_above") || is_liquid_block(under) {
        set(level, pos, melts_into(state));
    }
}

// Frosted ice and brittle ice, the ice that cracks through four ages.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cracking {
    Frosted,
    Brittle,
}

impl Cracking {
    fn id(self) -> u32 {
        match self {
            Cracking::Frosted => crate::bkid!("minecraft:frosted_ice"),
            Cracking::Brittle => crate::bkid!("minecraft:brittle_ice"),
        }
    }

    // Frosted ice melts into water, brittle ice breaks without drops.
    fn melt(self, level: &mut dyn Level, state: u32, pos: Pos) {
        match self {
            Cracking::Frosted => melt(level, state, pos),
            Cracking::Brittle => {
                crate::update::destroy_block(level, pos, false, flags::LIMIT);
            }
        }
    }

    fn tick_delay(self, level: &mut dyn Level) -> i32 {
        match self {
            Cracking::Frosted => next_between(level, 20, 40),
            Cracking::Brittle => 24,
        }
    }

    // Ages the ice one step or melts it at the last age, true when it melted.
    fn slightly_melt(self, level: &mut dyn Level, state: u32, pos: Pos) -> bool {
        let age = int(state, "age");
        if age >= 3 {
            self.melt(level, state, pos);
            return true;
        }
        set_block(level, pos, with_int(state, "age", age + 1), flags::CLIENTS);
        if self == Cracking::Brittle {
            level.sound(center(pos), "minecraft:block.brittle_ice.crack", 1.0, 1.0);
            if age == 0 {
                level.level_event(2014, pos, state as i32);
            }
        }
        crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(state));
        false
    }

    // Ages the neighbours of the same ice, waking those that did not melt, like propagateMelting.
    fn propagate(self, level: &mut dyn Level, pos: Pos) {
        let id = self.id();
        for dir in Dir::ALL {
            let np = offset(pos, dir);
            let ns = level.block(np);
            if bid(ns) == id && !self.slightly_melt(level, ns, np) {
                let delay = self.tick_delay(level);
                level.schedule_tick(np, id, delay, 0);
            }
        }
    }
}

struct Frosted;
static FROSTED: Frosted = Frosted;

// True when fewer than the limit of the six neighbours are frosted ice.
fn fewer_neighbours(level: &dyn Level, pos: Pos, limit: i32) -> bool {
    let id = Cracking::Frosted.id();
    let n = Dir::ALL
        .into_iter()
        .filter(|&d| bid(level.block(offset(pos, d))) == id)
        .count() as i32;
    n < limit
}

// Random delay between the bounds, like Mth.nextInt.
fn next_between(level: &mut dyn Level, min: i32, max: i32) -> i32 {
    min + level.next_int(max - min + 1)
}

// True when light is enough to crack frosted ice, like shouldEnvironmentIncreaseCracking.
fn environment_cracks(level: &mut dyn Level, state: u32, pos: Pos) -> bool {
    if level.next_int(3) != 0 && !fewer_neighbours(level, pos, 4) {
        return false;
    }
    let brightness = if level.dimension() == "minecraft:the_end" {
        block_light(level, pos, 8)
    } else {
        level.raw_brightness(pos)
    };
    brightness > 11 - int(state, "age") - light::dampening(state) as i32
}

impl Behaviour for Frosted {
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        let delay = next_between(level, 60, 120);
        level.schedule_tick(pos, bid(state), delay, 0);
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let ice = Cracking::Frosted;
        if environment_cracks(level, state, pos) && ice.slightly_melt(level, state, pos) {
            ice.propagate(level, pos);
        } else {
            let delay = ice.tick_delay(level);
            level.schedule_tick(pos, bid(state), delay, 0);
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        source: u32,
        _moved: bool,
    ) {
        if source == bid(state) && fewer_neighbours(level, pos, 2) {
            melt(level, state, pos);
        }
    }
}

/// True for brittle ice, which entities standing on it crack.
pub fn is_brittle_ice(state: u32) -> bool {
    bid(state) == Cracking::Brittle.id()
}

// True when the entity cracks brittle ice, like shouldEntityIncreaseCracking.
fn cracks_brittle_ice(level: &dyn Level, by: &EntityRef, protected: Option<bool>) -> bool {
    let spared = magnetite_data::entities::by_name(&by.kind).is_some_and(|k| {
        crate::items::stack::in_tag(
            "minecraft:entity_type",
            "minecraft:does_not_break_brittle_ice",
            k.id as i32,
        )
    });
    if !by.living || spared {
        return false;
    }
    match protected {
        Some(p) => !p,
        None => level.rule("mob_griefing") != 0,
    }
}

/// An entity stood on brittle ice, like BrittleIceBlock.stepOn, protected is set for players only.
pub fn brittle_ice_step_on(
    level: &mut dyn Level,
    pos: Pos,
    by: &EntityRef,
    protected: Option<bool>,
) {
    let ice = Cracking::Brittle;
    let state = level.block(pos);
    if bid(state) != ice.id()
        || !cracks_brittle_ice(level, by, protected)
        || level.has_scheduled_tick(pos, ice.id())
    {
        return;
    }
    if ice.slightly_melt(level, state, pos) {
        ice.propagate(level, pos);
    }
    let delay = ice.tick_delay(level);
    level.schedule_tick(pos, ice.id(), delay, 0);
}
