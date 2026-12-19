// Items that pick a block.

use super::{blockentity, stack};
use crate::state::{self, prop};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_world::BlockEntity;

// Item of a block whose own item is another one.
fn other_item(state: u32) -> Option<&'static str> {
    use magnetite_data::block_data::is_a;
    let name = state::name(state);
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        "attached_pumpkin_stem" => "minecraft:pumpkin_seeds",
        "attached_melon_stem" => "minecraft:melon_seeds",
        "bamboo_sapling" => "minecraft:bamboo",
        "cave_vines_plant" => "minecraft:glow_berries",
        "kelp_plant" => "minecraft:kelp",
        "weeping_vines_plant" => "minecraft:weeping_vines",
        "twisting_vines_plant" => "minecraft:twisting_vines",
        "tall_seagrass" => "minecraft:seagrass",
        "piston_head" if prop(state, "type") == Some("sticky") => "minecraft:sticky_piston",
        "piston_head" => "minecraft:piston",
        _ if is_a(state, "CandleCakeBlock") => "minecraft:cake",
        _ => {
            let plant = crate::blocks::plant_of_pot(state)?;
            let id = magnetite_data::registries::ITEM.id(&format!("minecraft:{plant}"))?;
            magnetite_data::registries::ITEM.name(id)?
        }
    })
}

// Keeps one property of the state on the stack.
fn keep_state(item: &mut ItemStack, state: u32, key: &str) {
    if let Some(value) = prop(state, key) {
        let kept = ComponentValue::BlockState(vec![(key.to_owned(), value.to_owned())]);
        stack::set_component(item, "minecraft:block_state", kept);
    }
}

/// The stack that picks a block. Empty for blocks nobody can pick.
pub fn clone_item(state: u32, be: Option<&BlockEntity>, data: bool) -> ItemStack {
    use magnetite_data::block_data::{is_a, item};
    let Some(name) = other_item(state).or_else(|| item(state)) else {
        return ItemStack::empty();
    };
    let mut picked = stack::stack_of(name, 1);
    if picked.is_empty() {
        return picked;
    }
    let kind = be.map(|b| b.kind.strip_prefix("minecraft:").unwrap_or(&b.kind));
    match (kind, be) {
        (Some("banner" | "copper_golem_statue"), Some(be)) => {
            crate::loot::apply_components(&mut picked, blockentity::components(be));
        }
        (Some("decorated_pot"), Some(be)) => {
            let mut all = blockentity::components(be);
            all.retain(|name, _| name == "minecraft:pot_decorations");
            crate::loot::apply_components(&mut picked, all);
        }
        _ => {}
    }
    if kind == Some("copper_golem_statue") {
        keep_state(&mut picked, state, "copper_golem_pose");
    } else if is_a(state, "LightBlock") {
        keep_state(&mut picked, state, "level");
    } else if is_a(state, "TestBlock") {
        keep_state(&mut picked, state, "mode");
    } else if data && is_a(state, "BeehiveBlock") {
        keep_state(&mut picked, state, "honey_level");
    }
    picked
}
