#![doc = "Menus, slots, click logic and recipes, independent of the game."]

mod display;
pub mod enchant;
pub mod furnace;
pub mod hash;
mod hash_components;
#[cfg(test)]
mod hash_tests;
mod layout;
pub mod menu;
#[cfg(test)]
mod mount_tests;
pub mod recipe;
mod special;
pub mod stack;
mod workstations;

pub use display::display;
pub use layout::{fuel_ticks, inventory_menu, is_fuel, new_menu};
pub use menu::{
    Drag, Event, Kind, Loc, Menu, MountFacts, OFFHAND, OUTSIDE, Out, Remote, Role, Slot,
    WorkstationState,
};
pub use recipe::{
    Cook, Grid, Ingredient, PluginRecipe, Recipe, Recipes, change_plugin_recipes, recipes,
    recipes_generation, set_pack_recipes,
};
pub use workstations::{
    anvil_rename, cost_a, enchant_apply, enchant_list, merchant_active, merchant_changed,
    merchant_select, table_offers,
};
