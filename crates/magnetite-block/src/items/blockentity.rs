// Block entity data carried by items, placing and picking blocks.

use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_world::BlockEntity;

// Component tag to saved block entity tag, like the vanilla applyImplicitComponents.
fn saved(name: &str, tag: &Tag) -> Option<(&'static str, Tag)> {
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        "custom_name" => ("CustomName", tag.clone()),
        "lock" => ("lock", tag.clone()),
        "bees" => ("bees", tag.clone()),
        "banner_patterns" => ("patterns", tag.clone()),
        "profile" => ("profile", tag.clone()),
        "note_block_sound" => ("note_block_sound", tag.clone()),
        "sign_text_front" => ("front_text", tag.clone()),
        "sign_text_back" => ("back_text", tag.clone()),
        "waxed" => ("is_waxed", Tag::Byte(1)),
        "container" => {
            let Tag::List(list) = tag else {
                return None;
            };
            let items = list
                .iter()
                .filter_map(|t| {
                    let c = t.as_compound()?;
                    let mut item = c.get("item")?.as_compound()?.clone();
                    let slot = c.get("slot")?.as_i64()?;
                    item.insert("Slot".into(), Tag::Byte(slot as i8));
                    Some(Tag::Compound(item))
                })
                .collect();
            ("Items", Tag::List(items))
        }
        "container_loot" => {
            let c = tag.as_compound()?;
            ("LootTable", c.get("loot_table")?.clone())
        }
        "pot_decorations" => {
            let c = tag.as_compound()?;
            let ids = ["back", "left", "right", "front"]
                .iter()
                .map(|k| {
                    c.get(*k)
                        .and_then(Tag::as_compound)
                        .and_then(|i| i.get("id"))
                        .cloned()
                        .unwrap_or_else(|| Tag::String("minecraft:brick".into()))
                })
                .collect();
            ("sherds", Tag::List(ids))
        }
        _ => return None,
    })
}

/// Copies the components of an item stack into the saved data of its block entity.
pub fn apply_item(be: &mut BlockEntity, stack: &ItemStack) {
    let saved_stack = magnetite_entity::item_to_nbt(stack);
    let Some(Tag::Compound(comps)) = saved_stack.get("components") else {
        return;
    };
    for (name, tag) in comps {
        if let Some((key, value)) = saved(name, tag) {
            be.data.insert(key.to_owned(), value);
        }
    }
}

/// Merges the block entity data component of an item into a block entity.
pub fn apply_entity_data(be: &mut BlockEntity, stack: &ItemStack) {
    let Some(ComponentValue::TypedData(d)) =
        super::stack::patched(stack, "minecraft:block_entity_data")
    else {
        return;
    };
    if let Tag::Compound(c) = &d.tag {
        for (k, v) in c {
            if !matches!(k.as_str(), "id" | "x" | "y" | "z") {
                be.data.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Saved data of a block entity as item components, for pick block with data.
pub fn to_item_data(be: &BlockEntity) -> Compound {
    let mut c = be.data.clone();
    c.shift_remove("id");
    c.shift_remove("x");
    c.shift_remove("y");
    c.shift_remove("z");
    c
}
