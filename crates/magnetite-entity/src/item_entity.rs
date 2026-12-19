// What an item gives the entity it places.

use crate::item_info::{DYES, component};
use crate::item_nbt::component_to_nbt;
use crate::loot_entity::{HORSE_COLORS, RABBITS, Read, SYNCHED};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};

// Types whose entity data only operators may set.
const OP_ONLY_DATA: [&str; 3] = [
    "minecraft:falling_block",
    "minecraft:command_block_minecart",
    "minecraft:spawner_minecart",
];

// Saved fields that put an entity somewhere else.
const MOVES: [&str; 3] = ["Motion", "Pos", "sleeping_pos"];

/// How far the entity data of an item counts.
#[derive(Debug, Clone, Copy)]
pub struct Trust {
    /// Types only operators may set count.
    pub guarded: bool,
    /// Fields that move the entity count.
    pub moves: bool,
}

impl Trust {
    /// What an item of nobody may set.
    pub const NOBODY: Self = Self {
        guarded: false,
        moves: false,
    };
}

// Components every entity or one type keeps under another saved name.
const PLAIN: &[(&str, &str, &str)] = &[
    ("custom_name", "", "CustomName"),
    ("custom_data", "", "data"),
    ("profile", "mannequin", "profile"),
    ("cushion/color", "cushion", "color"),
];

// Parts of the variant of a tropical fish with their first bit and size.
const FISH: [(&str, i32, i32); 3] = [
    ("tropical_fish/pattern", 0, 0xffff),
    ("tropical_fish/base_color", 16, 0xff),
    ("tropical_fish/pattern_color", 24, 0xff),
];

// Saved form of a component value.
fn saved_as(read: Read, value: &Tag, old: Option<&Tag>) -> Option<Tag> {
    let place = |names: &[&str]| {
        let name = value.as_str()?;
        names.iter().position(|n| *n == name).map(|i| i as i32)
    };
    Some(match read {
        Read::Name => value.clone(),
        Read::Dye => Tag::Byte(place(&DYES)? as i8),
        Read::Ordinal(names) => Tag::Int(place(names)?),
        Read::HorseColor => {
            let marks = old.and_then(Tag::as_i64).unwrap_or(0) as i32 & !0xff;
            Tag::Int(marks | place(HORSE_COLORS)?)
        }
        Read::Rabbit => {
            let name = value.as_str()?;
            let (id, _) = RABBITS.iter().find(|(_, n)| *n == name)?;
            Tag::Int(*id as i32)
        }
    })
}

// Merges one compound into another.
fn merge(into: &mut Compound, other: &Compound) {
    for (k, v) in other {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Writes what a stack says about an entity into its saved form. True when it said anything.
pub fn dress(saved: &mut Compound, stack: &ItemStack, kind: &str, trust: Trust) -> bool {
    let short = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let value = |name: &str| component_to_nbt(name, component(stack, name)?);
    let mut told = false;
    for &(name, only, key) in PLAIN {
        if (only.is_empty() || only == short)
            && let Some(tag) = value(name)
        {
            saved.insert(key.to_owned(), tag);
            told = true;
        }
    }
    for &(name, kinds, key, read) in SYNCHED {
        if kinds.contains(&short)
            && let Some(tag) = value(name)
            && let Some(tag) = saved_as(read, &tag, saved.get(key))
        {
            saved.insert(key.to_owned(), tag);
            told = true;
        }
    }
    let color = match short {
        "sheep" => value("sheep/color"),
        "shulker" => value("shulker/color"),
        _ => None,
    };
    if let Some(tag) = color.and_then(|c| saved_as(Read::Dye, &c, None)) {
        saved.insert("Color".to_owned(), tag);
        told = true;
    }
    if short == "tropical_fish" {
        for (name, shift, mask) in FISH {
            if let Some(ComponentValue::VarInt(part)) = component(stack, name) {
                let old = saved.get("Variant").and_then(Tag::as_i64).unwrap_or(0) as i32;
                let new = (old & !(mask << shift)) | (part & mask) << shift;
                saved.insert("Variant".to_owned(), Tag::Int(new));
                told = true;
            }
        }
    }
    if matches!(short, "villager" | "zombie_villager")
        && let Some(tag) = value("villager/variant")
    {
        let mut data = match saved.get("VillagerData") {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        data.insert("type".to_owned(), tag);
        saved.insert("VillagerData".to_owned(), Tag::Compound(data));
        saved.insert("VillagerDataFinalized".to_owned(), Tag::Byte(1));
        told = true;
    }
    if let Some(ComponentValue::TypedData(data)) = component(stack, "entity_data")
        && let Some(more) = data.tag.as_compound().filter(|c| !c.is_empty())
        && let Some(of) = u32::try_from(data.kind)
            .ok()
            .and_then(magnetite_data::entities::by_id)
        && of.name == kind
        && (trust.guarded || !OP_ONLY_DATA.contains(&kind))
    {
        let mut more = more.clone();
        if !trust.moves {
            more.retain(|k, _| !MOVES.contains(&k.as_str()));
        }
        merge(saved, &more);
        told = true;
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_nbt::item_from_nbt;

    // A stack with components from their saved form.
    fn stack(item: &str, all: &[(&str, Tag)]) -> ItemStack {
        let mut parts = Compound::new();
        for (name, tag) in all {
            parts.insert(format!("minecraft:{name}"), tag.clone());
        }
        let mut saved = Compound::new();
        saved.insert("id".into(), Tag::from(item));
        saved.insert("components".into(), Tag::Compound(parts));
        item_from_nbt(&saved).expect("a stack")
    }

    const ANYONE: Trust = Trust {
        guarded: false,
        moves: true,
    };

    fn dressed(item: &ItemStack, kind: &str, op: bool) -> Option<Compound> {
        let mut saved = Compound::new();
        let trust = Trust {
            guarded: op,
            ..ANYONE
        };
        dress(&mut saved, item, kind, trust).then_some(saved)
    }

    #[test]
    fn plain_items_say_nothing() {
        for (item, kind) in [
            ("minecraft:cow_spawn_egg", "minecraft:cow"),
            ("minecraft:oak_boat", "minecraft:oak_boat"),
            ("minecraft:armor_stand", "minecraft:armor_stand"),
        ] {
            assert_eq!(dressed(&stack(item, &[]), kind, true), None, "{item}");
        }
    }

    #[test]
    fn names_and_looks_reach_the_entity() {
        let named = stack("minecraft:oak_boat", &[("custom_name", Tag::from("Ark"))]);
        let saved = dressed(&named, "minecraft:oak_boat", false).expect("a name");
        assert!(saved.contains_key("CustomName"));
        let red = stack(
            "minecraft:sheep_spawn_egg",
            &[("sheep/color", Tag::from("red"))],
        );
        let saved = dressed(&red, "minecraft:sheep", false).expect("a color");
        assert_eq!(saved.get("Color"), Some(&Tag::Byte(14)));
        // Another type keeps its own look.
        assert_eq!(dressed(&red, "minecraft:cow", false), None);
        let horse = stack(
            "minecraft:horse_spawn_egg",
            &[("horse/variant", Tag::from("black"))],
        );
        let mut saved = Compound::new();
        saved.insert("Variant".into(), Tag::Int(0x302));
        assert!(dress(&mut saved, &horse, "minecraft:horse", ANYONE));
        assert_eq!(saved.get("Variant"), Some(&Tag::Int(0x304)), "marks stay");
    }

    #[test]
    fn only_operators_set_the_data_of_command_minecarts() {
        let mut data = Compound::new();
        data.insert("id".into(), Tag::from("minecraft:command_block_minecart"));
        data.insert("Command".into(), Tag::from("say hi"));
        let item = "minecraft:command_block_minecart";
        let cart = stack(item, &[("entity_data", Tag::Compound(data))]);
        assert_eq!(dressed(&cart, item, false), None);
        let saved = dressed(&cart, item, true).expect("data");
        assert_eq!(saved.get("Command"), Some(&Tag::from("say hi")));
    }
}
