// The potent sulfur block that makes geysers.

use super::attached::default_entity;
use super::util::{in_tag, is_water_source, water_at};
use crate::GameEvent;
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, center, offset};
use crate::state::{block_id, prop, with};
use magnetite_data::blocks::{Fluid, fluid};
use magnetite_world::BlockEntity;

/// Property that holds what a geyser does.
pub const STATE: &str = "potent_sulfur_state";
/// Saved seconds until a geyser changes.
pub const COUNTDOWN: &str = "countdown";

/// Potent sulfur.
pub struct PotentSulfur;

// True for solid blocks and fluid sources.
fn still(state: u32) -> bool {
    fluid(state) == Fluid::None || crate::state::int(state, "level") == 0
}

// What the water above and the block below make of it.
fn settled(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    if !water_at(level, offset(pos, Dir::Up)) {
        return with(state, STATE, "dry");
    }
    let below = level.block(offset(pos, Dir::Down));
    if in_tag(below, "minecraft:causes_continuous_geyser_eruptions") && still(below) {
        return with(state, STATE, "continuous");
    }
    if !in_tag(below, "minecraft:causes_periodic_geyser_eruptions") || !still(below) {
        return with(state, STATE, "wet");
    }
    match prop(state, STATE) {
        Some("erupting") => state,
        _ => with(state, STATE, "dormant"),
    }
}

impl Behaviour for PotentSulfur {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(settled(level, default, ctx.pos))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        let new = settled(level, state, pos);
        // A new geyser counts down from the start.
        if prop(new, STATE) == Some("dormant")
            && prop(state, STATE) != Some("dormant")
            && let Some(be) = level.block_entity_mut(pos)
        {
            be.data.insert(COUNTDOWN.into(), (-1).into());
        }
        new
    }

    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        let sound = match prop(state, STATE) {
            Some("erupting") => "block.potent_sulfur.geyser_eruption",
            Some("continuous") => "block.potent_sulfur.geyser_continuous_eruption",
            _ => return,
        };
        level.block_event(pos, block_id(state), 0, 0);
        level.sound(center(pos), sound, 1.0, 1.0);
        crate::game_event(level, GameEvent::BlockActivate, pos, None, Some(state));
    }

    fn triggered_event(&self, _: &mut dyn Level, _: u32, _: Pos, _: u8, _: u8) -> bool {
        true
    }

    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

// True when a geyser flows through a block.
fn open(state: u32) -> bool {
    magnetite_data::blocks::collision_boxes(state).is_empty()
}

/// The open block on top of the water over potent sulfur.
pub fn geyser_mouth(level: &dyn Level, sulfur: Pos) -> Option<Pos> {
    const MOST_WATER: i32 = 4;
    for up in 1..=MOST_WATER + 1 {
        let at = [sulfur[0], sulfur[1] + up, sulfur[2]];
        let state = level.block(at);
        if !open(state) {
            return None;
        }
        if !is_water_source(state) {
            return Some(at);
        }
    }
    None
}

/// How many blocks above the sulfur a geyser lifts entities.
pub fn geyser_height(level: &dyn Level, sulfur: Pos, water: i32) -> i32 {
    let most = 6 * water;
    (0..most)
        .find(|i| !open(level.block([sulfur[0], sulfur[1] + 1 + i, sulfur[2]])))
        .unwrap_or(most)
}

#[cfg(test)]
#[path = "geyser_tests.rs"]
mod tests;
