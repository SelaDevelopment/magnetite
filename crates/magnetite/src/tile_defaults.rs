// What a new block entity saves.

use magnetite_data::facts;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::BlockEntity;
use std::collections::HashMap;
use std::sync::OnceLock;

const COOK_SPEED: (&str, Tag) = ("Paper.CookSpeedMultiplier", Tag::Double(1.0));

// The fields that only plugins can change.
fn own(kind: &str) -> Option<(&'static str, Tag)> {
    match kind {
        "minecraft:furnace" | "minecraft:blast_furnace" | "minecraft:smoker" => Some(COOK_SPEED),
        "minecraft:beacon" => Some(("Paper.Range", Tag::Double(-1.0))),
        "minecraft:beehive" => Some(("Bukkit.MaxEntities", Tag::Int(3))),
        "minecraft:campfire" => Some(("Paper.StopCooking", Tag::ByteArray(vec![0; 4]))),
        _ => None,
    }
}

fn all() -> &'static HashMap<String, Compound> {
    static ALL: OnceLock<HashMap<String, Compound>> = OnceLock::new();
    ALL.get_or_init(|| {
        facts::entries("block_entity")
            .filter_map(|(kind, facts)| {
                let saved = facts["saved"].as_str()?;
                let mut data = magnetite_command::snbt::parse_compound(saved).ok()?;
                if let Some((key, value)) = own(kind) {
                    data.insert(key.to_owned(), value);
                }
                Some((kind.clone(), data))
            })
            .collect()
    })
}

/// Adds the fields that a block entity does not have yet.
pub(crate) fn fill(be: &mut BlockEntity) {
    // A container with a loot table saves no items.
    let looted = magnetite_entity::loot_refill::sealed(&be.data);
    for (key, value) in all().get(&be.kind).into_iter().flatten() {
        let held = be.data.contains_key(key) || looted && key == "Items";
        if !held {
            be.data.insert(key.clone(), value.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_are_filled() {
        let mut furnace = BlockEntity::new("minecraft:furnace");
        furnace
            .data
            .insert("cooking_time_spent".into(), Tag::Int(5));
        fill(&mut furnace);
        assert_eq!(furnace.data.get("cooking_time_spent"), Some(&Tag::Int(5)));
        assert_eq!(furnace.data.get("speed_multiplier"), Some(&Tag::Float(1.0)));
        assert_eq!(furnace.data.get(COOK_SPEED.0), Some(&COOK_SPEED.1));
    }

    #[test]
    fn looted_containers_get_no_items() {
        let mut chest = BlockEntity::new("minecraft:chest");
        chest
            .data
            .insert("LootTable".into(), Tag::from("minecraft:empty"));
        fill(&mut chest);
        assert_eq!(chest.data.get("Items"), None);
    }

    #[test]
    fn every_type_but_the_moving_piston_is_known() {
        let types = &magnetite_data::registries::BLOCK_ENTITY_TYPE.names;
        let unknown: Vec<_> = types.iter().filter(|t| !all().contains_key(**t)).collect();
        assert_eq!(unknown, [&"minecraft:piston"]);
    }
}
