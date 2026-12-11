// Recipe book packets.

use super::{rid, stack};
use crate::samples::{Sample, add};
use crate::types::recipe::{
    RecipeBookAddEntry, RecipeBookSettings as RecipeBookSettingsData, RecipeDisplay,
    StonecutterOption,
};
use crate::types::{Holder, VarInt};
use crate::{Decode, Encode, packet};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_text::Component;

/// Ghost recipe shown in an open crafting screen.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlaceGhostRecipe {
    #[mc(varint)]
    pub container_id: i32,
    /// Recipe display.
    pub display: RecipeDisplay,
}
packet!(PlaceGhostRecipe, Play, Clientbound, cb::PLACE_GHOST_RECIPE);

/// Adds recipes to the recipe book.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RecipeBookAdd {
    pub entries: Vec<RecipeBookAddEntry>,
    /// Replace the whole book.
    pub replace: bool,
}
packet!(RecipeBookAdd, Play, Clientbound, cb::RECIPE_BOOK_ADD);

/// Removes recipes from the recipe book.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RecipeBookRemove {
    /// Recipe display ids.
    pub recipes: Vec<VarInt>,
}
packet!(RecipeBookRemove, Play, Clientbound, cb::RECIPE_BOOK_REMOVE);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RecipeBookSettings {
    /// Settings of all books.
    pub settings: RecipeBookSettingsData,
}
packet!(
    RecipeBookSettings,
    Play,
    Clientbound,
    cb::RECIPE_BOOK_SETTINGS
);

/// Recipe property sets and stonecutter options.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UpdateRecipes {
    /// Property set id with item ids.
    pub item_sets: Vec<(String, Vec<VarInt>)>,
    /// Stonecutter options.
    pub stonecutter: Vec<StonecutterOption>,
}
packet!(UpdateRecipes, Play, Clientbound, cb::UPDATE_RECIPES);

/// Asks the server to fill a recipe.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlaceRecipe {
    #[mc(varint)]
    pub container_id: i32,
    /// Recipe display id.
    #[mc(varint)]
    pub recipe: i32,
    /// Use the maximum amount of items.
    pub use_max_items: bool,
}
packet!(PlaceRecipe, Play, Serverbound, sb::PLACE_RECIPE);

/// Client changes recipe book settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RecipeBookChangeSettings {
    /// 0 crafting, 1 furnace, 2 blast furnace, 3 smoker.
    #[mc(varint)]
    pub book_type: i32,
    /// Book is open.
    pub open: bool,
    /// Only craftable recipes shown.
    pub filtering: bool,
}
packet!(
    RecipeBookChangeSettings,
    Play,
    Serverbound,
    sb::RECIPE_BOOK_CHANGE_SETTINGS
);

/// Client has seen a recipe.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RecipeBookSeenRecipe {
    /// Recipe display id.
    #[mc(varint)]
    pub recipe: i32,
}
packet!(
    RecipeBookSeenRecipe,
    Play,
    Serverbound,
    sb::RECIPE_BOOK_SEEN_RECIPE
);

fn sample_recipe_entry(id: i32) -> crate::types::recipe::RecipeDisplayEntry {
    use crate::types::recipe::{ItemHolderSet, RecipeDisplayEntry, SlotDisplay};
    use magnetite_data::registries as reg;
    let plank = rid(&reg::ITEM, "minecraft:oak_planks");
    RecipeDisplayEntry {
        id,
        display: RecipeDisplay::CraftingShapeless {
            ingredients: vec![SlotDisplay::Item(plank)],
            result: SlotDisplay::ItemStack(Box::new(stack("minecraft:stick", 4))),
            station: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:crafting_table")),
        },
        group: Some(3),
        category: rid(&reg::RECIPE_BOOK_CATEGORY, "minecraft:crafting_misc"),
        crafting_requirements: Some(vec![ItemHolderSet::Items(vec![plank])]),
    }
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use crate::types::recipe::{
        ItemHolderSet, RecipeBookTypeSettings, SlotDisplay, TrimPatternDirect,
    };
    use magnetite_data::registries as reg;
    let _id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    let plank = rid(&reg::ITEM, "minecraft:oak_planks");
    let table = SlotDisplay::Item(rid(&reg::ITEM, "minecraft:crafting_table"));
    let shaped = RecipeDisplay::CraftingShaped {
        width: 2,
        height: 2,
        ingredients: vec![
            SlotDisplay::Item(plank),
            SlotDisplay::Tag(ItemHolderSet::Tag("minecraft:planks".into())),
            SlotDisplay::Empty,
            SlotDisplay::Composite(vec![SlotDisplay::Item(plank), SlotDisplay::AnyFuel]),
        ],
        result: SlotDisplay::ItemStack(Box::new(stack("minecraft:crafting_table", 1))),
        station: table.clone(),
    };
    add(
        out,
        "play/place_ghost_recipe",
        PlaceGhostRecipe {
            container_id: 2,
            display: shaped.clone(),
        },
    );
    let furnace = RecipeDisplay::Furnace {
        ingredient: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:raw_iron")),
        fuel: SlotDisplay::AnyFuel,
        result: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:iron_ingot")),
        station: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:furnace")),
        duration: 200,
        experience: 0.7,
    };
    add(
        out,
        "play/place_ghost_recipe_furnace",
        PlaceGhostRecipe {
            container_id: 3,
            display: furnace.clone(),
        },
    );
    let stonecutter = RecipeDisplay::Stonecutter {
        input: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:stone")),
        result: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:stone_bricks")),
        station: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:stonecutter")),
    };
    let smithing = RecipeDisplay::Smithing {
        template: SlotDisplay::Item(rid(
            &reg::ITEM,
            "minecraft:netherite_upgrade_smithing_template",
        )),
        base: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:diamond_sword")),
        addition: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:netherite_ingot")),
        result: SlotDisplay::ItemStack(Box::new(stack("minecraft:netherite_sword", 1))),
        station: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:smithing_table")),
    };
    add(
        out,
        "play/place_ghost_recipe_stonecutter",
        PlaceGhostRecipe {
            container_id: 1,
            display: stonecutter,
        },
    );
    add(
        out,
        "play/place_ghost_recipe_smithing",
        PlaceGhostRecipe {
            container_id: 1,
            display: smithing,
        },
    );
    // Every slot display variant in one recipe.
    let every = RecipeDisplay::CraftingShapeless {
        ingredients: vec![
            SlotDisplay::WithAnyPotion(Box::new(SlotDisplay::Item(rid(
                &reg::ITEM,
                "minecraft:glass_bottle",
            )))),
            SlotDisplay::OnlyWithComponent {
                source: Box::new(SlotDisplay::Item(plank)),
                component: 0,
            },
            SlotDisplay::Dyed {
                dye: Box::new(SlotDisplay::Item(rid(&reg::ITEM, "minecraft:red_dye"))),
                target: Box::new(SlotDisplay::Item(rid(
                    &reg::ITEM,
                    "minecraft:leather_helmet",
                ))),
            },
            SlotDisplay::SmithingTrim {
                base: Box::new(SlotDisplay::Item(rid(
                    &reg::ITEM,
                    "minecraft:iron_chestplate",
                ))),
                material: Box::new(SlotDisplay::Item(rid(&reg::ITEM, "minecraft:gold_ingot"))),
                pattern: Box::new(Holder::Reference(0)),
            },
            SlotDisplay::SmithingTrim {
                base: Box::new(SlotDisplay::Empty),
                material: Box::new(SlotDisplay::Empty),
                pattern: Box::new(Holder::Direct(TrimPatternDirect {
                    asset_id: "magnetite:custom".into(),
                    description: Component::text("Custom"),
                    decal: false,
                })),
            },
            SlotDisplay::WithRemainder {
                input: Box::new(SlotDisplay::Item(rid(&reg::ITEM, "minecraft:water_bucket"))),
                remainder: Box::new(SlotDisplay::Item(rid(&reg::ITEM, "minecraft:bucket"))),
            },
            SlotDisplay::Tag(ItemHolderSet::Items(vec![
                plank,
                rid(&reg::ITEM, "minecraft:birch_planks"),
            ])),
        ],
        result: SlotDisplay::Empty,
        station: table,
    };
    add(
        out,
        "play/place_ghost_recipe_all_slots",
        PlaceGhostRecipe {
            container_id: 0,
            display: every,
        },
    );

    let mut entry_shaped = sample_recipe_entry(1);
    entry_shaped.display = shaped;
    entry_shaped.group = None;
    entry_shaped.crafting_requirements = None;
    let mut entry_furnace = sample_recipe_entry(2);
    entry_furnace.display = furnace;
    entry_furnace.category = rid(&reg::RECIPE_BOOK_CATEGORY, "minecraft:furnace_food");
    entry_furnace.crafting_requirements = Some(vec![ItemHolderSet::Tag("minecraft:planks".into())]);
    add(
        out,
        "play/recipe_book_add",
        RecipeBookAdd {
            entries: vec![
                RecipeBookAddEntry {
                    contents: sample_recipe_entry(0),
                    flags: 3,
                },
                RecipeBookAddEntry {
                    contents: entry_shaped,
                    flags: 0,
                },
                RecipeBookAddEntry {
                    contents: entry_furnace,
                    flags: 1,
                },
            ],
            replace: true,
        },
    );
    add(
        out,
        "play/recipe_book_add_empty",
        RecipeBookAdd {
            entries: vec![],
            replace: false,
        },
    );
    add(
        out,
        "play/recipe_book_remove",
        RecipeBookRemove {
            recipes: vec![VarInt(0), VarInt(5)],
        },
    );
    add(
        out,
        "play/recipe_book_settings",
        RecipeBookSettings {
            settings: RecipeBookSettingsData {
                crafting: RecipeBookTypeSettings {
                    open: true,
                    filtering: false,
                },
                furnace: RecipeBookTypeSettings {
                    open: false,
                    filtering: true,
                },
                blast_furnace: RecipeBookTypeSettings::default(),
                smoker: RecipeBookTypeSettings {
                    open: true,
                    filtering: true,
                },
            },
        },
    );
    add(
        out,
        "play/update_recipes",
        UpdateRecipes {
            item_sets: vec![
                (
                    "minecraft:furnace_input".into(),
                    vec![VarInt(plank), VarInt(rid(&reg::ITEM, "minecraft:raw_iron"))],
                ),
                ("minecraft:smithing_base".into(), vec![]),
            ],
            stonecutter: vec![
                StonecutterOption {
                    input: ItemHolderSet::Items(vec![rid(&reg::ITEM, "minecraft:stone")]),
                    display: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:stone_bricks")),
                },
                StonecutterOption {
                    input: ItemHolderSet::Tag("minecraft:planks".into()),
                    display: SlotDisplay::Item(rid(&reg::ITEM, "minecraft:oak_stairs")),
                },
            ],
        },
    );
    add(
        out,
        "play/update_recipes_empty",
        UpdateRecipes {
            item_sets: vec![],
            stonecutter: vec![],
        },
    );
    add(
        out,
        "play/place_recipe",
        PlaceRecipe {
            container_id: 2,
            recipe: 4,
            use_max_items: true,
        },
    );
    add(
        out,
        "play/recipe_book_change_settings",
        RecipeBookChangeSettings {
            book_type: 1,
            open: true,
            filtering: false,
        },
    );
    add(
        out,
        "play/recipe_book_seen_recipe",
        RecipeBookSeenRecipe { recipe: 9 },
    );
}
