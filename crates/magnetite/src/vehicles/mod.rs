// Riding, vehicles, hanging entities and thrown potions on the game side.

#[cfg(test)]
mod boat_tests;
mod carts;
pub(crate) mod golems;
mod interact;
pub(crate) mod potions;
mod riding;
mod spin;
mod throw;
mod water;

pub(crate) use interact::{
    attack, chest_read, chest_write, interact, open_container, packet, use_on_block,
};
pub(crate) use interact::{bind_to_knot, consume_one, painting_variants, tick_leashed};
pub(crate) use riding::{apply, tick, unseat};
#[cfg(test)]
pub(crate) use spin::tick as spin_tick;
pub(crate) use spin::{Spin, start_spin};
pub(crate) use throw::use_in_air;
pub(crate) use water::put_out;
