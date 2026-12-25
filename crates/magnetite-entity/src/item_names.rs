// Names of item stacks as the game shows them.

use crate::item_info::{component, item_name, removed};
use magnetite_data::registries::POTION;
use magnetite_protocol::types::{ComponentValue, ItemStack, PotionContents, ProfileData};
use magnetite_text::Component;

// The name a player or a book title gave the stack.
fn given_name(stack: &ItemStack) -> Option<Component> {
    if let Some(ComponentValue::Text(name)) = component(stack, "custom_name") {
        return Some(name.clone());
    }
    match component(stack, "written_book_content") {
        Some(ComponentValue::WrittenBook(book)) if !book.title.raw.trim().is_empty() => {
            Some(Component::text(book.title.raw.clone()))
        }
        _ => None,
    }
}

// Long and strong potions share the name of the plain one.
fn brew(contents: &PotionContents) -> String {
    if let Some(name) = &contents.custom_name {
        return name.clone();
    }
    let id = contents
        .potion
        .as_ref()
        .and_then(|p| POTION.name(p.0 as u32));
    let id = id.map_or("empty", |n| n.strip_prefix("minecraft:").unwrap_or(n));
    let plain = id.strip_prefix("long_").or(id.strip_prefix("strong_"));
    plain.unwrap_or(id).to_owned()
}

// Names that depend on what the stack holds.
fn special_name(stack: &ItemStack) -> Option<Component> {
    let item = item_name(stack.item);
    match item {
        "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow" => {
            let Some(ComponentValue::PotionContents(brewed)) = component(stack, "potion_contents")
            else {
                return None;
            };
            let key = format!("item.minecraft.{item}.effect.{}", brew(brewed));
            Some(Component::translate(key, vec![]))
        }
        "compass" => component(stack, "lodestone_tracker")
            .map(|_| Component::translate("item.minecraft.lodestone_compass", vec![])),
        "shield" => {
            let Some(ComponentValue::VarInt(color)) = component(stack, "base_color") else {
                return None;
            };
            let color = crate::item_nbt::DYES.get(*color as usize)?;
            let key = format!("item.minecraft.shield.{color}");
            Some(Component::translate(key, vec![]))
        }
        "player_head" => {
            let Some(ComponentValue::Profile(owner)) = component(stack, "profile") else {
                return None;
            };
            let name = match &owner.profile {
                ProfileData::Full(p) => Some(p.name.clone()),
                ProfileData::Partial(p) => p.name.clone(),
            };
            let key = "block.minecraft.player_head.named";
            Some(Component::translate(key, vec![Component::text(name?)]))
        }
        _ => None,
    }
}

/// The name of the item of a stack without a name it was given.
pub fn own_name(stack: &ItemStack) -> Component {
    if let Some(name) = special_name(stack) {
        return name;
    }
    match component(stack, "item_name") {
        Some(ComponentValue::Text(name)) => name.clone(),
        _ if removed(stack, "item_name") => Component::text(""),
        _ => Component::translate(format!("item.minecraft.{}", item_name(stack.item)), vec![]),
    }
}

/// The name of a stack in a menu.
pub fn hover_name(stack: &ItemStack) -> Component {
    given_name(stack).unwrap_or_else(|| own_name(stack))
}

#[cfg(test)]
mod tests {}
