#![doc = "Vanilla block behaviour on any world that implements Level."]

#[cfg(test)]
mod ask_tests;
pub mod asks;
mod behaviour;
pub mod blocks;
#[cfg(test)]
mod click_tests;
pub mod container_loot;
#[cfg(test)]
mod fire_hook_tests;
pub mod items;
mod level;
pub mod loot;
pub mod pattern;
pub mod plugin;
pub mod ray;
pub mod redstone;
mod registry;
pub mod sculk;
#[cfg(test)]
mod world_ask_tests;
pub use magnetite_entity::gameevent::GameEvent;
pub use sculk::{game_event, game_event_at};
mod breaking;
pub mod state;
pub mod ticking;
mod update;

pub use behaviour::{
    Behaviour, Clicker, PlaceContext, Plain, Shot, UseAction, UseContext, UseResult, behaviour,
};
pub use breaking::{Breaking, break_naturally};
pub use level::{
    Audience, BeesOut, Dir, EntityRef, EntityUse, Fertilize, Gear, Level, PistonPush, PlayerFacts,
    Pos, TrackedEntity, TrialMob, default_rule, flags, offset,
};
pub use registry::{drops, pop_resource};
pub use update::{
    STRICT, block_written, command_block_placed, command_place_block, command_set_block,
    destroy_block, destroy_block_by, fluid_remainder, keeps_block_entity, neighbor_changed,
    neighbor_changed_unasked, neighbour_shape_changed, set_block, set_block_limited,
    update_neighbors_at, update_neighbors_except, update_neighbour_for_output_signal,
    update_neighbour_shapes, update_or_destroy,
};
