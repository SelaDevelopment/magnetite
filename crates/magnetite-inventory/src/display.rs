// Recipe book display entries.

use crate::recipe::{Cook, Ingredient, Kind, Recipe, recipes};
use crate::stack::item_id;
use magnetite_protocol::types::recipe::{
    ItemHolderSet, RecipeDisplay, RecipeDisplayEntry, SlotDisplay, SlotStackTemplate,
};

fn slot_display(i: &Ingredient) -> SlotDisplay {
    // Like Paper, the book shows each exact stack with its components.
    if !i.exact.is_empty() {
        return SlotDisplay::Composite(
            i.exact
                .iter()
                .map(|s| {
                    SlotDisplay::ItemStack(Box::new(SlotStackTemplate {
                        item: s.item,
                        count: s.count,
                        components: s.components.clone(),
                    }))
                })
                .collect(),
        );
    }
    match (&i.tag, i.ids.as_slice()) {
        (Some(t), _) => SlotDisplay::Tag(ItemHolderSet::Tag(t.clone())),
        (None, [one]) => SlotDisplay::Item(*one),
        (None, ids) => SlotDisplay::Composite(ids.iter().map(|&x| SlotDisplay::Item(x)).collect()),
    }
}

fn holder_set(i: &Ingredient) -> ItemHolderSet {
    match &i.tag {
        Some(t) => ItemHolderSet::Tag(t.clone()),
        None => ItemHolderSet::Items(i.ids.clone()),
    }
}

fn category_id(r: &Recipe) -> i32 {
    let name = match &r.kind {
        Kind::Cooking { station, .. } => match (station, r.category.as_str()) {
            (Cook::Smelting, "food") => "furnace_food",
            (Cook::Smelting, "blocks") => "furnace_blocks",
            (Cook::Smelting, _) => "furnace_misc",
            (Cook::Blasting, "blocks") => "blast_furnace_blocks",
            (Cook::Blasting, _) => "blast_furnace_misc",
            (Cook::Smoking, _) => "smoker_food",
            (Cook::Campfire, _) => "campfire",
        },
        Kind::Stonecutting(_) => "stonecutter",
        Kind::SmithTransform { .. } | Kind::SmithTrim { .. } => "smithing",
        _ => match r.category.as_str() {
            "building" | "blocks" => "crafting_building_blocks",
            "redstone" => "crafting_redstone",
            "equipment" => "crafting_equipment",
            _ => "crafting_misc",
        },
    };
    magnetite_data::registries::RECIPE_BOOK_CATEGORY
        .id(&format!("minecraft:{name}"))
        .map_or(0, |i| i as i32)
}

/// Recipe book display of a recipe, none for special recipes.
pub fn display(r: &Recipe) -> Option<RecipeDisplayEntry> {
    let result = SlotDisplay::ItemStack(Box::new(SlotStackTemplate {
        item: r.result.item,
        count: r.result.count,
        components: r.result.components.clone(),
    }));
    let station = |n: &str| SlotDisplay::Item(item_id(n));
    let table = || station("minecraft:crafting_table");
    let reqs = Some(r.ingredients().into_iter().map(holder_set).collect());
    let display = match &r.kind {
        Kind::Shaped(s) => RecipeDisplay::CraftingShaped {
            width: s.w as i32,
            height: s.h as i32,
            ingredients: s
                .cells
                .iter()
                .map(|c| c.as_ref().map_or(SlotDisplay::Empty, slot_display))
                .collect(),
            result,
            station: table(),
        },
        Kind::Shapeless(v) => RecipeDisplay::CraftingShapeless {
            ingredients: v.iter().map(slot_display).collect(),
            result,
            station: table(),
        },
        Kind::Transmute { input, material } => RecipeDisplay::CraftingShapeless {
            ingredients: vec![slot_display(input), slot_display(material)],
            result,
            station: table(),
        },
        Kind::Cooking {
            station: st,
            ingredient,
            xp,
            time,
        } => RecipeDisplay::Furnace {
            ingredient: slot_display(ingredient),
            fuel: SlotDisplay::AnyFuel,
            result,
            station: station(match st {
                Cook::Smelting => "minecraft:furnace",
                Cook::Blasting => "minecraft:blast_furnace",
                Cook::Smoking => "minecraft:smoker",
                Cook::Campfire => "minecraft:campfire",
            }),
            duration: *time,
            experience: *xp,
        },
        Kind::Stonecutting(i) => RecipeDisplay::Stonecutter {
            input: slot_display(i),
            result,
            station: station("minecraft:stonecutter"),
        },
        Kind::SmithTransform {
            template,
            base,
            addition,
        }
        | Kind::SmithTrim {
            template,
            base,
            addition,
            ..
        } => RecipeDisplay::Smithing {
            template: slot_display(template),
            base: slot_display(base),
            addition: slot_display(addition),
            result,
            station: station("minecraft:smithing_table"),
        },
        Kind::Special(..) => return None,
    };
    Some(RecipeDisplayEntry {
        id: r.display_id,
        display,
        group: recipes().group_id(&r.group),
        category: category_id(r),
        crafting_requirements: reqs,
    })
}
