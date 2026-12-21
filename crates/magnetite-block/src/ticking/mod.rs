// Fluids, falling blocks, growth and other ticking blocks.

#[macro_use]
pub(crate) mod util;
mod bonemeal;
mod capture;
pub mod effects;
mod falling;
mod fire;
pub mod fluid;
#[cfg(test)]
mod grow_event_tests;
mod liquid;
mod plants;
mod spread;
#[cfg(test)]
pub(crate) mod testlevel;
mod weather;

use crate::behaviour::Behaviour;
use crate::level::{Level, Pos};

pub use bonemeal::{Fertilized, bonemeal, fertilize};
pub use falling::{
    FALLING_BLOCK, Landing, damaged_anvil, fall, fall_with, falling_block_broke,
    falling_block_landed, is_free, land, scaffold_distance, state_to_nbt,
};
pub use fire::{
    can_be_lit_at as fire_can_be_lit_at, can_be_placed_at as fire_can_be_placed_at, fire_state,
    ignite_odds, ignited_by_lava, is_flammable,
};
pub use fluid::{FluidState, Kind as FluidKind, fluid_at, fluid_of, place_liquid};
pub(crate) use plants::turn_potted_eyeblossom;
pub(crate) use spread::drips_on;
pub use spread::{
    brittle_ice_step_on, fewer_eggs, ice_player_destroy, is_brittle_ice, lightning_cleans,
    tread_on_eggs,
};
pub use util::{face_center_sturdy, face_rigid_sturdy, face_sturdy, in_tag};
pub use weather::{
    handle_precipitation, receive_drip, should_freeze, should_snow, tick_precipitation,
};

static WATER: liquid::Liquid = liquid::Liquid(fluid::Kind::Water);
static LAVA: liquid::Liquid = liquid::Liquid(fluid::Kind::Lava);
static BUBBLE: liquid::BubbleColumn = liquid::BubbleColumn;

pub(crate) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    match short {
        "water" => Some(&WATER),
        "lava" => Some(&LAVA),
        "bubble_column" => Some(&BUBBLE),
        _ => falling::lookup(short)
            .or_else(|| plants::lookup(short))
            .or_else(|| spread::lookup(short))
            .or_else(|| fire::lookup(short)),
    }
}

/// Runs a scheduled fluid tick for a fluid registry id at a position.
pub fn fluid_tick(level: &mut dyn Level, pos: Pos, fluid_id: u32) {
    fluid::tick(level, pos, fluid_id);
}

/// Schedules the fluid tick a block holding a source needs after one of its neighbours changed.
pub fn fluid_shape_update(level: &mut dyn Level, pos: Pos, state: u32) {
    fluid::on_shape_update(level, pos, state);
}

/// Random tick of the fluid a state holds.
pub fn fluid_random_tick(level: &mut dyn Level, pos: Pos, state: u32) {
    if fluid::fluid_of(state).is_some_and(|f| f.kind == fluid::Kind::Lava)
        && fluid::is_liquid_block(state)
    {
        fire::lava_random_tick(level, pos);
    }
}
