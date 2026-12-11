// Play state packets, split by area.

mod join;
pub use join::*;

mod inventory;
pub use inventory::*;
mod metadata;
pub use metadata::*;

mod entity;
pub use entity::*;
mod world;
pub use world::*;

mod chat;
pub use chat::*;

mod common;
pub use common::*;
mod stats;
pub use stats::*;
mod recipe_book;
pub use recipe_book::*;
mod advancement;
pub use advancement::*;
mod map;
pub use map::*;
mod waypoint;
pub use waypoint::*;
mod debug;
pub use debug::*;

use crate::samples::Sample;

/// Id of a vanilla registry entry by name, for sample packets.
pub(super) fn rid(r: &magnetite_data::registry::Registry, name: &str) -> i32 {
    r.id(name)
        .unwrap_or_else(|| panic!("unknown registry entry {name}")) as i32
}

/// Item stack template of an item name, for sample packets.
pub(super) fn stack(item: &str, count: i32) -> crate::types::recipe::SlotStackTemplate {
    crate::types::recipe::SlotStackTemplate {
        item: rid(&magnetite_data::registries::ITEM, item),
        count,
        components: Default::default(),
    }
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    join::samples(out);
    inventory::samples(out);
    metadata::samples(out);
    entity::samples(out);
    world::samples(out);
    chat::samples(out);
    common::samples(out);
    stats::samples(out);
    recipe_book::samples(out);
    advancement::samples(out);
    map::samples(out);
    waypoint::samples(out);
    debug::samples(out);
}
