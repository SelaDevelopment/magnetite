#![doc = "Menus, slots, click logic and recipes, independent of the game."]

mod action;
mod bundle;
mod display;
pub mod enchant;
mod fuel;
pub mod furnace;
pub mod hash;
mod hash_components;
#[cfg(test)]
mod hash_tests;
mod layout;
pub mod menu;
#[cfg(test)]
mod mount_tests;
mod place;
#[cfg(test)]
mod quick_tests;
pub mod recipe;
mod special;
pub mod stack;
mod workstations;

pub use bundle::{Bundle, Pick};
pub use display::display;
pub use fuel::{fuel_ticks, is_fuel};
pub use layout::{crafting_recipe, inventory_menu, new_menu};
pub use menu::{
    Drag, Event, Kind, Loc, Menu, MountFacts, OFFHAND, OUTSIDE, Out, Remote, Role, Slot,
    WorkstationState,
};
pub use recipe::{
    Cook, Grid, Ingredient, PluginRecipe, Recipe, Recipes, change_plugin_recipes, recipe_exists,
    recipes, recipes_generation, set_pack_recipes,
};
pub use workstations::{
    anvil_rename, cost_a, enchant_apply, enchant_list, enchant_reseed, loom_pick, merchant_active,
    merchant_changed, merchant_select, page_count, table_offers,
};
