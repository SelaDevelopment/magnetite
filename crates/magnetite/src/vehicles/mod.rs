// Riding, vehicles, hanging entities and thrown potions on the game side.

#[cfg(test)]
mod boarding_tests;
#[cfg(test)]
mod boat_tests;
mod carts;
mod dismount;
#[cfg(test)]
mod end_tests;
pub(crate) mod golems;
mod interact;
#[cfg(test)]
mod lead_tests;
pub(crate) mod potions;
mod rider_effects;
mod riding;
mod spin;
mod throw;
mod water;

pub(crate) use interact::{Drive, click_entity, grab, hand_of, own_click, with_hand};
pub(crate) use interact::{attack, chest_read, chest_write, open_container, packet, use_on_block};
pub(crate) use interact::{bind_to_knot, painting_variants, tick_leashed};
pub(crate) use rider_effects::Ridden;
pub(crate) use riding::{apply, dismount, part, place_riders, tick, unseat};
#[cfg(test)]
pub(crate) use spin::tick as spin_tick;
pub(crate) use spin::{Spin, start_spin};
pub(crate) use throw::use_in_air;
pub(crate) use water::put_out;
