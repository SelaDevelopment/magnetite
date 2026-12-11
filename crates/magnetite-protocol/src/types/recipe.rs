// Recipe book, slot display and stonecutter recipe types.

use super::{ComponentPatch, Holder};
use crate::{Decode, DecodeError, DecodeResult, Encode, read_varint, write_varint};
use magnetite_text::Component;

/// Item holder set, either a tag or a direct list of item ids.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemHolderSet {
    /// Item tag id.
    Tag(String),
    /// Item registry ids.
    Items(Vec<i32>),
}

impl Encode for ItemHolderSet {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Tag(tag) => {
                write_varint(w, 0);
                tag.encode(w);
            }
            Self::Items(ids) => {
                write_varint(w, ids.len() as i32 + 1);
                ids.iter().for_each(|&id| write_varint(w, id));
            }
        }
    }
}

impl Decode for ItemHolderSet {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Self::Tag(String::decode(r)?)),
            n if n > 0 => {
                let n = n as usize - 1;
                if n > r.len() {
                    return Err(DecodeError::BadLength(n as i64));
                }
                Ok(Self::Items(
                    (0..n)
                        .map(|_| read_varint(r))
                        .collect::<DecodeResult<_>>()?,
                ))
            }
            n => Err(DecodeError::BadLength(n as i64)),
        }
    }
}

/// Item template with count and component changes.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SlotStackTemplate {
    /// Item registry id.
    #[mc(varint)]
    pub item: i32,
    /// Stack size.
    #[mc(varint)]
    pub count: i32,
    /// Component changes.
    pub components: ComponentPatch,
}

/// Trim pattern sent inline.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TrimPatternDirect {
    pub asset_id: String,
    pub description: Component,
    /// Decal flag.
    pub decal: bool,
}

/// How a recipe slot is shown.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotDisplay {
    /// Nothing.
    Empty,
    /// Any fuel item.
    AnyFuel,
    /// Display with every potion applied.
    WithAnyPotion(Box<SlotDisplay>),
    /// Display filtered by a component type id.
    OnlyWithComponent {
        /// Source display.
        source: Box<SlotDisplay>,
        /// Data component type id.
        component: i32,
    },
    /// One item by registry id.
    Item(i32),
    /// One item stack.
    ItemStack(Box<SlotStackTemplate>),
    /// Items of a tag or list.
    Tag(ItemHolderSet),
    /// Dye demonstration.
    Dyed {
        /// Dye display.
        dye: Box<SlotDisplay>,
        /// Target display.
        target: Box<SlotDisplay>,
    },
    /// Smithing trim demonstration.
    SmithingTrim {
        /// Base display.
        base: Box<SlotDisplay>,
        /// Material display.
        material: Box<SlotDisplay>,
        /// Pattern holder.
        pattern: Box<Holder<TrimPatternDirect>>,
    },
    /// Input with remainder.
    WithRemainder {
        /// Input display.
        input: Box<SlotDisplay>,
        /// Remainder display.
        remainder: Box<SlotDisplay>,
    },
    /// Several displays cycled.
    Composite(Vec<SlotDisplay>),
}

impl Encode for SlotDisplay {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Empty => write_varint(w, 0),
            Self::AnyFuel => write_varint(w, 1),
            Self::WithAnyPotion(d) => {
                write_varint(w, 2);
                d.encode(w);
            }
            Self::OnlyWithComponent { source, component } => {
                write_varint(w, 3);
                source.encode(w);
                write_varint(w, *component);
            }
            Self::Item(id) => {
                write_varint(w, 4);
                write_varint(w, *id);
            }
            Self::ItemStack(s) => {
                write_varint(w, 5);
                s.encode(w);
            }
            Self::Tag(t) => {
                write_varint(w, 6);
                t.encode(w);
            }
            Self::Dyed { dye, target } => {
                write_varint(w, 7);
                dye.encode(w);
                target.encode(w);
            }
            Self::SmithingTrim {
                base,
                material,
                pattern,
            } => {
                write_varint(w, 8);
                base.encode(w);
                material.encode(w);
                pattern.encode(w);
            }
            Self::WithRemainder { input, remainder } => {
                write_varint(w, 9);
                input.encode(w);
                remainder.encode(w);
            }
            Self::Composite(v) => {
                write_varint(w, 10);
                v.encode(w);
            }
        }
    }
}

fn boxed(r: &mut &[u8]) -> DecodeResult<Box<SlotDisplay>> {
    SlotDisplay::decode(r).map(Box::new)
}

impl Decode for SlotDisplay {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(match read_varint(r)? {
            0 => Self::Empty,
            1 => Self::AnyFuel,
            2 => Self::WithAnyPotion(boxed(r)?),
            3 => Self::OnlyWithComponent {
                source: boxed(r)?,
                component: read_varint(r)?,
            },
            4 => Self::Item(read_varint(r)?),
            5 => Self::ItemStack(Box::new(SlotStackTemplate::decode(r)?)),
            6 => Self::Tag(ItemHolderSet::decode(r)?),
            7 => Self::Dyed {
                dye: boxed(r)?,
                target: boxed(r)?,
            },
            8 => Self::SmithingTrim {
                base: boxed(r)?,
                material: boxed(r)?,
                pattern: Box::new(Decode::decode(r)?),
            },
            9 => Self::WithRemainder {
                input: boxed(r)?,
                remainder: boxed(r)?,
            },
            10 => Self::Composite(Decode::decode(r)?),
            _ => return Err(DecodeError::Invalid("slot display type")),
        })
    }
}

/// How a recipe is shown in the recipe book.
#[derive(Debug, Clone, PartialEq)]
pub enum RecipeDisplay {
    /// Shapeless crafting.
    CraftingShapeless {
        ingredients: Vec<SlotDisplay>,
        result: SlotDisplay,
        /// Crafting station.
        station: SlotDisplay,
    },
    /// Shaped crafting.
    CraftingShaped {
        /// Grid width.
        width: i32,
        /// Grid height.
        height: i32,
        /// Ingredients, width times height of them.
        ingredients: Vec<SlotDisplay>,
        result: SlotDisplay,
        /// Crafting station.
        station: SlotDisplay,
    },
    /// Furnace style cooking.
    Furnace {
        ingredient: SlotDisplay,
        fuel: SlotDisplay,
        result: SlotDisplay,
        /// Crafting station.
        station: SlotDisplay,
        /// Cooking ticks.
        duration: i32,
        experience: f32,
    },
    /// Stonecutting.
    Stonecutter {
        input: SlotDisplay,
        result: SlotDisplay,
        /// Crafting station.
        station: SlotDisplay,
    },
    Smithing {
        template: SlotDisplay,
        base: SlotDisplay,
        addition: SlotDisplay,
        result: SlotDisplay,
        /// Crafting station.
        station: SlotDisplay,
    },
}

impl Encode for RecipeDisplay {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::CraftingShapeless {
                ingredients,
                result,
                station,
            } => {
                write_varint(w, 0);
                ingredients.encode(w);
                result.encode(w);
                station.encode(w);
            }
            Self::CraftingShaped {
                width,
                height,
                ingredients,
                result,
                station,
            } => {
                write_varint(w, 1);
                write_varint(w, *width);
                write_varint(w, *height);
                ingredients.encode(w);
                result.encode(w);
                station.encode(w);
            }
            Self::Furnace {
                ingredient,
                fuel,
                result,
                station,
                duration,
                experience,
            } => {
                write_varint(w, 2);
                ingredient.encode(w);
                fuel.encode(w);
                result.encode(w);
                station.encode(w);
                write_varint(w, *duration);
                experience.encode(w);
            }
            Self::Stonecutter {
                input,
                result,
                station,
            } => {
                write_varint(w, 3);
                input.encode(w);
                result.encode(w);
                station.encode(w);
            }
            Self::Smithing {
                template,
                base,
                addition,
                result,
                station,
            } => {
                write_varint(w, 4);
                template.encode(w);
                base.encode(w);
                addition.encode(w);
                result.encode(w);
                station.encode(w);
            }
        }
    }
}

impl Decode for RecipeDisplay {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(match read_varint(r)? {
            0 => Self::CraftingShapeless {
                ingredients: Decode::decode(r)?,
                result: Decode::decode(r)?,
                station: Decode::decode(r)?,
            },
            1 => Self::CraftingShaped {
                width: read_varint(r)?,
                height: read_varint(r)?,
                ingredients: Decode::decode(r)?,
                result: Decode::decode(r)?,
                station: Decode::decode(r)?,
            },
            2 => Self::Furnace {
                ingredient: Decode::decode(r)?,
                fuel: Decode::decode(r)?,
                result: Decode::decode(r)?,
                station: Decode::decode(r)?,
                duration: read_varint(r)?,
                experience: Decode::decode(r)?,
            },
            3 => Self::Stonecutter {
                input: Decode::decode(r)?,
                result: Decode::decode(r)?,
                station: Decode::decode(r)?,
            },
            4 => Self::Smithing {
                template: Decode::decode(r)?,
                base: Decode::decode(r)?,
                addition: Decode::decode(r)?,
                result: Decode::decode(r)?,
                station: Decode::decode(r)?,
            },
            _ => return Err(DecodeError::Invalid("recipe display type")),
        })
    }
}

/// One recipe book entry.
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeDisplayEntry {
    /// Display id used by the client to refer to the recipe.
    pub id: i32,
    pub display: RecipeDisplay,
    /// Group id, if any.
    pub group: Option<i32>,
    /// Recipe book category registry id.
    pub category: i32,
    /// Required ingredients, if craftable.
    pub crafting_requirements: Option<Vec<ItemHolderSet>>,
}

impl Encode for RecipeDisplayEntry {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.id);
        self.display.encode(w);
        write_varint(w, self.group.map_or(0, |g| g + 1));
        write_varint(w, self.category);
        self.crafting_requirements.encode(w);
    }
}

impl Decode for RecipeDisplayEntry {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            id: read_varint(r)?,
            display: RecipeDisplay::decode(r)?,
            group: match read_varint(r)? {
                0 => None,
                n => Some(n - 1),
            },
            category: read_varint(r)?,
            crafting_requirements: Decode::decode(r)?,
        })
    }
}

/// Recipe book entry with notification flags.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RecipeBookAddEntry {
    /// Entry.
    pub contents: RecipeDisplayEntry,
    /// Bit 0 notification, bit 1 highlight.
    pub flags: u8,
}

/// Open and filter state of one recipe book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Encode, Decode)]
pub struct RecipeBookTypeSettings {
    /// Book is open.
    pub open: bool,
    /// Only craftable recipes shown.
    pub filtering: bool,
}

/// Settings of all recipe books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Encode, Decode)]
pub struct RecipeBookSettings {
    pub crafting: RecipeBookTypeSettings,
    pub furnace: RecipeBookTypeSettings,
    pub blast_furnace: RecipeBookTypeSettings,
    pub smoker: RecipeBookTypeSettings,
}

/// One stonecutter option with its input.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct StonecutterOption {
    /// Accepted input items.
    pub input: ItemHolderSet,
    /// Display of the option.
    pub display: SlotDisplay,
}
